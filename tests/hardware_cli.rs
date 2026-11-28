//! Hardware diagnostics must remain non-destructive and independent of a display.
use anyhow::Result;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_kerf"))
        .args(args)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("RUST_LOG")
        .output()?)
}

#[test]
fn development_cli_has_no_release_version() -> Result<()> {
    let help = run(&["--help"])?;
    assert!(help.status.success());
    assert!(!String::from_utf8_lossy(&help.stdout).contains("--version"));
    assert!(!run(&["--version"])?.status.success());
    Ok(())
}
#[test]
fn seat_requires_probe_and_valid_identifier() -> Result<()> {
    assert!(!run(&["--seat", "seat0"])?.status.success());
    let invalid = run(&["--probe-hardware", "--seat", "../seat0"])?;
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("seat must contain"));
    Ok(())
}
#[test]
fn probe_cannot_start_compositor_actions() -> Result<()> {
    for args in [
        vec!["--probe-hardware", "--socket", "wayland-test"],
        vec!["--probe-hardware", "--check-config"],
        vec!["--probe-hardware", "--print-default-config"],
    ] {
        assert!(!run(&args)?.status.success());
    }
    Ok(())
}
#[cfg(not(feature = "udev"))]
#[test]
fn probe_explains_optional_feature() -> Result<()> {
    let output = run(&["--probe-hardware"])?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--features udev"));
    assert!(output.stdout.is_empty());
    Ok(())
}
#[cfg(feature = "udev")]
#[test]
fn native_probe_is_explicitly_unverified() -> Result<()> {
    let output = run(&["--probe-hardware"])?;
    if output.stdout.is_empty() {
        // Restricted CI may prohibit even a read-only udev monitor. This must
        // surface as a normal contextual error, never a panic or false report.
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).starts_with("Error:"));
    } else {
        let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(report["probe_only"], true);
        assert_eq!(report["scanout_implemented"], true);
        let blockers = report["blockers"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("missing blocker array"))?;
        assert_eq!(output.status.success(), blockers.is_empty());
        assert!(report["notes"]
            .as_array()
            .is_some_and(|notes| !notes.is_empty()));
    }
    Ok(())
}

#[cfg(not(feature = "udev"))]
#[test]
fn native_requires_feature() -> Result<()> {
    let output = run(&["--native"])?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--features udev"));
    Ok(())
}
