//! Both binaries use disposable profiles and explicit loopback-only builds.
use super::*;
use std::io::Read;

fn command(role: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_stream-io-setup-test"));
    cmd.arg(role)
        .arg(fixtures())
        .arg(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

fn start(dir: &Path) -> Host {
    let mut host = Host(command("host", dir).spawn().unwrap());
    let mut line = String::new();
    BufReader::new(host.0.stderr.as_mut().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "listener open for 60 seconds");
    host
}

fn preamble() -> Vec<u8> {
    let mut bytes = b"SIOVID01".to_vec();
    for file in ["synthetic-60.csv", "synthetic-60.h264"] {
        bytes.extend(fs::read(fixtures().join(file)).unwrap());
    }
    bytes
}

#[test]
#[ignore = "requires pinned setup fixture"]
fn exact_pipe_and_authenticated_completion() {
    let (host, laptop) = pair("setup");
    let server = start(&host);
    let output = command("laptop", &laptop).output().unwrap();
    assert!(output.status.success());
    server.finish(true);
    assert_eq!(
        String::from_utf8(output.stderr)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["setup test connected", "setup test received 600 pictures"]
    );
    let index = fs::read_to_string(fixtures().join("synthetic-60.csv")).unwrap();
    let clip = fs::read(fixtures().join("synthetic-60.h264")).unwrap();
    let mut expected = preamble();
    for (tick, row) in index.lines().skip(4).cycle().take(600).enumerate() {
        let fields: Vec<_> = row
            .split(',')
            .map(|s| s.parse::<usize>().unwrap())
            .collect();
        let (offset, length) = (fields[1], fields[2]);
        expected.extend(b"AU01");
        expected.extend((tick as u32 + 1).to_be_bytes());
        expected.extend((tick as u64 * 10_000_000 / 60).to_be_bytes());
        expected.extend((length as u32).to_be_bytes());
        expected.extend(&clip[offset..offset + length]);
    }
    expected.extend(b"SIOEND01");
    assert_eq!(expected.len(), output.stdout.len());
    assert!(expected == output.stdout);
    println!("Exact setup preamble, 600 indexed units, authenticated end marker and EOF");
}

#[test]
#[ignore = "requires pinned setup fixture"]
fn no_preamble_without_approval_and_distinct_opening() {
    let (host, laptop) = pair("wrong-mode");
    let denied = |dir: &Path| {
        let output = command("laptop", dir).output().unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    };
    let server = Host::start(&host);
    denied(&laptop);
    server.finish(false);

    let (host, laptop) = pair("wrong-v601");
    let server = Host::launch(
        host_command(&host, 5)
            .arg("--synthetic-video")
            .arg(fixtures()),
    );
    denied(&laptop);
    server.finish(false);

    let (host, laptop) = pair("no-setup");
    let server = start(&host);
    assert!(
        !command("laptop", &laptop)
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        review(&laptop, Role::Laptop, |_| true).unwrap(),
        Change::Revoked
    );
    denied(&laptop);
    let other = profile("other-laptop", "alternate-laptop", "host", 1);
    fs::copy(
        host.join("host-address.txt"),
        other.join("host-address.txt"),
    )
    .unwrap();
    approve(&other, Role::Laptop);
    denied(&other);
    server.finish(false);

    let (host, laptop) = pair("no-setup-client");
    let server = start(&host);
    denied_client(&laptop);
    server.finish(false);
}

#[test]
#[ignore = "requires pinned setup fixture"]
fn both_references_required_before_listening() {
    let (host, _) = pair("setup-references");
    let bundle = fixtures().join("bad");
    fs::create_dir(&bundle).unwrap();
    for bad in ["synthetic-60.csv", "synthetic-60.h264"] {
        for file in ["synthetic-60.csv", "synthetic-60.h264"] {
            let mut payload = fs::read(fixtures().join(file)).unwrap();
            if file == bad {
                payload[0] ^= 1;
            }
            fs::write(bundle.join(file), payload).unwrap();
        }
        let output = Command::new(env!("CARGO_BIN_EXE_stream-io-setup-test"))
            .arg("host")
            .arg(&bundle)
            .arg(&host)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap().trim(),
            "setup test failed or declined"
        );
    }
}

#[test]
#[ignore = "requires pinned setup fixture"]
fn revocation_and_broken_pipe_abort_in_flight_without_success() {
    for case in [
        "revoke-server",
        "revoke-laptop",
        "broken-pipe",
        "disconnect",
    ] {
        let (host, laptop) = pair(case);
        let mut server = start(&host);
        let mut client = Host(command("laptop", &laptop).spawn().unwrap());
        let mut out = client.0.stdout.take().unwrap();
        let mut prefix = vec![0; preamble().len() + 4];
        out.read_exact(&mut prefix).unwrap();
        assert!(prefix.starts_with(&preamble()) && prefix.ends_with(b"AU01"));
        match case {
            "revoke-server" => {
                review(&host, Role::Host, |_| true).unwrap();
            }
            "revoke-laptop" => {
                review(&laptop, Role::Laptop, |_| true).unwrap();
            }
            "disconnect" => server.0.kill().unwrap(),
            _ => {}
        }
        if case == "broken-pipe" {
            drop(out);
        } else {
            let mut rest = vec![];
            out.take(250_000).read_to_end(&mut rest).unwrap();
            assert!(!rest.ends_with(b"SIOEND01"));
        }
        client.finish(false);
        server.finish(false);
    }
}

#[test]
#[ignore = "requires pinned setup fixture"]
fn stalled_pipe_expires_while_reader_remains_open() {
    let (host, laptop) = pair("setup-stall");
    let server = start(&host);
    let mut client = Host(command("laptop", &laptop).spawn().unwrap());
    let mut tag = [0; 8];
    client
        .0
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut tag)
        .unwrap();
    assert_eq!(&tag, b"SIOVID01");
    let start = Instant::now();
    while client.0.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(20));
    }
    client.finish(false);
    server.finish(false);
}
