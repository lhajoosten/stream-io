//! Runtime DLGTEMPLATE in dialog units. Native buttons and the drop-down
//! supply the tab order, mnemonics, accessibility labels and focus rings.
use super::{Command, Command::*, Role};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) const PROFILE: i32 = 30;
pub(super) const DIAGNOSTICS: i32 = 31;
pub(super) const AUDIO: i32 = 32;
pub(super) const COUNTERS: i32 = 33;
pub(super) const TIMING: i32 = 34;
pub(super) const OUTPUTS: i32 = 35;
pub(super) const PREVIEW: i32 = 36;
pub(super) const VOLUME: i32 = 37;
pub(super) const TARGET: i32 = 38;
pub(super) const PAD: i32 = 39;
const WARNING: i32 = 40;
const HELP: i32 = 41;
pub(super) const TOGGLE: i32 = 43;
pub(super) const HIDE: &str = "Hide &controls / diagnostics";
pub(super) const SHOW: &str = "Show &controls / diagnostics";
pub(super) const HEIGHT: u16 = 245;
pub(super) const BAR_HEIGHT: u16 = 49;

const BUTTON: u16 = 0x80;
const LABEL: u16 = 0x82;
const COMBO: u16 = 0x85;
type BoxUnits = [u16; 4];

pub(super) fn buttons(role: Role) -> impl Iterator<Item = (Command, &'static str, BoxUnits)> {
    let (confirm, allow, top) = match role {
        Role::Host => ("&Share all playback", "&Grant test input", 74),
        Role::Laptop => ("&Receive muted", "&Use test input", 96),
    };
    [
        (Mute, "&Mute", [110, 27, 49, 18]),
        (Unmute, "U&nmute", [162, 27, 59, 18]),
        (List, "&List outputs", [6, top, 73, 18]),
        (Confirm, confirm, [250, top + 21, 96, 18]),
        (StopAudio, "S&top audio", [269, top, 77, 18]),
        (Lower, "Level &-", [250, 137, 47, 17]),
        (Raise, "Level &+", [299, 137, 47, 17]),
        (Allow, allow, [6, 181, 90, 19]),
        (Revoke, "Re&voke input", [99, 181, 85, 19]),
    ]
    .into_iter()
    .filter(move |(cmd, ..)| role == Role::Laptop || !matches!(cmd, Mute | Unmute | Lower | Raise))
}

pub(super) fn details() -> impl Iterator<Item = i32> {
    [
        AUDIO, COUNTERS, TIMING, OUTPUTS, PREVIEW, TARGET, PAD, WARNING, HELP,
    ]
    .into_iter()
    .chain(
        buttons(Role::Laptop).filter_map(|(cmd, ..)| (!super::in_bar(cmd)).then_some(cmd as i32)),
    )
}

fn text(words: &mut Vec<u16>, value: &str) {
    words.extend(value.encode_utf16().chain([0]));
}

fn child(words: &mut Vec<u16>, id: i32, class: u16, label: &str, rect: BoxUnits, flags: u32) {
    if !words.len().is_multiple_of(2) {
        words.push(0);
    }
    let style = WS_CHILD | WS_VISIBLE | flags;
    words.extend([style as u16, (style >> 16) as u16, 0, 0]);
    words.extend(rect);
    words.extend([id as u16, 0xffff, class]);
    text(words, label);
    words.push(0);
    words[4] += 1;
}

pub(super) fn template(role: Role) -> Vec<u32> {
    let (title, warning, help) = match role {
        Role::Host => (
            "Stream I/O  ·  Host session controls",
            "Share ALL playback, including calls and alerts. No mic. Output names may be visible.",
            "Only this test target can change.\r\nThe laptop cannot control Windows.\r\nThe square moves with Left / Right.",
        ),
        Role::Laptop => (
            "Stream I/O  ·  Laptop session controls",
            "Receive all host playback on one output. Starts muted. Stop audio to change it.",
            "Tab or click to focus. Left / Right move.\r\nHold Space for A or left mouse for B.\r\nTab away to release.",
        ),
    };
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_SETFONT | DS_MODALFRAME) as u32;
    let mut words = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        0,
        0,
        0,
        352,
        HEIGHT,
        0,
        0,
    ];
    text(&mut words, title);
    words.push(9);
    text(&mut words, "Segoe UI");
    child(
        &mut words,
        IDCANCEL,
        BUTTON,
        "&Disconnect (Esc)",
        [251, 5, 95, 19],
        WS_TABSTOP,
    );
    let laptop = role == Role::Laptop;
    if laptop {
        child(
            &mut words,
            TOGGLE,
            BUTTON,
            HIDE,
            [224, 27, 122, 18],
            WS_TABSTOP,
        );
    }
    for (id, label, rect) in [
        (PROFILE, "", [6, 5, 243, 11]),
        (DIAGNOSTICS, "", [6, 16, 243, 11]),
        (AUDIO, "", [6, if laptop { 49 } else { 31 }, 340, 11]),
        (COUNTERS, "", [6, if laptop { 60 } else { 43 }, 340, 11]),
        (WARNING, warning, [6, if laptop { 82 } else { 56 }, 340, 13]),
        (PREVIEW, "", [6, if laptop { 117 } else { 95 }, 240, 32]),
        (TARGET, "", [6, 157, 179, 23]),
        (HELP, help, [6, 206, 179, 35]),
    ] {
        // SS_NOPREFIX: a device name can include literal ampersands.
        child(&mut words, id, LABEL, label, rect, 0x80);
    }
    let disabled = WS_TABSTOP | WS_DISABLED;
    for (cmd, label, rect) in buttons(role) {
        child(&mut words, cmd as i32, BUTTON, label, rect, disabled);
        if cmd == List {
            child(
                &mut words,
                OUTPUTS,
                COMBO,
                "",
                [83, rect[1] + 1, 182, 90],
                disabled | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            );
        }
    }
    if laptop {
        child(&mut words, VOLUME, LABEL, "", [6, 31, 103, 12], 0);
        child(&mut words, TIMING, LABEL, "", [6, 71, 340, 11], 0);
        child(
            &mut words,
            PAD,
            BUTTON,
            "Test pad: arrows, Space, left mouse",
            [189, 157, 157, 82],
            disabled,
        );
    } else {
        child(
            &mut words,
            42,
            LABEL,
            "Stop audio to revoke sharing or change the output.",
            [6, 132, 340, 12],
            0,
        );
        child(
            &mut words,
            PAD,
            BUTTON,
            "Host test target",
            [189, 157, 157, 82],
            WS_DISABLED,
        );
    }

    // WORD pairs in little-endian order, with DWORD alignment for Win32.
    if !words.len().is_multiple_of(2) {
        words.push(0);
    }
    words
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u32::from(p[0]) | (u32::from(p[1]) << 16))
        .collect()
}
