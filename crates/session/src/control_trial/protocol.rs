use super::{Action, Phase, Result, Shared};
use crate::{Events, MAX_SESSION, Profile, Role, SessionId, open_client_inner, open_host_inner};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    io::{Read, Write},
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) const OPEN: &[u8; 4] = b"CTL1";
pub(super) const ROUND: Duration = Duration::from_millis(750);
const PERIOD: Duration = Duration::from_millis(40);

// One outstanding challenge. The client echoes the session, exact next
// round, grant bit and a fresh random nonce, then one action byte. Even
// authenticated peers cannot pre-buffer actions before local approval.
type Challenge = [u8; 37];

fn challenge(id: SessionId, seq: u32, on: bool) -> Result<Challenge> {
    let mut bytes = [0; 37];
    bytes[..16].copy_from_slice(&id);
    bytes[16..20].copy_from_slice(&seq.to_be_bytes());
    bytes[20] = u8::from(on);
    SystemRandom::new()
        .fill(&mut bytes[21..])
        .map_err(|_| "random source failed")?;
    Ok(bytes)
}

fn action(request: &Challenge, response: &[u8; 38]) -> Result<Option<Action>> {
    if request != &response[..37] || (request[20] == 0 && response[37] != 0) {
        return Err("invalid or unapproved response".into());
    }
    Ok(match response[37] {
        0 => None,
        1 => Some(Action::Left),
        2 => Some(Action::Right),
        3 => Some(Action::A(true)),
        4 => Some(Action::A(false)),
        5 => Some(Action::B(true)),
        6 => Some(Action::B(false)),
        _ => return Err("unknown action".into()),
    })
}

pub(super) fn host(shared: &Shared, dir: &Path) -> Result<()> {
    // Keep Events in its cancellable nonblocking I/O mode; the owner
    // window uses the trial's own approval and connected states.
    let mut events = Events::Window(shared.listener.clone());
    let (profile, mut tls, id) = open_host_inner(dir, Duration::from_secs(30), OPEN, &mut events)?;
    tls.sock.tcp.set_nodelay(true)?;
    let end = Instant::now() + MAX_SESSION;
    for seq in 1..=u32::MAX {
        let remaining = end.saturating_duration_since(Instant::now());
        tls.sock.phase(ROUND.min(remaining), ROUND);
        let request = profile.try_authorized(|| {
            let on = {
                let mut state = shared.lock();
                state.check()?;
                if state.status.phase == Phase::Preparing {
                    state.status.phase = Phase::AwaitingApproval;
                }
                state.status.phase == Phase::On
            };
            let request = challenge(id, seq, on)?;
            tls.write_all(&request)?;
            tls.flush()?;
            Ok(request)
        })?;
        let mut response = [0; 38];
        tls.read_exact(&mut response)?;
        // Check the deadline again after TLS buffering, and hold the
        // enrollment permit through the actual mutation, including release.
        profile.try_authorized(|| {
            tls.sock.remaining(ROUND)?;
            let mut state = shared.lock();
            state.check()?;
            if let Some(action) = action(&request, &response)? {
                state.apply(action)?;
            }
            Ok(())
        })?;
        thread::sleep(PERIOD);
    }
    Err("trial limit".into())
}

pub(super) fn laptop(shared: &Shared, dir: &Path) -> Result<()> {
    let (profile, mut tls, id) = open_client_inner(
        Profile::load(dir, Role::Laptop)?,
        &shared.cancel,
        OPEN,
        true,
    )?;
    // A laptop blur must also interrupt a pending read for the next
    // challenge. Use the same cancellable, deadline-bound I/O as the host.
    Events::Window(shared.listener.clone()).prepare_io(&mut tls.sock)?;
    tls.sock.tcp.set_nodelay(true)?;
    let end = Instant::now() + MAX_SESSION;
    for seq in 1..=u32::MAX {
        let remaining = end.saturating_duration_since(Instant::now());
        tls.sock.phase(ROUND.min(remaining), ROUND);
        let mut request = [0; 37];
        tls.read_exact(&mut request)?;
        if request[..16] != id || request[16..20] != seq.to_be_bytes() || request[20] > 1 {
            return Err("invalid host challenge".into());
        }
        profile.try_authorized(|| {
            tls.sock.remaining(ROUND)?;
            let mut response = [0; 38];
            response[..37].copy_from_slice(&request);
            response[37] = {
                let mut state = shared.lock();
                state.check()?;
                state.status.phase = match request[20] {
                    1 => Phase::On,
                    0 if state.status.phase != Phase::On => Phase::AwaitingApproval,
                    _ => return Err("grant withdrawn".into()),
                };
                match state.next_action()? {
                    None => 0,
                    Some(Action::Left) => 1,
                    Some(Action::Right) => 2,
                    Some(Action::A(true)) => 3,
                    Some(Action::A(false)) => 4,
                    Some(Action::B(true)) => 5,
                    Some(Action::B(false)) => 6,
                }
            };
            tls.write_all(&response)?;
            tls.flush()?;
            Ok(())
        })?;
    }
    Err("trial limit".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_echo_and_explicit_grant_required() {
        let request = challenge([1; 16], 1, true).unwrap();
        let mut reply = [0; 38];
        reply[..37].copy_from_slice(&request);
        reply[37] = 3;
        assert_eq!(action(&request, &reply).unwrap(), Some(Action::A(true)));
        for i in 0..37 {
            let mut wrong = reply;
            wrong[i] ^= 1;
            assert!(action(&request, &wrong).is_err());
        }
        reply[37] = 7;
        assert!(action(&request, &reply).is_err());
        let waiting = challenge([1; 16], 1, false).unwrap();
        reply[..37].copy_from_slice(&waiting);
        reply[37] = 3;
        assert!(action(&waiting, &reply).is_err());
    }
}
