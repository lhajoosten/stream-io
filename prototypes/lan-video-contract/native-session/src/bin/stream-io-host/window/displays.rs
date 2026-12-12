//! Local selection only. A confirmation never authorizes or starts capture.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Monitor {
    pub label: String,
    // Internal monitor interface and desktop source. Never log or persist.
    identity: (String, String),
}

#[derive(Default)]
pub(crate) struct Selection {
    monitors: Vec<Monitor>,
    chosen: Option<usize>,
    confirmed: bool,
    changed: bool,
}

impl Selection {
    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    pub fn refresh(&mut self, monitors: Vec<Monitor>, invalidate: bool) -> bool {
        if !invalidate && self.monitors == monitors {
            return false;
        }
        self.changed |= self.chosen.take().is_some();
        self.confirmed = false;
        self.monitors = monitors;
        true
    }

    pub fn choose(&mut self, index: usize) {
        self.chosen = (index < self.monitors.len()).then_some(index);
        self.confirmed = false;
        self.changed = false;
    }

    pub fn approve(&mut self, index: usize) {
        self.confirmed = self.chosen == Some(index);
    }

    pub fn locked_status(&self) -> String {
        let Some(monitor) = self
            .chosen
            .filter(|_| self.confirmed)
            .and_then(|i| self.monitors.get(i))
        else {
            return "No display approved. You can choose again after this test.".into();
        };
        // The disabled combo may clip long names. Repeat the display in
        // the status and escape mnemonic markers in the User32 label.
        format!(
            "Approved for this test only. No capture.\r\n{}",
            monitor.label.replace('&', "&&")
        )
    }

    pub fn status(&self) -> &'static str {
        if self.monitors.is_empty() {
            "No eligible display. Check your monitors and choose Recheck."
        } else if self.changed {
            "Selection cleared. Choose a display again."
        } else if self.confirmed {
            "Display approved locally for this check only. No capture."
        } else if self.chosen.is_some() {
            "Review your choice, then choose Approve display."
        } else {
            "Optional display check. Select a monitor first."
        }
    }
}

#[cfg(windows)]
mod user32 {
    use super::Monitor;
    use std::{mem::size_of, ptr};

    // windows-sys gates this single User32 query behind the GDI feature.
    // DISPLAY_DEVICEW has fixed 32-bit DWORDs and inline WCHAR arrays.
    #[repr(C)]
    struct Device {
        cb: u32,
        name: [u16; 32],
        description: [u16; 128],
        flags: u32,
        id: [u16; 128],
        key: [u16; 128],
    }
    const _: () = assert!(size_of::<Device>() == 840);
    const ATTACHED_OR_ACTIVE: u32 = 1;
    const MIRROR_DRIVER: u32 = 8;
    const INTERFACE_NAME: u32 = 1;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayDevicesW(
            parent: *const u16,
            index: u32,
            device: *mut Device,
            flags: u32,
        ) -> i32;
    }

    fn device(parent: Option<&Device>, index: u32) -> Option<Device> {
        let mut out = Device {
            cb: size_of::<Device>() as u32,
            name: [0; 32],
            description: [0; 128],
            flags: 0,
            id: [0; 128],
            key: [0; 128],
        };
        let (source, flags) = if let Some(adapter) = parent {
            if !adapter.name.contains(&0) || adapter.name[0] == 0 {
                return None;
            }
            (adapter.name.as_ptr(), INTERFACE_NAME)
        } else {
            (ptr::null(), 0)
        };
        // SAFETY: the parent name is null or a live terminated UTF-16
        // buffer. User32 writes one sized DISPLAY_DEVICEW synchronously.
        // No retained pointers, ownership transfer, or callback.
        (unsafe { EnumDisplayDevicesW(source, index, &mut out, flags) } != 0).then_some(out)
    }

    fn string(field: &[u16]) -> Option<String> {
        let end = field.iter().position(|ch| *ch == 0)?;
        (end > 0)
            .then(|| String::from_utf16(&field[..end]).ok())
            .flatten()
    }

    pub(crate) fn enumerate() -> Vec<Monitor> {
        let mut monitors = Vec::new();
        // Keep only an unambiguous active monitor per desktop source.
        // Cloned outputs, duplicate identities and over-limit topologies
        // must never silently select a different screen.
        for i in 0..32 {
            let Some(adapter) = device(None, i) else {
                return monitors;
            };
            if adapter.flags & (ATTACHED_OR_ACTIVE | MIRROR_DRIVER) != ATTACHED_OR_ACTIVE {
                continue;
            }
            let Some(source) = string(&adapter.name) else {
                continue;
            };
            let mut active = (0..32)
                .map_while(|j| device(Some(&adapter), j))
                .filter(|m| m.flags & ATTACHED_OR_ACTIVE != 0);
            let Some(monitor) = active.next() else {
                continue;
            };
            if active.next().is_some() || device(Some(&adapter), 32).is_some() {
                continue;
            }
            let Some(id) = string(&monitor.id) else {
                continue;
            };
            if monitors.iter().any(|m: &Monitor| m.identity.1 == id) {
                return vec![];
            }
            let Some(number) = source
                .strip_prefix(r"\\.\DISPLAY")
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            let description = string(&monitor.description)
                .filter(|s| s.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
                .unwrap_or_else(|| "Monitor".into());
            monitors.push(Monitor {
                label: format!("Display {number} · {:.40}", description),
                identity: (source, id),
            });
        }
        vec![]
    }
}

#[cfg(windows)]
pub(super) use user32::enumerate;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn screens(ids: &[&str]) -> Vec<Monitor> {
        ids.iter()
            .enumerate()
            .map(|(i, id)| Monitor {
                label: format!("Display {i}"),
                identity: (i.to_string(), id.to_string()),
            })
            .collect()
    }

    #[test]
    fn recheck_never_approves_or_retargets_a_selection() {
        let mut s = Selection::default();
        assert!(s.monitors().is_empty());
        assert!(s.locked_status().contains("No display approved"));
        assert!(s.status().contains("No eligible display"));
        assert!(s.refresh(screens(&["a", "b"]), false));
        s.approve(0);
        assert!(!s.confirmed);
        s.choose(1);
        s.approve(0);
        assert!(!s.confirmed);
        s.approve(1);
        assert!(s.status().contains("No capture"));
        assert!(!s.refresh(screens(&["a", "b"]), false));
        assert!(s.confirmed);
        s.choose(0);
        assert!(!s.confirmed);
        s.approve(0);
        assert!(s.confirmed);
        s.choose(usize::MAX);
        s.approve(usize::MAX);
        assert!(!s.confirmed);
    }

    #[test]
    fn locked_summary_only_names_a_current_approved_display() {
        let mut s = Selection::default();
        let mut monitors = screens(&["a", "b"]);
        monitors[1].label = "Display 2 · A&B".into();
        s.refresh(monitors, false);
        s.choose(1);
        assert!(!s.locked_status().contains("Display 2"));
        s.approve(1);
        assert!(s.locked_status().contains("Display 2 · A&&B"));
        s.refresh(screens(&["a", "new"]), false);
        assert!(s.locked_status().contains("No display approved"));
    }

    #[test]
    fn removal_reordering_replacement_and_session_changes_clear_consent() {
        for (next, invalidate) in [
            (vec![], false),
            (vec!["b"], false),
            (vec!["b", "a"], false),
            (vec!["new", "b"], false),
            (vec!["a", "b"], true),
        ] {
            let mut s = Selection::default();
            s.refresh(screens(&["a", "b"]), false);
            s.choose(0);
            s.approve(0);
            assert!(s.confirmed);
            assert!(s.refresh(screens(&next), invalidate));
            assert!(!s.confirmed);
            assert!(s.chosen.is_none());
            s.approve(0);
            assert!(!s.confirmed);
            s.refresh(screens(&["a", "b"]), false);
            assert!(s.status().contains("cleared"));
        }
    }
}
