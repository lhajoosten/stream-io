//! Single-use code enrollment. The caller owns one invitation, one socket,
//! one deadline and both local dialogs. No retry loop or persisted code.
use super::{Endpoints, Preparation, identity};
use crate::{Profile, Role, allowed_pair, policy::sha256};
use channel::{Channel, Message};
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    net::{SocketAddr, TcpStream},
    sync::atomic::AtomicBool,
    time::Instant,
};
use wire::Wire;

mod channel;
#[cfg(test)]
mod tests;
mod wire;

type Outcome<T> = Result<T, &'static str>;

const CANCELLED: &str = "Pairing cancelled. Start again with a new code on the gaming PC.";
const EXPIRED: &str = "The code expired. Start again with a new code on the gaming PC.";
const DISCONNECTED: &str =
    "The other device stopped pairing. Check both devices and try a new code.";
const AUTH: &str =
    "Could not verify the code or device. Check the gaming PC address and try a new code.";
const LAN: &str = "Use two different devices on the same private IPv4 network.";
const IDENTITY: &str = "Could not verify device credentials. Check both clocks and try a new code.";
const CHANGED: &str = "Pairing settings changed. Check saved devices before trying again.";
const INTERRUPTED: &str = "Could not confirm pairing on both devices. A device may have saved approval. Check both devices and revoke any saved pairing before trying a new code.";

fn random<const N: usize>() -> crate::Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "random source unavailable")?;
    Ok(bytes)
}

pub(super) fn generate() -> crate::Result<String> {
    const RANGE: u32 = 1_000_000;
    loop {
        let n = u32::from_be_bytes(random()?);
        // Reject the incomplete final bucket to give every code equal odds.
        if n < u32::MAX - u32::MAX % RANGE {
            return Ok(format!("{:06}", n % RANGE));
        }
    }
}

fn addresses(socket: &TcpStream, role: Role) -> Outcome<Endpoints> {
    let local = socket.local_addr().map_err(|_| LAN)?;
    let remote = socket.peer_addr().map_err(|_| LAN)?;
    let (host, SocketAddr::V4(laptop)) = (match role {
        Role::Host => (local, remote),
        Role::Laptop => (remote, local),
    }) else {
        return Err(LAN);
    };
    let client = *laptop.ip();
    if !allowed_pair(host, client) {
        return Err(LAN);
    }
    Ok(Endpoints { host, client })
}

fn credentials(
    draft: &Preparation,
    endpoints: Endpoints,
    channel: &mut Channel<'_>,
) -> Outcome<Profile> {
    match draft.role {
        Role::Host => {
            let request = channel.receive(Message::Request)?;
            let (profile, bundle) =
                identity::issue(&draft.dir, endpoints, &request).map_err(|_| IDENTITY)?;
            channel.send(Message::Bundle, &bundle)?;
            Ok(profile)
        }
        Role::Laptop => {
            let laptop = identity::Laptop::new().map_err(|_| IDENTITY)?;
            channel.send(Message::Request, &laptop.request().map_err(|_| IDENTITY)?)?;
            let bundle = channel.receive(Message::Bundle)?;
            laptop
                .finish(&draft.dir, endpoints, &bundle)
                .map_err(|_| IDENTITY)
        }
    }
}

// Commit before revealing either nonce so even a peer who knows the code
// cannot adapt the last input to manufacture a matching short comparison.
// The full value, never the displayed truncation, binds the approvals.
fn comparison(channel: &mut Channel<'_>, profile: &Profile) -> Outcome<hmac::Tag> {
    let ours = random::<32>().map_err(|_| IDENTITY)?;
    channel.send(Message::Commitment, &sha256(&ours))?;
    let commitment = channel.receive(Message::Commitment)?;
    channel.send(Message::Reveal, &ours)?;
    let theirs: [u8; 32] = channel
        .receive(Message::Reveal)?
        .try_into()
        .map_err(|_| AUTH)?;
    if sha256(&theirs).as_slice() != commitment {
        return Err(AUTH);
    }
    let ordered = match profile.role {
        Role::Host => [
            sha256(&profile.identity),
            sha256(&profile.peer),
            ours,
            theirs,
        ],
        Role::Laptop => [
            sha256(&profile.peer),
            sha256(&profile.identity),
            theirs,
            ours,
        ],
    };
    let mut context = hmac::Context::with_key(&channel.comparison);
    context.update(&sha256(&profile.root));
    context.update(ordered.as_flattened());
    Ok(context.sign())
}

fn prompt(profile: &Profile, comparison: &hmac::Tag) -> String {
    let peer = match profile.role {
        Role::Host => "laptop",
        Role::Laptop => "gaming PC",
    };
    let number = u64::from_be_bytes(comparison.as_ref()[..8].try_into().unwrap()) % 100_000_000;
    format!(
        "Trust this {peer} for future connections?\n\n\
         Gaming PC    {}\nLaptop    {}\n\
         Safety number    {:04} {:04}\n\
         Cancel if addresses or digits differ between screens.\n\
         Approval saves new credentials. No stream starts.",
        profile.host,
        profile.client_ip,
        number / 10_000,
        number % 10_000,
    )
}

// No policy lock is held over network I/O. Both sides explicitly approve
// the same candidate before the first local install. TCP cannot make two
// independent disk commits atomic. After this point, a lost receipt gives
// recovery instructions, never an assertion that neither device saved.
fn save(
    draft: &Preparation,
    profile: &Profile,
    channel: &mut Channel<'_>,
    binding: &[u8],
) -> Outcome<()> {
    if draft.role == Role::Host {
        channel.expect(Message::Saved, binding)?;
    }
    channel.wire.check()?;
    identity::install(draft, profile).map_err(|_| INTERRUPTED)?;
    profile.try_authorized(|| Ok(())).map_err(|_| INTERRUPTED)?;
    channel.send(Message::Saved, binding)?;
    exchange_receipts(draft.role, profile, channel, binding)?;
    channel.wire.check()?;
    profile.try_authorized(|| Ok(())).map_err(|_| INTERRUPTED)
}

fn exchange_receipts(
    role: Role,
    profile: &Profile,
    channel: &mut Channel<'_>,
    binding: &[u8],
) -> Outcome<()> {
    match role {
        Role::Laptop => laptop_receipts(channel, binding)?,
        Role::Host => {
            channel.expect(Message::Receipt, binding)?;
            channel.wire.expect_eof()?;
            profile.try_authorized(|| Ok(())).map_err(|_| INTERRUPTED)?;
            channel.send(Message::Receipt, binding)?;
            channel.wire.finish_writing()?;
        }
    }
    Ok(())
}

fn laptop_receipts(channel: &mut Channel<'_>, binding: &[u8]) -> Outcome<()> {
    channel.expect(Message::Saved, binding)?;
    channel.send(Message::Receipt, binding)?;
    // Keep TIME_WAIT off the future stream listener's port.
    channel.wire.finish_writing()?;
    channel.expect(Message::Receipt, binding)?;
    channel.wire.expect_eof()
}

pub(super) struct PairWindow<'a> {
    pub deadline: Instant,
    pub cancel: &'a AtomicBool,
}

pub(super) fn pair(
    draft: &Preparation,
    stream: TcpStream,
    pin: &str,
    window: PairWindow<'_>,
    approve: impl FnOnce(&str) -> bool,
) -> Outcome<()> {
    if pin.len() != 6 || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err(AUTH);
    }
    let endpoints = addresses(&stream, draft.role)?;
    let wire = Wire::new(stream, window.deadline, window.cancel)?;
    let mut channel = Channel::open(wire, endpoints, draft.role, pin)?;
    let profile = credentials(draft, endpoints, &mut channel)?;
    let binding = comparison(&mut channel, &profile)?;
    approve_candidate(&mut channel, &profile, &binding, approve)?;
    identity::check_draft(draft).map_err(|_| CHANGED)?;
    exchange_approval(draft.role, &mut channel, binding.as_ref())?;
    save(draft, &profile, &mut channel, binding.as_ref()).map_err(|_| INTERRUPTED)
}

fn approve_candidate(
    channel: &mut Channel<'_>,
    profile: &Profile,
    binding: &hmac::Tag,
    approve: impl FnOnce(&str) -> bool,
) -> Outcome<()> {
    channel.wire.check()?;
    let approved = approve(&prompt(profile, binding));
    channel.wire.check()?;
    if !approved {
        return Err(CANCELLED);
    }
    Ok(())
}

fn exchange_approval(role: Role, channel: &mut Channel<'_>, binding: &[u8]) -> Outcome<()> {
    // The host releases its approval only after receiving the laptop's.
    // Once that reply is sent, the laptop can start its local commit.
    match role {
        Role::Host => {
            channel.expect(Message::Approval, binding)?;
            channel.send(Message::Approval, binding)?;
        }
        Role::Laptop => {
            channel.send(Message::Approval, binding)?;
            channel.expect(Message::Approval, binding)?;
        }
    }
    Ok(())
}
