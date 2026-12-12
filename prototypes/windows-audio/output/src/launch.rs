//! Explicit opt-in for one display share with separately granted channels.
#![forbid(unsafe_code)]
use crate::game::session::End;
use std::{ffi::OsString, path::PathBuf};
use stream_io_native_session::live::{
    Display, Endpoint, Failure, Share, ShareLength, Stage, gameplay::Reason,
};

pub struct Request {
    pub endpoint: Endpoint,
    pub executable: PathBuf,
    pub expected_sha256: [u8; 32],
    pub length: ShareLength,
}

pub fn mode(mut args: impl Iterator<Item = OsString>) -> Option<Request> {
    if args.next()? != "--owner-approved" || args.next()? != "--play" {
        return None;
    }
    let role = args.next()?;
    let adapter = args.next()?;
    let adapter = adapter.to_str()?;
    let endpoint = match role.to_str()? {
        "host" => Endpoint::Host(Display::parse(
            adapter,
            args.next()?.to_str()?,
            args.next()?.to_str()?,
            args.next()?.to_str()?,
            args.next()?.to_str()?,
        )?),
        "laptop" => {
            let number: u32 = adapter.parse().ok()?;
            if number.to_string() != adapter {
                return None;
            }
            Endpoint::Laptop(number)
        }
        _ => return None,
    };
    let executable = args.next()?;
    if executable.is_empty() {
        return None;
    }
    let digest = args.next()?;
    let digest = digest.to_str()?;
    if digest.len() != 64 || !digest.bytes().all(|n| n.is_ascii_hexdigit()) {
        return None;
    }
    let mut expected_sha256 = [0; 32];
    for (i, byte) in expected_sha256.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16).ok()?;
    }
    let length = match args.next() {
        None => ShareLength::Trial,
        Some(arg) if arg == "--up-to-65-minutes" && args.next().is_none() => {
            ShareLength::UpTo65Minutes
        }
        _ => return None,
    };
    Some(Request {
        endpoint,
        executable: executable.into(),
        expected_sha256,
        length,
    })
}

impl Request {
    pub fn into_share(self, #[cfg(unix)] fixture: PathBuf) -> (Share, ShareLength) {
        (
            Share {
                endpoint: self.endpoint,
                executable: self.executable,
                expected_sha256: self.expected_sha256,
                #[cfg(unix)]
                fixture,
            },
            self.length,
        )
    }
}

fn advice(end: &End) -> &'static str {
    match (end.failure, end.reason) {
        (Failure::Cleanup, _) => {
            "Busy or cleanup unconfirmed. Verify both processes, the local output and the share fence before a fresh attempt."
        }
        (Failure::ViewerClosed, _) => "Disconnected in the local viewer.",
        (Failure::Cancelled, _) => "Stopped locally.",
        (_, Some(Reason::HostStopped)) => "The authenticated host stopped sharing.",
        (_, Some(Reason::Revoked)) => {
            "Access was revoked. Review enrollment before a fresh attempt."
        }
        (Failure::Timeout(_), _) | (_, Some(Reason::Timeout)) => {
            "The session timed out. Check both ends and the network."
        }
        (Failure::At(Stage::Approval), _) => {
            "Check enrollment and confirm the paired device for a fresh attempt."
        }
        (Failure::At(Stage::Setup), _) => {
            "Check the controls, reviewed codec path and local SHA-256."
        }
        _ => {
            "The session ended without a confirmed cause. Check both owners, device access and pairing."
        }
    }
}

#[cfg(windows)]
pub fn run(request: Request) -> std::process::ExitCode {
    use crate::game::session::Outcome;
    use std::process::ExitCode;
    use stream_io_native_session::Role;
    let laptop = request.endpoint.role() == Role::Laptop;
    match crate::wasapi::play(request) {
        Ok(Outcome { video, audio, sync }) => {
            println!(
                "Gameplay closed. {} pictures at {} requested. Audio routes={} blocks={} dropped={} underruns={} failures={}",
                video.frames.len(),
                video.preset.name(),
                audio.routes,
                audio.blocks,
                audio.dropped,
                audio.underruns,
                audio.failures
            );
            if laptop && sync.matched != 0 {
                let reference = match sync.within_reference(audio.blocks) {
                    Some(true) => "within",
                    Some(false) => "exceeded",
                    None => "incomplete",
                };
                println!(
                    "Software estimate only. Paint matches={} peak_abs_offset_us={} peak_drift_us={} offline_reference={reference}",
                    sync.matched, sync.peak_offset_us, sync.peak_drift_us
                );
            } else if laptop {
                println!("No matching audio and software paint markers. A/V estimate unavailable.");
            }
            ExitCode::SUCCESS
        }
        Err(end) => {
            eprintln!("Gameplay incomplete ({:?}). {}", end.failure, advice(&end));
            if end.failure == Failure::ViewerClosed {
                ExitCode::from(5)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stream_io_native_session::Role;

    #[test]
    fn exact_owner_approved_gameplay_modes_do_not_restore_grants() {
        let parse = |s: &str| mode(s.split_ascii_whitespace().map(OsString::from));
        let pin = "A1".repeat(32);
        let host =
            format!("--owner-approved --play host 0 1 0x2704 00000000:0000ABCD DISPLAY1 EXE {pin}");
        let laptop = format!("--owner-approved --play laptop 2 EXE {pin}");
        let request = parse(&host).unwrap();
        assert_eq!(request.length, ShareLength::Trial);
        assert!(request.endpoint.role() == Role::Host);
        assert_eq!(request.executable, PathBuf::from("EXE"));
        assert_eq!(request.expected_sha256, [0xa1; 32]);
        let (share, length) = request.into_share(
            #[cfg(unix)]
            PathBuf::from("fixture"),
        );
        assert!(share.endpoint.role() == Role::Host);
        assert_eq!(length, ShareLength::Trial);
        let request = parse(&format!("{laptop} --up-to-65-minutes")).unwrap();
        assert_eq!(request.length, ShareLength::UpTo65Minutes);
        assert!(request.endpoint.role() == Role::Laptop);
        for bad in [
            laptop.replace("--owner-approved ", ""),
            laptop.replace("--play ", ""),
            laptop.replace("laptop 2", "laptop 02"),
            laptop.replace("laptop 2", "host 2"),
            laptop.replace(&pin, &"G1".repeat(32)),
            laptop.replace(&pin, &pin[1..]),
            host.replace("DISPLAY1", "DISPLAY0"),
            format!("{host} --audio"),
            format!("{host} --input"),
            format!("{host} --up-to-65-minutes --up-to-65-minutes"),
            format!("{laptop} --approve-once DIR"),
        ] {
            assert!(parse(&bad).is_none());
        }
    }

    #[test]
    fn only_a_confirmed_reason_identifies_peer_intent() {
        let transfer = Failure::At(Stage::Transfer);
        let diagnosis = |failure, reason| advice(&End { failure, reason });
        assert!(diagnosis(transfer, None).contains("without a confirmed cause"));
        assert!(diagnosis(transfer, Some(Reason::HostStopped)).contains("authenticated host"));
        assert!(diagnosis(transfer, Some(Reason::Revoked)).contains("revoked"));
        assert!(diagnosis(transfer, Some(Reason::Timeout)).contains("timed out"));
        assert!(diagnosis(Failure::Timeout(Stage::Connection), None).contains("timed out"));
        assert!(diagnosis(Failure::Cancelled, None).contains("locally"));
        assert!(diagnosis(Failure::ViewerClosed, None).contains("local viewer"));
        assert!(
            diagnosis(Failure::Cleanup, Some(Reason::HostStopped)).contains("cleanup unconfirmed")
        );
    }
}
