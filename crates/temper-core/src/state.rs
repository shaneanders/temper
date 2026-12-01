//! How the window was left, kept between launches in
//! `$XDG_STATE_HOME/temper/state.toml`.
//!
//! Unlike the config, the person never edits this file, so it is read and
//! written on a best-effort basis: a missing or unreadable file gives the
//! defaults, and a failed save is ignored.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::Env;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct State {
    /// The card list's width, as the person last dragged it.
    pub card_list: Option<SidebarWidth>,
}

/// A split view's sidebar width: the widest it may be, in the split view's
/// own unit, and the share of the split view it takes below that.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SidebarWidth {
    pub max: f64,
    pub fraction: f64,
}

impl SidebarWidth {
    /// Wider than any screen, but small enough that the split view's layout,
    /// which works in whole pixels, can't overflow.
    const WIDEST: f64 = 10_000.0;
    /// The split view divides by `1 - fraction` to size itself, so the share
    /// must stay clear of 1. A drag leaves room for the card, so it only
    /// passes this on a window over 36,000 pixels wide.
    const LARGEST_SHARE: f64 = 0.99;

    fn is_valid(&self) -> bool {
        self.max > 0.0
            && self.max <= Self::WIDEST
            && (0.0..=Self::LARGEST_SHARE).contains(&self.fraction)
    }
}

pub fn load(env: &Env) -> State {
    read(&env.state_file()).unwrap_or_default()
}

fn read(path: &Path) -> Option<State> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut state: State = toml::from_str(&text).ok()?;
    state.card_list = state.card_list.filter(SidebarWidth::is_valid);
    Some(state)
}

/// Saves the state, replacing the file in one step so a crash mid-write
/// can't leave half of it behind.
pub fn save(env: &Env, state: &State) -> std::io::Result<()> {
    let path = env.state_file();
    let dir = path.parent().expect("the state file is inside a folder");
    std::fs::create_dir_all(dir)?;
    let text = toml::to_string(state).map_err(std::io::Error::other)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut tmp, text.as_bytes())?;
    tmp.persist(&path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(dir: &Path) -> Env {
        Env {
            home: dir.join("home"),
            xdg_config_home: None,
            xdg_data_home: None,
            xdg_state_home: Some(dir.join("state")),
            host_xdg_data_home: None,
        }
    }

    #[test]
    fn missing_file_gives_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(load(&env(tmp.path())), State::default());
    }

    #[test]
    fn saved_state_loads_again() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        let state = State {
            card_list: Some(SidebarWidth {
                max: 512.5,
                fraction: 0.45,
            }),
        };
        save(&env, &state).unwrap();
        assert!(tmp.path().join("state/temper/state.toml").exists());
        assert_eq!(load(&env), state);
    }

    #[test]
    fn garbage_and_nonsense_widths_give_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        let path = env.state_file();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();

        std::fs::write(&path, "not toml [").unwrap();
        assert_eq!(load(&env), State::default());

        std::fs::write(&path, "[card_list]\nmax = -3.0\nfraction = 0.4\n").unwrap();
        assert_eq!(load(&env), State::default());

        std::fs::write(&path, "[card_list]\nmax = 1e100\nfraction = 0.4\n").unwrap();
        assert_eq!(load(&env), State::default());

        std::fs::write(&path, "[card_list]\nmax = 400.0\nfraction = 1.0\n").unwrap();
        assert_eq!(load(&env), State::default());

        std::fs::write(&path, "[card_list]\nmax = 400.0\nfraction = 7.0\n").unwrap();
        assert_eq!(load(&env), State::default());
    }
}
