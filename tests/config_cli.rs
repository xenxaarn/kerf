//! Headless CLI/config tests: no graphical test dependencies required.
use anyhow::Result;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "kerf-config-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn run(&self, args: &[&str]) -> Result<Output> {
        Ok(Command::new(env!("CARGO_BIN_EXE_kerf"))
            .args(args)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("RUST_LOG")
            .env("HOME", &self.0)
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .current_dir(&self.0)
            .output()?)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn default_validation_needs_no_display() -> Result<()> {
    let fixture = Fixture::new()?;
    let output = fixture.run(&["--check-config"])?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !fixture.0.join("config").exists(),
        "validation must not write config"
    );
    Ok(())
}
#[test]
fn explicit_missing_file_is_an_error() -> Result<()> {
    let fixture = Fixture::new()?;
    let output = fixture.run(&["--config", "absent.toml", "--check-config"])?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("absent.toml"));
    Ok(())
}
#[test]
fn strict_file_validation_and_size_limit() -> Result<()> {
    let fixture = Fixture::new()?;
    for text in [
        "[placement]\nwrap_after = 0".to_owned(),
        "typo = true".to_owned(),
        "#".repeat(65537),
    ] {
        fs::write(fixture.0.join("bad.toml"), text)?;
        let output = fixture.run(&["--config", "bad.toml", "--check-config"])?;
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("bad.toml"));
    }
    fs::write(fixture.0.join("bad.toml"), [0xff, 0xfe])?;
    assert!(!fixture
        .run(&["--config", "bad.toml", "--check-config"])?
        .status
        .success());
    Ok(())
}
#[test]
fn xdg_discovery_and_explicit_override() -> Result<()> {
    let fixture = Fixture::new()?;
    let directory = fixture.0.join("config/kerf");
    fs::create_dir_all(&directory)?;
    fs::write(directory.join("config.toml"), "unknown = true")?;
    assert!(!fixture.run(&["--check-config"])?.status.success());
    fs::write(
        fixture.0.join("good.toml"),
        "terminals = [[\"foot\", \"--title=test\"]]",
    )?;
    assert!(fixture
        .run(&["--config", "good.toml", "--check-config"])?
        .status
        .success());
    Ok(())
}
#[test]
fn printed_defaults_roundtrip_through_cli() -> Result<()> {
    let fixture = Fixture::new()?;
    let output = fixture.run(&["--print-default-config"])?;
    assert!(output.status.success());
    fs::write(fixture.0.join("generated.toml"), output.stdout)?;
    assert!(fixture
        .run(&["--config", "generated.toml", "--check-config"])?
        .status
        .success());
    Ok(())
}

#[test]
fn xwayland_is_opt_in_and_feature_gated() -> Result<()> {
    let config = kerf::config::Config::default();
    assert!(!config.xwayland);
    let result = kerf::config::Config::parse("xwayland = true");
    assert_eq!(result.is_ok(), cfg!(feature = "xwayland"));
    Ok(())
}

#[test]
fn special_config_files_fail_without_blocking() -> Result<()> {
    use smithay::reexports::rustix::fs::{mkfifoat, Mode, CWD};
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let fixture = Fixture::new()?;
    mkfifoat(CWD, fixture.0.join("fifo.toml"), Mode::RUSR | Mode::WUSR)?;
    // A regression must fail within a deadline, not hang the entire test runner.
    let mut child = Command::new(env!("CARGO_BIN_EXE_kerf"))
        .args(["--config", "fifo.toml", "--check-config"])
        .current_dir(&fixture.0)
        .env_remove("RUST_LOG")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            anyhow::bail!("FIFO configuration blocked waiting for a writer");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output()?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("must be a regular file"));
    assert!(!fixture
        .run(&["--config", ".", "--check-config"])?
        .status
        .success());
    // Ordinary symlink-based configuration management remains supported.
    fs::write(fixture.0.join("regular.toml"), "")?;
    std::os::unix::fs::symlink("regular.toml", fixture.0.join("link.toml"))?;
    assert!(fixture
        .run(&["--config", "link.toml", "--check-config"])?
        .status
        .success());
    Ok(())
}
