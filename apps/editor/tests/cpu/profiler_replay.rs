//! CPU tests for `Profiler` tab disk retention (`Profiles: X MB — [Purge old]`) and timeline
//! viewport replay (Plan 0193 Phases 1 & 3).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};
use svet_editor::ui::profiler::ProfilerUi;
use svet_runtime::profiler::{
    PINNED_MARKER_FILE, ProfilesUsage, RETENTION_MAX_AGE_SECS, RETENTION_MAX_BYTES, unix_now_secs,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_profiles_root(tag: &str) -> PathBuf {
    let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "svet-editor-profiles-{tag}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp profiles root");
    dir
}

fn run_profiler_frame(
    ctx: &egui::Context,
    ui_state: &mut ProfilerUi,
    time_s: f64,
    events: Vec<egui::Event>,
) {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 320.0),
        )),
        time: Some(time_s),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            ui_state.draw(ui);
        });
    });
    out.textures_delta.clear();
}

/// Plan 0193 Phase 1 done-when: the `[Purge old]` toolbar chip stays hidden under threshold,
/// appears above the `500 MB` or `7`-day retention threshold, and clicking `[Purge old]` prunes
/// older unpinned `profile-*` directories while keeping `latest/`, pinned exports, and the
/// newest 3 unpinned exports.
#[test]
fn retention_chip_appears_above_threshold_and_prunes_older_unpinned_exports() {
    let root = temp_profiles_root("chip");
    let now = unix_now_secs();
    let fresh_time = UNIX_EPOCH + Duration::from_secs(now.saturating_sub(60));
    let old_time =
        UNIX_EPOCH + Duration::from_secs(now.saturating_sub(RETENTION_MAX_AGE_SECS + 7200));

    // Start under threshold: latest/ + 2 recent small exports -> chip must stay hidden.
    std::fs::create_dir_all(root.join("latest")).unwrap();
    std::fs::write(root.join("latest/trace.json"), b"[]").unwrap();
    for secs in [1_000u64, 2_000] {
        let d = root.join(format!("profile-{secs}"));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("trace.json");
        std::fs::write(&f, vec![b'a'; 1024]).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(fresh_time)
            .unwrap();
    }

    let ctx = egui::Context::default();
    let mut profiler = ProfilerUi::default();
    profiler.retention.root = root.clone();
    profiler.retention.now_secs_override = Some(now);
    run_profiler_frame(&ctx, &mut profiler, 1.0, Vec::new());
    assert!(
        !profiler.retention.should_show_chip(),
        "chip must stay hidden below 500 MB and 7 days"
    );
    assert!(profiler.retention.last_chip_rect.is_none());
    assert!(profiler.retention.last_purge_button_rect.is_none());

    // Add 3 more exports: two older unpinned (> 7 days) and one pinned older export.
    // Unpinned exports are now: 100 (old), 200 (old), 1000 (fresh), 2000 (fresh), 3000 (fresh)
    // Plus 150 (old, pinned). Newest 3 unpinned = 1000, 2000, 3000.
    for (secs, is_old, pinned) in [
        (100u64, true, false),
        (150, true, true),
        (200, true, false),
        (3_000, false, false),
    ] {
        let d = root.join(format!("profile-{secs}"));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("trace.json");
        std::fs::write(&f, vec![b'b'; 4096]).unwrap();
        if pinned {
            std::fs::write(d.join(PINNED_MARKER_FILE), b"").unwrap();
        }
        std::fs::OpenOptions::new()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(if is_old { old_time } else { fresh_time })
            .unwrap();
    }

    profiler.retention.invalidate();
    run_profiler_frame(&ctx, &mut profiler, 2.0, Vec::new());
    assert!(
        profiler.retention.should_show_chip(),
        "chip must appear once oldest unpinned export exceeds 7 days"
    );
    let btn_rect = profiler
        .retention
        .last_purge_button_rect
        .expect("[Purge old] button rect must be rendered");

    // Click the rendered `[Purge old]` button through egui pointer events.
    let center = btn_rect.center();
    run_profiler_frame(
        &ctx,
        &mut profiler,
        2.1,
        vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_profiler_frame(
        &ctx,
        &mut profiler,
        2.2,
        vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );

    assert!(root.join("latest").is_dir(), "latest/ must never be purged");
    assert!(
        root.join("profile-150").is_dir(),
        "pinned export must be kept"
    );
    assert!(
        root.join("profile-1000").is_dir()
            && root.join("profile-2000").is_dir()
            && root.join("profile-3000").is_dir(),
        "newest 3 unpinned exports must be kept"
    );
    assert!(
        !root.join("profile-100").exists() && !root.join("profile-200").exists(),
        "older unpinned exports must be pruned"
    );
    assert!(
        !profiler.retention.should_show_chip(),
        "chip must disappear immediately after pruning brings usage below threshold"
    );

    // Also verify the 500 MB size threshold trips `exceeds_retention`.
    let big = ProfilesUsage {
        total_bytes: RETENTION_MAX_BYTES + 1,
        oldest_export_age_secs: 10,
        export_count: 5,
        prunable_count: 2,
        prunable_bytes: 100 * 1024 * 1024,
    };
    assert!(big.exceeds_retention());
    let under = ProfilesUsage {
        total_bytes: RETENTION_MAX_BYTES,
        oldest_export_age_secs: RETENTION_MAX_AGE_SECS,
        export_count: 3,
        prunable_count: 0,
        prunable_bytes: 0,
    };
    assert!(!under.exceeds_retention());

    let _ = std::fs::remove_dir_all(&root);
}

struct ReplayMockApp {
    snapshot: svet_runtime::profiler::ProfilerSnapshot,
    jumped_poses: Vec<svet_runtime::profiler::FramePose>,
}

impl svet_app::App for ReplayMockApp {
    fn init(&mut self, _: &svet_app::Gpu) {}

    fn frame(
        &mut self,
        _: &svet_app::Gpu,
        _: &svet_app::Input,
        _: f32,
        _: &svet_render::wgpu::TextureView,
    ) -> svet_app::Flow {
        svet_app::Flow::Continue
    }
}

impl svet_editor::app::InspectApp for ReplayMockApp {
    fn inspect_line(
        &mut self,
        _: &mut svet_runtime::inspect::Session,
        _: &str,
        out: &mut Vec<String>,
    ) {
        out.push("end".to_owned());
    }

    fn glance(&self, _: f32) -> Option<svet_runtime::inspect::Glance> {
        None
    }

    fn held(&self) -> Option<(bool, u64)> {
        Some((false, 0))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }

    fn profiler_snapshot(
        &self,
        _: Option<f32>,
    ) -> Option<svet_runtime::profiler::ProfilerSnapshot> {
        Some(self.snapshot.clone())
    }

    fn profiler_control(
        &mut self,
        cmd: svet_runtime::profiler::ProfilerControl,
    ) -> Result<Option<PathBuf>, String> {
        match cmd {
            svet_runtime::profiler::ProfilerControl::Freeze => self.snapshot.frozen = true,
            svet_runtime::profiler::ProfilerControl::Resume => self.snapshot.frozen = false,
            _ => {}
        }
        Ok(None)
    }

    fn jump_viewport_to_pose(
        &mut self,
        pose: svet_runtime::profiler::FramePose,
    ) -> Result<(), String> {
        self.jumped_poses.push(pose);
        Ok(())
    }
}

fn step_editor(
    editor: &mut svet_editor::app::Editor<ReplayMockApp>,
    surface: [u32; 2],
    time: &mut f64,
    events: Vec<egui::Event>,
) {
    *time += 0.016;
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(surface[0] as f32, surface[1] as f32),
        )),
        time: Some(*time),
        events,
        ..Default::default()
    };
    editor.step_ui_cpu(raw, surface, 1.0 / 60.0);
}

fn click_editor_at(
    editor: &mut svet_editor::app::Editor<ReplayMockApp>,
    surface: [u32; 2],
    time: &mut f64,
    pos: egui::Pos2,
) {
    step_editor(editor, surface, time, vec![egui::Event::PointerMoved(pos)]);
    step_editor(
        editor,
        surface,
        time,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    step_editor(
        editor,
        surface,
        time,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
}

fn press_key_editor(
    editor: &mut svet_editor::app::Editor<ReplayMockApp>,
    surface: [u32; 2],
    time: &mut f64,
    key: egui::Key,
) {
    step_editor(
        editor,
        surface,
        time,
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    step_editor(
        editor,
        surface,
        time,
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
}

fn test_pose_of(i: usize) -> svet_runtime::profiler::FramePose {
    svet_runtime::profiler::FramePose {
        position: [10.0 + i as f32 * 0.5, -2.0, 6.0],
        yaw: 0.25 + (i as f32) * 0.001,
        pitch: -0.15,
        vfov: 1.0,
        time_of_day_s: 36_000.0 + (i as f32) * 10.0,
        entity_tick: i as u64 * 3,
        op_seq: i as u32,
    }
}

fn build_replay_snapshot(total: usize) -> svet_runtime::profiler::ProfilerSnapshot {
    use std::sync::Arc;
    use svet_runtime::profiler::{
        FrameThumbnail, GpuPassSample, ProfilerFrame, ProfilerSnapshot, THUMB_HEIGHT,
        THUMB_RGB_BYTES, THUMB_TIER1_FRAMES, THUMB_TIER2_STRIDE, THUMB_WIDTH, THUMB_WINDOW_FRAMES,
    };
    let first_thumb = total.saturating_sub(THUMB_WINDOW_FRAMES);
    let tier1_start = total.saturating_sub(THUMB_TIER1_FRAMES);
    let mut frames = Vec::with_capacity(total);
    let mut thumbnails = Vec::new();
    let shared_px = Arc::new(vec![128u8; THUMB_RGB_BYTES]);
    for i in 0..total {
        let is_spike = i == total.saturating_sub(50) || i == total.saturating_sub(20);
        let wall_ms = if is_spike { 32.0 } else { 8.0 };
        frames.push(ProfilerFrame {
            index: i as u64,
            start_ns: 0,
            end_ns: (f64::from(wall_ms) * 1e6) as i64,
            wall_ms,
            main_ms: 4.0,
            bake_ms: None,
            gpu_passes: vec![GpuPassSample::new("hit", 3.0)],
            bake_gpu_ms: None,
            allocs: None,
            scopes: Vec::new(),
            pose: Some(test_pose_of(i)),
        });
        if i >= first_thumb && (i >= tier1_start || (i as u64).is_multiple_of(THUMB_TIER2_STRIDE)) {
            thumbnails.push(FrameThumbnail {
                frame_index: i as u64,
                width: THUMB_WIDTH,
                height: THUMB_HEIGHT,
                rgb: Arc::clone(&shared_px),
            });
        }
    }
    ProfilerSnapshot {
        frames,
        threads: vec!["main".to_owned()],
        frozen: true,
        armed_threshold_ms: None,
        cpu_scopes_built: true,
        thumbnails,
        thumb_gpu_ms: Some(0.03),
    }
}

/// Plan 0193 Phase 3 done-when:
/// 1. Scrubbing/stepping (`Left`/`Right`, `Prev Spike`/`Next Spike`, hover) updates the single
///    `256x144` preview texture only on frame-index change (`0` re-uploads while stationary);
/// 2. Frames inside the 2-tier `3,600`-frame window resolve via `latest_at_or_before` within
///    `<= 4` frames; frames strictly older than `3,600` show their `FramePose` metadata with
///    `"outside 3600-frame filmstrip — click Jump viewport to frame"`;
/// 3. Clicking `Jump viewport to frame` and pressing `J` while frozen apply the recorded pose
///    and `time_of_day` to `InspectApp` while keeping the `Profiler` session frozen.
#[test]
fn timeline_scrub_uploads_texture_only_on_change_shows_outside_note_and_jumps_pose_frozen() {
    use svet_editor::app::Editor;
    use svet_editor::ui::profiler::OUTSIDE_FILMSTRIP_NOTE;

    assert_eq!(
        OUTSIDE_FILMSTRIP_NOTE,
        "outside 3600-frame filmstrip — click Jump viewport to frame"
    );

    let total = 3_600usize;
    let spike_a = total - 50;
    let spike_b = total - 20;
    let mut snap = build_replay_snapshot(total);
    // Drop the earliest 50 frames' thumbnails to exercise the pre-filmstrip fallback at frame 10
    // while keeping frames 50..3600 (both Tier 2 and Tier 1) populated.
    snap.thumbnails.retain(|t| t.frame_index >= 50);
    let mut editor = Editor::new(ReplayMockApp {
        snapshot: snap.clone(),
        jumped_poses: Vec::new(),
    });
    editor.set_profiler_active(true);
    editor.model_mut().profiler.ingest_snapshot(snap);
    editor.model_mut().profiler.freeze_at(Some(total - 1));
    editor.model_mut().profiler.pending_controls.clear();

    let surface = [1280, 720];
    let mut t = 1.0;

    // Draw newest frame stationary 5 times: exactly 1 texture upload, 0 re-uploads while stationary.
    for _ in 0..5 {
        step_editor(&mut editor, surface, &mut t, Vec::new());
    }
    assert_eq!(
        editor.model().profiler.replay.uploaded_frame_index(),
        Some((total - 1) as u64)
    );
    assert_eq!(editor.model().profiler.replay.texture_upload_count, 1);
    assert!(!editor.model().profiler.replay.last_outside_filmstrip_shown);

    // Step Left -> frame total-2: uploads once; 3 more stationary frames -> 0 re-uploads.
    press_key_editor(&mut editor, surface, &mut t, egui::Key::ArrowLeft);
    for _ in 0..3 {
        step_editor(&mut editor, surface, &mut t, Vec::new());
    }
    assert_eq!(
        editor.model().profiler.replay.uploaded_frame_index(),
        Some((total - 2) as u64)
    );
    assert_eq!(editor.model().profiler.replay.texture_upload_count, 2);

    // Step Right -> back to newest: uploads once.
    press_key_editor(&mut editor, surface, &mut t, egui::Key::ArrowRight);
    step_editor(&mut editor, surface, &mut t, Vec::new());
    assert_eq!(
        editor.model().profiler.replay.uploaded_frame_index(),
        Some((total - 1) as u64)
    );
    assert_eq!(editor.model().profiler.replay.texture_upload_count, 3);

    // Click Prev Spike twice -> spike_b then spike_a, uploading once per distinct frame.
    let prev_rect = editor
        .model()
        .profiler
        .last_prev_spike_rect
        .expect("Prev Spike button");
    click_editor_at(&mut editor, surface, &mut t, prev_rect.center());
    step_editor(&mut editor, surface, &mut t, Vec::new());
    assert_eq!(
        editor.model().profiler.replay.uploaded_frame_index(),
        Some(spike_b as u64)
    );
    assert_eq!(editor.model().profiler.replay.texture_upload_count, 4);

    let prev_rect = editor
        .model()
        .profiler
        .last_prev_spike_rect
        .expect("Prev Spike button");
    click_editor_at(&mut editor, surface, &mut t, prev_rect.center());
    step_editor(&mut editor, surface, &mut t, Vec::new());
    assert_eq!(
        editor.model().profiler.replay.uploaded_frame_index(),
        Some(spike_a as u64)
    );
    assert_eq!(editor.model().profiler.replay.texture_upload_count, 5);

    // Press `J` while frozen on spike_a -> jumps viewport while keeping Profiler frozen.
    press_key_editor(&mut editor, surface, &mut t, egui::Key::J);
    step_editor(&mut editor, surface, &mut t, Vec::new());
    assert_eq!(
        editor.app().jumped_poses.last(),
        Some(&test_pose_of(spike_a))
    );
    assert!(
        editor.model().profiler.frozen,
        "J shortcut must keep Profiler frozen"
    );

    // Move to a Tier-2 frame inside the 3,600-frame window (not divisible by 5, e.g. 503):
    // resolves nearest Tier-2 thumbnail (500) cleanly with no outside-filmstrip note.
    editor.model_mut().profiler.freeze_at(Some(503));
    editor.model_mut().profiler.pending_controls.clear();
    step_editor(&mut editor, surface, &mut t, Vec::new());
    assert!(!editor.model().profiler.replay.last_outside_filmstrip_shown);
    assert_eq!(
        editor.model().profiler.replay.uploaded_frame_index(),
        Some(500)
    );

    // Move to frame 10 (strictly outside the 3,600-frame filmstrip): shows outside-filmstrip note,
    // does NOT upload a texture, and clicking `Jump viewport to frame` applies pose 10 while
    // keeping Profiler frozen.
    let uploads_before_old = editor.model().profiler.replay.texture_upload_count;
    editor.model_mut().profiler.freeze_at(Some(10));
    editor.model_mut().profiler.pending_controls.clear();
    step_editor(&mut editor, surface, &mut t, Vec::new());
    assert!(
        editor.model().profiler.replay.last_outside_filmstrip_shown,
        "frame 10 is outside 3600-frame filmstrip and must show the fallback note"
    );
    assert_eq!(
        editor.model().profiler.replay.texture_upload_count,
        uploads_before_old,
        "missing thumbnail must perform 0 texture uploads"
    );

    let jump_rect = editor
        .model()
        .profiler
        .replay
        .last_jump_button_rect
        .expect("Jump viewport to frame button");
    click_editor_at(&mut editor, surface, &mut t, jump_rect.center());
    step_editor(&mut editor, surface, &mut t, Vec::new());
    assert_eq!(editor.app().jumped_poses.last(), Some(&test_pose_of(10)));
    assert!(
        editor.model().profiler.frozen,
        "clicking Jump viewport to frame must keep Profiler frozen"
    );
}

/// Plan 0193 pre-close polish: `J` while frozen resolves from the hovered bar (matching the
/// preview card) before falling back to `selected_pos`, and ignores modified `Ctrl+J`.
#[test]
fn j_shortcut_jumps_hovered_preview_frame_and_ignores_modifiers() {
    use svet_editor::app::Editor;

    let snap = build_replay_snapshot(600);
    let mut editor = Editor::new(ReplayMockApp {
        snapshot: snap.clone(),
        jumped_poses: Vec::new(),
    });
    editor.set_profiler_active(true);
    editor.model_mut().profiler.ingest_snapshot(snap);
    editor.model_mut().profiler.freeze_at(Some(550));
    editor.model_mut().profiler.pending_controls.clear();

    let surface = [1280, 720];
    let mut t = 1.0;
    step_editor(&mut editor, surface, &mut t, Vec::new());

    // Modified `Ctrl+J` must NOT trigger a viewport jump.
    step_editor(
        &mut editor,
        surface,
        &mut t,
        vec![egui::Event::Key {
            key: egui::Key::J,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        }],
    );
    step_editor(
        &mut editor,
        surface,
        &mut t,
        vec![egui::Event::Key {
            key: egui::Key::J,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        }],
    );
    assert!(
        editor.app().jumped_poses.is_empty(),
        "Ctrl+J must not trigger Jump viewport to frame"
    );

    // Hovering bar 580 while 550 is selected and pressing plain `J` jumps to hovered frame 580.
    let bar_580 = editor
        .model()
        .profiler
        .bar_center(580)
        .expect("bar 580 visible in graph");
    step_editor(
        &mut editor,
        surface,
        &mut t,
        vec![egui::Event::PointerMoved(bar_580)],
    );
    assert_eq!(editor.model().profiler.hovered_pos, Some(580));
    step_editor(
        &mut editor,
        surface,
        &mut t,
        vec![
            egui::Event::PointerMoved(bar_580),
            egui::Event::Key {
                key: egui::Key::J,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    step_editor(
        &mut editor,
        surface,
        &mut t,
        vec![egui::Event::Key {
            key: egui::Key::J,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert_eq!(
        editor.app().jumped_poses.last(),
        Some(&test_pose_of(580)),
        "J while hovering bar 580 must jump to hovered frame 580 matching the preview card"
    );
    assert_eq!(editor.model().profiler.selected_pos, Some(550));
}

#[cfg(feature = "flythrough")]
#[test]
fn flythrough_inspect_app_jump_viewport_to_pose_restores_camera_and_time_while_frozen() {
    use svet_editor::app::Editor;
    use svet_runtime::profiler::{FramePose, ProfilerControl};

    let args = flythrough::cli::parse_args_from(vec!["--source".to_owned(), "level".to_owned()])
        .expect("parse level args");
    let mut app = flythrough::setup::flythrough(flythrough::app::start_clock(), args)
        .expect("build flythrough");
    app.start_cpu_run().expect("start cpu run");

    let mut editor = Editor::new(app);
    editor
        .send_profiler_control(ProfilerControl::Freeze)
        .expect("freeze");
    assert!(editor.model().profiler.frozen);

    let target = FramePose {
        position: [24.5, -11.25, 19.0],
        yaw: 1.2,
        pitch: -0.35,
        vfov: 1.0,
        time_of_day_s: 18.0 * 3600.0 + 15.0 * 60.0,
        entity_tick: 12,
        op_seq: 4,
    };
    editor
        .app_mut()
        .jump_viewport_to_pose(target)
        .expect("jump pose");
    assert!(
        editor.model().profiler.frozen,
        "Profiler must remain frozen after pose jump"
    );
    let basis = editor.app().camera_basis().expect("camera basis");
    let expected_fwd = [
        target.yaw.cos() * target.pitch.cos(),
        target.yaw.sin() * target.pitch.cos(),
        target.pitch.sin(),
    ];
    for c in 0..3 {
        assert!(
            (basis[0][c] - expected_fwd[c]).abs() < 1e-4,
            "camera forward[{c}] mismatch: got {}, expected {}",
            basis[0][c],
            expected_fwd[c]
        );
    }
    let notice = editor.app().notice().unwrap_or("");
    assert!(
        notice.contains("24.5, -11.2, 19.0") && notice.contains("18:15"),
        "notice reflects jumped pose and time of day: {notice}"
    );
}

/// Plan 0193 post-window upgrade: across a full `3,600`-frame (`60 s`) capture (`60 Hz` host
/// `ThumbnailRing` + `15 Hz` editor `ProfilerUi::ingest_snapshot` polling), total unique live
/// `Arc<Vec<u8>>` allocations stay `<= 914` (`<= 110 MiB`), freezing delivers all `912` 2-tier
/// thumbnails via shared `Arc` handles, and `latest_at_or_before` resolves a valid thumbnail
/// within `<= 4` frames across the entire `0..3,600` range.
#[test]
fn dual_ring_60hz_and_15hz_bounds_live_arcs_under_110_mib_and_covers_3600_frames() {
    use std::collections::HashSet;
    use std::sync::Arc;
    use svet_runtime::profiler::{
        GpuPassSample, ProfilerFrame, ProfilerSnapshot, THUMB_RGB_BYTES, THUMB_RGBA_BYTES,
        THUMB_RING_CAP, THUMB_TIER1_FRAMES, THUMB_TIER2_STRIDE, THUMB_WINDOW_FRAMES, ThumbnailRing,
    };

    let mut host_ring = ThumbnailRing::new();
    let mut sparse_ring = ThumbnailRing::new();
    let mut ui = ProfilerUi::default();
    ui.start_recording();

    let mut rgba = vec![0u8; THUMB_RGBA_BYTES];
    let mut max_unique_dual = 0usize;
    let mut max_unique_sparse = 0usize;

    for frame in 0..(THUMB_WINDOW_FRAMES as u64) {
        rgba[0] = (frame % 251) as u8;
        rgba[1] = ((frame / 251) % 251) as u8;
        rgba[2] = 0x55;
        rgba[3] = 0xff;
        host_ring.push(frame, &rgba);

        if frame % 4 == 0 {
            let latest_thumbs = host_ring.snapshot_latest();
            for t in &latest_thumbs {
                sparse_ring.push_shared(t.clone());
            }
            let snap = ProfilerSnapshot {
                frames: vec![ProfilerFrame {
                    index: frame,
                    start_ns: 0,
                    end_ns: 8_000_000,
                    wall_ms: 8.0,
                    main_ms: 4.0,
                    bake_ms: None,
                    gpu_passes: vec![GpuPassSample::new("hit", 3.0)],
                    bake_gpu_ms: None,
                    allocs: None,
                    scopes: Vec::new(),
                    pose: Some(test_pose_of(frame as usize)),
                }],
                threads: vec!["main".to_owned()],
                frozen: false,
                armed_threshold_ms: None,
                cpu_scopes_built: true,
                thumbnails: latest_thumbs,
                thumb_gpu_ms: Some(0.02),
            };
            ui.ingest_snapshot(snap);
            assert!(
                ui.thumbnails.len() <= 1,
                "live ProfilerUi must retain at most 1 thumbnail, got {} at frame {frame}",
                ui.thumbnails.len()
            );
        }

        if frame % 60 == 0 || frame + 1 == THUMB_WINDOW_FRAMES as u64 {
            let mut dual_ptrs: HashSet<*const Vec<u8>> = HashSet::new();
            for t in host_ring.snapshot_all() {
                dual_ptrs.insert(Arc::as_ptr(&t.rgb));
            }
            for t in ui.thumbnails.snapshot_all() {
                dual_ptrs.insert(Arc::as_ptr(&t.rgb));
            }
            max_unique_dual = max_unique_dual.max(dual_ptrs.len());
            assert!(
                dual_ptrs.len() <= THUMB_RING_CAP + 1,
                "dual-ring live Arc count {} exceeded {} at frame {frame}",
                dual_ptrs.len(),
                THUMB_RING_CAP + 1
            );
            assert!(
                dual_ptrs.len() * THUMB_RGB_BYTES <= 110 * 1024 * 1024,
                "dual-ring RAM {} B exceeded 110 MiB at frame {frame}",
                dual_ptrs.len() * THUMB_RGB_BYTES
            );

            let mut sparse_ptrs: HashSet<*const Vec<u8>> = HashSet::new();
            for t in host_ring.snapshot_all() {
                sparse_ptrs.insert(Arc::as_ptr(&t.rgb));
            }
            for t in sparse_ring.snapshot_all() {
                sparse_ptrs.insert(Arc::as_ptr(&t.rgb));
            }
            max_unique_sparse = max_unique_sparse.max(sparse_ptrs.len());
            assert!(
                sparse_ptrs.len() <= THUMB_RING_CAP + 1,
                "sparse 15 Hz ring exceeded cap (unique Arcs={} at frame {frame})",
                sparse_ptrs.len()
            );
        }
    }

    assert!(max_unique_dual <= THUMB_RING_CAP + 1);
    assert!(max_unique_sparse <= THUMB_RING_CAP + 1);

    // Freezing delivers all 912 2-tier thumbnails via shared `Arc` handles.
    let frozen_snap = ProfilerSnapshot {
        frames: Vec::new(),
        threads: vec!["main".to_owned()],
        frozen: true,
        armed_threshold_ms: None,
        cpu_scopes_built: true,
        thumbnails: host_ring.snapshot_all(),
        thumb_gpu_ms: Some(0.02),
    };
    ui.ingest_snapshot(frozen_snap);
    assert!(ui.frozen);
    assert_eq!(ui.thumbnails.len(), 912);
    assert!(ui.thumbnails.pixel_bytes() <= 110 * 1024 * 1024);

    // Every frame across 0..3,600 resolves within <= 4 frames (<= 67 ms) and shares exact Arc.
    for idx in 0..(THUMB_WINDOW_FRAMES as u64) {
        let a = host_ring
            .latest_at_or_before(idx)
            .unwrap_or_else(|| panic!("missing host thumb for frame {idx}"));
        let b = ui
            .thumbnails
            .latest_at_or_before(idx)
            .unwrap_or_else(|| panic!("missing frozen ui thumb for frame {idx}"));
        assert_eq!(a.frame_index, b.frame_index);
        assert!(
            Arc::ptr_eq(&a.rgb, &b.rgb),
            "frozen thumbnail for frame {idx} must share Arc without copying pixels"
        );
        let gap = idx - b.frame_index;
        if idx >= (THUMB_WINDOW_FRAMES - THUMB_TIER1_FRAMES) as u64 {
            assert_eq!(gap, 0);
        } else {
            assert!(gap < THUMB_TIER2_STRIDE);
        }
    }
    let mut frozen_ptrs: HashSet<*const Vec<u8>> = HashSet::new();
    for t in host_ring.snapshot_all() {
        frozen_ptrs.insert(Arc::as_ptr(&t.rgb));
    }
    for t in ui.thumbnails.snapshot_all() {
        frozen_ptrs.insert(Arc::as_ptr(&t.rgb));
    }
    assert_eq!(frozen_ptrs.len(), 912);
}

/// Plan 0193 pre-close fix: when `<= 3` unpinned exports are all `> 7` days old
/// (`prunable_count == 0`), `[Purge old]` must stay hidden (never stuck in a no-op loop), and
/// when a 4th old export is added, purging deletes the oldest 1 and hides the chip immediately.
#[test]
fn retention_chip_hides_when_prunable_count_is_zero_even_if_all_exports_are_old() {
    let root = temp_profiles_root("no-op-guard");
    let now = unix_now_secs();
    let old_time =
        UNIX_EPOCH + Duration::from_secs(now.saturating_sub(RETENTION_MAX_AGE_SECS + 7200));

    // Create 3 unpinned exports all older than 7 days: `exceeds_retention()` is true,
    // `prunable_count == 0` -> chip must NOT show.
    for secs in [1_000u64, 2_000, 3_000] {
        let d = root.join(format!("profile-{secs}"));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("trace.json");
        std::fs::write(&f, vec![b'a'; 2048]).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(old_time)
            .unwrap();
    }

    let ctx = egui::Context::default();
    let mut profiler = ProfilerUi::default();
    profiler.retention.root = root.clone();
    profiler.retention.now_secs_override = Some(now);
    run_profiler_frame(&ctx, &mut profiler, 1.0, Vec::new());

    assert!(profiler.retention.usage.exceeds_retention());
    assert_eq!(profiler.retention.usage.prunable_count, 0);
    assert!(
        !profiler.retention.should_show_chip(),
        "chip must not show when prunable_count == 0"
    );
    assert!(profiler.retention.last_chip_rect.is_none());
    assert!(profiler.retention.last_purge_button_rect.is_none());

    // Add a 4th older unpinned export (profile-500): now `prunable_count == 1` -> chip shows.
    let d4 = root.join("profile-500");
    std::fs::create_dir_all(&d4).unwrap();
    let f4 = d4.join("trace.json");
    std::fs::write(&f4, vec![b'b'; 2048]).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&f4)
        .unwrap()
        .set_modified(old_time)
        .unwrap();

    profiler.retention.invalidate();
    run_profiler_frame(&ctx, &mut profiler, 2.0, Vec::new());
    assert_eq!(profiler.retention.usage.prunable_count, 1);
    assert!(profiler.retention.should_show_chip());
    let btn_rect = profiler
        .retention
        .last_purge_button_rect
        .expect("[Purge old] button must show when prunable_count == 1");

    // Click `[Purge old]`: removes `profile-500`, leaves the 3 remaining old exports with
    // `prunable_count == 0`, and hides the chip immediately.
    let center = btn_rect.center();
    run_profiler_frame(
        &ctx,
        &mut profiler,
        2.1,
        vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    run_profiler_frame(
        &ctx,
        &mut profiler,
        2.2,
        vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );

    assert!(!root.join("profile-500").exists());
    assert_eq!(profiler.retention.usage.prunable_count, 0);
    assert!(
        !profiler.retention.should_show_chip(),
        "chip must hide right after purging older siblings down to newest 3"
    );
    run_profiler_frame(&ctx, &mut profiler, 2.3, Vec::new());
    assert!(profiler.retention.last_chip_rect.is_none());

    let _ = std::fs::remove_dir_all(&root);
}
