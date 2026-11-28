//! Nested output, shared input, and opt-in hardware diagnostics.
//! Direct DRM scanout is in development; diagnostics do not start that backend.
pub mod udev;

pub mod input;

pub mod winit;

pub mod common;

pub mod recovery;
