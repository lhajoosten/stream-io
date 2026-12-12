use super::{
    CHANGED, Lan, Preparation, Role, STORAGE, SavedPc, Step, bluetooth, choose, device,
    invitation::{self, EXPIRED, TCP, accept_once},
    network, private_directory, progress,
};
use crate::{
    desktop::dialog,
    first_run::{code, form, identity},
};
use std::{
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream},
    path::Path,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK};

use zeroize::Zeroizing;

mod tcp;

const NETWORK: &str = "Check that both devices are still on the same private network. Cancel on both and try a fresh code.";
const LIFETIME: Duration = Duration::from_secs(180);
const SEARCH: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Discovery {
    Lan,
    Bluetooth,
}

fn select(role: Role, revoked: bool) -> Step<Option<(Lan, Discovery)>> {
    let (action, notice) = match role {
        Role::Host => (
            "&Show code",
            "Invite one laptop for up to 3 minutes. Others on this network can see the invitation. The code stays private.",
        ),
        Role::Laptop => (
            "&Enter code",
            "Show a code on the gaming PC first. Enter it here to find the PC on this network.",
        ),
    };
    let networks = network::available();
    let selected = match networks.as_slice() {
        [] => {
            return Err(
                "No private network found. Connect both devices to the same trusted Wi-Fi or Ethernet network with private IPv4 addresses.",
            );
        }
        [(lan, medium)] => format!("{medium} · {}", lan.ip),
        _ => "Choose a private network next.".to_owned(),
    };
    let status = if revoked {
        "Revoked · Pair both devices again."
    } else {
        "Ready to pair"
    };
    let mode = match choose(
        &format!("{} · {status}\r\n{selected}\r\n{notice}", device(role)),
        action,
        "&Bluetooth",
        "Cancel",
    ) {
        Some(true) => Discovery::Lan,
        Some(false) => Discovery::Bluetooth,
        None => return Ok(None),
    };
    // Bluetooth always gets a separate consent step, even with one adapter.
    // No advertisement, watcher or socket exists until the owner opts in.
    let instructions = match (mode, role) {
        (Discovery::Bluetooth, Role::Host) => {
            "Invite by Bluetooth for up to 3 minutes? Nearby devices may see this PC’s local IP. The code stays private. Both PCs still need this network."
        }
        (Discovery::Bluetooth, Role::Laptop) => {
            "Look for a Bluetooth invitation for 6 seconds after you enter the code? Choose Bluetooth on the gaming PC too. Both PCs still need this network."
        }
        (Discovery::Lan, _) => notice,
    };
    for &(lan, medium) in networks.iter().cycle() {
        let prompt = format!("{} · {medium} · {}\r\n{instructions}", device(role), lan.ip);
        if networks.len() == 1 {
            let agreed = mode == Discovery::Lan || form::consent(&prompt, action);
            return Ok(agreed.then_some((lan, mode)));
        }
        match choose(&prompt, action, "&Next network", "Cancel") {
            Some(true) => return Ok(Some((lan, mode))),
            Some(false) => continue,
            None => break,
        }
    }
    Ok(None)
}

fn read_code(mode: Discovery) -> Option<Zeroizing<String>> {
    let source = match mode {
        Discovery::Lan => "on this private network",
        Discovery::Bluetooth => "by Bluetooth",
    };
    let instructions = format!(
        "Laptop · Read the six digits on the gaming PC. Keep leading zeros.\r\nFind PC looks for one invitation {source} for 6 seconds and tries one connection on the selected network."
    );
    loop {
        let pin = form::code(&instructions)?;
        if pin.len() == 6 && pin.bytes().all(|b| b.is_ascii_digit()) {
            return Some(pin);
        }
        dialog(
            "Enter exactly six digits from the gaming PC, including any leading zero.",
            MB_ICONWARNING | MB_OK,
        );
    }
}

fn connect(
    lan: Lan,
    mode: Discovery,
    deadline: Instant,
    ui: &progress::Controls,
    winsock: &tcp::Winsock,
) -> Step<TcpStream> {
    let end = deadline.min(Instant::now() + SEARCH);
    let cancel = &ui.cancel;
    let pc = match mode {
        Discovery::Lan => lan.find(end, cancel).ok_or("Could not find just one gaming PC. Check that the code is open on one PC on the same network. Try a new code or choose Bluetooth on both devices.")?,
        Discovery::Bluetooth => bluetooth::find(lan, end, cancel)?,
    };
    if !lan.peer(pc) || !network::direct(lan, pc) {
        return Err(tcp::ROUTE);
    }
    ui.status(format!(
        "Laptop   {}\nFound gaming PC   {pc}\n\nConnecting on TCP {TCP} for up to 10 seconds…\nKeep the code open. Both devices need the same private network, even with Bluetooth.",
        lan.ip
    ))?;
    winsock.dial(
        lan.ip,
        lan.index,
        SocketAddrV4::new(pc, TCP),
        deadline,
        cancel,
    )
}

fn ready(ip: Ipv4Addr, mode: Discovery, pin: &str) -> String {
    let steps = match mode {
        Discovery::Lan => "Laptop → Enter code",
        Discovery::Bluetooth => "Laptop → Bluetooth → Enter code",
    };
    format!(
        "Gaming PC   {ip}     Ready · TCP {TCP}\n\nOne-time code     {pin}\n\nChoose {steps}.\nType all six digits and choose Find PC. Keep the code private.\n\nWaiting for one laptop. Cancel to stop inviting."
    )
}

fn wait(
    lan: Lan,
    mode: Discovery,
    deadline: Instant,
    ui: &progress::Controls,
    pin: &str,
) -> Step<TcpStream> {
    let cancel = &ui.cancel;
    let listener = lan.listen(deadline, cancel)?;
    let show_code = || ui.status(ready(lan.ip, mode, pin));
    match mode {
        Discovery::Lan => lan.broadcast(
            listener,
            deadline,
            cancel,
            |ip| network::direct(lan, ip),
            show_code,
        ),
        Discovery::Bluetooth => {
            let advertisement = bluetooth::advertise(lan, deadline, cancel)?;
            let stream = accept_once(
                listener,
                deadline,
                cancel,
                || advertisement.check(),
                show_code,
            )?;
            advertisement.check()?;
            advertisement.stop()?;
            Ok(stream)
        }
    }
}

pub(super) fn enroll(dir: &Path, role: Role, revoked: bool) -> Step<Option<SavedPc>> {
    let Some((lan, mode)) = select(role, revoked)? else {
        return Ok(None);
    };
    let parent = dir.parent().ok_or(STORAGE)?;
    if !parent.try_exists().map_err(|_| STORAGE)? {
        private_directory(parent).map_err(|_| STORAGE)?;
    }
    let draft = Preparation::begin(dir, role).map_err(|_| STORAGE)?;
    identity::check_draft(&draft).map_err(|_| CHANGED)?;
    let method = match mode {
        Discovery::Lan => "the private network",
        Discovery::Bluetooth => "Bluetooth",
    };
    let (pin, prompt) = match role {
        Role::Host => {
            let pin = code::generate()
                .map_err(|_| "Could not generate a secure code. Close First run and try again.")?;
            let prompt = format!(
                "Gaming PC   {}\n\nStarting the invitation on {method}…\nWait for Ready and a one-time code.",
                lan.ip
            );
            (Zeroizing::new(pin), prompt)
        }
        Role::Laptop => {
            let Some(pin) = read_code(mode) else {
                return Ok(None);
            };
            let prompt = format!(
                "Laptop   {}\n\nFinding a gaming PC on {method} for 6 seconds…\nKeep the code open on the gaming PC.",
                lan.ip
            );
            (pin, prompt)
        }
    };
    let deadline = Instant::now() + LIFETIME;
    let paired = progress::run(&prompt, deadline, |ui| {
        if ui.cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
            return Err(EXPIRED);
        }
        // Selection or code entry can outlive a network change.
        if !network::available()
            .iter()
            .any(|(current, _)| *current == lan)
        {
            return Err(NETWORK);
        }
        let winsock = tcp::Winsock::start()?;
        let stream = match role {
            Role::Laptop => connect(lan, mode, deadline, ui, &winsock)?,
            Role::Host => wait(lan, mode, deadline, ui, &pin)?,
        };
        let SocketAddr::V4(peer) = stream.peer_addr().map_err(|_| NETWORK)? else {
            return Err(NETWORK);
        };
        if stream.local_addr().map_err(|_| NETWORK)?.ip() != lan.ip
            || !lan.peer(*peer.ip())
            || !network::direct(lan, *peer.ip())
        {
            return Err(NETWORK);
        }
        let (host, laptop) = match role {
            Role::Host => (lan.ip, *peer.ip()),
            Role::Laptop => (*peer.ip(), lan.ip),
        };
        ui.status(format!(
            "Gaming PC   {host}\nLaptop   {laptop}\n\nConnected. Checking the code and device credentials…\nKeep both windows open. Compare the next number before approving."
        ))?;
        code::pair(&draft, stream, &pin, deadline, &ui.cancel, |s| {
            ui.approve(s)
        })
    })?;
    Ok(paired.map(|()| SavedPc::for_role(dir, role)))
}
