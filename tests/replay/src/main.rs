mod model;
mod report;

use report::{Outcome, Trial};
use std::path::Path;
use std::process::Command;

const CASES: [(&str, &str); 5] = [
    (
        "complete-60-a",
        include_str!("../fixtures/complete-60-a.json"),
    ),
    (
        "complete-60-b",
        include_str!("../fixtures/complete-60-b.json"),
    ),
    ("mismatch-60", include_str!("../fixtures/mismatch-60.json")),
    (
        "mismatch-120",
        include_str!("../fixtures/mismatch-120.json"),
    ),
    ("cancel-120", include_str!("../fixtures/cancel-120.json")),
];

fn replay(t: &Trial, native: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if t.outcome == Outcome::CancelledBeforeVideo {
        if t.inputs != 0 {
            return Err("cancelled fixture contains video".into());
        }
        return Ok(());
    }
    for rate in [60, 120] {
        let status = Command::new(native)
            .arg(rate.to_string())
            .arg(t.schedule.concat())
            .arg(t.inputs.to_string())
            .arg(t.encoded.to_string())
            .status()?;
        if !status.success() {
            return Err("native checks failed".into());
        }
    }
    Ok(())
}

fn verify(native: &Path) -> Result<(), Box<dyn std::error::Error>> {
    for (name, data) in CASES {
        let t: Trial = serde_json::from_str(data)?;
        println!(
            "recorded {name} {:?} target_mbps={} inputs={} encoded={} sent={} received={} painted={} ack_wait_us={}",
            t.outcome,
            t.mbps,
            t.inputs,
            t.encoded,
            t.sent,
            t.received,
            t.painted,
            t.full_window_wait_us
        );
        replay(&t, native)?;
        model::compare(&t);
    }
    Ok(())
}

fn summary(
    command: &str,
    host: &Path,
    laptop: &Path,
) -> Result<String, Box<dyn std::error::Error>> {
    if command == "inspect" {
        Ok(serde_json::to_string_pretty(&report::inspect(
            host, laptop,
        )?)?)
    } else {
        Ok(serde_json::to_string_pretty(&report::stages(
            host, laptop,
        )?)?)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    match (args.first().and_then(|arg| arg.to_str()), args.as_slice()) {
        (Some("import"), [_, host, laptop]) => {
            let t = report::import(host.as_ref(), laptop.as_ref())?;
            println!("{}", serde_json::to_string_pretty(&t)?);
        }
        (Some(command @ ("inspect" | "stages")), [_, host, laptop]) => {
            let json = summary(command, host.as_ref(), laptop.as_ref())?;
            println!("{json}");
        }
        (Some("verify"), [_, exe]) => {
            verify(exe.as_ref())?;
        }
        (Some("pair"), [_, exe, host, laptop]) => {
            let t = report::import(host.as_ref(), laptop.as_ref())?;
            replay(&t, exe.as_ref())?;
            model::compare(&t);
        }
        _ => {
            return Err(
                "usage: stream-replay import HOST LAPTOP | stages HOST LAPTOP | inspect HOST|- LAPTOP|- | verify NATIVE | pair NATIVE HOST LAPTOP"
                    .into(),
            );
        }
    }
    Ok(())
}

#[test]
fn recorded_failure_boundary_is_distinct_from_the_paint_backlog() {
    for (_, json) in CASES {
        let t: Trial = serde_json::from_str(json).unwrap();
        assert_eq!(t.schedule.len(), 15);
        assert!(t.schedule.iter().all(|r| r.len() == 120));
        assert_eq!(t.sent, t.received);
        match t.outcome {
            Outcome::EncoderMismatch => {
                assert_eq!((t.last_sent, t.last_ack), (Some(344), Some(343)));
                assert_eq!(t.received - t.painted, 10);
                assert_eq!(t.inputs, t.encoded + 1);
            }
            Outcome::Complete => {
                assert_eq!(t.inputs, t.painted);
                assert!(t.readbacks_over_budget * 100 > t.painted * 95);
                assert!(t.full_window_wait_us > 13_000_000);
            }
            Outcome::CancelledBeforeVideo => assert_eq!(t.inputs, 0),
        }
    }
}
