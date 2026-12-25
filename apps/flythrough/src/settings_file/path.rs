//! Per-OS `settings.toml` path resolution and `SVET_CONFIG=<path|none>` handling (ADR-0058,
//! Plan 0073 Phase 2). Pure functions over injected env closures so CPU tests verify Linux,
//! Windows and macOS paths without mutating process environment variables.

use super::{APP_FLYTHROUGH, FILE_NAME};
use std::path::{Path, PathBuf};

/// Environment variable overriding the per-OS config path (`<path>` or `none`).
pub const ENV_CONFIG: &str = "SVET_CONFIG";

/// Target OS for config directory conventions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
    MacOs,
}

impl Os {
    /// The host OS this binary was compiled for.
    pub const fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            Self::Linux
        }
    }
}

/// Resolved settings-file target for one run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ConfigTarget {
    /// Reading/writing disabled (`SVET_CONFIG=none`, or `--headless`/`--tester` without an
    /// explicit `SVET_CONFIG=<path>`).
    #[default]
    Disabled,
    /// Explicit path named by `SVET_CONFIG=<path>` (read even under `--headless`/`--tester`).
    Explicit(PathBuf),
    /// Per-OS default config path (interactive/windowed runs only).
    Default(PathBuf),
    /// Environment carried neither `XDG_CONFIG_HOME`/`HOME` (Linux/macOS) nor `APPDATA` (Windows).
    Unavailable,
}

impl ConfigTarget {
    /// Path to load from, if config loading is active for this run.
    pub fn load_path(&self) -> Option<&Path> {
        match self {
            Self::Explicit(p) | Self::Default(p) => Some(p.as_path()),
            Self::Disabled | Self::Unavailable => None,
        }
    }

    /// Path that `settings save` and `settings reset` operate on.
    pub fn save_path(&self) -> Option<&Path> {
        self.load_path()
    }

    /// Short human-readable label for `--settings` header and warnings.
    pub fn label(&self) -> String {
        match self {
            Self::Explicit(p) | Self::Default(p) => p.display().to_string(),
            Self::Disabled => "disabled".to_owned(),
            Self::Unavailable => "unavailable".to_owned(),
        }
    }
}

fn non_empty(env: &dyn Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    env(key).and_then(|v| {
        let trimmed = v.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

/// Joins `base`, `app` and `FILE_NAME` using OS-appropriate separators (using `\` when testing
/// Windows paths on non-Windows hosts).
fn join_for(os: Os, base: &str, parts: &[&str]) -> PathBuf {
    if os == Os::Windows && !cfg!(windows) {
        let mut s = base.trim_end_matches(['\\', '/']).to_owned();
        for p in parts {
            s.push('\\');
            s.push_str(p);
        }
        PathBuf::from(s)
    } else {
        let mut p = PathBuf::from(base);
        for part in parts {
            p.push(part);
        }
        p
    }
}

/// Resolves the per-OS default `settings.toml` path for `app` from injected `env`:
/// - Linux: `$XDG_CONFIG_HOME/<app>/settings.toml`, else `$HOME/.config/<app>/settings.toml`
/// - Windows: `%APPDATA%\<app>\settings.toml`
/// - macOS: `$HOME/Library/Application Support/<app>/settings.toml`
pub fn default_config_path_for(
    os: Os,
    app: &str,
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<PathBuf> {
    match os {
        Os::Linux => {
            if let Some(xdg) = non_empty(env, "XDG_CONFIG_HOME") {
                Some(join_for(os, &xdg, &[app, FILE_NAME]))
            } else {
                non_empty(env, "HOME").map(|h| join_for(os, &h, &[".config", app, FILE_NAME]))
            }
        }
        Os::Windows => non_empty(env, "APPDATA").map(|a| join_for(os, &a, &[app, FILE_NAME])),
        Os::MacOs => non_empty(env, "HOME")
            .map(|h| join_for(os, &h, &["Library", "Application Support", app, FILE_NAME])),
    }
}

/// Resolves the effective [`ConfigTarget`] for a run of `app` under `os` and injected `env`.
///
/// Precedence:
/// 1. `SVET_CONFIG=none` -> [`ConfigTarget::Disabled`]
/// 2. `SVET_CONFIG=<path>` -> [`ConfigTarget::Explicit`] (loaded even under `--headless`/`--tester`)
/// 3. `--headless` or `--tester` without `SVET_CONFIG` -> [`ConfigTarget::Disabled`]
/// 4. Otherwise -> [`ConfigTarget::Default`] from [`default_config_path_for`] (or `Unavailable`)
pub fn resolve_config_target(
    os: Os,
    app: &str,
    headless: bool,
    tester: bool,
    env: &dyn Fn(&str) -> Option<String>,
) -> ConfigTarget {
    if let Some(raw) = non_empty(env, ENV_CONFIG) {
        if raw.eq_ignore_ascii_case("none") {
            return ConfigTarget::Disabled;
        }
        return ConfigTarget::Explicit(PathBuf::from(raw));
    }
    if headless || tester {
        return ConfigTarget::Disabled;
    }
    match default_config_path_for(os, app, env) {
        Some(p) => ConfigTarget::Default(p),
        None => ConfigTarget::Unavailable,
    }
}

/// Convenience helper resolving [`APP_FLYTHROUGH`]'s target from host `std::env::var`.
pub fn host_config_target(headless: bool, tester: bool) -> ConfigTarget {
    resolve_config_target(Os::current(), APP_FLYTHROUGH, headless, tester, &|k| {
        std::env::var(k).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_map(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|&(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        move |k: &str| map.get(k).cloned()
    }

    #[test]
    fn headless_flag_ignores_default_disk_file_unless_svet_config_is_explicit() {
        let dir = std::env::temp_dir().join(format!("svet-p0073-hl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let xdg_file = dir.join(APP_FLYTHROUGH).join(FILE_NAME);
        std::fs::create_dir_all(xdg_file.parent().unwrap()).unwrap();
        std::fs::write(
            &xdg_file,
            "profile = \"rich\"\n[render]\nbloom_levels = 5\n",
        )
        .unwrap();

        let explicit_file = dir.join("explicit.toml");
        std::fs::write(&explicit_file, "[render]\nbloom_levels = 2\n").unwrap();

        let env_xdg = env_map(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())]);
        let hl = crate::cli::parse_args_with_env(["--headless".to_owned()], Os::Linux, &env_xdg)
            .expect("parses");
        assert_eq!(hl.config_target, ConfigTarget::Disabled);
        assert_eq!(hl.render_settings().bloom_levels, 3, "Floor default kept");

        let env_explicit = env_map(&[
            ("XDG_CONFIG_HOME", dir.to_str().unwrap()),
            (ENV_CONFIG, explicit_file.to_str().unwrap()),
        ]);
        let hl_explicit =
            crate::cli::parse_args_with_env(["--headless".to_owned()], Os::Linux, &env_explicit)
                .expect("parses");
        assert_eq!(
            hl_explicit.config_target,
            ConfigTarget::Explicit(explicit_file.clone())
        );
        assert_eq!(hl_explicit.render_settings().bloom_levels, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
