//! Compiled only by tests/run_owned_pair.py in a private disposable directory.
//! Stand-ins assert the exact pipe, including ticks skipped by the source.
use std::{
    env, fs,
    io::{self, Read, Write},
    process, thread,
    time::Duration,
};

fn packet(tick: u32, rate: u32) -> Vec<u8> {
    let body = b"\0\0\0\x01\x67x\0\0\x01\x68y\0\0\x01\x65z";
    [
        b"SIO1".as_slice(),
        &tick.to_be_bytes(),
        &rate.to_be_bytes(),
        &(1000 + tick as u64).to_be_bytes(),
        &(1050 + tick as u64).to_be_bytes(),
        &(body.len() as u32).to_be_bytes(),
        body,
    ]
    .concat()
}

fn burst_packet(tick: u32) -> Vec<u8> {
    let mut bytes = packet(tick, 8_000_000);
    if tick == 0 {
        bytes[28..32].copy_from_slice(&1_048_576u32.to_be_bytes());
        bytes.resize(1_048_576 + 32, 0xaa);
    }
    bytes
}

fn burst(encoder: bool) {
    let end = b"END1\0\0\x03\x84";
    if encoder {
        let mut out = io::stdout().lock();
        for tick in 0..900 {
            out.write_all(&burst_packet(tick)).unwrap();
        }
        out.write_all(end).unwrap();
    } else {
        let mut input = io::stdin().lock();
        for tick in 0..900 {
            let expected = burst_packet(tick);
            let mut observed = vec![0; expected.len()];
            input.read_exact(&mut observed).unwrap();
            assert!(observed == expected);
            println!("FRAME {} {} {}", tick, tick + 2_000, tick + 3_000);
        }
        let mut trailer = Vec::new();
        input.take(9).read_to_end(&mut trailer).unwrap();
        assert_eq!(trailer, end);
        println!("DONE 900");
    }
}

fn main() {
    let args: Vec<_> = env::args_os().skip(1).collect();
    assert_eq!(args[0], "--live-synthetic");
    let case = args[1].to_str().unwrap();
    let encoder = env::current_exe().unwrap().ends_with("video-encode.exe");
    let marker = fs::File::create(if encoder { "encoded" } else { "decoded" }).unwrap();
    marker.lock().unwrap();
    if case == "10" {
        return burst(encoder);
    }
    let end = b"END1\0\0\0\x02";
    if encoder {
        assert_eq!(args.len(), 4);
        assert_eq!(args[2], "--preset");
        let rate = match args[3].to_str().unwrap() {
            "Low Latency" => 5_000_000,
            "Balanced" => 8_000_000,
            "High Quality" => 12_000_000,
            _ => panic!(),
        };
        let mut out = io::stdout().lock();
        out.write_all(&packet(0, rate)).unwrap();
        out.flush().unwrap();
        if case == "3" {
            thread::sleep(Duration::from_secs(30));
        }
        if case == "7" {
            thread::sleep(Duration::from_millis(650));
        }
        if case == "9" {
            return;
        }
        out.write_all(&packet(4, if case == "1" { rate + 1 } else { rate }))
            .unwrap();
        out.write_all(end).unwrap();
        if case == "2" {
            out.write_all(&[0]).unwrap();
        }
        out.flush().unwrap();
        if case == "8" {
            process::exit(5);
        }
    } else {
        assert_eq!(args.len(), 2);
        if case == "11" {
            process::exit(5);
        }
        let mut bytes = Vec::new();
        io::stdin().take(200).read_to_end(&mut bytes).unwrap();
        assert!(
            [5_000_000, 8_000_000, 12_000_000]
                .into_iter()
                .any(|rate| bytes == [packet(0, rate), packet(4, rate), end.to_vec()].concat())
        );
        if case == "6" {
            thread::sleep(Duration::from_secs(30));
        }
        println!("FRAME 0 2000 2100");
        println!("FRAME {} 3000 0", if case == "4" { 3 } else { 4 });
        println!("DONE 2");
        if case == "5" {
            process::exit(5);
        }
    }
}
