//! `Profiler` tab disk-retention toolbar chip (`Profiles: X MB — [Purge old]`) and viewport
//! replay preview card helpers (Plan 0193 Phases 1 & 3).

use super::graph::FrameAnomaly;
use std::path::PathBuf;
use svet_runtime::profiler::{
    DEFAULT_PROFILES_ROOT, FramePose, FrameThumbnail, ProfilerFrame, ProfilesUsage,
    RETENTION_KEEP_NEWEST, RETENTION_MAX_AGE_DAYS, RETENTION_MAX_BYTES, THUMB_RING_CAP,
    purge_old_profiles, scan_profiles_dir, unix_now_secs,
};

/// Note shown when the selected/hovered frame predates the 480-frame thumbnail ring.
pub const OUTSIDE_FILMSTRIP_NOTE: &str =
    "outside 480-frame filmstrip — click Jump viewport to frame";

/// Logical width of the replay preview card column inside the `Profiler` split pane.
pub const PREVIEW_CARD_WIDTH: f32 = 208.0;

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

    /// Whether the non-intrusive `Profiles: X MB — [Purge old]` chip should appear in the toolbar
    /// (requires exceeding retention AND having at least one prunable export so clicking never
    /// loops on a no-op).
    pub const fn should_show_chip(&self) -> bool {
        self.usage.exceeds_retention() && self.usage.prunable_count > 0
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

/// Reusable single-texture `320x180` thumbnail preview card & `Jump viewport to frame` state
/// (Plan 0193 Phase 3).
#[derive(Default)]
pub struct ReplayPreviewState {
    /// Single reusable `egui::TextureHandle`, updated strictly when `frame_index` changes.
    texture: Option<egui::TextureHandle>,
    /// Frame index currently uploaded into [`Self::texture`].
    uploaded_frame_index: Option<u64>,
    /// Total texture create/update uploads performed (for zero-reupload-while-stationary tests).
    pub texture_upload_count: u64,
    /// Frame index displayed on the last draw pass.
    pub preview_frame_index: Option<u64>,
    /// Most recent preview card rect painted, if visible.
    pub last_card_rect: Option<egui::Rect>,
    /// Most recent `Jump viewport to frame` button rect painted, if visible.
    pub last_jump_button_rect: Option<egui::Rect>,
    /// Whether [`OUTSIDE_FILMSTRIP_NOTE`] was shown on the last draw pass.
    pub last_outside_filmstrip_shown: bool,
    /// Brief status line from the most recent viewport jump.
    pub last_jump_status: Option<String>,
}

impl std::fmt::Debug for ReplayPreviewState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplayPreviewState")
            .field("has_texture", &self.texture.is_some())
            .field("uploaded_frame_index", &self.uploaded_frame_index)
            .field("texture_upload_count", &self.texture_upload_count)
            .field("preview_frame_index", &self.preview_frame_index)
            .field(
                "last_outside_filmstrip_shown",
                &self.last_outside_filmstrip_shown,
            )
            .finish()
    }
}

impl ReplayPreviewState {
    /// Clears cached frame index and releases the reusable texture handle (on `Clear` / new run).
    pub fn reset(&mut self) {
        self.texture = None;
        self.uploaded_frame_index = None;
        self.preview_frame_index = None;
        self.last_card_rect = None;
        self.last_jump_button_rect = None;
        self.last_outside_filmstrip_shown = false;
    }

    /// Frame index currently resident in the reusable `egui::TextureHandle`, if any.
    pub const fn uploaded_frame_index(&self) -> Option<u64> {
        self.uploaded_frame_index
    }

    /// Records the status returned by `InspectApp::jump_viewport_to_pose`.
    pub fn set_jump_status(&mut self, res: &Result<(), String>) {
        self.last_jump_status = match res {
            Ok(()) => Some("jumped viewport".to_owned()),
            Err(why) => Some(why.clone()),
        };
    }

    /// Uploads `thumb` into the single reusable `egui::TextureHandle` ONLY when
    /// `thumb.frame_index` differs from [`Self::uploaded_frame_index`] (`0` re-uploads while
    /// stationary).
    pub fn sync_thumbnail(
        &mut self,
        ctx: &egui::Context,
        thumb: Option<&FrameThumbnail>,
    ) -> Option<egui::TextureId> {
        let t = thumb?;
        if self.uploaded_frame_index != Some(t.frame_index) || self.texture.is_none() {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [t.width as usize, t.height as usize],
                &t.rgba,
            );
            if let Some(handle) = self.texture.as_mut() {
                handle.set(image, egui::TextureOptions::LINEAR);
            } else {
                self.texture = Some(ctx.load_texture(
                    "profiler_replay_thumb",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            self.uploaded_frame_index = Some(t.frame_index);
            self.texture_upload_count += 1;
        }
        self.texture.as_ref().map(egui::TextureHandle::id)
    }

    /// Draws the replay preview card (`320x180` thumbnail scaled to 16:9, `FramePose` metadata,
    /// spike tags, and `Jump viewport to frame` button). Returns `Some(pose)` when the user
    /// clicks `Jump viewport to frame`.
    #[allow(
        clippy::too_many_arguments,
        reason = "draws the replay preview card from explicit frame, anomaly, thumbnail, ring-window and frozen state"
    )]
    pub fn draw_card(
        &mut self,
        ui: &mut egui::Ui,
        frame: &ProfilerFrame,
        preview_pos: usize,
        total_frames: usize,
        anomaly: FrameAnomaly,
        thumb: Option<&FrameThumbnail>,
        has_any_thumbs: bool,
        frozen: bool,
    ) -> Option<FramePose> {
        self.preview_frame_index = Some(frame.index);
        self.last_jump_button_rect = None;
        self.last_outside_filmstrip_shown = false;

        let tex_id = self.sync_thumbnail(ui.ctx(), thumb);
        let outside_filmstrip = thumb.is_none()
            && (preview_pos + THUMB_RING_CAP < total_frames
                || (has_any_thumbs && frame.pose.is_some()));

        let mut jumped = None;
        let resp = egui::Frame::new()
            .fill(egui::Color32::from_rgb(20, 22, 28))
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(56, 62, 74)))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Frame #{}", frame.index))
                            .monospace()
                            .strong()
                            .size(10.5),
                    );
                    if anomaly.wall_spike {
                        ui.colored_label(
                            egui::Color32::from_rgb(245, 92, 84),
                            egui::RichText::new("SPIKE wall").monospace().size(9.5),
                        );
                    }
                    if anomaly.alloc_spike {
                        ui.colored_label(
                            egui::Color32::from_rgb(250, 198, 66),
                            egui::RichText::new("SPIKE alloc").monospace().size(9.5),
                        );
                    }
                });

                let reserve_below = if frame.pose.is_some() { 52.0 } else { 4.0 };
                let max_img_h = (ui.available_height() - reserve_below).clamp(24.0, 110.0);
                let max_img_w = (max_img_h * 16.0 / 9.0).min(ui.available_width());
                let img_w = max_img_w.clamp(48.0, 196.0);
                let img_h = (img_w * 9.0 / 16.0).round().min(max_img_h);
                if let Some(id) = tex_id {
                    ui.image(egui::load::SizedTexture::new(id, egui::vec2(img_w, img_h)));
                } else {
                    let box_h = max_img_h.min(48.0);
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width().min(196.0), box_h),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(
                        rect,
                        3.0,
                        egui::Color32::from_rgb(14, 16, 22),
                    );
                    let note = if outside_filmstrip {
                        self.last_outside_filmstrip_shown = true;
                        OUTSIDE_FILMSTRIP_NOTE
                    } else {
                        "no thumbnail captured"
                    };
                    let inner = rect.shrink(3.0);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                egui::RichText::new(note)
                                    .size(9.0)
                                    .color(egui::Color32::from_rgb(176, 184, 200)),
                            );
                        });
                    });
                }

                if let Some(pose) = frame.pose {
                    let pos_tod = format!(
                        "({:.1},{:.1},{:.1}) {}",
                        pose.position[0],
                        pose.position[1],
                        pose.position[2],
                        pose.time_hh_mm()
                    );
                    let ang_sim = format!(
                        "y{:.0} p{:.0} t{} #{}",
                        pose.yaw.to_degrees(),
                        pose.pitch.to_degrees().clamp(-89.0, 89.0),
                        pose.entity_tick,
                        pose.op_seq
                    );
                    let full_tip = format!(
                        "pos ({:.2}, {:.2}, {:.2})\nyaw {:.1} deg, pitch {:.1} deg, vfov {:.1} deg\ntime {}, entity_tick {}, op_seq {}",
                        pose.position[0],
                        pose.position[1],
                        pose.position[2],
                        pose.yaw.to_degrees(),
                        pose.pitch.to_degrees().clamp(-89.0, 89.0),
                        pose.vfov.to_degrees(),
                        pose.time_hh_mm(),
                        pose.entity_tick,
                        pose.op_seq
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&pos_tod)
                                .monospace()
                                .size(9.5)
                                .color(egui::Color32::from_rgb(196, 204, 218)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&full_tip);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&ang_sim)
                                .monospace()
                                .size(9.5)
                                .color(egui::Color32::from_rgb(158, 168, 186)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&full_tip);
                    let btn_label = if frozen {
                        "Jump viewport to frame (J)"
                    } else {
                        "Jump viewport to frame"
                    };
                    let btn_resp = ui
                        .add(egui::Button::new(egui::RichText::new(btn_label).size(10.0)).small())
                        .on_hover_text(
                            "Snap live 3D camera and time of day to this frame's recorded pose (keeps Profiler frozen)",
                        );
                    self.last_jump_button_rect = Some(btn_resp.rect);
                    if btn_resp.clicked() {
                        jumped = Some(pose);
                    }
                }
            });
        self.last_card_rect = Some(resp.response.rect);
        jumped
    }
}
