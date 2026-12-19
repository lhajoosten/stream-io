//! Compiled by the fixture runner in tests/runner in a private disposable directory.
//! Stand-ins assert the exact pipe, including ticks skipped by the source.
use std::{
    env, fs,
    io::{self, Read, Write},
    process,
    sync::mpsc,
    thread,
    time::Duration,
};

fn packet(tick: u32, rate: u32) -> Vec<u8> {
    let offset = if tick >= 900 {
        u64::from(tick) * 1_000_000
            / if env::var_os("STREAM_IO_FIXTURE_120").is_some() {
                120
            } else {
                60
            }
    } else {
        u64::from(tick)
    };
    let body = b"\0\0\0\x01\x67x\0\0\x01\x68y\0\0\x01\x65z";
    [
        b"SIO1".as_slice(),
        &tick.to_be_bytes(),
        &rate.to_be_bytes(),
        &(1000 + offset).to_be_bytes(),
        &(1050 + offset).to_be_bytes(),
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
            io::stdout().flush().unwrap();
        }
        let mut trailer = Vec::new();
        input.take(9).read_to_end(&mut trailer).unwrap();
        assert_eq!(trailer, end);
        println!("DONE 900");
    }
}

// All 80 pictures and END fit in 4 KiB. Read ahead independently so
// that an extra picture cannot hide behind a sleeping decoder.
fn delayed_decoder(encoder: bool, case: &str) {
    const COUNT: u32 = 80;
    const WINDOW: u32 = 16;
    let end = [b"END1".as_slice(), &COUNT.to_be_bytes()].concat();
    let picture = |index| packet(index * 2, 8_000_000); // source gaps
    if encoder {
        let mut out = io::stdout().lock();
        for index in 0..COUNT {
            out.write_all(&picture(index)).unwrap();
        }
        out.write_all(&end).unwrap();
        return;
    }

    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut input = io::stdin().lock();
        for index in 0..COUNT {
            let expected = picture(index);
            let mut observed = vec![0; expected.len()];
            input.read_exact(&mut observed).unwrap();
            assert_eq!(observed, expected);
            tx.send(index).unwrap();
        }
        let mut trailer = Vec::new();
        input.take(9).read_to_end(&mut trailer).unwrap();
        assert_eq!(trailer, end);
    });
    let report = |index: u32| {
        println!("FRAME {} {} {}", index * 2, index + 2_000, index + 3_000);
        io::stdout().flush().unwrap();
    };
    for index in 0..COUNT {
        assert_eq!(rx.recv().unwrap(), index);
        if index + 1 < WINDOW || index + 1 == COUNT {
            continue;
        }
        // Sustain progress for over five seconds. Each FRAME must let
        // exactly one more packet through, even at the last source gap.
        assert_eq!(
            rx.recv_timeout(Duration::from_millis(90)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        if case == "25" {
            fs::File::create("window-full").unwrap();
            thread::sleep(Duration::from_secs(30));
        }
        if case == "26" {
            report(1); // wrong oldest tick, no capacity may be released
            thread::sleep(Duration::from_secs(30));
        }
        report(index + 1 - WINDOW);
    }
    // Require END and EOF while all 16 final pictures await drain.
    reader.join().unwrap();
    for index in COUNT - WINDOW..COUNT {
        report(index);
    }
    println!("DONE {COUNT}");
}

// Real Share::run_gameplay workers need time for the simulated local
// owners to change their grants while frames are still moving.
fn gameplay(encoder: bool, long: bool, case: &str) {
    let ticks = 48u32;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    for index in 0..ticks {
        let tick = if long && index == ticks - 1 {
            233_999
        } else {
            index
        };
        let mut expected = packet(tick, 8_000_000);
        if case == "40" && index > 0 {
            // First route during a long still, replacement after motion.
            // Separate encode and acquisition times on the fresh pictures.
            let (source, encoded) = if index <= 20 {
                (1_000u64, 201_000 + u64::from(tick))
            } else {
                (401_000 + u64::from(tick), 451_000 + u64::from(tick))
            };
            expected[12..20].copy_from_slice(&source.to_be_bytes());
            expected[20..28].copy_from_slice(&encoded.to_be_bytes());
        }
        if encoder {
            output.write_all(&expected).unwrap();
            output.flush().unwrap();
            if case == "21" && index == 10 {
                thread::sleep(Duration::from_secs(2));
            }
            thread::sleep(Duration::from_millis(20));
        } else {
            let mut observed = vec![0; expected.len()];
            input.read_exact(&mut observed).unwrap();
            assert_eq!(observed, expected);
            writeln!(output, "FRAME {tick} {} {}", index + 2_000, index + 3_000).unwrap();
        }
    }
    let end = [b"END1".as_slice(), &ticks.to_be_bytes()].concat();
    if encoder {
        output.write_all(&end).unwrap();
    } else {
        let mut trailer = Vec::new();
        input.take(9).read_to_end(&mut trailer).unwrap();
        assert_eq!(trailer, end);
        writeln!(output, "DONE {ticks}").unwrap();
    }
}

fn display_rate(args: &mut Vec<std::ffi::OsString>, fast: bool) -> u32 {
    if let Ok(rate) = env::var("STREAM_IO_FIXTURE_MBPS") {
        assert!(matches!(rate.as_str(), "120" | "240"));
        assert_eq!(args.pop().unwrap(), rate.as_str());
        assert_eq!(args.pop().unwrap(), "--mbps");
        rate.parse::<u32>().unwrap() * 1_000_000
    } else if fast {
        60_000_000
    } else {
        8_000_000
    }
}

fn greeting(output: Option<&str>, high: bool, session: bool) -> &'static str {
    match (output, high, session) {
        (Some("1440"), false, false) => "H1415",
        (Some("1440"), false, true) => "H1465",
        (Some("1600"), false, false) => "H1615",
        (Some("1600"), false, true) => "H1665",
        (Some("1800"), false, false) => "H1815",
        (Some("1800"), false, true) => "H1865",
        (None, false, false) => "VIEW1",
        (None, false, true) => "PLAY1",
        (None, true, false) => "QHD15",
        (None, true, true) => "QHD65",
        _ => panic!(),
    }
}

struct CodecFixture {
    args: Vec<std::ffi::OsString>,
    high: bool,
    output: Option<String>,
    sharing: bool,
    display_rate: u32,
    encoder: bool,
    session: bool,
    last: u32,
}

impl CodecFixture {
    fn new() -> Self {
        let mut args: Vec<_> = env::args_os().skip(1).collect();
        let exe = env::current_exe().unwrap();
        let high = exe.ends_with("video-share-1440.exe") || exe.ends_with("video-decode-1440.exe");
        assert_eq!(high, env::var_os("STREAM_IO_FIXTURE_1440").is_some());
        let output = env::var("STREAM_IO_FIXTURE_120").ok();
        let sharing = if let Some(height) = &output {
            let host = exe.ends_with(format!("video-share-{height}-120.exe"));
            assert!(host || exe.ends_with(format!("video-decode-{height}-120.exe")));
            host
        } else {
            exe.ends_with("video-share.exe") || exe.ends_with("video-share-1440.exe")
        };
        let display_rate = display_rate(&mut args, output.is_some());
        let encoder = sharing || exe.ends_with("video-encode.exe");
        let case = args[1].to_str().unwrap();
        let session = env::var_os("STREAM_IO_FIXTURE_SESSION").is_some();
        let last = match case {
            _ if output.is_some() => {
                if session {
                    467_999
                } else {
                    1_799
                }
            }
            "17" => 233_999,
            "18" => 234_000,
            _ => 4,
        };
        Self {
            args,
            high,
            output,
            sharing,
            display_rate,
            encoder,
            session,
            last,
        }
    }

    fn case(&self) -> &str {
        self.args[1].to_str().unwrap()
    }

    fn validate(&self) {
        let Self {
            args,
            high,
            output,
            sharing,
            encoder,
            session,
            ..
        } = self;
        let (high, sharing, encoder, session) = (*high, *sharing, *encoder, *session);
        let case = self.case();
        if sharing {
            assert_eq!(
                args[0],
                if session {
                    "--share-display-session"
                } else {
                    "--share-display-once"
                }
            );
            assert_eq!(&args[2..], ["2", "0x2704", "00000000:0000ABCD", "DISPLAY3"]);
            let expected = env::var("STREAM_IO_FIXTURE_HINT").unwrap();
            let mut bytes = [0; 23];
            io::stdin().read_exact(&mut bytes).unwrap();
            let tag = greeting(output.as_deref(), high, session);
            assert!(bytes == format!("{tag} {expected}\n").as_bytes());
        } else if env::var_os("STREAM_IO_FIXTURE_HINT").is_some() {
            assert!(!encoder);
            assert_eq!(
                args[0],
                if session {
                    "--live-display-session"
                } else {
                    "--live-display"
                }
            );
        } else if !encoder
            && matches!(
                case,
                "27" | "28" | "29" | "31" | "32" | "33" | "34" | "35" | "36" | "37"
            )
        {
            assert_eq!(args[0], "--live-synthetic-d3d11");
        } else {
            assert_eq!(args[0], "--live-synthetic");
        }
    }

    fn trace(&self) {
        let Self {
            high,
            output,
            encoder,
            ..
        } = self;
        let (high, encoder) = (*high, *encoder);
        let case = self.case();
        if env::var_os("STREAM_IO_DESKTOP_TRACE").is_some() && case != "15" {
            assert!(high || output.as_deref() == Some("1440"));
            // Force concurrent draining. Oversized lines containing a valid
            // suffix and a transport event from the child must be discarded.
            let mut errors = io::stderr().lock();
            errors.write_all(&[b'x'; 100_000]).unwrap();
            writeln!(errors, "SIO1 1 0 999 0\nSIO1 12 0 999 0").unwrap();
            if encoder {
                writeln!(errors, "SIO1 1 0 345 0").unwrap();
            } else {
                writeln!(errors, "SIO1 9 0 0 0\nSIO1 10 0 456 0").unwrap();
            }
        }
    }

    fn special(&self) -> bool {
        let encoder = self.encoder;
        let session = self.session;
        let case = self.case();
        if case == "10" {
            burst(encoder);
            return true;
        }
        if matches!(case, "24" | "25" | "26") {
            delayed_decoder(encoder, case);
            return true;
        }
        if case == "22" {
            let single = [packet(0, 8_000_000), b"END1\0\0\0\x01".to_vec()].concat();
            if encoder {
                io::stdout().write_all(&single).unwrap();
            } else {
                let mut bytes = Vec::new();
                io::stdin().take(200).read_to_end(&mut bytes).unwrap();
                assert_eq!(bytes, single);
                println!("FRAME 0 2000 2100");
                println!("DONE 1");
            }
            return true;
        }
        if case == "23" {
            if encoder {
                // The first picture exceeds the decoder's pipe capacity.
                // A second picture fills the host window without an ACK.
                let mut out = io::stdout().lock();
                out.write_all(&burst_packet(0)).unwrap();
                out.write_all(&burst_packet(1)).unwrap();
                out.write_all(b"END1\0\0\0\x02").unwrap();
            } else {
                thread::sleep(Duration::from_secs(30));
            }
            return true;
        }
        if matches!(case, "20" | "21" | "40") {
            gameplay(encoder, session, case);
            return true;
        }
        false
    }

    fn encoding_rate(&self) -> u32 {
        let args = &self.args;
        let sharing = self.sharing;
        let display_rate = self.display_rate;
        let case = self.case();
        if sharing {
            match case {
                "12" => process::exit(5), // explicit local refusal
                "13" => thread::sleep(Duration::from_secs(30)),
                "14" => thread::sleep(Duration::from_millis(5_300)),
                "15" => {
                    eprintln!("category=error stage=process-dxgi-input");
                    process::exit(1);
                }
                _ => (),
            }
            display_rate
        } else {
            assert_eq!(args.len(), 4);
            assert_eq!(args[2], "--preset");
            match args[3].to_str().unwrap() {
                "Low Latency" => 5_000_000,
                "Balanced" => 8_000_000,
                "High Quality" => 12_000_000,
                _ => panic!(),
            }
        }
    }

    fn encode(&self) {
        let last = self.last;
        let case = self.case();
        let second = |rate| second_packet(case, last, rate);
        let end = b"END1\0\0\0\x02";
        let rate = self.encoding_rate();
        let mut out = io::stdout().lock();
        out.write_all(&packet(0, rate)).unwrap();
        out.flush().unwrap();
        if case == "3" {
            thread::sleep(Duration::from_secs(30));
        }
        if matches!(case, "7" | "16" | "38") {
            thread::sleep(Duration::from_millis(650));
        }
        if case == "9" {
            return;
        }
        let next_rate = match case {
            "1" => rate + 1,
            "41" => 120_000_000, // negotiated 240 Mbps, then switched mid-stream
            _ => rate,
        };
        out.write_all(&second(next_rate)).unwrap();
        out.write_all(end).unwrap();
        if case == "2" {
            out.write_all(&[0]).unwrap();
        }
        out.flush().unwrap();
        if case == "38" {
            // END is ready but closing stdout and exiting are delayed.
            thread::sleep(Duration::from_millis(650));
        }
        if case == "8" {
            process::exit(5);
        }
    }

    fn decoder_receipt(&self) {
        let args = &self.args;
        let case = self.case();
        let last = self.last;
        if args[0] == "--live-synthetic-d3d11" && case != "34" {
            match case {
                "33" => println!("GPU 0 2000 0 hidden"), // no accepted picture
                "35" => println!("GPU 0 2000 2100 busy"), // contradictory receipt
                _ => println!("GPU 0 2000 2100 accepted"),
            }
            println!("GPU {last} 3000 0 readiness");
            match case {
                "33" => println!("STATS 1200 1 0 0 0 0"),
                "36" => (), // previous decoder without statistics
                "37" => println!("STATS 1200 1 0 2 1 1"), // only one acceptance
                _ => println!("STATS 1200 1 0 1 0 0"),
            }
        } else {
            // Case 34 simulates an outdated D3D11 decoder.
            println!("FRAME 0 2000 2100");
            println!("FRAME {} 3000 0", if case == "4" { 3 } else { last });
        }
        println!("DONE 2");
    }

    fn decode(&self) {
        let Self {
            args,
            display_rate,
            last,
            ..
        } = self;
        let (display_rate, last) = (*display_rate, *last);
        let case = self.case();
        let second = |rate| second_packet(case, last, rate);
        let end = b"END1\0\0\0\x02";
        assert_eq!(args.len(), 2);
        if matches!(case, "11" | "32") {
            process::exit(5);
        }
        if matches!(case, "28" | "30") {
            process::exit(6);
        }
        let mut bytes = Vec::new();
        if case == "16" {
            let first = packet(0, display_rate);
            bytes.resize(first.len(), 0);
            io::stdin().read_exact(&mut bytes).unwrap();
            assert!(bytes == first);
            fs::File::create("active").unwrap();
        }
        io::stdin().take(200).read_to_end(&mut bytes).unwrap();
        let expected = |rate| [packet(0, rate), second(rate), end.to_vec()].concat();
        // A permissive stand-in cannot hide a missing transport check.
        if case == "41" {
            if bytes == packet(0, display_rate) {
                return;
            }
            assert_eq!(
                bytes,
                [packet(0, display_rate), second(120_000_000), end.to_vec()].concat()
            );
        } else if env::var_os("STREAM_IO_FIXTURE_HINT").is_some() {
            assert_eq!(bytes, expected(display_rate));
        } else {
            assert!(
                [5_000_000, 8_000_000, 12_000_000]
                    .into_iter()
                    .any(|rate| bytes == expected(rate))
            );
        }
        if case == "6" {
            thread::sleep(Duration::from_secs(30));
        }
        if case == "31" {
            process::exit(4);
        }
        self.decoder_receipt();
        if case == "29" {
            process::exit(7); // even a full receipt must not override device loss
        }
        if case == "5" {
            process::exit(5);
        }
    }
}

fn second_packet(case: &str, last: u32, rate: u32) -> Vec<u8> {
    let mut bytes = packet(last, rate);
    if case == "39" {
        // A new picture tick from the original desktop acquisition.
        bytes[12..20].copy_from_slice(&1000u64.to_be_bytes());
    }
    bytes
}

fn main() {
    let fixture = CodecFixture::new();
    fixture.validate();
    let marker = fs::File::create(if fixture.encoder {
        "encoded"
    } else {
        "decoded"
    })
    .unwrap();
    marker.lock().unwrap();
    fixture.trace();
    if fixture.special() {
        return;
    }
    if fixture.encoder {
        fixture.encode();
    } else {
        fixture.decode();
    }
}
