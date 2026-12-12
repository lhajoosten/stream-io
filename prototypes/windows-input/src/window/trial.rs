//! Foreground-only adapter. No network activity until the visible local
//! Listen or Connect action. The host cannot send, the laptop cannot grant.
use super::{BUTTONS, Button, Command, Command::*};
use std::path::PathBuf;
use stream_io_native_session::{
    Role,
    control_trial::{Phase, Status, Trial},
};

pub(super) const HOST: &[Button] = &[
    (11, "L&isten", StartSession),
    BUTTONS[3], // Approve locally
    BUTTONS[4], // Stop
];
pub(super) const LAPTOP: &[Button] = &[
    (11, "&Connect", StartSession),
    BUTTONS[4],
    BUTTONS[5],
    BUTTONS[6],
    BUTTONS[7],
    BUTTONS[8],
    BUTTONS[9],
    BUTTONS[10],
];

pub(super) struct Panel {
    role: Role,
    profile: PathBuf,
    trial: Option<Trial>,
    displayed: Option<Phase>,
    focused: bool,
}

impl Panel {
    pub(super) fn new(role: Role, profile: PathBuf) -> Self {
        Self {
            role,
            profile,
            trial: None,
            displayed: None,
            focused: false,
        }
    }

    pub(super) fn buttons(&self) -> &'static [Button] {
        match self.role {
            Role::Host => HOST,
            Role::Laptop => LAPTOP,
        }
    }

    pub(super) fn update(&mut self, command: Option<Command>) -> String {
        if let Some(Focus(focused)) = command {
            self.focused = focused;
        }
        if let Some(trial) = &self.trial {
            match command {
                Some(Stop) | Some(Focus(false)) => trial.stop(),
                Some(Approve)
                    if self.focused && self.displayed == Some(Phase::AwaitingApproval) =>
                {
                    trial.approve();
                }
                Some(Simulate(action)) if self.focused && self.displayed == Some(Phase::On) => {
                    trial.send(action);
                }
                _ => {}
            }
        } else if self.focused && command == Some(StartSession) {
            self.trial = Trial::start(self.role, self.profile.clone()).ok();
            if self.trial.is_none() {
                return "Control OFF\r\nCannot start. Check the profile and try again.".to_owned();
            }
        }

        let status = self.trial.as_ref().map(Trial::poll);
        self.displayed = status.map(|s| s.phase);
        describe(self.role, status)
    }
}

fn describe(role: Role, status: Option<Status>) -> String {
    use Phase::*;
    let phase = status.map(|s| s.phase);
    let note = match (role, phase) {
        (Role::Host, None) => "Choose Listen for one paired laptop (30 seconds).",
        (Role::Laptop, None) => "Choose Connect after the host starts listening.",
        (_, Some(Preparing)) => "Preparing a paired connection...",
        (_, Some(Listening)) => "Listening for one paired laptop...",
        (Role::Host, Some(AwaitingApproval)) => "Paired laptop verified. Approve only if expected.",
        (Role::Laptop, Some(AwaitingApproval)) => {
            "Paired host verified. Waiting for local approval."
        }
        (Role::Host, Some(On)) => "Paired laptop active. Stop or leave to release.",
        (Role::Laptop, Some(On)) => "Use the buttons below. Stop or leave to end.",
        (_, Some(Ended)) => "Trial ended. Reopen to try a new connection.",
    };
    let flag = if phase == Some(On) { "ON" } else { "OFF" };
    let mut text = format!("Control {flag}\r\n{note}");
    if let (Role::Host, Some(status)) = (role, status) {
        let held = match (status.a, status.b) {
            (true, true) => "A and B",
            (true, false) => "A",
            (false, true) => "B",
            _ => "none",
        };
        text.push_str(&format!(
            "\r\nPosition {}    Event {}    Held buttons: {held}",
            status.position, status.events
        ));
    }
    text
}

#[test]
fn layouts_expose_only_local_role_controls_and_indicate_release() {
    for buttons in [HOST, LAPTOP] {
        assert!(buttons.iter().any(|b| b.2 == Stop));
        assert!(buttons.iter().any(|b| b.2 == StartSession));
    }
    assert!(HOST.iter().any(|b| b.2 == Approve));
    assert!(!LAPTOP.iter().any(|b| b.2 == Approve));
    assert!(!HOST.iter().any(|b| matches!(b.2, Simulate(_))));
    assert_eq!(
        LAPTOP.iter().filter(|b| matches!(b.2, Simulate(_))).count(),
        6
    );

    let mut status = Status {
        phase: Phase::On,
        a: true,
        b: true,
        position: 1,
        events: 3,
    };
    let text = describe(Role::Host, Some(status));
    assert!(text.starts_with("Control ON"));
    assert!(text.contains("Held buttons: A and B"));
    status.phase = Phase::Ended;
    status.a = false;
    status.b = false;
    let text = describe(Role::Host, Some(status));
    assert!(text.starts_with("Control OFF"));
    assert!(text.contains("Held buttons: none"));
}
