//! Local controls for one authenticated display session. The decoder owns
//! the picture. Only the laptop's dedicated game pad can generate input.
use crate::game::{AudioState, AudioStatus};
use stream_io_native_session::{
    Role,
    live::{
        Preset,
        gameplay::{Action, Phase, Status},
    },
};

#[cfg(windows)]
mod layout;
#[cfg(windows)]
mod pad;
#[cfg(windows)]
mod window;
#[cfg(windows)]
pub(crate) use window::run;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Command {
    List = 10,
    Confirm,
    StopAudio,
    Mute,
    Unmute,
    Lower,
    Raise,
    Allow,
    Revoke,
}

fn in_bar(cmd: Command) -> bool {
    matches!(cmd, Command::Mute | Command::Unmute)
}

fn release_pad(compact: bool, foreground: bool, focused: bool) -> bool {
    compact || !foreground || !focused
}

// Names are validated for length, uniqueness and safe display by the
// endpoint enumerator. Never infer a selection from the first/default row.
#[derive(Clone, Copy)]
struct Choice {
    snapshot: u64,
    index: usize,
}

fn selected(audio: &AudioStatus, choice: Option<Choice>) -> Option<&str> {
    let choice = choice?;
    if audio.state != AudioState::Choosing || audio.snapshot != choice.snapshot {
        return None;
    }
    let name = audio.devices.get(choice.index)?;
    (!name.is_empty()).then_some(name)
}

fn allowed(
    cmd: Command,
    role: Role,
    session: Status,
    audio: &AudioStatus,
    choice: Option<Choice>,
) -> bool {
    use AudioState::*;
    use Command::*;
    if session.phase != Phase::Live {
        return false;
    }
    let laptop = role == Role::Laptop;
    match cmd {
        List => matches!(audio.state, Off | Lost | Failed),
        Confirm => selected(audio, choice).is_some(),
        StopAudio => matches!(audio.state, Loading | Choosing | Waiting | Active),
        Mute => laptop && !audio.muted,
        Unmute => laptop && audio.state == Active && session.audio && audio.muted,
        Lower => laptop && audio.level > 1,
        Raise => laptop && audio.level < 5,
        Allow => !session.local_input,
        Revoke => session.local_input,
    }
}

fn channel(on: bool, local: bool, peer: bool, revoked: bool) -> &'static str {
    match (on, local, peer, revoked) {
        (true, ..) => "on",
        (_, true, true, _) => "starting",
        (_, true, false, _) => "waiting for peer",
        (_, false, true, _) => "peer ready",
        (_, _, _, true) => "revoked",
        _ => "off",
    }
}

fn profile(status: Status) -> String {
    let state = match status.phase {
        Phase::Connecting => "Waiting for video",
        Phase::Live => "Live",
        Phase::Ended => "Ended",
    };
    // Display shares are restricted to this preset by the live protocol.
    let preset = Preset::Balanced;
    format!(
        "{state}   ·   {}   ·   1080p60   ·   {} Mbps requested",
        preset.name(),
        preset.bps() / 1_000_000
    )
}

fn diagnostics(status: Status) -> String {
    let roundtrip = status
        .roundtrip_us
        .map_or_else(|| "—".to_owned(), |us| format!("{us} µs"));
    format!(
        "Tick {}   ·   Frame exchange {roundtrip} (excludes display)",
        status.tick
    )
}

fn audio_permission(status: Status) -> &'static str {
    channel(
        status.audio,
        status.local_audio,
        status.peer_audio,
        status.audio_revoked,
    )
}

fn input_permission(status: Status) -> &'static str {
    channel(
        status.input,
        status.local_input,
        status.peer_input,
        status.input_revoked,
    )
}

fn permissions(status: Status, audio: &AudioStatus) -> String {
    let sound = audio_permission(status);
    let input = input_permission(status);
    let warning = match audio.state {
        AudioState::Lost => " (lost)",
        AudioState::Failed => " (failed)",
        AudioState::Unconfirmed => " (check output)",
        _ => "",
    };
    format!("Audio {sound}{warning}   ·   Test input {input}")
}

fn audio_status(status: Status, audio: &AudioStatus) -> String {
    use AudioState::*;
    let state = audio_permission(status);
    let route = match audio.state {
        Off => "off",
        Loading => "listing outputs…",
        Choosing => "select an output",
        Waiting => "waiting",
        Active => "active",
        Lost => "lost — choose again",
        Failed => "failed — choose again",
        Closing => "closing",
        Unconfirmed => "unavailable — verify device stopped",
    };
    format!("Audio {state}   ·   Local route {route}")
}

fn counters(audio: &AudioStatus) -> String {
    format!(
        "Blocks {}   ·   Dropped {}   ·   Underruns {}",
        audio.blocks, audio.dropped, audio.underruns
    )
}

fn volume(audio: &AudioStatus) -> String {
    if audio.state == AudioState::Unconfirmed {
        return "Verify output stopped".into();
    }
    let mute = if audio.muted { "Muted" } else { "Sound on" };
    format!("{mute}   ·   Level {}/5", audio.level)
}

fn timing(audio: &AudioStatus) -> String {
    let lead = audio
        .offset_us
        .map_or_else(|| "—".to_owned(), |us| format!("{us:+} µs"));
    let drift = audio
        .drift_us
        .map_or_else(|| "—".to_owned(), |us| format!("{us} µs"));
    format!("Est. audio lead vs video receipt {lead}   ·   Peak drift {drift}")
}

fn target(role: Role, status: Status) -> String {
    let state = input_permission(status);
    let held = match (status.a, status.b) {
        (true, true) => "A + B",
        (true, false) => "A",
        (false, true) => "B",
        _ => "none",
    };
    let detail = match role {
        Role::Host => format!("Pos {}   ·   {} actions", status.position, status.events),
        Role::Laptop if status.pad_focused => "Pad focused".into(),
        Role::Laptop => "Pad idle".into(),
    };
    format!("Test input {state}\r\n{detail}   ·   Held {held}")
}

// Only plain, nonrepeated pad presses start actions. Modifiers pressed
// after Space must not swallow a release. Local navigation stays local.
fn key(key: usize, down: bool, repeat: bool, modified: bool) -> Option<Action> {
    if down && (repeat || modified) {
        return None;
    }
    match key {
        0x25 if down => Some(Action::Left),
        0x27 if down => Some(Action::Right),
        0x20 => Some(Action::A(down)),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PointerAction {
    Ignore,
    Release,
    Focus,
    Send(u16, u16, Option<Action>),
}

fn pointer(
    status: Status,
    focused: bool,
    point: Option<(u16, u16)>,
    button: Option<bool>,
    modified: bool,
    left_held: bool,
) -> PointerAction {
    if !status.input || status.phase != Phase::Live {
        return PointerAction::Ignore;
    }
    let Some((x, y)) = point else {
        return if status.pointer.is_some() || status.b {
            PointerAction::Release
        } else {
            PointerAction::Ignore
        };
    };
    if !focused || !status.pad_focused {
        return if button == Some(true) && !modified {
            PointerAction::Focus
        } else {
            PointerAction::Ignore
        };
    }
    // A missing button flag on re-entry can reveal an outside release
    // before WM_MOUSELEAVE reaches the queue. Drop every held action.
    if status.b && button.is_none() && !left_held {
        return PointerAction::Release;
    }
    if (button == Some(true) && modified) || (button == Some(false) && !status.b) {
        return PointerAction::Ignore;
    }
    PointerAction::Send(x, y, button.map(Action::B))
}

// Use the very same integer rectangle for painting and hit testing. Points
// in the margins (or at the exclusive right/bottom edge) never get clamped.
#[derive(Debug, PartialEq, Eq)]
struct Picture {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Picture {
    fn fit(width: i32, height: i32) -> Option<Self> {
        let scale = (width / 16).min(height / 9);
        (scale > 0).then(|| Self {
            x: (width - scale * 16) / 2,
            y: (height - scale * 9) / 2,
            width: scale * 16,
            height: scale * 9,
        })
    }

    fn point(&self, x: i32, y: i32) -> Option<(u16, u16)> {
        let x = x.checked_sub(self.x)?;
        let y = y.checked_sub(self.y)?;
        if !(0..self.width).contains(&x) || !(0..self.height).contains(&y) {
            return None;
        }
        let project =
            |pixel: i32, size: i32, max: i64| (i64::from(pixel) * max / i64::from(size - 1)) as u16;
        Some((project(x, self.width, 1919), project(y, self.height, 1079)))
    }
}

#[cfg(test)]
mod tests;
