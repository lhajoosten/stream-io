//! The settings contain only gain and mute. No route, network grant or enrollment.
use super::{Laptop, Result};
use std::{fs, io::Write};

const FILE: &str = "audio.level";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub level: u8,
    pub muted: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            level: 1,
            muted: true,
        }
    }
}

impl Laptop {
    pub fn preferences(&self) -> Result<Preferences> {
        self.0.try_authorized(|| {
            let path = self.0.dir.join(FILE);
            match path.symlink_metadata() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(Preferences::default());
                }
                Err(e) => return Err(e.into()),
                Ok(metadata) if !metadata.is_file() => return Err("invalid preferences".into()),
                Ok(_) => {}
            }
            match crate::read(&self.0.dir, FILE)?.as_slice() {
                [b'A', 1, level @ 1..=5, muted @ 0..=1] => Ok(Preferences {
                    level: *level,
                    muted: *muted == 1,
                }),
                _ => Err("invalid preferences".into()),
            }
        })
    }

    pub fn save_preferences(&self, settings: Preferences) -> Result<()> {
        if !(1..=5).contains(&settings.level) {
            return Err("invalid level".into());
        }
        self.0.try_authorized(|| {
            let stage = self.0.dir.join("audio.next");
            let mut file = fs::File::create_new(&stage)?;
            let result = (|| {
                file.write_all(&[b'A', 1, settings.level, u8::from(settings.muted)])?;
                file.sync_all()?;
                drop(file);
                fs::rename(&stage, self.0.dir.join(FILE))
            })();
            if result.is_err() {
                let _ = fs::remove_file(stage);
            }
            Ok(result?)
        })
    }
}
