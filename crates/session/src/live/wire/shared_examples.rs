use super::{FrameError, MAX_BODY, ShareLength, Stream};

// The fixed bytes are shared with the portable native writer and reader tests.
fn fixture(fast: bool) -> Vec<u8> {
    let hex = include_str!("../../../../../tests/fixtures/live-framing.hex")
        .lines()
        .nth(if fast { 2 } else { 1 })
        .unwrap();
    hex.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn check(bytes: &[u8], fast: bool, expected: Option<FrameError>) {
    let mut stream = Stream::new(
        if fast { 60_000_000 } else { 8_000_000 },
        ShareLength::Trial,
        fast,
    );
    let mut input = bytes;
    loop {
        match stream.next(&mut input) {
            Ok(false) => (),
            Ok(true) => {
                assert_eq!(expected, None);
                assert!(input.is_empty());
                assert_eq!(
                    stream.frames.iter().map(|f| f.tick).collect::<Vec<_>>(),
                    [0, 7]
                );
                break;
            }
            Err(error) => {
                assert_eq!(error.downcast_ref::<FrameError>().copied(), expected);
                assert!(expected.is_some());
                break;
            }
        }
    }
}

fn put32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

#[test]
fn shared_live_framing_examples() {
    for fast in [false, true] {
        let golden = fixture(fast);
        let second = 32 + usize::from(golden[31]);
        let end = second + 32 + 5;
        assert_eq!(golden.len(), end + 8);
        check(&golden, fast, None);
        for (offset, value, error) in [
            (second + 4, 0, FrameError::InvalidTick),
            (
                second + 4,
                if fast { 1800 } else { 900 },
                FrameError::InvalidTick,
            ),
            (
                second + 8,
                if fast { 8_000_000 } else { 60_000_000 },
                FrameError::WrongBitrate,
            ),
            (second + 28, 0, FrameError::InvalidSize),
            (second + 28, MAX_BODY as u32 + 1, FrameError::InvalidSize),
            (end + 4, 7, FrameError::InvalidTotal),
        ] {
            let mut bad = golden.clone();
            put32(&mut bad, offset, value);
            check(&bad, fast, Some(error));
        }
        let mut bad = golden.clone();
        bad[second + 27] = 99;
        check(&bad, fast, Some(FrameError::InvalidTimestamp));

        // The native receiver owns codec-profile validation; Rust screens the
        // Annex B envelope, so this framing layer deliberately accepts it.
        bad = golden.clone();
        bad[37] = 100;
        check(&bad, fast, None);

        let mut maximum = golden[..end].to_vec();
        put32(&mut maximum, second + 28, MAX_BODY as u32);
        maximum.resize(second + 32 + MAX_BODY, 0xff);
        maximum.extend_from_slice(&golden[end..]);
        check(&maximum, fast, None);
    }
}
