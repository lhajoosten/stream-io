use std::{io, process::ExitCode};
use stream_io_native_session::{
    Role,
    live::{Failure, Limit, Presenter, Request, Stage, Step},
};

#[path = "stream-io-live-test/diagnostics.rs"]
mod diagnostics;

#[path = "stream-io-live-test/console.rs"]
mod console;

const TRIAL: &str = "live_synthetic";

fn request() -> Option<Request> {
    let mut args = std::env::args_os().skip(1);
    let role = match args.next()?.to_str()? {
        "host" => Role::Host,
        "laptop" => Role::Laptop,
        _ => return None,
    };
    let adapter = args.next()?;
    let digits = adapter.to_str()?;
    if digits.len() > 10 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let adapter = digits.parse().ok()?;
    let preset = match args.next()?.to_str()? {
        "Saved" if role == Role::Laptop => None,
        name => Some(name.parse().ok()?),
    };
    let executable = args.next()?.into();
    let expected_sha256 = console::pin(args.next()?.to_str()?)?;
    #[cfg(feature = "loopback-fixture")]
    let fixture = {
        if args.next()? != "--approve-once" {
            return None;
        }
        args.next()?.into()
    };
    let mut save_working = false;
    let mut presenter = Presenter::Reference;
    for flag in args {
        if role != Role::Laptop {
            return None;
        }
        match flag.to_str()? {
            "--save-working" if !save_working => save_working = true,
            "--d3d11" if presenter == Presenter::Reference => presenter = Presenter::D3d11,
            _ => return None,
        }
    }
    Some(Request {
        role,
        presenter,
        adapter,
        preset,
        executable,
        expected_sha256,
        save_working,
        #[cfg(feature = "loopback-fixture")]
        fixture,
    })
}

fn main() -> ExitCode {
    let Some(request) = request() else {
        eprintln!(
            "Expected host|laptop ADAPTER PRESET ABSOLUTE_EXE SHA256 [--save-working] [--d3d11] (both flags laptop only)"
        );
        return ExitCode::from(2);
    };
    if !console::install() {
        return ExitCode::FAILURE;
    }
    let role = request.role;
    match request.run(console::cancelled) {
        Ok(report) => match diagnostics::write_report(&mut io::stdout().lock(), role, &report) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Err(reason) => {
            let advice = match reason {
                Failure::Cleanup => {
                    "Cleanup unconfirmed. Keep both sides stopped and verify release."
                }
                Failure::ViewerClosed => {
                    "Disconnected in the local viewer. Both approvals are required to restart."
                }
                Failure::D3d11Unavailable => {
                    "D3D11 presentation failed or is unsupported. For a new GDI reference test, omit --d3d11 and approve again on both devices."
                }
                Failure::D3d11DeviceLost => {
                    "D3D11 device lost. Check the laptop adapter. For a new GDI reference test, omit --d3d11 and approve again on both devices."
                }
                Failure::Cancelled => "Stopped. A new attempt needs both approvals.",
                Failure::Interrupted(observation) => match observation.step {
                    Step::EncoderRead | Step::EncoderDrain => {
                        "Check the encoder and selected adapter on the gaming PC."
                    }
                    Step::DecoderWrite | Step::DecoderDrain => {
                        "Check the laptop decoder and keep the player visible."
                    }
                    Step::Ack | Step::DrainAck => {
                        "Compare the laptop result. A delayed reply alone cannot identify the cause."
                    }
                    Step::Send | Step::Receive | Step::Reply => {
                        "Check the other result and the private LAN."
                    }
                    Step::Close => "Compare both results and verify that both tests stopped.",
                },
                Failure::At(Stage::Save) => "Test completed but the preset could not be saved.",
                Failure::At(Stage::Approval) => "Check the paired PC, consent and saved choice.",
                _ => {
                    "Check pairing, matching requests, approved builds and adapter support. Try Saved if available."
                }
            };
            match reason {
                Failure::Interrupted(observation) => {
                    let step = observation.step.code();
                    let last = observation.last.map_or("unknown", Step::code);
                    let limit = observation.limit.map_or("none", Limit::code);
                    eprintln!(
                        "Live test interrupted. step={step} last={last} limit={limit} {advice}"
                    );
                }
                Failure::At(stage) => eprintln!("Live test ended at {stage:?}. {advice}"),
                Failure::Timeout(stage) => eprintln!("Live test timed out at {stage:?}. {advice}"),
                _ => eprintln!("Live test {reason:?}. {advice}"),
            }
            match reason {
                Failure::ViewerClosed => ExitCode::from(5),
                Failure::D3d11Unavailable => ExitCode::from(6),
                Failure::D3d11DeviceLost => ExitCode::from(7),
                _ => ExitCode::FAILURE,
            }
        }
    }
}
