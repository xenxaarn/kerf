//! Optional rootless Xwayland. Native Wayland remains the default.
#[cfg(feature = "xwayland")]
mod runtime;
#[cfg(feature = "xwayland")]
pub use runtime::*;
