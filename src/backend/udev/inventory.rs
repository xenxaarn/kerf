//! Native enumeration only. No session acquisition or device opens.
use super::{DeviceNode, HardwareReport};
use anyhow::{Context, Result};
use smithay::{backend::udev::UdevBackend, reexports::udev::Enumerator};
use std::{
    ffi::OsStr,
    os::unix::fs::FileTypeExt,
    path::{Path, PathBuf},
};

fn node(path: PathBuf) -> DeviceNode {
    let node_present = std::fs::metadata(&path)
        .map(|metadata| metadata.file_type().is_char_device())
        .unwrap_or(false);
    DeviceNode { path, node_present }
}
fn socket_present(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|metadata| metadata.file_type().is_socket())
        .unwrap_or(false)
}

pub(super) fn probe(seat: &str) -> Result<HardwareReport> {
    // Snapshot first: the calloop source would only deliver subsequent changes.
    // Creating this read-only monitor also validates that udev monitoring works.
    let monitor = UdevBackend::new(seat).context("create DRM udev monitor")?;
    let mut drm_devices: Vec<_> = monitor
        .device_list()
        .map(|(_, path)| node(path.to_owned()))
        .collect();
    drm_devices.sort_by(|a, b| a.path.cmp(&b.path));

    let mut enumerator = Enumerator::new().context("create input udev enumerator")?;
    enumerator.match_subsystem("input")?;
    enumerator.match_sysname("event[0-9]*")?;
    let mut input_devices: Vec<_> = enumerator
        .scan_devices()
        .context("enumerate input devices")?
        .filter(|device| {
            device
                .property_value("ID_SEAT")
                .unwrap_or_else(|| OsStr::new("seat0"))
                == OsStr::new(seat)
        })
        .filter_map(|device| device.devnode().map(|path| node(path.to_owned())))
        .collect();
    input_devices.sort_by(|a, b| a.path.cmp(&b.path));

    let udev_runtime_present = Path::new("/run/udev").is_dir();
    let seatd_socket = std::env::var_os("SEATD_SOCK")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/run/seatd.sock"));
    let seatd_socket_present = socket_present(&seatd_socket);
    let system_bus_socket_present = socket_present(Path::new("/run/dbus/system_bus_socket"));
    let mut blockers = Vec::new();
    if !drm_devices.iter().any(|device| device.node_present) {
        blockers.push(format!("No DRM card character device exposed for {seat}"));
    }
    if !input_devices.iter().any(|device| device.node_present) {
        blockers.push(format!(
            "No input event character device exposed for {seat}"
        ));
    }
    if !udev_runtime_present {
        blockers.push("/run/udev is missing; libinput seat enumeration cannot be validated".into());
    }
    let mut notes = vec![
        "Probe only: no libseat session was acquired and no DRM/input device was opened".into(),
        "Permissions, connectors/modes, EGL/GBM, VT switching and hotplug remain untested".into(),
        "Native scanout code is available via --native; physical operation remains unverified"
            .into(),
    ];
    if !seatd_socket_present && !system_bus_socket_present {
        notes.push("No seatd or system bus socket found; libseat access is unverified (this does not test built-in providers)".into());
    }
    Ok(HardwareReport {
        seat: seat.into(),
        probe_only: true,
        scanout_implemented: true,
        drm_devices,
        input_devices,
        udev_runtime_present,
        seatd_socket_present,
        system_bus_socket_present,
        blockers,
        notes,
    })
}
