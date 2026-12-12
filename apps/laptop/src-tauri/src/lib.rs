//! Native preview lifecycle and diagnostics policies.

pub mod fixture_diagnostics;
mod preview_lifecycle;

pub use preview_lifecycle::{Outcome, Paint, Preview, Session};

#[cfg(feature = "native-session")]
pub mod session_state;
