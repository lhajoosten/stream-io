//! Windows hosted probe wiring for two fixed native menu intents.
//!
//! No media worker, IPC, or path selection exists. A receipt can only be
//! emitted by the exact ordered start/stop sequence on the owned probe.

use std::{fs, io::Write, path::PathBuf, sync::Mutex};

use stream_io_laptop_shell::{Outcome, Preview, Session};
use tauri::{
    App,
    menu::{Menu, MenuItem, Submenu},
};

const START_ID: &str = "stream-io-probe-start";
const STOP_ID: &str = "stream-io-probe-stop";
const COMPLETE: &[u8] = b"PASS native menu intent start-busy-stop-idle-start-stop";

/// Build exactly two fixed native menu items. Neither is a Tauri command.
pub(crate) fn build(app: &App) -> tauri::Result<Menu<tauri::Wry>> {
    let start = MenuItem::with_id(app, START_ID, "Start preview intent", true, None::<&str>)?;
    let stop = MenuItem::with_id(app, STOP_ID, "Stop preview intent", true, None::<&str>)?;
    let group = Submenu::with_items(app, "Test preview", true, &[&start, &stop])?;
    Menu::with_items(app, &[&group])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Started,
    Busy,
    Stopped,
    Idle,
}

const EXPECTED: [Delivery; 6] = [
    Delivery::Started,
    Delivery::Busy,
    Delivery::Stopped,
    Delivery::Idle,
    Delivery::Started,
    Delivery::Stopped,
];

#[derive(Default)]
struct Router {
    preview: Preview,
    active: Option<Session>,
    verified: usize,
    failed: bool,
}

impl Router {
    fn deliver(&mut self, id: &str) -> Option<Delivery> {
        match id {
            START_ID => {
                if self.active.is_some() {
                    return Some(Delivery::Busy);
                }
                self.active = Some(self.preview.start()?);
                Some(Delivery::Started)
            }
            STOP_ID => {
                let Some(session) = self.active else {
                    return Some(Delivery::Idle);
                };
                // This slice owns no pane, worker, or frame on behalf of the
                // session. Ack cleanup only after verifying the stop fence.
                if !self.preview.stop(session)
                    || self.preview.cleanup(session) != Some(Outcome::Stopped)
                    || !self.preview.cleaned(session)
                {
                    return None;
                }
                self.active = None;
                Some(Delivery::Stopped)
            }
            _ => None,
        }
    }
}

/// Holds one ordered receipt; unknown menu ids cannot acquire a session.
pub(crate) struct Dispatch {
    state: Mutex<Router>,
    root: PathBuf,
}

impl Dispatch {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {
            state: Mutex::new(Router::default()),
            root,
        }
    }

    pub(crate) fn event(&self, id: &str) {
        if id != START_ID && id != STOP_ID {
            return;
        }
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.failed || state.verified >= EXPECTED.len() {
            return;
        }
        if state.deliver(id) != Some(EXPECTED[state.verified]) {
            state.failed = true;
            return;
        }
        state.verified += 1;
        if state.verified == EXPECTED.len() {
            let result = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(self.root.join("tauri-native-intent-receipt"))
                .and_then(|mut file| file.write_all(COMPLETE));
            state.failed = result.is_err();
        }
    }
}
