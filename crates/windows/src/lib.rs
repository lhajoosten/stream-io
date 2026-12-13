//! OS primitives for local session storage, certificate checks and codec setup.

#[cfg(feature = "codec")]
pub mod codec;
#[cfg(windows)]
pub mod key_usage;
#[cfg(windows)]
pub mod private_storage;
