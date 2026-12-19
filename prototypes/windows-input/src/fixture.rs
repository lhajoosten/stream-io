//! Single-window simulation. Only the local host can change session or grant
//! state. Synthetic events can change only the position and two button states.
use std::fmt::Write;

pub(super) use stream_io_native_session::control_trial::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    StartSession,
    Disconnect,
    Revoke,
    Approve,
    Stop,
    Focus(bool),
    Simulate(Action),
}

struct Session {
    id: u64,
    paired: bool,
    authenticated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Grant {
    session: u64,
    generation: u64,
}

// Held actions belong to their grant. Dropping this value releases both.
struct Active {
    grant: Grant,
    sequence: u64,
    a: bool,
    b: bool,
}

pub(super) struct Fixture {
    focused: bool,
    session: Option<Session>,
    generation: u64,
    active: Option<Active>,
    position: i8,
    notice: &'static str,
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            focused: false,
            session: None,
            generation: 0,
            active: None,
            position: 0,
            notice: "Pair a simulated session, then approve it locally.",
        }
    }
}

type Feedback = Result<&'static str, &'static str>;

impl Fixture {
    pub(super) fn apply(&mut self, command: Command) {
        use Command::*;
        let result = match command {
            Focus(true) => {
                self.focused = true;
                return;
            }
            Focus(false) => {
                self.focused = false;
                self.stop("Focus lost. Approve again to resume.")
            }
            Stop => self.stop("Stopped locally. Approve again to resume."),
            Disconnect => {
                self.session = None;
                self.stop("Disconnected. Pair a new simulated session.")
            }
            Revoke => {
                self.session = None;
                self.stop("Pairing revoked. Pair a new simulated session.")
            }
            StartSession => self.replace(true, true),
            Approve => self.approve(),
            Simulate(action) => self.simulate(action),
        };
        self.notice = result.unwrap_or_else(|message| message);
    }

    fn stop(&mut self, reason: &'static str) -> Feedback {
        self.active = None;
        Ok(reason)
    }

    fn next_id(&mut self) -> Result<u64, &'static str> {
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("ID limit reached. Close the fixture.")?;
        Ok(self.generation)
    }

    fn replace(&mut self, paired: bool, authenticated: bool) -> Feedback {
        self.active = None;
        self.session = None;
        self.session = Some(Session {
            id: self.next_id()?,
            paired,
            authenticated,
        });
        Ok("New session. Local approval required.")
    }

    fn approve(&mut self) -> Feedback {
        let session = self
            .session
            .as_ref()
            .ok_or("Pair a simulated session first.")?;
        if !self.focused || !session.paired || !session.authenticated {
            return Err("Approval requires focus and a paired, authenticated session.");
        }
        if self.active.is_some() {
            return Err("Already approved. Stop to end this grant.");
        }
        self.active = Some(Active {
            grant: Grant {
                session: session.id,
                generation: self.next_id()?,
            },
            sequence: 0,
            a: false,
            b: false,
        });
        Ok("Local approval granted. Stop or leave the window to release.")
    }

    fn simulate(&mut self, action: Action) -> Feedback {
        let active = self
            .active
            .as_ref()
            .ok_or("Control is off. Local approval required.")?;
        let Some(next) = active.sequence.checked_add(1) else {
            return self.stop("Event limit reached. Approve again to resume.");
        };
        self.deliver(active.grant, next, action)
    }

    fn deliver(&mut self, grant: Grant, sequence: u64, action: Action) -> Feedback {
        let active = self.active.as_mut().ok_or("Control is off.")?;
        if grant != active.grant {
            return Err("Rejected stale session or grant.");
        }
        if active.sequence.checked_add(1) != Some(sequence) {
            return Err("Rejected out-of-order event.");
        }
        match action {
            Action::Left => self.position = (self.position - 1).max(-4),
            Action::Right => self.position = (self.position + 1).min(4),
            Action::A(held) => active.a = held,
            Action::B(held) => active.b = held,
        }
        active.sequence = sequence;
        Ok("Applied to the local test target.")
    }

    pub(super) fn status(&self) -> String {
        let mut text = match &self.active {
            Some(active) => format!(
                "Control ON    Grant {}    Event {}",
                active.grant.generation, active.sequence
            ),
            None => "Control OFF".to_owned(),
        };
        match &self.session {
            Some(session) if session.paired && session.authenticated => {
                let _ = write!(
                    text,
                    "\r\nSession {}    Paired and authenticated (simulated)",
                    session.id
                );
            }
            Some(_) => text.push_str("\r\nSession untrusted"),
            None => text.push_str("\r\nNo session"),
        }
        let held = self.held_buttons();
        format!(
            "{text}\r\nPosition {} (range -4 to 4)    Held buttons: {held}\r\n\r\n{}",
            self.position, self.notice
        )
    }
    fn held_buttons(&self) -> &'static str {
        match &self.active {
            Some(active) if active.a && active.b => "A and B",
            Some(active) if active.a => "A",
            Some(active) if active.b => "B",
            _ => "none",
        }
    }
}

#[cfg(test)]
mod tests;
