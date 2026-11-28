//! Native backend and separate read-only hardware diagnostics.
//! `probe` never opens devices; `runtime::run` explicitly acquires a seat.
use anyhow::{ensure, Result};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct DeviceNode {
    pub path: PathBuf,
    /// A character device exists at this path; permissions are not tested.
    pub node_present: bool,
}

#[derive(Debug, Serialize)]
pub struct HardwareReport {
    pub seat: String,
    pub probe_only: bool,
    pub scanout_implemented: bool,
    pub drm_devices: Vec<DeviceNode>,
    pub input_devices: Vec<DeviceNode>,
    pub udev_runtime_present: bool,
    pub seatd_socket_present: bool,
    pub system_bus_socket_present: bool,
    pub blockers: Vec<String>,
    pub notes: Vec<String>,
}

pub fn validate_seat(seat: &str) -> Result<()> {
    ensure!(
        !seat.is_empty()
            && seat.len() <= 128
            && seat
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
        "seat must contain 1..=128 ASCII letters, digits, hyphens or underscores"
    );
    Ok(())
}

/// Enumerate prerequisites only. A report without blockers does not establish
/// that libseat permissions, DRM modesetting, EGL or actual input will work.
pub fn probe(seat: &str) -> Result<HardwareReport> {
    validate_seat(seat)?;
    #[cfg(feature = "udev")]
    {
        inventory::probe(seat)
    }
    #[cfg(not(feature = "udev"))]
    {
        anyhow::bail!("hardware probing requires the udev feature; use cargo run --features udev -- --probe-hardware")
    }
}

#[cfg(feature = "udev")]
#[path = "udev/inventory.rs"]
mod inventory;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seat_names_are_bounded_identifiers() {
        for seat in ["seat0", "seat_lab-2"] {
            assert!(validate_seat(seat).is_ok());
        }
        for seat in ["", "../seat0", "seat 0", "seat\0", "席"] {
            assert!(validate_seat(seat).is_err());
        }
        assert!(validate_seat(&"a".repeat(129)).is_err());
    }
    #[test]
    #[cfg(not(feature = "udev"))]
    fn default_build_reports_feature_requirement() {
        let result = probe("seat0");
        assert!(result.is_err());
        if let Err(error) = result {
            assert!(error.to_string().contains("--features udev"));
        }
    }
}

#[cfg(feature = "udev")]
mod graphics;

#[cfg(feature = "udev")]
pub mod device;
#[cfg(feature = "udev")]
pub mod runtime;
