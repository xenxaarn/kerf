//! Exact-modifier bindings using XKB keysym names (ASCII letters case-insensitive).
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Terminal,
    Close,
    Exit,
    Reload,
    FocusNext,
    Maximize,
    Fullscreen,
    Workspace(u8),
    SendToWorkspace(u8),
    SwitchVt(u8),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub key: String,
    pub action: Action,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Chord {
    pub modifiers: u8,
    pub symbol: u32,
}
pub fn normalized(symbol: u32) -> u32 {
    if (65..=90).contains(&symbol) {
        symbol + 32
    } else {
        symbol
    }
}
impl Chord {
    pub fn parse(text: &str) -> Result<Self> {
        let parts: Vec<_> = text.split('+').collect();
        ensure!(!parts.is_empty(), "empty keybinding");
        let mut modifiers = 0;
        for part in &parts[..parts.len() - 1] {
            let bit = match *part {
                "Super" => 1,
                "Shift" => 2,
                "Ctrl" => 4,
                "Alt" => 8,
                _ => anyhow::bail!("unknown modifier {part}"),
            };
            ensure!(modifiers & bit == 0, "duplicate modifier in {text}");
            modifiers |= bit;
        }
        let name = parts[parts.len() - 1];
        ensure!(
            !name.is_empty() && !name.contains('\0'),
            "empty/invalid keysym"
        );
        let symbol = normalized(
            xkbcommon::xkb::keysym_from_name(name, xkbcommon::xkb::KEYSYM_CASE_INSENSITIVE).raw(),
        );
        ensure!(symbol != 0, "unknown keysym {name}");
        ensure!(modifiers != 0, "bindings must include a modifier");
        Ok(Self { modifiers, symbol })
    }
}
pub fn defaults() -> Vec<Binding> {
    let mut bindings: Vec<_> = [
        ("Super+Return", Action::Terminal),
        ("Super+q", Action::Close),
        ("Super+Shift+e", Action::Exit),
        ("Super+Shift+r", Action::Reload),
        ("Super+Tab", Action::FocusNext),
        ("Super+m", Action::Maximize),
        ("Super+f", Action::Fullscreen),
    ]
    .into_iter()
    .map(|(key, action)| Binding {
        key: key.into(),
        action,
    })
    .collect();
    for n in 1..=9 {
        bindings.push(Binding {
            key: format!("Super+{n}"),
            action: Action::Workspace(n),
        });
        bindings.push(Binding {
            key: format!("Super+Shift+{n}"),
            action: Action::SendToWorkspace(n),
        });
    }
    for n in 1..=12 {
        bindings.push(Binding {
            key: format!("Ctrl+Alt+F{n}"),
            action: Action::SwitchVt(n),
        });
    }
    bindings
}
pub fn validate(bindings: &[Binding]) -> Result<()> {
    ensure!(
        !bindings.is_empty() && bindings.len() <= 128,
        "bindings must contain 1..=128 entries"
    );
    let mut seen = std::collections::HashSet::new();
    for binding in bindings {
        ensure!(
            seen.insert(Chord::parse(&binding.key)?),
            "duplicate binding {}",
            binding.key
        );
        if let Action::SwitchVt(n) = binding.action {
            ensure!((1..=12).contains(&n), "VT must be 1..=12");
        }
        if let Action::Workspace(n) | Action::SendToWorkspace(n) = binding.action {
            ensure!((1..=9).contains(&n), "workspace must be 1..=9");
        }
    }
    ensure!(
        bindings.iter().any(|b| b.action == Action::Exit),
        "bindings must include an exit action"
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chords() -> Result<()> {
        assert_eq!(
            Chord::parse("Super+Shift+Q")?,
            Chord::parse("Shift+Super+q")?
        );
        for bad in ["q", "Super+Super+q", "Super+", "Meta+q", "Super+not_a_key"] {
            assert!(Chord::parse(bad).is_err());
        }
        validate(&defaults())?;
        Ok(())
    }
    #[test]
    fn defaults_compile_and_require_exit() -> Result<()> {
        let config = crate::config::Config::default();
        let map = config.compiled_bindings()?;
        assert_eq!(
            map.get(&Chord::parse("Super+Return")?),
            Some(&Action::Terminal)
        );
        assert_eq!(
            map.get(&Chord::parse("Super+Shift+2")?),
            Some(&Action::SendToWorkspace(2))
        );
        assert_eq!(map.get(&Chord::parse("Ctrl+Super+q")?), None);
        let mut missing = defaults();
        missing.retain(|b| b.action != Action::Exit);
        assert!(validate(&missing).is_err());
        Ok(())
    }
    #[test]
    fn duplicates_and_workspace_bounds() {
        let mut duplicate = defaults();
        duplicate.push(Binding {
            key: "Super+Q".into(),
            action: Action::Close,
        });
        assert!(validate(&duplicate).is_err());
        for n in [0, 10, 255] {
            let mut bindings = defaults();
            bindings[0].action = Action::Workspace(n);
            assert!(validate(&bindings).is_err());
        }
    }
}
