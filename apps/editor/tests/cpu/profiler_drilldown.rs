//! Multi-track scope drilldown, timeline zoom/pan, splitter, spike navigation, and Chrome
//! Trace JSON export CPU tests extracted from `profiler.rs` (Plan 0171 Phases 3 & 4).

use super::*;

/// Multi-track synthetic frame host (`Main`, `svet bake`, `gpu`, `gpu bake`) with nested CPU
/// scopes and real temp-directory `trace.json` + `tree.txt` export for Phase 3 UI tests.
struct DrilldownApp {
    snapshot: ProfilerSnapshot,
    export_dir: Option<PathBuf>,
    exported_paths: Vec<PathBuf>,
}

impl DrilldownApp {
    fn new(export_dir: Option<PathBuf>) -> Self {
        let scope = |tid, name: &str, loc: Option<&str>, cat, start_ms: i64, end_ms: i64, depth| {
            PuffinScope {
                tid,
                name: name.into(),
                location: loc.map(Into::into),
                cat,
                start_ns: start_ms * 1_000_000,
                end_ns: end_ms * 1_000_000,
                depth,
            }
        };
        let frame = ProfilerFrame {
            index: 180,
            start_ns: 0,
            end_ns: 16_000_000,
            wall_ms: 16.0,
            main_ms: 16.0,
            bake_ms: Some(4.0),
            gpu_passes: vec![
                GpuPassSample::new("march", 6.5),
                GpuPassSample::new("egui", 0.5),
            ],
            bake_gpu_ms: Some(1.2),
            allocs: Some(Allocs {
                count: 37,
                bytes: 8192,
            }),
            scopes: vec![
                // Main (tid 0): frame total 16 (self 1) -> sync total 10 (self 2) -> upload_bricks 8, raymarch 5
                scope(
                    0,
                    "frame",
                    Some("apps/flythrough/src/run/frame.rs:10"),
                    ScopeCategory::App,
                    0,
                    16,
                    0,
                ),
                scope(
                    0,
                    "sync",
                    Some("crates/svet-render/src/sync.rs:55"),
                    ScopeCategory::Engine,
                    1,
                    11,
                    1,
                ),
                scope(
                    0,
                    "upload_bricks",
                    Some("crates/svet-render/src/upload.rs:142"),
                    ScopeCategory::Engine,
                    2,
                    10,
                    2,
                ),
                scope(
                    0,
                    "raymarch",
                    Some("crates/svet-render/src/march.rs:77"),
                    ScopeCategory::Engine,
                    11,
                    16,
                    1,
                ),
                // svet bake (tid 1): bake step 4 ms
                scope(
                    1,
                    "bake step",
                    Some("crates/svet-render/src/bake.rs:31"),
                    ScopeCategory::Engine,
                    0,
                    4,
                    0,
                ),
                // gpu (tid 2): gpu:march 6.5 ms, gpu:egui 0.5 ms
                PuffinScope {
                    tid: 2,
                    name: "gpu:march".into(),
                    location: None,
                    cat: ScopeCategory::Gpu,
                    start_ns: 5_000_000,
                    end_ns: 11_500_000,
                    depth: 0,
                },
                PuffinScope {
                    tid: 2,
                    name: "gpu:egui".into(),
                    location: None,
                    cat: ScopeCategory::Gpu,
                    start_ns: 11_500_000,
                    end_ns: 12_000_000,
                    depth: 0,
                },
                // gpu bake (tid 3): gpu:bake 1.2 ms
                PuffinScope {
                    tid: 3,
                    name: "gpu:bake".into(),
                    location: None,
                    cat: ScopeCategory::Gpu,
                    start_ns: 5_000_000,
                    end_ns: 6_200_000,
                    depth: 0,
                },
            ],
            pose: None,
        };
        Self {
            snapshot: ProfilerSnapshot {
                frames: vec![frame],
                threads: vec![
                    "main".to_owned(),
                    "svet bake".to_owned(),
                    "gpu".to_owned(),
                    "gpu bake".to_owned(),
                ],
                frozen: true,
                armed_threshold_ms: None,
                cpu_scopes_built: true,
                ..Default::default()
            },
            export_dir,
            exported_paths: Vec::new(),
        }
    }
}

impl svet_app::App for DrilldownApp {
    fn init(&mut self, _gpu: &svet_app::Gpu) {}

    fn frame(
        &mut self,
        _gpu: &svet_app::Gpu,
        _input: &svet_app::Input,
        _dt: f32,
        _surface: &svet_render::wgpu::TextureView,
    ) -> svet_app::Flow {
        svet_app::Flow::Continue
    }
}

impl InspectApp for DrilldownApp {
    fn inspect_line(
        &mut self,
        _session: &mut svet_runtime::inspect::Session,
        _line: &str,
        _out: &mut Vec<String>,
    ) {
    }

    fn glance(&self, _dt: f32) -> Option<svet_runtime::inspect::Glance> {
        None
    }

    fn held(&self) -> Option<(bool, u64)> {
        Some((true, 180))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }

    fn profiler_snapshot(&self, _egui_gpu_ms: Option<f32>) -> Option<ProfilerSnapshot> {
        Some(self.snapshot.clone())
    }

    fn profiler_control(&mut self, cmd: ProfilerControl) -> Result<Option<PathBuf>, String> {
        use svet_runtime::profiler::{PuffinDump, PuffinFrame};
        match cmd {
            ProfilerControl::ExportDump => {
                let dir = self
                    .export_dir
                    .clone()
                    .ok_or_else(|| "no export dir configured".to_owned())?;
                let dump = PuffinDump {
                    frames: self
                        .snapshot
                        .frames
                        .iter()
                        .map(|f| PuffinFrame {
                            index: f.index,
                            start_ns: f.start_ns,
                            end_ns: f.end_ns,
                            scopes: f.scopes.clone(),
                            allocs: f.allocs,
                        })
                        .collect(),
                    threads: self.snapshot.threads.clone(),
                };
                let trace_path = dump.write_trace(&dir).map_err(|e| e.to_string())?;
                let tree = svet_editor::ui::profiler::table::format_tree_text(
                    &self.snapshot.frames[0],
                    &self.snapshot.threads,
                );
                std::fs::write(dir.join("tree.txt"), tree).map_err(|e| e.to_string())?;
                self.exported_paths.push(trace_path.clone());
                Ok(Some(trace_path))
            }
            _ => Ok(None),
        }
    }
}

/// Plan 0171 Phase 3: sorting the scope tree by `Self ms` ranks the hottest scopes first in both
/// hierarchical (roots + siblings) and flat hot-list modes, and collapsing a parent hides its
/// children.
#[test]
fn profiler_tab_sort_scope_tree_by_self_ms_ranks_hottest_first() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::{ScopeKey, SortColumn, TableMode};

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    // Default Hierarchy sort is Total ms descending: frame (16.0) -> sync (10.0) -> upload_bricks (8.0) -> raymarch (5.0).
    let default_names: Vec<String> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        default_names,
        [
            "frame",
            "sync",
            "upload_bricks",
            "raymarch",
            "gpu:march",
            "bake step",
            "gpu:bake",
            "gpu:egui",
        ]
    );
    assert_eq!(
        editor.model().profiler.table.last_visible_rows[0].allocs,
        Some(37)
    );

    // Click the "Self ms" column header in the scope table.
    let self_hdr = editor
        .model()
        .profiler
        .table
        .header_rect(SortColumn::SelfMs)
        .expect("Self ms column header painted");
    click_at(&mut editor, surface, &mut t, self_hdr.center());
    assert_eq!(editor.model().profiler.table.sort_col, SortColumn::SelfMs);
    assert!(editor.model().profiler.table.sort_desc);

    // Hierarchy mode sorted by Self ms descending:
    // roots: gpu:march (6.5) > bake step (4.0) > gpu:bake (1.2) > frame (1.0) > gpu:egui (0.5);
    // under frame: raymarch (5.0 self) ranks ahead of sync (2.0 self) -> upload_bricks (8.0 self).
    let hierarchy_self: Vec<String> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        hierarchy_self,
        [
            "gpu:march",
            "bake step",
            "gpu:bake",
            "frame",
            "raymarch",
            "sync",
            "upload_bricks",
            "gpu:egui",
        ]
    );

    // Collapsing "frame" hides its children ("raymarch", "sync", "upload_bricks").
    editor
        .model_mut()
        .profiler
        .table
        .collapsed
        .insert(ScopeKey {
            tid: 0,
            path: vec!["frame".to_owned()],
        });
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let collapsed_names: Vec<String> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .map(|r| r.name.clone())
        .collect();
    assert_eq!(
        collapsed_names,
        ["gpu:march", "bake step", "gpu:bake", "frame", "gpu:egui"]
    );

    // Flat hot-list sorted by Self ms descending ranks the globally hottest scope
    // (`upload_bricks`, 8.0 ms self) strictly first at row 0.
    editor.model_mut().profiler.table.mode = TableMode::FlatList;
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let flat_self: Vec<(String, f32)> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .map(|r| (r.name.clone(), r.self_ms))
        .collect();
    assert_eq!(flat_self[0].0, "upload_bricks");
    assert!((flat_self[0].1 - 8.0).abs() < 1e-4);
    for pair in flat_self.windows(2) {
        assert!(
            pair[0].1 >= pair[1].1,
            "Self ms must be descending: {:?}",
            flat_self
        );
    }
}

/// Plan 0171 Phase 3: clicking a span in the multi-track mini-timeline (`Main`, `svet bake`,
/// `gpu`, `gpu bake`) auto-expands ancestors and highlights the matching row in the scope table;
/// pan/zoom clamps cleanly inside `[0.0, 1.0]`.
#[test]
fn profiler_tab_timeline_span_click_highlights_scope_table_row_and_pan_zoom() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::ScopeKey;

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    // Collapse "frame" before clicking a nested span in the timeline to prove auto-expansion.
    editor
        .model_mut()
        .profiler
        .table
        .collapsed
        .insert(ScopeKey {
            tid: 0,
            path: vec!["frame".to_owned()],
        });

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    // Verify spans from all 4 canonical tracks were painted.
    let painted_tracks: std::collections::BTreeSet<String> = editor
        .model()
        .profiler
        .timeline
        .last_spans
        .iter()
        .map(|s| s.track.to_string())
        .collect();
    assert_eq!(
        painted_tracks,
        ["Main", "gpu", "gpu bake", "svet bake"]
            .into_iter()
            .map(String::from)
            .collect()
    );

    // Click the nested "upload_bricks" span in the mini-timeline.
    let span_rect = editor
        .model()
        .profiler
        .timeline
        .span_rect_by_name("upload_bricks")
        .expect("upload_bricks span painted in timeline");
    click_at(&mut editor, surface, &mut t, span_rect.center());
    // Step one more frame so the scope table paints with expanded ancestors and highlight.
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    let want_key = ScopeKey {
        tid: 0,
        path: vec![
            "frame".to_owned(),
            "sync".to_owned(),
            "upload_bricks".to_owned(),
        ],
    };
    assert_eq!(
        editor.model().profiler.selected_scope,
        Some(want_key.clone())
    );
    let highlighted: Vec<&str> = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .filter(|r| r.highlighted)
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(highlighted, ["upload_bricks"]);

    // Reverse sync: clicking "bake step" in the scope table updates selected_scope.
    let bake_row_rect = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .find(|r| r.name == "bake step")
        .expect("bake step row painted")
        .rect;
    click_at(&mut editor, surface, &mut t, bake_row_rect.center());
    assert_eq!(
        editor.model().profiler.selected_scope,
        Some(ScopeKey {
            tid: 1,
            path: vec!["bake step".to_owned()],
        })
    );

    // Pan and zoom state invariants.
    let tl = &mut editor.model_mut().profiler.timeline;
    tl.zoom_around(2.0, 0.5);
    assert!((tl.view_start - 0.25).abs() < 1e-4 && (tl.view_end - 0.75).abs() < 1e-4);
    tl.pan_by(-0.5);
    assert!((tl.view_start - 0.5).abs() < 1e-4 && (tl.view_end - 1.0).abs() < 1e-4);
    tl.reset();
    assert_eq!((tl.view_start, tl.view_end), (0.0, 1.0));
}

/// Plan 0171 Phase 3: clicking `Export trace.json` writes valid parseable Chrome Trace JSON
/// (`trace.json`) + `tree.txt` to disk and updates visible status feedback with the path.
#[test]
fn profiler_tab_export_trace_json_writes_valid_chrome_trace_and_tree() {
    use svet_editor::app::Layout;

    let dir =
        std::env::temp_dir().join(format!("svet-profiler-export-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(Some(dir.clone())), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    let export_rect = editor
        .model()
        .profiler
        .last_export_button_rect
        .expect("Export trace.json button painted");
    click_at(&mut editor, surface, &mut t, export_rect.center());

    let trace_path = dir.join("trace.json");
    let tree_path = dir.join("tree.txt");
    assert!(trace_path.is_file(), "trace.json must be written");
    assert!(tree_path.is_file(), "tree.txt must be written");

    let status = editor
        .model()
        .profiler
        .last_export_status
        .as_deref()
        .expect("export status feedback shown");
    assert!(
        status.starts_with("exported ") && status.contains(&dir.display().to_string()),
        "expected status naming exported path, got: {status}"
    );

    let trace_json = std::fs::read_to_string(&trace_path).expect("reads trace.json");
    assert!(trace_json.trim_start().starts_with('['));
    assert!(trace_json.trim_end().ends_with(']'));
    assert!(trace_json.contains("\"ph\":\"M\""));
    assert!(trace_json.contains("\"ph\":\"X\""));
    assert!(trace_json.contains("\"upload_bricks\""));
    assert!(trace_json.contains("\"gpu:march\""));
    #[cfg(feature = "flythrough")]
    {
        let parsed = flythrough::report::json::parse(&trace_json)
            .expect("trace.json must parse as valid Chrome Trace JSON");
        let events = parsed.as_array().expect("root JSON value must be an array");
        assert!(
            events.len() >= 12,
            "expected 4 thread metadata + 8 scope events, got {}",
            events.len()
        );
        assert!(events.iter().any(|e| {
            e.get("name")
                == Some(&flythrough::report::json::Value::Str(
                    "upload_bricks".into(),
                ))
                && e.get("ph") == Some(&flythrough::report::json::Value::Str("X".into()))
                && e.get("dur")
                    .and_then(flythrough::report::json::Value::as_f64)
                    .is_some_and(|d| (d - 8000.0).abs() < 1e-2)
        }));
    }

    let tree_txt = std::fs::read_to_string(&tree_path).expect("reads tree.txt");
    assert!(tree_txt.contains("upload_bricks"));
    assert!(tree_txt.contains("gpu:march"));
    assert!(tree_txt.contains("hot list by self_ms:"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// Plan 0171 Phase 4 UX: opening the `Profiler` tab starts idle (`0` snapshot polls), clicking
/// `Record` starts live capture, and clicking `Stop` freezes the ring with `0` further polls.
#[test]
fn profiler_tab_idle_by_default_record_and_stop_transitions() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut editor = Editor::new(CountingProfilerApp {
        snapshot_calls: Arc::clone(&calls),
        controls: Vec::new(),
        frozen: false,
        armed: None,
    });
    let surface = [1280, 720];
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);

    let mut t = 0.0;
    for _ in 0..5 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    }
    assert!(!editor.model().profiler.recording);
    assert!(!editor.model().profiler.frozen);
    assert_eq!(calls.load(Ordering::Relaxed), 0);

    // Click the toolbar "Record" button.
    let rec_rect = editor
        .model()
        .profiler
        .last_record_button_rect
        .expect("Record button painted");
    click_at(&mut editor, surface, &mut t, rec_rect.center());
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert!(editor.model().profiler.recording);
    assert!(!editor.model().profiler.frozen);
    assert!(calls.load(Ordering::Relaxed) >= 1);
    assert!(editor.last_profiler_snapshot().is_some());

    // Click the toolbar "Stop" button: stops recording, freezes host, zero further polls.
    let stop_rect = editor
        .model()
        .profiler
        .last_record_button_rect
        .expect("Stop button painted");
    click_at(&mut editor, surface, &mut t, stop_rect.center());
    assert!(!editor.model().profiler.recording);
    assert!(editor.model().profiler.frozen);
    assert!(editor.app().frozen);
    let calls_after_stop = calls.load(Ordering::Relaxed);
    for _ in 0..5 {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    }
    assert_eq!(
        calls.load(Ordering::Relaxed),
        calls_after_stop,
        "stopped capture must perform zero snapshot polls"
    );
}

/// Plan 0171 Phase 4 UX: automatic abnormal-frame flagging detects both wall-time hitches and
/// allocation spikes, and `Prev Spike` / `Next Spike` buttons jump deterministically across them.
#[test]
fn profiler_tab_abnormal_frame_detection_and_spike_navigation() {
    use svet_editor::ui::profiler::{FrameAnomaly, detect_abnormal_frames};

    let mut app = SyntheticRingApp::spike_at_180(true);
    // Add a wall-only spike at 60, an alloc-only spike at 120, and an alloc spike on 180 too.
    app.frames[60].wall_ms = 24.5;
    app.frames[60].end_ns = 24_500_000;
    app.frames[120].allocs = Some(Allocs {
        count: 5000,
        bytes: 200_000,
    });
    app.frames[180].allocs = Some(Allocs {
        count: 8000,
        bytes: 320_000,
    });

    let summary = detect_abnormal_frames(&app.frames);
    assert_eq!(summary.spike_indices, [60, 120, 180]);
    assert_eq!(
        summary.flags[60],
        FrameAnomaly {
            wall_spike: true,
            alloc_spike: false
        }
    );
    assert_eq!(
        summary.flags[120],
        FrameAnomaly {
            wall_spike: false,
            alloc_spike: true
        }
    );
    assert_eq!(
        summary.flags[180],
        FrameAnomaly {
            wall_spike: true,
            alloc_spike: true
        }
    );
    assert!(!summary.flags[10].is_abnormal());

    let surface = [1280, 720];
    let mut editor = Editor::new(app);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);
    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert_eq!(
        editor.model().profiler.abnormal.spike_indices,
        [60, 120, 180]
    );

    // Click Prev Spike from live tail (pos 239): freezes and jumps to 180 -> 120 -> 60 -> wraps 180.
    for want in [180usize, 120, 60, 180] {
        let prev = editor
            .model()
            .profiler
            .last_prev_spike_rect
            .expect("Prev Spike button painted");
        click_at(&mut editor, surface, &mut t, prev.center());
        assert!(editor.model().profiler.frozen);
        assert!(!editor.model().profiler.recording);
        assert_eq!(editor.model().profiler.selected_pos, Some(want));
    }

    // Click Next Spike from 180: wraps to 60 -> 120 -> 180.
    for want in [60usize, 120, 180] {
        let next = editor
            .model()
            .profiler
            .last_next_spike_rect
            .expect("Next Spike button painted");
        click_at(&mut editor, surface, &mut t, next.center());
        assert_eq!(editor.model().profiler.selected_pos, Some(want));
    }
}

/// Plan 0171 Phase 4 UX: dragging the vertical splitter between Timeline and Scope Table resizes
/// both panes with clamping and persists across frames; double-clicking resets to default.
#[test]
fn profiler_tab_draggable_splitter_clamping_and_persistence() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::{DEFAULT_SPLIT_FRACTION, MIN_PANE_WIDTH};

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let initial_frac = editor.model().profiler.split_fraction;
    assert!((initial_frac - DEFAULT_SPLIT_FRACTION).abs() < 1e-4);

    let splitter = editor
        .model()
        .profiler
        .last_splitter_rect
        .expect("splitter rect painted");
    let start = splitter.center();
    let target = egui::pos2(start.x + 120.0, start.y);

    for events in [
        vec![egui::Event::PointerMoved(start)],
        vec![egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        vec![egui::Event::PointerMoved(target)],
        vec![egui::Event::PointerButton {
            pos: target,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ] {
        t += 0.016;
        editor.step_ui_cpu(raw_input(surface, 1.0, t, events), surface, 1.0 / 60.0);
    }

    let moved_frac = editor.model().profiler.split_fraction;
    assert!(
        moved_frac > initial_frac + 0.08,
        "dragging splitter right must widen left pane ({initial_frac} -> {moved_frac})"
    );

    // Persists across subsequent frames.
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    assert!((editor.model().profiler.split_fraction - moved_frac).abs() < 1e-5);

    // Extreme values clamp cleanly to MIN_PANE_WIDTH on both sides.
    editor.model_mut().profiler.split_fraction = 0.01;
    let (l_min, r_max) = editor.model().profiler.clamped_pane_widths(1000.0);
    assert!(l_min >= MIN_PANE_WIDTH && r_max >= MIN_PANE_WIDTH);
    editor.model_mut().profiler.split_fraction = 0.99;
    let (l_max, r_min) = editor.model().profiler.clamped_pane_widths(1000.0);
    assert!(l_max >= MIN_PANE_WIDTH && r_min >= MIN_PANE_WIDTH);
}

fn wheel_event(delta_y: f32, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    vec![egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, delta_y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers,
    }]
}

/// Plan 0171 Phase 4 UX: `Ctrl+Wheel` zooms anchored at the mouse cursor timestamp, plain wheel
/// leaves horizontal zoom untouched (for vertical track scrolling), `Shift+Wheel` / `W,A,S,D` /
/// `0` navigate cleanly, and double-clicking a span fits it with padding.
#[test]
fn profiler_tab_timeline_cursor_anchored_ctrl_wheel_zoom_pan_fit_and_reset() {
    use svet_editor::app::Layout;
    use svet_editor::ui::profiler::TIMELINE_SHORTCUT_HINT;

    assert!(TIMELINE_SHORTCUT_HINT.contains("Ctrl+Wheel"));
    assert!(TIMELINE_SHORTCUT_HINT.contains("Dbl-click"));

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let plot = editor
        .model()
        .profiler
        .timeline
        .last_plot_rect
        .expect("timeline plot rect painted");

    // Hover at 25% across the timeline plot.
    let anchor = 0.25f32;
    let hover = egui::pos2(plot.min.x + anchor * plot.width(), plot.center().y);
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, vec![egui::Event::PointerMoved(hover)]),
        surface,
        1.0 / 60.0,
    );

    // 1. Plain mouse wheel (no Ctrl/Shift) must NOT change horizontal zoom/pan.
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, wheel_event(2.0, egui::Modifiers::NONE)),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        (
            editor.model().profiler.timeline.view_start,
            editor.model().profiler.timeline.view_end
        ),
        (0.0, 1.0),
        "plain mouse wheel must leave horizontal timeline zoom unchanged"
    );

    // 2. Ctrl + mouse wheel zooms in while keeping timestamp under cursor (`anchor = 0.25`) fixed.
    let ts_before = {
        let tl = &editor.model().profiler.timeline;
        tl.view_start + anchor * (tl.view_end - tl.view_start)
    };
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, wheel_event(3.0, egui::Modifiers::CTRL)),
        surface,
        1.0 / 60.0,
    );
    let (v0, v1) = (
        editor.model().profiler.timeline.view_start,
        editor.model().profiler.timeline.view_end,
    );
    assert!(
        (v1 - v0) < 0.9,
        "Ctrl+Wheel must zoom in (view={v0:.4}..{v1:.4})"
    );
    let ts_after = v0 + anchor * (v1 - v0);
    assert!(
        (ts_after - ts_before).abs() < 1e-3,
        "timestamp under cursor must stay fixed during Ctrl+Wheel zoom ({ts_before:.4} vs {ts_after:.4})"
    );

    // 3. Shift + mouse wheel pans horizontally while preserving visible span.
    let span_before_pan = v1 - v0;
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, t, wheel_event(-2.0, egui::Modifiers::SHIFT)),
        surface,
        1.0 / 60.0,
    );
    let (p0, p1) = (
        editor.model().profiler.timeline.view_start,
        editor.model().profiler.timeline.view_end,
    );
    assert!(
        (p0 - v0).abs() > 1e-3,
        "Shift+Wheel must pan horizontally ({v0:.4} -> {p0:.4})"
    );
    assert!(((p1 - p0) - span_before_pan).abs() < 1e-3);

    // 4. Key `0` resets zoom back to full frame `[0.0, 1.0]`.
    t += 0.016;
    editor.step_ui_cpu(
        raw_input(
            surface,
            1.0,
            t,
            vec![egui::Event::Key {
                key: egui::Key::Num0,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        (
            editor.model().profiler.timeline.view_start,
            editor.model().profiler.timeline.view_end
        ),
        (0.0, 1.0)
    );

    // 5. Double-clicking "upload_bricks" (2..10 ms of 16 ms = 0.125..0.625) fits it with padding.
    t += 0.016;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);
    let span_rect = editor
        .model()
        .profiler
        .timeline
        .span_rect_by_name("upload_bricks")
        .expect("upload_bricks painted");
    click_at(&mut editor, surface, &mut t, span_rect.center());
    click_at(&mut editor, surface, &mut t, span_rect.center());
    let (f0, f1) = (
        editor.model().profiler.timeline.view_start,
        editor.model().profiler.timeline.view_end,
    );
    assert!(
        f0 > 0.05 && f0 <= 0.125 && (0.625..0.72).contains(&f1),
        "double-click must zoom-fit upload_bricks (0.125..0.625) with slight padding, got {f0:.3}..{f1:.3}"
    );
}

/// Plan 0171 Phase 4 UX: scope table rows carry puffin `file:line` source locations and
/// `% Parent`, and clicking the inline Copy button copies the scope name with toolbar feedback.
#[test]
fn profiler_tab_scope_location_metadata_and_copy_name_action() {
    use svet_editor::app::Layout;

    let surface = [1280, 800];
    let layout = Layout {
        dock: 360.0,
        ..Layout::default()
    };
    let mut editor = Editor::with_layout(DrilldownApp::new(None), layout);
    editor.init_layout_for(surface);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let mut t = 0.0;
    editor.step_ui_cpu(raw_input(surface, 1.0, t, Vec::new()), surface, 1.0 / 60.0);

    let row = editor
        .model()
        .profiler
        .table
        .last_visible_rows
        .iter()
        .find(|r| r.name == "upload_bricks")
        .expect("upload_bricks row painted")
        .clone();
    assert_eq!(
        row.location.as_deref(),
        Some("crates/svet-render/src/upload.rs:142")
    );
    // upload_bricks is 8 ms inside 10 ms parent `sync` -> 80.0% parent.
    assert!(
        row.pct_parent.is_some_and(|p| (p - 80.0).abs() < 1e-2),
        "expected ~80% parent, got {:?}",
        row.pct_parent
    );

    // Click the inline [cp] button on upload_bricks.
    click_at(&mut editor, surface, &mut t, row.copy_rect.center());
    assert_eq!(
        editor.model().profiler.last_copied_text.as_deref(),
        Some("upload_bricks")
    );
    assert_eq!(
        editor.model().profiler.last_copy_status.as_deref(),
        Some("Copied \"upload_bricks\"")
    );
}
