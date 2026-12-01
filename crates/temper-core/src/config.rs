//! `$XDG_CONFIG_HOME/temper/config.toml`.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The parts of the environment that decide where things live.
#[derive(Debug, Clone)]
pub struct Env {
    pub home: PathBuf,
    pub xdg_config_home: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub xdg_state_home: Option<PathBuf>,
    /// The host's `XDG_DATA_HOME`, which Flatpak passes in as `HOST_XDG_DATA_HOME`
    /// while pointing `XDG_DATA_HOME` into the sandbox.
    pub host_xdg_data_home: Option<PathBuf>,
}

impl Env {
    pub fn from_process() -> Self {
        let var = |k: &str| {
            std::env::var_os(k)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        Env {
            home: var("HOME").unwrap_or_else(|| PathBuf::from("/")),
            xdg_config_home: var("XDG_CONFIG_HOME"),
            xdg_data_home: var("XDG_DATA_HOME"),
            xdg_state_home: var("XDG_STATE_HOME"),
            host_xdg_data_home: var("HOST_XDG_DATA_HOME"),
        }
    }

    pub fn config_home(&self) -> PathBuf {
        self.xdg_config_home
            .clone()
            .unwrap_or_else(|| self.home.join(".config"))
    }

    pub fn data_home(&self) -> PathBuf {
        self.xdg_data_home
            .clone()
            .unwrap_or_else(|| self.home.join(".local/share"))
    }

    pub fn state_home(&self) -> PathBuf {
        self.xdg_state_home
            .clone()
            .unwrap_or_else(|| self.home.join(".local/state"))
    }

    /// The data folder outside any Flatpak sandbox, where other apps keep their data.
    pub fn host_data_home(&self) -> PathBuf {
        self.host_xdg_data_home
            .clone()
            .unwrap_or_else(|| self.data_home())
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_home().join("temper/config.toml")
    }

    pub fn state_file(&self) -> PathBuf {
        self.state_home().join("temper/state.toml")
    }

    pub fn default_data_dir(&self) -> PathBuf {
        self.data_home().join("temper")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub data_dir: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("couldn't read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} isn't valid: {message}")]
    Invalid { path: PathBuf, message: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    data_dir: Option<String>,
}

pub const TEMPLATE: &str = r#"# Temper configuration.

# The folder that holds your Collection (collection.db).
# Default: $XDG_DATA_HOME/temper, usually ~/.local/share/temper.
#
# Don't point this at a folder synced by a tool like Syncthing or Dropbox, or at
# a network share: a live database that gets synced can be corrupted.
#
# data_dir = "~/.local/share/temper"
"#;

/// Reads the config file. If it doesn't exist, writes a commented template
/// (best effort) and returns the defaults.
pub fn load(env: &Env) -> Result<Config, ConfigError> {
    let path = env.config_file();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, TEMPLATE));
            }
            return Ok(Config {
                data_dir: env.default_data_dir(),
            });
        }
        Err(source) => return Err(ConfigError::Read { path, source }),
    };
    parse(env, &path, &text)
}

pub fn parse(env: &Env, path: &Path, text: &str) -> Result<Config, ConfigError> {
    let invalid = |message: String| ConfigError::Invalid {
        path: path.to_path_buf(),
        message,
    };
    let raw: RawConfig = toml::from_str(text).map_err(|e| invalid(e.message().to_string()))?;
    let data_dir = match raw.data_dir {
        None => env.default_data_dir(),
        Some(s) => expand(env, &s).ok_or_else(|| {
            invalid(format!(
                "data_dir must be an absolute path or start with ~/ (got “{s}”)"
            ))
        })?,
    };
    Ok(Config { data_dir })
}

fn expand(env: &Env, s: &str) -> Option<PathBuf> {
    let s = s.trim();
    let path = if s == "~" {
        env.home.clone()
    } else if let Some(rest) = s.strip_prefix("~/") {
        env.home.join(rest)
    } else {
        PathBuf::from(s)
    };
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(dir: &Path) -> Env {
        Env {
            home: dir.join("home"),
            xdg_config_home: Some(dir.join("cfg")),
            xdg_data_home: None,
            xdg_state_home: None,
            host_xdg_data_home: None,
        }
    }

    #[test]
    fn missing_file_gives_defaults_and_writes_template() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        let config = load(&env).unwrap();
        assert_eq!(config.data_dir, tmp.path().join("home/.local/share/temper"));
        assert_eq!(
            std::fs::read_to_string(tmp.path().join("cfg/temper/config.toml")).unwrap(),
            TEMPLATE
        );
        // The template itself parses to the defaults.
        assert_eq!(load(&env).unwrap(), config);
    }

    #[test]
    fn tilde_is_expanded() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        let c = parse(&env, Path::new("c"), "data_dir = \"~/cards\"").unwrap();
        assert_eq!(c.data_dir, tmp.path().join("home/cards"));
    }

    #[test]
    fn typos_and_relative_paths_are_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        assert!(parse(&env, Path::new("c"), "dta_dir = \"/x\"").is_err());
        assert!(parse(&env, Path::new("c"), "data_dir = \"cards\"").is_err());
        assert!(parse(&env, Path::new("c"), "data_dir = ").is_err());
    }
}
