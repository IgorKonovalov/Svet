//! OS user-cache persistence for `svet_render::ShaderCache` (ADR-0150).
//!
//! Resolves the per-adapter cache file in the user's OS cache directory (`$XDG_CACHE_HOME` or
//! `$HOME/.cache` on Linux, `%LOCALAPPDATA%` on Windows, `~/Library/Caches` on macOS), defaults
//! off on `wgpu::DeviceType::Cpu` so parallel software tests never contend on `$HOME/.cache`,
//! respects `SVET_PIPELINE_CACHE=<path>` or `SVET_PIPELINE_CACHE=off`, and writes cache files
//! atomically via `<file>.<pid>.tmp` + `rename`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use svet_render::{CacheStatus, ColdReason, ShaderCache, wgpu};

/// Environment variable overriding the pipeline cache path (`<path>` or `off`).
pub const ENV_VAR: &str = "SVET_PIPELINE_CACHE";

/// Target operating system for cache directory resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
    MacOs,
}

impl Os {
    /// The host OS compiled for this binary.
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

/// Resolution result for a session's pipeline cache file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathChoice {
    /// Explicitly disabled (`SVET_PIPELINE_CACHE=off`) or CPU adapter default-off.
    Disabled,
    /// Adapter does not support `PIPELINE_CACHE`, has no cache key, or OS cache dir is absent.
    Unsupported,
    /// Cache file path to read on startup and write atomically after pipeline compilation.
    File(PathBuf),
}

fn is_disabled_override(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "off" | "0" | "false" | "none"
    )
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn os_cache_dir(
    os: Os,
    xdg_cache_home: Option<&str>,
    home: Option<&str>,
    local_app_data: Option<&str>,
) -> Option<PathBuf> {
    match os {
        Os::Linux => {
            if let Some(xdg) = non_empty(xdg_cache_home) {
                Some(PathBuf::from(xdg).join("svet").join("pipeline-cache"))
            } else {
                non_empty(home).map(|h| {
                    PathBuf::from(h)
                        .join(".cache")
                        .join("svet")
                        .join("pipeline-cache")
                })
            }
        }
        Os::Windows => non_empty(local_app_data)
            .map(|local| PathBuf::from(local).join("svet").join("pipeline-cache")),
        Os::MacOs => non_empty(home).map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("Caches")
                .join("svet")
                .join("pipeline-cache")
        }),
    }
}

/// Resolves the pipeline cache file path from explicit OS, adapter and environment inputs.
pub fn resolve_path_with(
    os: Os,
    device_type: wgpu::DeviceType,
    file_key: Option<&str>,
    env_override: Option<&str>,
    xdg_cache_home: Option<&str>,
    home: Option<&str>,
    local_app_data: Option<&str>,
) -> PathChoice {
    if let Some(raw) = non_empty(env_override) {
        if is_disabled_override(raw) {
            return PathChoice::Disabled;
        }
        return PathChoice::File(PathBuf::from(raw));
    }
    if device_type == wgpu::DeviceType::Cpu {
        return PathChoice::Disabled;
    }
    let Some(key) = non_empty(file_key) else {
        return PathChoice::Unsupported;
    };
    let Some(dir) = os_cache_dir(os, xdg_cache_home, home, local_app_data) else {
        return PathChoice::Unsupported;
    };
    PathChoice::File(dir.join(format!("{key}.bin")))
}

/// Resolves the cache path for `adapter` using the host OS and process environment.
pub fn resolve_path(adapter: &wgpu::Adapter) -> PathChoice {
    let info = adapter.get_info();
    let key = ShaderCache::file_key(adapter);
    let env_override = std::env::var(ENV_VAR).ok();
    let xdg = std::env::var("XDG_CACHE_HOME").ok();
    let home = std::env::var("HOME").ok();
    let local_app_data = std::env::var("LOCALAPPDATA").ok();
    resolve_path_with(
        Os::current(),
        info.device_type,
        key.as_deref(),
        env_override.as_deref(),
        xdg.as_deref(),
        home.as_deref(),
        local_app_data.as_deref(),
    )
}

/// Writes `bytes` to `path` atomically via `<file>.<pid>.tmp` + `rename`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let res = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

fn cold_reason_word(reason: ColdReason) -> &'static str {
    match reason {
        ColdReason::Unsupported => "unsupported",
        ColdReason::NoBytes => "no file",
        ColdReason::Envelope => "invalid envelope",
        ColdReason::Key => "key changed",
    }
}

/// Session-scoped pipeline cache held by `Flythrough` (and shared by `svet-editor`) for the
/// lifetime of its `wgpu::Device`.
pub struct SessionCache {
    cache: Option<ShaderCache>,
    path: Option<PathBuf>,
    status: &'static str,
    flushed_bytes: Mutex<usize>,
}

impl SessionCache {
    /// Opens the session's pipeline cache for `(adapter, device)` and logs one diagnostic line
    /// to stderr (`start-up: pipeline cache: ...`).
    pub fn open(adapter: &wgpu::Adapter, device: &wgpu::Device) -> Self {
        match resolve_path(adapter) {
            PathChoice::Disabled => {
                eprintln!("start-up: pipeline cache: disabled");
                Self {
                    cache: None,
                    path: None,
                    status: "disabled",
                    flushed_bytes: Mutex::new(0),
                }
            }
            PathChoice::Unsupported => {
                eprintln!("start-up: pipeline cache: unsupported");
                Self {
                    cache: None,
                    path: None,
                    status: "unsupported",
                    flushed_bytes: Mutex::new(0),
                }
            }
            PathChoice::File(path) => {
                let initial = std::fs::read(&path).ok();
                let initial_len = initial.as_ref().map_or(0, Vec::len);
                let cache = ShaderCache::open(adapter, device, initial.as_deref());
                let (status, detail) = match cache.status() {
                    CacheStatus::Warm => ("warm", format!("{initial_len} B read")),
                    CacheStatus::Cold(ColdReason::Unsupported) => {
                        ("unsupported", "backend lacks PIPELINE_CACHE".to_owned())
                    }
                    CacheStatus::Cold(reason) => ("cold", cold_reason_word(reason).to_owned()),
                };
                eprintln!(
                    "start-up: pipeline cache: {status} ({detail}, {})",
                    path.display()
                );
                let initial_flushed = if status == "warm" { initial_len } else { 0 };
                Self {
                    cache: (status != "unsupported").then_some(cache),
                    path: (status != "unsupported").then_some(path),
                    status,
                    flushed_bytes: Mutex::new(initial_flushed),
                }
            }
        }
    }

    /// Status word recorded in `run.json` (`"warm"`, `"cold"`, `"disabled"`, `"unsupported"`).
    pub fn status(&self) -> &'static str {
        self.status
    }

    /// Flushes fresh cache bytes atomically to disk when non-empty and larger than what was
    /// already written (or when the file does not exist yet).
    pub fn flush(&self) {
        let (Some(cache), Some(path)) = (&self.cache, &self.path) else {
            return;
        };
        let Some(bytes) = cache.bytes() else {
            return;
        };
        let mut flushed = self
            .flushed_bytes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if bytes.len() <= *flushed && path.exists() {
            return;
        }
        match write_atomic(path, &bytes) {
            Ok(()) => {
                *flushed = bytes.len();
                eprintln!(
                    "start-up: pipeline cache: saved {} B to {}",
                    bytes.len(),
                    path.display()
                );
            }
            Err(e) => {
                eprintln!(
                    "start-up: pipeline cache: write failed for {}: {e}",
                    path.display()
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_os_cache_dirs_across_linux_windows_and_macos() {
        let gpu = wgpu::DeviceType::DiscreteGpu;
        assert_eq!(
            resolve_path_with(
                Os::Linux,
                gpu,
                Some("vk_key-0123"),
                None,
                Some("/xdg/cache"),
                Some("/home/u"),
                None,
            ),
            PathChoice::File(PathBuf::from(
                "/xdg/cache/svet/pipeline-cache/vk_key-0123.bin"
            ))
        );
        assert_eq!(
            resolve_path_with(
                Os::Linux,
                gpu,
                Some("vk_key-0123"),
                None,
                None,
                Some("/home/u"),
                None,
            ),
            PathChoice::File(PathBuf::from(
                "/home/u/.cache/svet/pipeline-cache/vk_key-0123.bin"
            ))
        );
        assert_eq!(
            resolve_path_with(
                Os::Windows,
                gpu,
                Some("vk_key-0123"),
                None,
                None,
                None,
                Some("C:\\Users\\u\\AppData\\Local"),
            ),
            PathChoice::File(
                PathBuf::from("C:\\Users\\u\\AppData\\Local")
                    .join("svet")
                    .join("pipeline-cache")
                    .join("vk_key-0123.bin")
            )
        );
        assert_eq!(
            resolve_path_with(
                Os::MacOs,
                gpu,
                Some("vk_key-0123"),
                None,
                None,
                Some("/Users/u"),
                None,
            ),
            PathChoice::File(PathBuf::from(
                "/Users/u/Library/Caches/svet/pipeline-cache/vk_key-0123.bin"
            ))
        );
    }

    #[test]
    fn cpu_defaults_off_and_env_override_controls_enable_or_disable() {
        let cpu = wgpu::DeviceType::Cpu;
        let gpu = wgpu::DeviceType::DiscreteGpu;
        assert_eq!(
            resolve_path_with(
                Os::Linux,
                cpu,
                Some("vk_cpu-abcd"),
                None,
                Some("/xdg/cache"),
                Some("/home/u"),
                None,
            ),
            PathChoice::Disabled
        );
        assert_eq!(
            resolve_path_with(
                Os::Linux,
                cpu,
                Some("vk_cpu-abcd"),
                Some("/tmp/custom-pc.bin"),
                Some("/xdg/cache"),
                Some("/home/u"),
                None,
            ),
            PathChoice::File(PathBuf::from("/tmp/custom-pc.bin"))
        );
        assert_eq!(
            resolve_path_with(
                Os::Linux,
                gpu,
                Some("vk_gpu-abcd"),
                Some("off"),
                Some("/xdg/cache"),
                Some("/home/u"),
                None,
            ),
            PathChoice::Disabled
        );
        assert_eq!(
            resolve_path_with(
                Os::Linux,
                gpu,
                None,
                None,
                Some("/xdg/cache"),
                Some("/home/u"),
                None,
            ),
            PathChoice::Unsupported
        );
    }

    #[test]
    fn write_atomic_writes_file_and_leaves_no_tmp_file() {
        let dir =
            std::env::temp_dir().join(format!("svet-pipeline-cache-atomic-{}", std::process::id()));
        let path = dir.join("nested").join("pc.bin");
        let _ = std::fs::remove_dir_all(&dir);
        write_atomic(&path, b"SVETPC01-test-payload").expect("atomic write succeeds");
        assert_eq!(
            std::fs::read(&path).expect("file reads"),
            b"SVETPC01-test-payload"
        );
        let mut tmp = path.as_os_str().to_os_string();
        tmp.push(format!(".{}.tmp", std::process::id()));
        assert!(
            !Path::new(&tmp).exists(),
            "temp file must be renamed away cleanly"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
