use std::{io, time::Instant};

use crate::transport::{TIMEOUT, Tls, reject, remaining};

pub const MAX_BODY: usize = 1024;
pub const SUBSCRIBE: u8 = 1;
#[cfg(test)]
pub const AU: u8 = 2;
pub const END: u8 = 3;

pub fn send_frame(tls: &mut Tls, kind: u8, body: &[u8]) -> io::Result<()> {
    if body.len() > MAX_BODY {
        return Err(reject("frame length exceeds the replay limit"));
    }
    let mut frame = Vec::with_capacity(5 + body.len());
    frame.push(kind);
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(body);
    tls.send(&frame)
}

fn recv_exact(tls: &mut Tls, mut body: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !body.is_empty() {
        remaining(deadline, "replay read deadline exceeded")?;
        match tls.read(body, deadline) {
            Ok(0) => return Err(reject("unexpected transport EOF")),
            Ok(count) => body = &mut body[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                return Err(reject("unexpected transport EOF"));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "replay read deadline exceeded",
                ));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub fn recv_frame(tls: &mut Tls, deadline: Instant) -> io::Result<(u8, Vec<u8>)> {
    let mut header = [0; 5];
    recv_exact(tls, &mut header, deadline)?;
    let length = u32::from_be_bytes(header[1..].try_into().unwrap()) as usize;
    if length > MAX_BODY {
        return Err(reject("frame length exceeds the replay limit"));
    }
    let mut body = vec![0; length];
    recv_exact(tls, &mut body, deadline)?;
    Ok((header[0], body))
}

pub fn subscribe(tls: &mut Tls, subscription: &[u8]) -> io::Result<()> {
    send_frame(tls, SUBSCRIBE, subscription)
}

pub fn require_subscription(
    tls: &mut Tls,
    subscription: &[u8],
    message: &'static str,
) -> io::Result<()> {
    let (kind, body) = recv_frame(tls, Instant::now() + TIMEOUT)?;
    if kind != SUBSCRIBE || body != subscription {
        return Err(reject(message));
    }
    Ok(())
}

#[cfg(test)]
pub mod stub {
    use super::*;
    use crate::transport::digest;
    use std::time::Duration;
    use subtle::ConstantTimeEq;

    const SUBSCRIPTION: &[u8] = b"stub-video-v1";

    #[derive(Debug, PartialEq, Eq)]
    pub struct Unit<'a>(pub u16, pub u64, pub &'a [u8]);

    pub const STUB: [Unit<'static>; 3] = [
        Unit(1, 0, b"stub-picture-\x00\x01"),
        Unit(2, 166_666, b"stub-picture-\x00\x02"),
        Unit(3, 333_333, b"stub-picture-\x00\x03"),
    ];

    pub fn send_subscription(tls: &mut Tls) -> io::Result<()> {
        subscribe(tls, SUBSCRIPTION)
    }

    pub fn require_stub(tls: &mut Tls) -> io::Result<()> {
        require_subscription(
            tls,
            SUBSCRIPTION,
            "only the fixed read-only video subscription is allowed",
        )
    }

    pub fn send_unit(tls: &mut Tls, unit: &Unit<'_>) -> io::Result<()> {
        let mut bytes = Vec::with_capacity(10 + unit.2.len());
        bytes.extend_from_slice(&unit.0.to_be_bytes());
        bytes.extend_from_slice(&unit.1.to_be_bytes());
        bytes.extend_from_slice(unit.2);
        send_frame(tls, AU, &bytes)
    }

    pub fn send_stub(
        tls: &mut Tls,
        after_first: impl FnOnce() -> io::Result<()>,
        before_end: impl FnOnce(),
    ) -> io::Result<()> {
        require_stub(tls)?;
        send_unit(tls, &STUB[0])?;
        after_first()?;
        for unit in &STUB[1..] {
            send_unit(tls, unit)?;
        }
        before_end();
        send_frame(tls, END, &[])
    }

    fn validate_unit(body: &[u8], count: usize) -> io::Result<Unit<'_>> {
        let expected = STUB
            .get(count)
            .ok_or_else(|| reject("too many access unit markers"))?;
        let frame = Unit(
            u16::from_be_bytes(body[..2].try_into().unwrap()),
            u64::from_be_bytes(body[2..10].try_into().unwrap()),
            &body[10..],
        );
        if frame.0 != expected.0
            || frame.1 != expected.1
            || !bool::from(digest(frame.2).ct_eq(&digest(expected.2)))
        {
            return Err(reject("access unit marker identity or digest mismatch"));
        }
        Ok(frame)
    }

    pub fn receive_stub(
        tls: &mut Tls,
        timeout: Duration,
        mut verified: impl FnMut(Unit<'_>),
    ) -> io::Result<usize> {
        send_subscription(tls)?;
        let deadline = Instant::now() + timeout;
        let mut count = 0;
        loop {
            let (kind, body) = recv_frame(tls, deadline)?;
            if kind == END && body.is_empty() {
                if count != STUB.len() {
                    return Err(reject("END arrived before the complete replay"));
                }
                return Ok(count);
            }
            if kind != AU || body.len() <= 10 {
                return Err(reject("unexpected replay message"));
            }
            let frame = validate_unit(&body, count)?;
            verified(frame);
            count += 1;
        }
    }
}
