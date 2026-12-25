//! `Profiler` tab disk-retention toolbar chip (`Profiles: X MB — [Purge old]`) and viewport
//! replay preview card helpers (Plan 0193 Phases 1 & 3).

use std::path::PathBuf;
use svet_runtime::profiler::{
    DEFAULT_PROFILES_ROOT, ProfilesUsage, RETENTION_KEEP_NEWEST, RETENTION_MAX_AGE_DAYS,
    RETENTION_MAX_BYTES, purge_old_profiles, scan_profiles_dir, unix_now_secs,
};

/// Minimum seconds between lazy filesystem scans of `live/profiles/` while the `Profiler` tab is
/// open (`0` disk IO per frame).
const SCAN_INTERVAL_S: f64 = 30.0;

/// Toolbar retention chip state for `live/profiles/` (Plan 0193 Phase 1).
#[derive(Debug)]
pub struct RetentionChipState {
    /// Directory scanned and pruned (defaults to `live/profiles`, overridable in tests).
    pub root: PathBuf,
    /// Last scanned usage summary.
    pub usage: ProfilesUsage,
    /// `egui` timestamp of the last scan (`None` forces a scan on next draw).
    last_scan_ui_time: Option<f64>,
    /// Optional fixed epoch seconds used by deterministic tests (`None` reads wall clock).
    pub now_secs_override: Option<u64>,
    /// Most recent chip rect painted in the toolbar, when visible.
    pub last_chip_rect: Option<egui::Rect>,
    /// Most recent `[Purge old]` button rect painted in the toolbar, when visible.
    pub last_purge_button_rect: Option<egui::Rect>,
    /// Brief status text from the most recent `[Purge old]` click.
    pub last_purge_status: Option<String>,
}

impl Default for RetentionChipState {
    fn default() -> Self {
        Self {
            root: PathBuf::from(DEFAULT_PROFILES_ROOT),
            usage: ProfilesUsage::default(),
            last_scan_ui_time: None,
            now_secs_override: None,
            last_chip_rect: None,
            last_purge_button_rect: None,
            last_purge_status: None,
        }
    }
}

impl RetentionChipState {
    /// Forces a rescan on the next toolbar draw (called after `ExportDump` or root change).
    pub fn invalidate(&mut self) {
        self.last_scan_ui_time = None;
    }

    /// Scans [`Self::root`] immediately at `now_secs`.
    pub fn refresh_at(&mut self, now_secs: u64) {
        self.usage = scan_profiles_dir(&self.root, now_secs);
    }

    /// Whether the non-intrusive `Profiles: X MB — [Purge old]` chip should appear in the toolbar.
    pub const fn should_show_chip(&self) -> bool {
        self.usage.exceeds_retention()
    }

    /// Executes one `[Purge old]` pass, keeping `latest/`, pinned exports, and the newest
    /// [`RETENTION_KEEP_NEWEST`] unpinned `profile-*` directories, then rescans immediately.
    pub fn purge_now(&mut self) {
        let now = self.now_secs_override.unwrap_or_else(unix_now_secs);
        match purge_old_profiles(&self.root, RETENTION_KEEP_NEWEST) {
            Ok(report) => {
                let freed_mb = report.freed_bytes as f64 / (1024.0 * 1024.0);
                self.last_purge_status = Some(format!(
                    "purged {} old ({:.1} MB freed)",
                    report.removed_dirs, freed_mb
                ));
            }
            Err(why) => {
                self.last_purge_status = Some(format!("purge failed: {why}"));
            }
        }
        self.refresh_at(now);
    }

    /// Draws the non-intrusive `Profiles: X MB — [Purge old]` toolbar chip whenever disk usage
    /// exceeds `500 MB` or the oldest unpinned export is older than `7` days.
    pub fn draw_toolbar_chip(&mut self, ui: &mut egui::Ui) {
        self.last_chip_rect = None;
        self.last_purge_button_rect = None;
        let ui_time = ui.input(|i| i.time);
        let due = self
            .last_scan_ui_time
            .is_none_or(|t| (ui_time - t).abs() >= SCAN_INTERVAL_S);
        if due {
            let now = self.now_secs_override.unwrap_or_else(unix_now_secs);
            self.refresh_at(now);
            self.last_scan_ui_time = Some(ui_time);
        }

        if !self.should_show_chip() {
            return;
        }

        ui.separator();
        let mb = self.usage.total_mb();
        let age_days = self.usage.oldest_export_age_secs / (24 * 60 * 60);
        let label = if mb >= 1.0 {
            format!("Profiles: {mb:.0} MB —")
        } else {
            format!("Profiles: {mb:.1} MB —")
        };
        let tip = format!(
            "{} ({} export(s), oldest {} d; threshold > {} MB or > {} d). Keeps latest/, pinned, and newest {}.",
            self.root.display(),
            self.usage.export_count,
            age_days,
            RETENTION_MAX_BYTES / (1024 * 1024),
            RETENTION_MAX_AGE_DAYS,
            RETENTION_KEEP_NEWEST
        );
        let chip_resp = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.colored_label(
                egui::Color32::from_rgb(240, 194, 92),
                egui::RichText::new(label).monospace().size(11.0),
            )
            .on_hover_text(&tip);
            let btn = egui::Button::new(
                egui::RichText::new("Purge old")
                    .color(egui::Color32::from_rgb(255, 226, 150))
                    .size(11.0),
            )
            .small();
            let btn_resp = ui.add(btn).on_hover_text(&tip);
            self.last_purge_button_rect = Some(btn_resp.rect);
            if btn_resp.clicked() {
                self.purge_now();
                self.last_scan_ui_time = Some(ui_time);
            }
        });
        self.last_chip_rect = Some(chip_resp.response.rect);
    }
}
