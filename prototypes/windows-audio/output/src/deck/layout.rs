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

const BUTTON: u16 = 0x80;
const LABEL: u16 = 0x82;
const COMBO: u16 = 0x85;
type BoxUnits = [u16; 4];

pub(super) fn buttons(role: Role) -> impl Iterator<Item = (Command, &'static str, BoxUnits)> {
    let (confirm, allow) = match role {
        Role::Host => ("&Share all playback", "&Grant test input"),
        Role::Laptop => ("&Receive muted", "&Use test input"),
    };
    [
        (List, "&List outputs", [6, 74, 73, 18]),
        (Confirm, confirm, [250, 96, 96, 19]),
        (StopAudio, "S&top audio", [269, 74, 77, 18]),
        (Mute, "&Mute", [115, 128, 50, 18]),
        (Unmute, "U&nmute", [168, 128, 61, 18]),
        (Lower, "Level &-", [232, 128, 55, 18]),
        (Raise, "Level &+", [290, 128, 56, 18]),
        (Allow, allow, [6, 181, 90, 19]),
        (Revoke, "Re&voke input", [99, 181, 85, 19]),
    ]
    .into_iter()
    .filter(move |(cmd, ..)| role == Role::Laptop || !matches!(cmd, Mute | Unmute | Lower | Raise))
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
        245,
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
    for (id, label, rect) in [
        (PROFILE, "", [6, 6, 243, 11]),
        (DIAGNOSTICS, "", [6, 18, 243, 11]),
        (AUDIO, "", [6, 31, 340, 11]),
        (COUNTERS, "", [6, 43, 340, 11]),
        (40, warning, [6, 56, 340, 17]),
        (PREVIEW, "", [6, 95, 240, 32]),
        (TARGET, "", [6, 157, 179, 23]),
        (41, help, [6, 206, 179, 35]),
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
                [83, 75, 182, 90],
                disabled | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            );
        }
    }
    if role == Role::Laptop {
        child(&mut words, VOLUME, LABEL, "", [6, 132, 108, 12], 0);
        // Keep diagnostics clear of the action buttons.
        child(&mut words, TIMING, LABEL, "", [6, 146, 340, 10], 0);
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
