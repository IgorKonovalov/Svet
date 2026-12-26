//! Profiler capture pose metadata, atomic `live/profiles/latest/` spike-bundle writing, and
//! `live/profiles/` disk-retention scanning/pruning (Plan 0193 Phase 1).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default directory under the workspace holding manual `profile-<secs>/` dumps and the
/// overwritten `latest/` spike bundle.
pub const DEFAULT_PROFILES_ROOT: &str = "live/profiles";

/// Fixed overwritten spike-bundle subdirectory under the profiles root.
pub const LATEST_PROFILE_DIR: &str = "latest";

/// Prefix for timestamped manual profiler export directories (`profile-<secs>/`).
pub const PROFILE_DIR_PREFIX: &str = "profile-";

/// Optional marker filename inside a `profile-*` directory that protects it from `[Purge old]`.
pub const PINNED_MARKER_FILE: &str = ".pinned";

/// Bytes per mebibyte (used consistently for threshold checks and `Profiles: X MB` display).
pub const BYTES_PER_MB: u64 = 1024 * 1024;

/// Disk usage threshold above which the editor toolbar displays the `[Purge old]` chip (500 MB).
pub const RETENTION_MAX_BYTES: u64 = 500 * BYTES_PER_MB;

/// Maximum age in days before an export triggers the `[Purge old]` toolbar chip.
pub const RETENTION_MAX_AGE_DAYS: u64 = 7;

/// Maximum age in seconds (`7` days) before an export triggers the `[Purge old]` toolbar chip.
pub const RETENTION_MAX_AGE_SECS: u64 = RETENTION_MAX_AGE_DAYS * 24 * 60 * 60;

/// Number of newest unpinned `profile-*` directories retained by `[Purge old]`.
pub const RETENTION_KEEP_NEWEST: usize = 3;

/// Per-frame camera, time-of-day and simulation pose recorded alongside profiler frames for
/// `pose.json` export and `Jump viewport to frame` viewport replay (Plan 0193).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FramePose {
    /// Camera world position in voxels.
    pub position: [f32; 3],
    /// Camera yaw in radians (counter-clockwise from `+x`, `pi/2` north).
    pub yaw: f32,
    /// Camera pitch in radians (up positive).
    pub pitch: f32,
    /// Vertical field of view in radians.
    pub vfov: f32,
    /// Time of day in seconds after midnight (`0.0..86400.0`).
    pub time_of_day_s: f32,
    /// Authoritative simulation / entity server tick at this frame.
    pub entity_tick: u64,
    /// Next world `OpLog` sequence number at this frame.
    pub op_seq: u32,
}

impl FramePose {
    /// Formats [`Self::time_of_day_s`] as `HH:MM` (matching `--time HH:MM`).
    pub fn time_hh_mm(&self) -> String {
        let secs = self.time_of_day_s.rem_euclid(86_400.0);
        let total_min = (secs / 60.0).floor() as u32 % 1440;
        format!("{:02}:{:02}", total_min / 60, total_min % 60)
    }

    /// Formats camera position and orientation as `X,Y,Z,YAW_DEG,PITCH_DEG` (matching `--eye`).
    pub fn eye_flag_value(&self) -> String {
        let yaw_deg = self.yaw.to_degrees();
        let pitch_deg = self.pitch.to_degrees().clamp(-89.0, 89.0);
        format!(
            "{:.3},{:.3},{:.3},{:.2},{:.2}",
            self.position[0], self.position[1], self.position[2], yaw_deg, pitch_deg
        )
    }

    /// Builds exact CLI reproduction flags for `flythrough` / `svet-editor`, replacing any
    /// prior `--eye` / `--time` flags in `base_flags` with this frame's pose and time of day.
    pub fn repro_args(&self, base_flags: &[String], include_time: bool) -> Vec<String> {
        let mut out = Vec::with_capacity(base_flags.len() + 4);
        let mut i = 0;
        while i < base_flags.len() {
            let f = base_flags[i].as_str();
            if matches!(
                f,
                "--eye" | "--time" | "--pose" | "--shot" | "--castle-shot"
            ) {
                i += 2;
                continue;
            }
            out.push(base_flags[i].clone());
            i += 1;
        }
        out.push("--eye".to_owned());
        out.push(self.eye_flag_value());
        if include_time {
            out.push("--time".to_owned());
            out.push(self.time_hh_mm());
        }
        out
    }

    /// Formats `pose.json` containing the recorded pose, frame metadata, and exact CLI
    /// reproduction flags.
    pub fn to_json(
        &self,
        frame_index: u64,
        wall_ms: f32,
        source: &str,
        cli_flags: &[String],
        thumbnail_captured: bool,
    ) -> String {
        let mut out = String::from("{\n");
        let _ = writeln!(out, "  \"frame_index\": {frame_index},");
        let _ = writeln!(out, "  \"wall_ms\": {:.3},", wall_ms.max(0.0));
        out.push_str("  \"source\": ");
        write_json_escaped(&mut out, source);
        out.push_str(",\n");
        let _ = writeln!(
            out,
            "  \"position\": [{:.4}, {:.4}, {:.4}],",
            self.position[0], self.position[1], self.position[2]
        );
        let _ = writeln!(out, "  \"yaw\": {:.6},", self.yaw);
        let _ = writeln!(out, "  \"pitch\": {:.6},", self.pitch);
        let _ = writeln!(out, "  \"yaw_deg\": {:.3},", self.yaw.to_degrees());
        let _ = writeln!(
            out,
            "  \"pitch_deg\": {:.3},",
            self.pitch.to_degrees().clamp(-89.0, 89.0)
        );
        let _ = writeln!(out, "  \"vfov\": {:.6},", self.vfov);
        let _ = writeln!(out, "  \"time_of_day_s\": {:.3},", self.time_of_day_s);
        let hh_mm = self.time_hh_mm();
        out.push_str("  \"time_hh_mm\": ");
        write_json_escaped(&mut out, &hh_mm);
        out.push_str(",\n");
        let _ = writeln!(out, "  \"entity_tick\": {},", self.entity_tick);
        let _ = writeln!(out, "  \"op_seq\": {},", self.op_seq);
        let _ = writeln!(out, "  \"thumbnail_captured\": {thumbnail_captured},");
        out.push_str("  \"cli_flags\": [");
        for (i, flag) in cli_flags.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            write_json_escaped(&mut out, flag);
        }
        out.push_str("],\n");
        let cmd = format!(
            "cargo run --release -p flythrough -- {}",
            cli_flags.join(" ")
        );
        out.push_str("  \"repro_command\": ");
        write_json_escaped(&mut out, &cmd);
        out.push_str("\n}\n");
        out
    }
}

/// Summary of disk usage and retention state under a profiles root (`live/profiles/`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfilesUsage {
    /// Total bytes across `latest/` and all `profile-*` subdirectories.
    pub total_bytes: u64,
    /// Age in seconds of the oldest unpinned `profile-*` directory (`0` when none exist).
    pub oldest_export_age_secs: u64,
    /// Number of `profile-*` directories currently present.
    pub export_count: usize,
    /// Number of older unpinned `profile-*` directories that `[Purge old]` would remove.
    pub prunable_count: usize,
    /// Total bytes that `[Purge old]` would reclaim.
    pub prunable_bytes: u64,
}

impl ProfilesUsage {
    /// Whether the profiles root exceeds the `500 MB` size cap or `7`-day age threshold.
    pub const fn exceeds_retention(&self) -> bool {
        self.total_bytes > RETENTION_MAX_BYTES
            || self.oldest_export_age_secs > RETENTION_MAX_AGE_SECS
    }

    /// Total disk usage in mebibytes (`total_bytes / 1048576`).
    pub fn total_mb(&self) -> f64 {
        self.total_bytes as f64 / BYTES_PER_MB as f64
    }
}

/// Result of one [`purge_old_profiles`] pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PurgeReport {
    /// Number of older unpinned `profile-*` directories deleted.
    pub removed_dirs: usize,
    /// Total bytes reclaimed across deleted directories.
    pub freed_bytes: u64,
}

struct ExportEntry {
    path: PathBuf,
    name: String,
    bytes: u64,
    modified_secs: u64,
    name_secs: u64,
    pinned: bool,
}

/// Current wall-clock seconds since the Unix epoch (for retention age checks and dump names;
/// never read by simulation code).
pub fn unix_now_secs() -> u64 {
    #[allow(
        clippy::disallowed_methods,
        reason = "wall-clock timestamp for profile directory naming and 7-day retention checks"
    )]
    let now = SystemTime::now();
    now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Recursively computes total file size in bytes under `path` (best-effort, skipping unreadable
/// entries).
pub fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        total = total.saturating_add(dir_size_bytes(&entry.path()));
    }
    total
}

fn parse_profile_epoch(name: &str) -> u64 {
    name.strip_prefix(PROFILE_DIR_PREFIX)
        .and_then(|rest| rest.split(['-', '_']).next())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

fn collect_profile_entries(root: &Path) -> (u64, Vec<ExportEntry>) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return (0, Vec::new());
    };
    let mut other_bytes = 0u64;
    let mut exports = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_dir() {
            other_bytes = other_bytes.saturating_add(meta.len());
            continue;
        }
        let bytes = dir_size_bytes(&path);
        if name == LATEST_PROFILE_DIR {
            other_bytes = other_bytes.saturating_add(bytes);
            continue;
        }
        if !name.starts_with(PROFILE_DIR_PREFIX) {
            other_bytes = other_bytes.saturating_add(bytes);
            continue;
        }
        let dir_mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let trace_mtime = std::fs::metadata(path.join("trace.json"))
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        let modified_secs = match trace_mtime {
            Some(t) if dir_mtime > 0 => dir_mtime.min(t),
            Some(t) => t,
            None => dir_mtime,
        };
        let name_secs = parse_profile_epoch(&name);
        let pinned = path.join(PINNED_MARKER_FILE).exists();
        exports.push(ExportEntry {
            path,
            name,
            bytes,
            modified_secs,
            name_secs,
            pinned,
        });
    }
    // Sort newest first: prefer modification time, then parsed epoch suffix, then name.
    exports.sort_by(|a, b| {
        b.modified_secs
            .cmp(&a.modified_secs)
            .then_with(|| b.name_secs.cmp(&a.name_secs))
            .then_with(|| b.name.cmp(&a.name))
    });
    (other_bytes, exports)
}

/// Scans `root` (`live/profiles/`) at `now_secs` and returns total bytes, oldest unpinned export
/// age, and how many older unpinned `profile-*` directories [`purge_old_profiles`] would prune
/// while keeping `latest/`, pinned directories, and the newest [`RETENTION_KEEP_NEWEST`] exports.
pub fn scan_profiles_dir(root: &Path, now_secs: u64) -> ProfilesUsage {
    let (other_bytes, exports) = collect_profile_entries(root);
    let mut total_bytes = other_bytes;
    let mut oldest_age = 0u64;
    let mut unpinned_seen = 0usize;
    let mut prunable_count = 0usize;
    let mut prunable_bytes = 0u64;
    for e in &exports {
        total_bytes = total_bytes.saturating_add(e.bytes);
        if !e.pinned {
            if e.modified_secs > 0 {
                let age = now_secs.saturating_sub(e.modified_secs);
                oldest_age = oldest_age.max(age);
            }
            if unpinned_seen >= RETENTION_KEEP_NEWEST {
                prunable_count += 1;
                prunable_bytes = prunable_bytes.saturating_add(e.bytes);
            }
            unpinned_seen += 1;
        }
    }
    ProfilesUsage {
        total_bytes,
        oldest_export_age_secs: oldest_age,
        export_count: exports.len(),
        prunable_count,
        prunable_bytes,
    }
}

/// Prunes older unpinned `profile-*` directories under `root`, keeping `latest/`, any directory
/// containing [`.pinned`](PINNED_MARKER_FILE), and the newest `keep_newest` unpinned exports.
///
/// # Errors
/// Returns any filesystem error removing an eligible directory.
pub fn purge_old_profiles(root: &Path, keep_newest: usize) -> std::io::Result<PurgeReport> {
    let (_, exports) = collect_profile_entries(root);
    let mut report = PurgeReport::default();
    let mut unpinned_kept = 0usize;
    for e in exports {
        if e.pinned {
            continue;
        }
        if unpinned_kept < keep_newest {
            unpinned_kept += 1;
            continue;
        }
        std::fs::remove_dir_all(&e.path)?;
        report.removed_dirs += 1;
        report.freed_bytes = report.freed_bytes.saturating_add(e.bytes);
    }
    Ok(report)
}

static ATOMIC_SEQ: AtomicU64 = AtomicU64::new(0);

/// Atomically writes a complete bundle into `root/latest/` by staging all files in a hidden
/// sibling directory and swapping it into place with zero leftover sibling directories.
///
/// # Errors
/// Returns any filesystem error staging or swapping `root/latest/`.
pub fn write_latest_bundle_atomic(
    root: &Path,
    write_files: impl FnOnce(&Path) -> std::io::Result<()>,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    let seq = ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let tmp = root.join(format!(".latest-tmp-{pid}-{seq}"));
    let old = root.join(format!(".latest-old-{pid}-{seq}"));
    let latest = root.join(LATEST_PROFILE_DIR);

    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::remove_dir_all(&old);
    std::fs::create_dir_all(&tmp)?;
    if let Err(e) = write_files(&tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }

    let had_existing = std::fs::symlink_metadata(&latest).is_ok();
    if had_existing && let Err(e) = std::fs::rename(&latest, &old) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, &latest) {
        if had_existing {
            let _ = std::fs::rename(&old, &latest);
        }
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    if had_existing {
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(latest)
}

fn write_json_escaped(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let seq = ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "svet-profile-ret-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn frame_pose_formats_eye_time_repro_and_valid_json() {
        let pose = FramePose {
            position: [12.5, -4.25, 8.0],
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: -0.25,
            vfov: std::f32::consts::FRAC_PI_3,
            time_of_day_s: 15.0 * 3600.0 + 30.0 * 60.0,
            entity_tick: 420,
            op_seq: 17,
        };
        assert_eq!(pose.time_hh_mm(), "15:30");
        assert!(
            pose.eye_flag_value()
                .starts_with("12.500,-4.250,8.000,90.00,")
        );
        let base = vec![
            "--source".to_owned(),
            "ruins".to_owned(),
            "--shot".to_owned(),
            "lake".to_owned(),
            "--eye".to_owned(),
            "0,0,0,0,0".to_owned(),
        ];
        let repro = pose.repro_args(&base, true);
        assert_eq!(
            repro,
            vec![
                "--source",
                "ruins",
                "--eye",
                &pose.eye_flag_value(),
                "--time",
                "15:30",
            ]
        );
        let json = pose.to_json(99, 24.5, "ruins", &repro, true);
        assert!(json.contains("\"frame_index\": 99"));
        assert!(json.contains("\"entity_tick\": 420"));
        assert!(json.contains("\"op_seq\": 17"));
        assert!(json.contains("\"time_hh_mm\": \"15:30\""));
        assert!(json.contains("\"--eye\""));
        assert!(json.contains("\"thumbnail_captured\": true"));
    }

    #[test]
    fn write_latest_bundle_atomic_overwrites_without_sibling_dirs() {
        let root = temp_dir("atomic");
        for i in 0..3u32 {
            let latest = write_latest_bundle_atomic(&root, |dir| {
                std::fs::write(dir.join("trace.json"), format!("[{i}]"))?;
                std::fs::write(dir.join("tree.txt"), format!("tree {i}"))?;
                std::fs::write(dir.join("pose.json"), format!("{{\"n\":{i}}}"))?;
                std::fs::write(dir.join("frame.png"), [0x89, b'P', b'N', b'G'])?;
                Ok(())
            })
            .expect("atomic write");
            assert_eq!(latest, root.join("latest"));
        }
        let entries: Vec<String> = std::fs::read_dir(&root)
            .expect("read root")
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["latest"]);
        assert_eq!(
            std::fs::read_to_string(root.join("latest/trace.json")).unwrap(),
            "[2]"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_and_purge_keeps_latest_pinned_and_newest_three() {
        let root = temp_dir("purge");
        std::fs::create_dir_all(root.join("latest")).unwrap();
        std::fs::write(root.join("latest/trace.json"), vec![b'a'; 1024]).unwrap();

        let now = unix_now_secs();
        let old_secs = now.saturating_sub(RETENTION_MAX_AGE_SECS + 3600);
        for (idx, secs) in [100u64, 200, 300, 400, 500, 600].iter().enumerate() {
            let dir = root.join(format!("profile-{secs}"));
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("trace.json");
            std::fs::write(&file, vec![b'x'; 2048]).unwrap();
            if idx == 1 {
                // Pin profile-200 so purge must keep it.
                std::fs::write(dir.join(PINNED_MARKER_FILE), b"").unwrap();
            }
            if idx == 0 {
                // Backdate trace.json mtime over 7 days to trigger age retention portably.
                let old_time = UNIX_EPOCH + Duration::from_secs(old_secs);
                if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&file) {
                    let _ = f.set_modified(old_time);
                }
            }
        }

        let usage = scan_profiles_dir(&root, now);
        assert_eq!(usage.export_count, 6);
        assert_eq!(usage.prunable_count, 2); // profile-100 and profile-300 (200 is pinned; 400,500,600 newest 3)
        assert_eq!(usage.prunable_bytes, 4096);

        let report = purge_old_profiles(&root, RETENTION_KEEP_NEWEST).expect("purge");
        assert_eq!(report.removed_dirs, 2);
        assert!(root.join("latest").is_dir());
        assert!(root.join("profile-200").is_dir(), "pinned kept");
        assert!(root.join("profile-400").is_dir(), "newest 3 kept");
        assert!(root.join("profile-500").is_dir(), "newest 3 kept");
        assert!(root.join("profile-600").is_dir(), "newest 3 kept");
        assert!(
            !root.join("profile-100").exists(),
            "oldest unpinned removed"
        );
        assert!(!root.join("profile-300").exists(), "older unpinned removed");
        let _ = std::fs::remove_dir_all(&root);
    }
}
