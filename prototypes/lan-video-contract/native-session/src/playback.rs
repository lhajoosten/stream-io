//! Read-only playback history shared by the laptop menu and the opt-in trial.
//! This record never supplies an endpoint, credential or permission.
use crate::{Result, policy};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Balanced,
    LowLatency,
    HighQuality,
}

impl Preset {
    pub fn name(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::LowLatency => "Low Latency",
            Self::HighQuality => "High Quality",
        }
    }
    pub fn bps(self) -> u32 {
        match self {
            Self::Balanced => 8_000_000,
            Self::LowLatency => 5_000_000,
            Self::HighQuality => 12_000_000,
        }
    }
    // A different opening for every request. In particular OPEN, V601 and
    // V610 cannot acknowledge any live trial.
    pub(crate) fn opening(self) -> &'static [u8; 4] {
        match self {
            Self::Balanced => b"L008",
            Self::LowLatency => b"L005",
            Self::HighQuality => b"L012",
        }
    }
}

impl std::str::FromStr for Preset {
    type Err = &'static str;
    fn from_str(name: &str) -> std::result::Result<Self, Self::Err> {
        [Self::Balanced, Self::LowLatency, Self::HighQuality]
            .into_iter()
            .find(|p| p.name() == name)
            .ok_or("unsupported preset")
    }
}

pub(crate) const QUALITY: &str = "live.quality";
pub(crate) const STAGE: &str = "live.quality.next";

impl Preset {
    pub(crate) fn preference(self, binding: &[u8; 32]) -> Vec<u8> {
        let mut data = [self.opening().as_slice(), binding].concat();
        data.extend(policy::sha256(&data));
        data
    }

    pub(crate) fn restore(dir: &Path, binding: &[u8; 32]) -> Result<Self> {
        #[cfg(windows)]
        if !crate::private_storage::owner_only(&dir.join(QUALITY)) {
            return Err("private preference required".into());
        }
        let data = crate::read(dir, QUALITY)?;
        [Self::Balanced, Self::LowLatency, Self::HighQuality]
            .into_iter()
            .find(|&p| p.preference(binding) == data)
            .ok_or("no saved preset for current pair".into())
    }
}
