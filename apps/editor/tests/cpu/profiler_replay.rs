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
