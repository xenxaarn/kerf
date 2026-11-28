//! Strict startup configuration. Missing default file uses built-in defaults;
//! an explicitly requested missing file or any invalid file is an error.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Ordered argv vectors, executed directly without a shell.
    pub terminals: Vec<Vec<String>>,
    /// Linear RGBA, each component in 0..=1. Nested background must be opaque.
    pub background: [f32; 4],
    /// Opt-in screen capture: any connected client can capture while enabled.
    pub allow_screencopy: bool,
    /// Same-UID local status/workspace socket; requires a private runtime directory.
    pub allow_ipc: bool,
    /// Experimental single-output lock protocol; not a security certification.
    pub allow_session_lock: bool,
    /// Start a rootless Xwayland server; requires the xwayland build feature.
    pub xwayland: bool,
    pub placement: Placement,
    pub bindings: Vec<crate::bindings::Binding>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            terminals: ["foot", "alacritty", "weston-terminal"]
                .into_iter()
                .map(|name| vec![name.to_owned()])
                .collect(),
            background: [0.045, 0.055, 0.07, 1.0],
            allow_screencopy: false,
            allow_ipc: false,
            allow_session_lock: false,
            xwayland: false,
            placement: Placement::default(),
            bindings: crate::bindings::defaults(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Placement {
    pub origin: [i32; 2],
    pub step: i32,
    pub wrap_after: usize,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            origin: [32, 32],
            step: 28,
            wrap_after: 12,
        }
    }
}
impl Config {
    pub fn compiled_bindings(
        &self,
    ) -> Result<std::collections::HashMap<crate::bindings::Chord, crate::bindings::Action>> {
        crate::bindings::validate(&self.bindings)?;
        self.bindings
            .iter()
            .map(|binding| Ok((crate::bindings::Chord::parse(&binding.key)?, binding.action)))
            .collect()
    }
    pub fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            !self.xwayland || cfg!(feature = "xwayland"),
            "xwayland requires a build with --features xwayland"
        );
        crate::bindings::validate(&self.bindings)?;
        anyhow::ensure!(
            !self.terminals.is_empty() && self.terminals.len() <= 32,
            "terminals must contain between 1 and 32 argv arrays"
        );
        for argv in &self.terminals {
            anyhow::ensure!(
                !argv.is_empty() && !argv[0].trim().is_empty(),
                "each terminal must have a nonempty executable"
            );
            anyhow::ensure!(
                argv.len() <= 128
                    && argv
                        .iter()
                        .all(|arg| !arg.contains('\0') && arg.len() <= 4096),
                "terminal arguments must be NUL-free and bounded (128 arguments, 4096 bytes each)"
            );
        }
        anyhow::ensure!(
            self.background
                .iter()
                .all(|c| c.is_finite() && (0.0..=1.0).contains(c))
                && self.background[3] == 1.0,
            "background must be finite RGBA in 0..=1 with alpha 1"
        );
        anyhow::ensure!(
            (1..=128).contains(&self.placement.wrap_after),
            "placement.wrap_after must be 1..=128"
        );
        anyhow::ensure!(
            (0..=1024).contains(&self.placement.step),
            "placement.step must be 0..=1024"
        );
        anyhow::ensure!(
            self.placement
                .origin
                .iter()
                .all(|x| (-32768..=32768).contains(x)),
            "placement.origin must be within -32768..=32768"
        );
        Ok(())
    }
    pub fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text).context("invalid configuration TOML")?;
        config.validate()?;
        Ok(config)
    }
    pub fn load(path: &Path, required: bool) -> Result<Self> {
        // Opening a FIFO must not stall the compositor's synchronous reload path.
        // Check the opened descriptor, not a racy path metadata pre-check.
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(smithay::reexports::rustix::fs::OFlags::NONBLOCK.bits() as i32)
            .open(path)
        {
            Ok(file) => file,
            Err(error) if !required && error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default())
            }
            Err(error) => {
                return Err(error).with_context(|| format!("read config {}", path.display()))
            }
        };
        anyhow::ensure!(
            file.metadata()
                .with_context(|| format!("inspect config {}", path.display()))?
                .is_file(),
            "config {} must be a regular file",
            path.display()
        );
        let mut text = String::new();
        file.take(65537)
            .read_to_string(&mut text)
            .with_context(|| format!("read config {}", path.display()))?;
        anyhow::ensure!(
            text.len() <= 65536,
            "config {} exceeds 64 KiB",
            path.display()
        );
        Self::parse(&text).with_context(|| format!("config {}", path.display()))
    }
}
/// XDG_CONFIG_HOME must be absolute; relative values fall back to HOME.
/// Explicit inputs keep discovery testable without mutating process environment.
pub fn default_path(xdg: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    xdg.filter(|path| path.is_absolute())
        .map(Path::to_path_buf)
        .or_else(|| {
            home.filter(|path| path.is_absolute())
                .map(|path| path.join(".config"))
        })
        .map(|path| path.join("kerf/config.toml"))
}

#[derive(Debug, thiserror::Error)]
#[error("socket name must be a nonempty filename, not a path")]
pub struct InvalidSocketName;
pub fn validate_socket_name(value: &str) -> Result<(), InvalidSocketName> {
    if value.is_empty()
        || value.contains('/')
        || value.contains('\0')
        || value == "."
        || value == ".."
    {
        Err(InvalidSocketName)
    } else {
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn socket_name_validation() {
        assert!(validate_socket_name("wayland-kerf").is_ok());
        for value in ["", ".", "..", "/tmp/kerf", "a/b", "bad\0name"] {
            assert!(validate_socket_name(value).is_err());
        }
    }
    #[test]
    fn defaults_and_roundtrip() -> Result<()> {
        let defaults = Config::default();
        assert_eq!(Config::parse("")?, defaults);
        assert_eq!(Config::parse(&toml::to_string(&defaults)?)?, defaults);
        Ok(())
    }
    #[test]
    fn partial_config_uses_defaults() -> Result<()> {
        let config = Config::parse(
            "terminals = [[\"foot\", \"--title=hello world\"]]\n[placement]\nstep = 12",
        )?;
        assert_eq!(config.terminals[0][1], "--title=hello world");
        assert_eq!(config.placement.step, 12);
        assert_eq!(config.placement.origin, [32, 32]);
        assert_eq!(config.background, Config::default().background);
        Ok(())
    }
    #[test]
    fn rejects_invalid_configuration() {
        for text in [
            "typo = 1",
            "terminals = []",
            "terminals = [[]]",
            "terminals = [[\"\"]]",
            "terminals = [[\"x\\u0000y\"]]",
            "background = [nan, 0, 0, 1]",
            "background = [0, 0, 0, 0.5]",
            "background = [2, 0, 0, 1]",
            "[placement]\nwrap_after = 0",
            "[placement]\nstep = -1",
            "[placement]\norigin = [999999, 0]",
            "[placement]\ntypo = true",
            "[broken",
        ] {
            assert!(Config::parse(text).is_err(), "accepted: {text}");
        }
    }
    #[test]
    fn xdg_discovery() {
        assert_eq!(
            default_path(Some(Path::new("/xdg")), Some(Path::new("/home/test"))),
            Some(PathBuf::from("/xdg/kerf/config.toml"))
        );
        assert_eq!(
            default_path(Some(Path::new("relative")), Some(Path::new("/home/test"))),
            Some(PathBuf::from("/home/test/.config/kerf/config.toml"))
        );
        assert_eq!(default_path(None, None), None);
    }
}
