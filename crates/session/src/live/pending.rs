//! Waiting for the separate host capture prompt must neither hold the policy
//! lock nor strand the other endpoint on a long blocking socket read.
use super::{Profile, Result, SessionId, Stage, Watch};
use crate::{receive, record, write_record};
use std::{
    io::{Read, Write},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

pub(super) const FIRST: Duration = Duration::from_secs(45);
const INTERVAL: Duration = Duration::from_millis(200);
const MAX_HOLDS: u32 = (FIRST.as_millis() / INTERVAL.as_millis()) as u32;

pub(super) fn host(
    watch: &Watch,
    profile: &Profile,
    tls: &mut (impl Read + Write),
    id: &SessionId,
    first_frame: impl FnOnce() -> Result<bool> + Send,
) -> Result<()> {
    // Exactly one outstanding read. On a lost peer or revoked permit, ask
    // the supervisor to terminate the child *before* joining the pipe reader.
    thread::scope(|scope| {
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new().spawn_scoped(scope, move || {
            let _ = tx.send(first_frame());
        })?;
        let result = (|| {
            for _ in 0..=MAX_HOLDS {
                watch.progress(Stage::Encode)?;
                let ready = match rx.recv_timeout(INTERVAL) {
                    Ok(Ok(false)) => true,
                    Ok(Err(error)) => return Err(error),
                    Err(RecvTimeoutError::Timeout) => false,
                    _ => return Err(super::transfer::TransferError::DisplaySourceEnded.into()),
                };
                let tag = if ready { b"SEND" } else { b"HOLD" };
                profile.try_authorized(|| write_record(tls, tag, id))?;
                receive(tls, b"HERE", id)?;
                if ready {
                    return Ok(());
                }
            }
            Err(super::transfer::TransferError::DisplayWaitExpired.into())
        })();
        if let Err(error) = &result {
            watch.trace.error(error.as_ref());
            watch.abort();
        }
        result
    })
}

pub(super) fn laptop(
    watch: &Watch,
    profile: &Profile,
    tls: &mut (impl Read + Write),
    id: &SessionId,
) -> Result<()> {
    for _ in 0..=MAX_HOLDS {
        watch.progress(Stage::Transfer)?;
        let mut message = [0; 20];
        tls.read_exact(&mut message)?;
        let ready = message == record(b"SEND", id);
        if !ready && message != record(b"HOLD", id) {
            return Err("unexpected display status".into());
        }
        profile.try_authorized(|| write_record(tls, b"HERE", id))?;
        if ready {
            return Ok(());
        }
    }
    Err(super::transfer::TransferError::DisplayWaitExpired.into())
}
