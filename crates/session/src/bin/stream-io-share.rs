//! Native, view-only display handoff. No synthetic switches or saved requests.
use std::{io, process::ExitCode};
use stream_io_native_session::live::{Display, Endpoint, Failure, Share, ShareLength, Stage};

#[path = "stream-io-live-test/console.rs"]
mod console;
#[path = "stream-io-live-test/diagnostics.rs"]
mod diagnostics;

const TRIAL: &str = "live_display";

fn request() -> Option<(Share, ShareLength)> {
    let mut args = std::env::args_os().skip(1);
    let endpoint = parse_endpoint(&mut args)?;
    let executable = args.next()?.into();
    let expected_sha256 = console::pin(args.next()?.to_str()?)?;
    #[cfg(feature = "loopback-fixture")]
    let fixture = {
        if args.next()? != "--approve-once" {
            return None;
        }
        args.next()?.into()
    };
    let length = parse_length(&mut args)?;
    Some((
        Share {
            endpoint,
            executable,
            expected_sha256,
            #[cfg(feature = "loopback-fixture")]
            fixture,
        },
        length,
    ))
}

fn parse_length(args: &mut impl Iterator<Item = std::ffi::OsString>) -> Option<ShareLength> {
    Some(match args.next() {
        None => ShareLength::Trial,
        Some(flag) if flag == "--up-to-65-minutes" && args.next().is_none() => {
            ShareLength::UpTo65Minutes
        }
        _ => return None,
    })
}

fn parse_endpoint(args: &mut impl Iterator<Item = std::ffi::OsString>) -> Option<Endpoint> {
    let role = args.next()?;
    let adapter = args.next()?;
    let adapter = adapter.to_str()?;
    Some(match role.to_str()? {
        "host" => Endpoint::Host(parse_display(adapter, args)?),
        "laptop" => {
            let number: u32 = adapter.parse().ok()?;
            if number.to_string() != adapter {
                return None;
            }
            Endpoint::Laptop(number)
        }
        _ => return None,
    })
}

fn parse_display(
    adapter: &str,
    args: &mut impl Iterator<Item = std::ffi::OsString>,
) -> Option<Display> {
    Display::parse(
        adapter,
        args.next()?.to_str()?,
        args.next()?.to_str()?,
        args.next()?.to_str()?,
        args.next()?.to_str()?,
    )
}

fn advice(reason: Failure) -> &'static str {
    match reason {
        Failure::Cleanup => {
            "Busy or cleanup unconfirmed. Verify both processes and the local share fence before a fresh attempt."
        }
        Failure::ViewerClosed => "Disconnected in the local viewer.",
        Failure::Cancelled => "Stopped locally.",
        Failure::At(Stage::Approval) => "Check the local pairing and fresh approval.",
        Failure::At(Stage::Setup) => "Check the reviewed local codec, its path and SHA-256.",
        _ => "Verify both pairings, builds, display selection and hardware support.",
    }
}

fn main() -> ExitCode {
    let Some((request, length)) = request() else {
        eprintln!(
            "Expected host ADAPTER OUTPUT 0xDEVICE HIGH8:LOW8 DISPLAYn ABSOLUTE_EXE SHA256 [--up-to-65-minutes]\n      or laptop ADAPTER ABSOLUTE_EXE SHA256 [--up-to-65-minutes]"
        );
        return ExitCode::from(2);
    };
    if !console::install() {
        return ExitCode::FAILURE;
    }
    let role = request.endpoint.role();
    match request.run_for(length, console::cancelled) {
        Ok(report) => {
            let mut out = io::stdout().lock();
            let written = match length {
                ShareLength::Trial => diagnostics::write_report(&mut out, role, &report),
                ShareLength::UpTo65Minutes
                | ShareLength::OneMinute
                | ShareLength::FiveMinutes
                | ShareLength::FifteenMinutes
                | ShareLength::SixtyMinutes => {
                    diagnostics::write_for(&mut out, role, &report, length)
                }
            };
            if written.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(reason) => {
            let advice = advice(reason);
            eprintln!("Display share incomplete ({reason:?}). {advice}");
            if reason == Failure::ViewerClosed {
                ExitCode::from(5)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}
