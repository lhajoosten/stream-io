use std::{
    process,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Instant,
};
use stream_io_native_session::synthetic_video::setup;

fn main() -> process::ExitCode {
    // The setup process owns one session, no files to commit and no child
    // processes. A blocked synchronous pipe write must not hold it open.
    // The OS releases all handles and locks on watchdog expiry. No retry.
    let (arm, deadlines) = mpsc::sync_channel::<Instant>(0);
    let watchdog = thread::spawn(move || {
        let Ok(mut end) = deadlines.recv() else {
            return;
        };
        loop {
            match deadlines.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(next) => end = next,
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => process::exit(1),
            }
        }
    });
    let result = setup::run(|end| {
        if end <= Instant::now() {
            return Err("deadline expired".into());
        }
        arm.send(end)?;
        Ok(())
    });
    if result.is_err() {
        eprintln!("setup test failed or declined");
    }
    drop(arm);
    if watchdog.join().is_ok() && result.is_ok() {
        process::ExitCode::SUCCESS
    } else {
        process::ExitCode::FAILURE
    }
}
