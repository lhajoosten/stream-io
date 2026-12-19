//! One explicit, local metadata query. No profile, listener or media session.
use super::{Display, Failure, Stage};
use std::path::Path;

/// Only the number and dimensions belong in the picker. Keep the exact
/// endpoint in native memory for the subsequent, separately approved share.
pub struct DisplayChoice {
    pub endpoint: Display,
    pub number: u32,
    pub width: u32,
    pub height: u32,
}

/// Call on a dedicated native worker with the installed host codec and its
/// build-time digest. An empty inventory is distinct from a failed query.
pub fn list_displays(
    executable: &Path,
    expected_sha256: [u8; 32],
    adapter: u32,
) -> Result<Vec<DisplayChoice>, Failure> {
    #[cfg(all(windows, not(feature = "loopback-fixture")))]
    {
        let (command, _pin) = probe::command(executable, expected_sha256, adapter)?;
        probe::collect(command, adapter, super::IO_TIMEOUT)
    }
    #[cfg(not(all(windows, not(feature = "loopback-fixture"))))]
    {
        let _ = (executable, expected_sha256, adapter);
        Err(Failure::At(Stage::Setup))
    }
}

#[cfg(any(test, all(windows, not(feature = "loopback-fixture"))))]
mod probe {
    use super::*;
    use crate::live::approval::pinned_command;
    use std::{
        fs::File,
        io::Read,
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    const INVALID: Failure = Failure::At(Stage::Setup);
    const MAX_LINE: usize = 80;
    const MAX_BYTES: usize = 16 * MAX_LINE;
    const POLL: Duration = Duration::from_millis(10);
    const CLEANUP: Duration = Duration::from_secs(2);

    pub(super) fn command(
        executable: &Path,
        expected_sha256: [u8; 32],
        adapter: u32,
    ) -> Result<(Command, File), Failure> {
        if adapter > 15 {
            return Err(INVALID);
        }
        let (mut command, pin) =
            pinned_command(executable.to_owned(), "video-share.exe", expected_sha256)
                .map_err(|_| INVALID)?;
        command
            .stdin(Stdio::null())
            .arg("--list-share-displays")
            .arg(adapter.to_string());
        #[cfg(windows)]
        stream_io_windows::codec::hide_console(&mut command);
        Ok((command, pin))
    }

    fn read(pipe: impl Read, adapter: u32) -> Option<Vec<DisplayChoice>> {
        let mut bytes = Vec::with_capacity(MAX_BYTES + 1);
        pipe.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_BYTES || !bytes.is_ascii() {
            return None;
        }
        let adapter = adapter.to_string();
        let mut previous = None;
        let mut choices = Vec::<DisplayChoice>::new();
        for line in std::str::from_utf8(&bytes).ok()?.split_inclusive('\n') {
            parse_line(line, &adapter, &mut previous, &mut choices)?;
        }
        Some(choices)
    }

    fn parse_line<'a>(
        line: &'a str,
        adapter: &str,
        previous: &mut Option<(u32, &'a str, &'a str)>,
        choices: &mut Vec<DisplayChoice>,
    ) -> Option<()> {
        let row = parse_fields(line, adapter)?;
        let ParsedRow {
            endpoint,
            index,
            number,
            width,
            height,
            device,
            luid,
            extra,
        } = row;
        // One adapter, strictly increasing DXGI outputs, unique Windows labels.
        if extra
            || index > 15
            || !valid_identity(index, device, luid, *previous)?
            || choices.iter().any(|d| d.number == number)
        {
            return None;
        }
        *previous = Some((index, device, luid));
        choices.push(DisplayChoice {
            endpoint,
            number,
            width,
            height,
        });
        Some(())
    }

    struct ParsedRow<'a> {
        endpoint: Display,
        index: u32,
        number: u32,
        width: u32,
        height: u32,
        device: &'a str,
        luid: &'a str,
        extra: bool,
    }

    fn parse_fields<'a>(line: &'a str, adapter: &str) -> Option<ParsedRow<'a>> {
        if line.len() > MAX_LINE {
            return None;
        }
        let line = line.strip_suffix('\n')?;
        let mut fields = line.strip_suffix('\r').unwrap_or(line).split(' ');
        let (label, output, device, luid) = (
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        );
        let (width, height) = dimensions(&mut fields)?;
        let endpoint = Display::parse(adapter, output, device, luid, label)?;
        let index: u32 = output.parse().ok()?;
        let number: u32 = label.strip_prefix("DISPLAY")?.parse().ok()?;
        Some(ParsedRow {
            endpoint,
            index,
            number,
            width,
            height,
            device,
            luid,
            extra: fields.next().is_some(),
        })
    }

    fn dimensions(fields: &mut std::str::Split<'_, char>) -> Option<(u32, u32)> {
        match (fields.next()?, fields.next()?) {
            ("1920", "1080") => Some((1920, 1080)),
            ("2560", "1440") => Some((2560, 1440)),
            _ => None,
        }
    }

    fn valid_identity(
        index: u32,
        device: &str,
        luid: &str,
        previous: Option<(u32, &str, &str)>,
    ) -> Option<bool> {
        let lowercase = device
            .strip_prefix("0x")?
            .bytes()
            .chain(luid.bytes())
            .any(|b| b.is_ascii_lowercase());
        Some(
            !lowercase
                && !previous
                    .is_some_and(|(last, pci, id)| index <= last || device != pci || luid != id),
        )
    }

    pub(super) fn collect(
        mut command: Command,
        adapter: u32,
        timeout: Duration,
    ) -> Result<Vec<DisplayChoice>, Failure> {
        let started = Instant::now();
        let mut child = command.spawn().map_err(|_| INVALID)?;
        drop(command);
        // This reviewed codec is a leaf. Drain while it runs, but require
        // both valid EOF and a successful exit before returning any choice.
        let mut reader = start_reader(&mut child, adapter);
        let failure = match wait_for_inventory(&mut child, &mut reader, started, timeout) {
            Ok(choices) => return Ok(choices),
            Err(failure) => failure,
        };
        cleanup(child, reader)?;
        Err(failure)
    }

    fn wait_for_inventory(
        child: &mut std::process::Child,
        reader: &mut Option<std::thread::JoinHandle<Option<Vec<DisplayChoice>>>>,
        started: Instant,
        timeout: Duration,
    ) -> Result<Vec<DisplayChoice>, Failure> {
        let mut choices = None;
        loop {
            if started.elapsed() >= timeout {
                return Err(Failure::Timeout(Stage::Setup));
            }
            if reader.as_ref().is_some_and(|r| r.is_finished()) {
                choices = reader.take().and_then(|r| r.join().ok().flatten());
            }
            if reader.is_none() && choices.is_none() {
                return Err(INVALID);
            }
            match child.try_wait() {
                Ok(Some(status)) if status.success() => {
                    if let Some(choices) = choices {
                        return Ok(choices);
                    }
                }
                Ok(None) => (),
                _ => return Err(INVALID),
            }
            thread::sleep(POLL);
        }
    }

    fn start_reader(
        child: &mut std::process::Child,
        adapter: u32,
    ) -> Option<std::thread::JoinHandle<Option<Vec<DisplayChoice>>>> {
        child.stdout.take().and_then(|pipe| {
            thread::Builder::new()
                .spawn(move || read(pipe, adapter))
                .ok()
        })
    }

    fn cleanup(
        mut child: std::process::Child,
        reader: Option<std::thread::JoinHandle<Option<Vec<DisplayChoice>>>>,
    ) -> Result<(), Failure> {
        // Terminate on every failure, including failure to start the reader.
        // A racing exit can make kill fail. Only a confirmed wait counts.
        let _ = child.kill();
        let cleanup = Instant::now();
        while !matches!(child.try_wait(), Ok(Some(_)))
            || reader.as_ref().is_some_and(|r| !r.is_finished())
        {
            if cleanup.elapsed() >= CLEANUP {
                return Err(Failure::Cleanup);
            }
            thread::sleep(POLL);
        }
        if let Some(reader) = reader {
            let _ = reader.join();
        }
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::live::{Endpoint, ShareLength};
        use std::{env, fs, process};

        const FIRST: &str = "DISPLAY8 0 0x2704 00000000:0000ABCD 2560 1440\n";
        const LAST: &str = "DISPLAY2 15 0x2704 00000000:0000ABCD 1920 1080\r\n";

        #[test]
        fn empty_or_complete_inventory_preserves_the_exact_share_endpoint() {
            assert!(read(&b""[..], 0).unwrap().is_empty());
            let mut rows = read(format!("{FIRST}{LAST}").as_bytes(), 3).unwrap();
            assert_eq!(rows.len(), 2);
            let first = &rows[0];
            assert_eq!((first.number, first.width, first.height), (8, 2560, 1440));
            let last = rows.pop().unwrap();
            assert_eq!((last.number, last.width, last.height), (2, 1920, 1080));
            let mut share = Command::new("video-share.exe");
            Endpoint::Host(last.endpoint).configure(&mut share, ShareLength::Trial);
            assert!(share.get_args().eq([
                "--share-display-once",
                "3",
                "15",
                "0x2704",
                "00000000:0000ABCD",
                "DISPLAY2",
            ]));
        }

        #[test]
        fn rejects_malformed_records_truncation_and_noncanonical_fields() {
            for (field, invalid) in [
                ("DISPLAY8", "DISPLAY08"),
                ("DISPLAY8", "DISPLAY0"),
                ("DISPLAY8", "DISPLAY100000"),
                (" 0 ", " 00 "),
                (" 0 ", " 16 "),
                (" 0 ", " +1 "),
                (" 0 ", " 0  "),
                ("0x2704", "0X2704"),
                ("0x2704", "0x0000"),
                ("0x2704", "0x270g"),
                ("0ABCD", "0abcd"),
                ("0ABCD", "00000"),
                ("0ABCD", "0ABC"),
                ("2560", "02560"),
                ("2560", "1920"),
                ("1440", "1080"),
                ("\n", ""),
                ("\n", "\r"),
                ("\n", "\r\r\n"),
                ("\n", "\n\n"),
                ("\n", " extra\n"),
                ("\n", "\0\n"),
                ("\n", "é\n"),
            ] {
                assert!(read(FIRST.replace(field, invalid).as_bytes(), 0).is_none());
            }
            let mut stream = std::io::repeat(0).take(100_000);
            assert!(read(&mut stream, 0).is_none());
            assert_eq!(stream.limit(), 100_000 - MAX_BYTES as u64 - 1);
        }

        #[test]
        fn rejects_partial_inventories_repeated_outputs_and_mixed_adapters() {
            for tail in [
                "bad\n".to_owned(),
                LAST.replace("DISPLAY2", "DISPLAY8"),
                LAST.replace(" 15 ", " 0 "),
                LAST.replace("2704", "2705"),
                LAST.replace("0ABCD", "0ABCE"),
            ] {
                assert!(read(format!("{FIRST}{tail}").as_bytes(), 0).is_none());
            }
            assert!(read(format!("{LAST}{FIRST}").as_bytes(), 0).is_none());
        }

        #[test]
        fn requires_fixed_absolute_name_correct_pin_and_valid_adapter() {
            let dir = env::temp_dir().join(format!("inventory-{}", process::id()));
            fs::create_dir(&dir).unwrap();
            let path = dir.join("video-share.exe");
            let other = dir.join("video-encode.exe");
            let bytes = b"synthetic placeholder";
            let hash = crate::policy::sha256(bytes);
            fs::write(&path, bytes).unwrap();
            fs::write(&other, bytes).unwrap();
            assert!(command(Path::new("video-share.exe"), hash, 0).is_err());
            assert!(command(&other, hash, 0).is_err());
            assert!(command(&path, hash, 16).is_err());
            assert!(command(&path, [0; 32], 0).is_err());
            let (query, pin) = command(&path, hash, 15).unwrap();
            assert_eq!(Path::new(query.get_program()), path.canonicalize().unwrap());
            assert!(query.get_args().eq(["--list-share-displays", "15"]));
            #[cfg(windows)]
            {
                assert!(File::options().write(true).open(&path).is_err());
                assert!(fs::remove_file(&path).is_err());
            }
            drop(pin);
            fs::write(&path, b"changed").unwrap();
            assert!(command(&path, hash, 0).is_err());
            fs::remove_file(path).unwrap();
            assert_eq!(collect(query, 15, Duration::ZERO).err(), Some(INVALID));
            fs::remove_file(other).unwrap();
            fs::remove_dir(dir).unwrap();
        }

        #[cfg(any(not(windows), feature = "loopback-fixture"))]
        #[test]
        fn unsupported_builds_refuse_inventory() {
            assert_eq!(
                list_displays(Path::new("video-share.exe"), [0; 32], 0).err(),
                Some(INVALID)
            );
        }

        #[cfg(unix)]
        #[test]
        fn requires_valid_eof_and_successful_exit_and_reaps_stalled_children() {
            let run = |script: &str, limit| {
                let _fork_guard = crate::TEST_FORK_ISOLATION
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let mut cmd = Command::new("/bin/sh");
                cmd.args(["-c", script])
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped());
                collect(cmd, 0, limit)
            };
            let query = format!("printf '{FIRST}'");
            let limit = Duration::from_secs(5);
            assert_eq!(run(&query, limit).unwrap().len(), 1);
            assert_eq!(run(&format!("{query}; exit 1"), limit).err(), Some(INVALID));
            assert_eq!(
                run("printf '%2000s' x; exec /bin/sleep 10", limit).err(),
                Some(INVALID)
            );
            for _ in 0..3 {
                assert_eq!(
                    run("exec /bin/sleep 10", Duration::from_millis(50)).err(),
                    Some(Failure::Timeout(Stage::Setup))
                );
            }
        }
    }
}
