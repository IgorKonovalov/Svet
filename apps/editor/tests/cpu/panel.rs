//! The tree's rows to the settings panels (Plan 0118 Phase 2): a panel per group in the
//! tree's order, each entry drawn by its kind, a number bounded by its range, an unavailable
//! entry disabled with its reason, and the search across groups. CPU only, no window.

use svet_editor::line::{EntryRow, Kind, Line};
use svet_editor::ui::settings::{Widget, panels};

fn row(group: &str, label: &str, kind: Kind, words: &str, range: &str, needs: &str) -> EntryRow {
    EntryRow {
        group: group.into(),
        label: label.into(),
        kind,
        words: words.into(),
        keys: String::new(),
        range: range.into(),
        needs: (!needs.is_empty()).then(|| needs.into()),
        choices: Vec::new(),
        meta: String::new(),
    }
}

/// A fixture tree of 13 groups: in the first four one entry of each kind (a switch, a cycle,
/// a number, an action) and an unavailable one; in the rest one switch each.
fn fixture() -> Vec<EntryRow> {
    let mut t = vec![
        row("g0", "lamp", Kind::Flip, "lamp on", "", ""),
        row("g1", "look", Kind::Flip, "look face", "", ""),
        row(
            "g2",
            "dig radius",
            Kind::Number,
            "dig radius 0.5 m",
            "0.1 m..4 m",
            "",
        ),
        row("g3", "drop", Kind::Action, "drop", "", ""),
        row("g3", "trim", Kind::Number, "no audio", "", "needs --audio"),
    ];
    for g in 4..13 {
        t.push(row(
            &format!("g{g}"),
            &format!("s{g}"),
            Kind::Flip,
            "x off",
            "",
            "",
        ));
    }
    t.push(row(
        "g12",
        "lamp bounce",
        Kind::Flip,
        "lamp bounce on",
        "",
        "",
    ));
    t
}

#[test]
fn the_tree_becomes_panels_by_group() {
    let tree = fixture();
    let p = panels(&tree, "");
    let groups: Vec<&str> = p.iter().map(|p| p.group).collect();
    let want: Vec<String> = (0..13).map(|g| format!("g{g}")).collect();
    assert_eq!(groups, want);
    assert_eq!(p[0].items[0].widget, Widget::Check { on: true });
    assert_eq!(p[1].items[0].widget, Widget::Cycle);
    assert_eq!(
        p[2].items[0].widget,
        Widget::Number {
            value: Some(0.5),
            range: Some((0.1, 4.0))
        }
    );
    assert_eq!(p[3].items[0].widget, Widget::Action);
    let unavailable = &p[3].items[1];
    assert!(!unavailable.enabled);
    assert_eq!(unavailable.entry.needs.as_deref(), Some("needs --audio"));
    assert!(
        p.iter()
            .flat_map(|p| &p.items)
            .filter(|i| !i.enabled)
            .count()
            == 1
    );

    // `lam` across groups: the lamp in g0 and the lamp bounce in g12, in the tree's order.
    let found = panels(&tree, "LAM");
    let labels: Vec<(&str, &str)> = found
        .iter()
        .flat_map(|p| {
            p.items
                .iter()
                .map(move |i| (p.group, i.entry.label.as_str()))
        })
        .collect();
    assert_eq!(labels, [("g0", "lamp"), ("g12", "lamp bounce")]);
    // Every word must match: `lamp on` leaves both (`on` in their words), `lamp off` none.
    assert_eq!(panels(&tree, "lamp on").len(), 2);
    assert!(panels(&tree, "lamp off").is_empty());
}

/// Plan 0118 Phase 3: the readings keep each page's last whole answer, rows in order with
/// their colours, and `hello` names the pages to ask; the fixture's page names are made up,
/// the inspector reads them from the lines.
#[test]
fn the_readings_keep_each_pages_last_answer() {
    use svet_editor::line::{hello_pages, parse};
    use svet_editor::ui::readings::Readings;
    let hello = parse("ok\tsvet-inspect\t1\tflythrough\t0.0.0\tone,two");
    let Line::Ok(f) = &hello else {
        panic!("{hello:?}")
    };
    assert_eq!(hello_pages(f), ["one", "two"]);
    assert!(hello_pages(&["lamp".to_owned(), "lamp on".to_owned()]).is_empty());
    let mut r = Readings::default();
    for l in [
        "row\tone\t1\twhite\tfirst",
        "row\tone\t2\tyellow\tsecond",
        "end",
        "row\ttwo\t1\tred\tthird",
        "end",
    ] {
        r.take(&parse(l));
    }
    let one: Vec<(&str, &str)> = r
        .page("one")
        .iter()
        .map(|x| (x.color.as_str(), x.text.as_str()))
        .collect();
    assert_eq!(one, [("white", "first"), ("yellow", "second")]);
    assert_eq!(r.page("two")[0].text, "third");
    for l in ["row\tone\t1\tred\tanew", "end"] {
        r.take(&parse(l));
    }
    assert_eq!(r.page("one").len(), 1);
    assert_eq!(r.page("one")[0].text, "anew");
    assert_eq!(
        r.page("two").len(),
        1,
        "an answer for one page leaves the other's"
    );
    assert!(r.page("three").is_empty());
}

/// The link that records each line it hands on, to a session over a sink at a plain run's
/// start state (the session's `Host`, as the run is in the window).
#[cfg(feature = "flythrough")]
struct Seen {
    inner: svet_editor::link::Over<flythrough::inspect::Sink>,
    lines: Vec<String>,
}

#[cfg(feature = "flythrough")]
impl Seen {
    fn new() -> Self {
        let args = flythrough::cli::parse_args_from(Vec::<String>::new()).expect("parses");
        let (m, v) = flythrough::hud::menu::start_state(&args);
        Self {
            inner: svet_editor::link::Over::new(flythrough::inspect::Sink::new(m, v)),
            lines: Vec::new(),
        }
    }
}

#[cfg(feature = "flythrough")]
impl svet_editor::link::Link for Seen {
    fn send(&mut self, line: &str) -> Vec<String> {
        self.lines.push(line.to_owned());
        self.inner.send(line)
    }
}

/// An entry's words in `model`'s tree.
fn words(model: &svet_editor::ui::Model, label: &str) -> String {
    model
        .tree
        .entries
        .iter()
        .find(|e| e.label == label)
        .map(|e| e.words.clone())
        .expect("the tree has the entry")
}

/// Plan 0138 Phase 1: the panel model's click on `lamp` hands `flip<TAB>lamp` to the session;
/// the reply is `ok` with the lamp's new words, the tree takes them, and `get<TAB>lamp` then
/// reads `on`. A plain run starts with the lamp off.
#[cfg(feature = "flythrough")]
#[test]
fn a_panel_flip_is_the_menus_enter() {
    use svet_editor::link::Link;
    let mut link = Seen::new();
    let mut model = svet_editor::ui::Model::default();
    model.refresh(&mut link);
    assert_eq!(words(&model, "lamp"), "lamp off");
    let asked = link.lines.len();
    let reply = model.click("lamp", &mut link).expect("a lamp entry");
    assert_eq!(&link.lines[asked..], ["flip\tlamp"]);
    assert_eq!(reply, ["ok\tlamp\tlamp on"]);
    assert_eq!(words(&model, "lamp"), "lamp on");
    assert_eq!(link.send("get\tlamp"), ["value\tlamp\tlamp on"]);
    assert!(model.click("no such entry", &mut link).is_none());
    assert_eq!(link.lines.len(), asked + 2, "a miss sends nothing");
}

/// Plan 0138 Phase 2: a number field typed to `0.7` hands `set<TAB>dig radius<TAB>0.7`; the
/// reply is `ok` with the new words and `get` reads `0.7 m`. A value outside the range answers
/// `err` naming the range, which the panel shows, and the entry keeps its value.
#[cfg(feature = "flythrough")]
#[test]
fn a_typed_number_is_the_entrys_set() {
    use svet_editor::link::Link;
    let mut link = Seen::new();
    let mut model = svet_editor::ui::Model::default();
    model.refresh(&mut link);
    let reply = model
        .type_number("dig radius", "0.7", &mut link)
        .expect("a dig radius entry");
    assert_eq!(
        link.lines.last().map(String::as_str),
        Some("set\tdig radius\t0.7")
    );
    assert_eq!(reply, ["ok\tdig radius\tdig radius 0.7 m"]);
    assert_eq!(words(&model, "dig radius"), "dig radius 0.7 m");
    assert_eq!(
        link.send("get\tdig radius"),
        ["value\tdig radius\tdig radius 0.7 m"]
    );
    let range = model
        .tree
        .entries
        .iter()
        .find(|e| e.label == "dig radius")
        .map(|e| e.range.clone())
        .expect("a range");
    let out = model
        .type_number("dig radius", "90", &mut link)
        .expect("a dig radius entry");
    assert_eq!(out, [format!("err\t3\tout of range: {range}")]);
    assert_eq!(
        model.last_err.as_deref(),
        Some(format!("set\tdig radius\t90: field 3: out of range: {range}").as_str())
    );
    assert_eq!(
        link.send("get\tdig radius"),
        ["value\tdig radius\tdig radius 0.7 m"]
    );
}

/// Plan 0138 Phase 3: a click's line and its reply are the console's last two rows, and the
/// panels' own refresh (`tree`, `scene`, the pages) leaves the console alone.
#[cfg(feature = "flythrough")]
#[test]
fn the_console_shows_what_the_panel_sent() {
    let mut link = Seen::new();
    let mut model = svet_editor::ui::Model::default();
    model.refresh(&mut link);
    assert!(model.console.is_empty(), "{:?}", model.console);
    assert!(!model.pages.is_empty(), "hello named the pages");
    model.click("lamp", &mut link).expect("a lamp entry");
    model.refresh(&mut link);
    assert_eq!(model.console, ["> flip\tlamp", "ok\tlamp\tlamp on"]);
}

/// Plan 0138 Phase 3: `flip<TAB>lamp` typed in the console and the panel's click on `lamp` hand
/// the session the same line, and two runs from one start read the same `get` after them.
#[cfg(feature = "flythrough")]
#[test]
fn a_typed_line_is_a_panel_click() {
    use svet_editor::link::Link;
    let (mut typed, mut clicked) = (Seen::new(), Seen::new());
    let (mut a, mut b) = (
        svet_editor::ui::Model::default(),
        svet_editor::ui::Model::default(),
    );
    a.refresh(&mut typed);
    b.refresh(&mut clicked);
    let line = format!("{}lamp", a.tab("flip"));
    assert_eq!(line, "flip\tlamp", "a tab after the verb breaks the field");
    let ra = a.send(&line, &mut typed);
    let rb = b.click("lamp", &mut clicked).expect("a lamp entry");
    assert_eq!(ra, rb);
    assert_eq!(typed.lines.last(), clicked.lines.last());
    assert_eq!(typed.send("get\tlamp"), clicked.send("get\tlamp"));
    assert_eq!(typed.send("get\tlamp"), ["value\tlamp\tlamp on"]);
}

/// Plan 0138 Phase 3: the console completes a line's last field from the tree's labels: `la`
/// offers `lamp` and `lamp bounce` and nothing the tree lacks; the verb is not completed.
#[test]
fn completion_is_the_trees_labels() {
    let mut model = svet_editor::ui::Model::default();
    model.tree.entries = fixture();
    assert_eq!(model.complete("flip\tla"), ["lamp", "lamp bounce"]);
    assert_eq!(model.complete("flip\tlook"), ["look"]);
    assert!(model.complete("flip\tzz").is_empty());
    assert_eq!(model.tab("flip\tlo"), "flip\tlook");
    assert_eq!(model.tab("flip\tla"), "flip\tlamp");
    assert_eq!(model.tab("flip\tlook"), "flip\tlook\t");
    assert_eq!(
        svet_editor::ui::Model::completed("flip\tla", "lamp bounce"),
        "flip\tlamp bounce"
    );
}

/// The scene's rect the panels leave in a `screen` window at one pixel per point.
fn scene_rect(chrome: &mut svet_editor::chrome::Chrome, screen: [u32; 2]) -> [u32; 4] {
    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(screen[0] as f32, screen[1] as f32),
        )),
        ..Default::default()
    };
    let mut px = [0; 4];
    let mut full = ctx.run_ui(raw, |ui| px = chrome.panels(ui, None, screen).1);
    full.textures_delta.clear();
    px
}

/// Plan 0138 Phase 4: with `F11` the scene's rect, which the editor sizes the run's target to,
/// is the whole window; `F11` again gives the panels their room back.
#[test]
fn the_maximized_view_is_the_window() {
    let mut chrome = svet_editor::chrome::Chrome::default();
    let screen = [1280, 720];
    let framed = scene_rect(&mut chrome, screen);
    assert!(framed[2] < 1280 && framed[3] < 720, "{framed:?}");
    chrome.toggle_full();
    assert_eq!(scene_rect(&mut chrome, screen), [0, 0, 1280, 720]);
    chrome.toggle_full();
    assert_eq!(scene_rect(&mut chrome, screen), framed);
}

/// Plan 0138 Phase 6: every entry a plain run's `tree` answers is drawn by an inspector state
/// reachable from the hierarchy (a node selected, then one of its groups opened from the
/// group row) and by the search (its label typed). Selecting a node opens its first group.
#[cfg(feature = "flythrough")]
#[test]
fn the_panels_cover_the_tree() {
    let mut link = Seen::new();
    let mut model = svet_editor::ui::Model::default();
    model.refresh(&mut link);
    assert!(!model.tree.entries.is_empty() && !model.tree.nodes.is_empty());
    let all: Vec<String> = model.tree.entries.iter().map(|e| e.label.clone()).collect();

    let mut from_hierarchy = std::collections::BTreeSet::new();
    let nodes: Vec<(String, Vec<String>)> = model
        .tree
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.groups.clone()))
        .collect();
    for (id, groups) in &nodes {
        model.search = "stale".to_owned();
        model.select(id);
        if let Some(first) = groups.first() {
            assert_eq!(
                model.group.as_deref(),
                Some(first.as_str()),
                "{id} opens its first"
            );
            assert!(model.search.is_empty(), "selecting {id} empties the search");
            let shown = model.shown();
            assert_eq!(shown.len(), 1);
            assert_eq!(shown[0].group, first, "{id} shows its first group");
        }
        for g in groups {
            model.group = Some(g.clone());
            for p in model.shown() {
                assert_eq!(p.group, g, "the open group is the one shown");
                from_hierarchy.extend(p.items.iter().map(|i| i.entry.label.clone()));
            }
        }
    }
    let missed: Vec<&String> = all
        .iter()
        .filter(|l| !from_hierarchy.contains(*l))
        .collect();
    assert!(
        missed.is_empty(),
        "not reachable from the hierarchy: {missed:?}"
    );

    for label in &all {
        model.search = label.clone();
        let found = model
            .shown()
            .iter()
            .flat_map(|p| &p.items)
            .any(|i| &i.entry.label == label);
        assert!(found, "the search for {label:?} draws it");
    }
}

/// Plan 0138 Phase 6: the inspector holds its width with a plain run's tree in it, every group
/// open in turn and the search over all of them: in `gpu_editor`'s layout (640 x 360, a
/// 24-point bar, a 120-point status bar, a 256-point inspector) the scene's rect stays
/// `[0, 24, 384, 216]`, so no row pushes the panel past the window's edge.
#[cfg(feature = "flythrough")]
#[test]
fn a_full_inspector_keeps_its_width() {
    use svet_editor::chrome::{Chrome, Layout};
    let layout = Layout {
        top: 24.0,
        tools: 0.0,
        bottom: 120.0,
        dock: 0.0,
        left: 0.0,
        right: 256.0,
        resizable: false,
    };
    let mut chrome = Chrome {
        layout,
        ..Chrome::default()
    };
    let screen = [640, 360];
    assert_eq!(scene_rect(&mut chrome, screen), [0, 24, 384, 216]);
    chrome.model.refresh(&mut Seen::new());
    let groups: Vec<String> = panels(&chrome.model.tree.entries, "")
        .iter()
        .map(|p| p.group.to_owned())
        .collect();
    assert!(groups.len() > 1);
    for g in groups {
        chrome.model.group = Some(g.clone());
        assert_eq!(scene_rect(&mut chrome, screen), [0, 24, 384, 216], "{g}");
    }
    chrome.model.search = "a".to_owned();
    assert_eq!(
        scene_rect(&mut chrome, screen),
        [0, 24, 384, 216],
        "searching"
    );
}

/// `first_number` and `range_of` parse scientific notation without splitting exponents or
/// consuming non-exponent letters and `..` range separators.
#[test]
fn first_number_parses_scientific_notation() {
    use svet_editor::ui::settings::{first_number, range_of};
    assert_eq!(first_number("bias 1e-3"), Some(1e-3));
    assert_eq!(first_number("-2.5E+4"), Some(-2.5e4));
    assert_eq!(first_number("exposure +0.58 EV"), Some(0.58));
    assert_eq!(first_number("scale 10em"), Some(10.0));
    assert_eq!(first_number("no audio"), None);
    assert_eq!(first_number("nan inf -inf"), None);
    assert_eq!(range_of("1e-3 m..2.5E+4 m"), Some((1e-3, 2.5e4)));
    assert_eq!(range_of("0.1..4"), Some((0.1, 4.0)));
}

/// Plan 0152 Phase 3: an external game embeds `svet_editor::app::Editor<A>` over its own
/// `InspectApp` + `svet_runtime::inspect::Host` without linking `flythrough`.
#[test]
fn external_inspect_app_embeds_editor_without_flythrough() {
    use svet_app::{App, Flow, Gpu, Input};
    use svet_editor::app::{Editor, InspectApp};
    use svet_editor::link::{Link, Over};
    use svet_render::wgpu;
    use svet_runtime::inspect::{Glance, Hello, Hold, Host, Roles, Session, err};

    #[derive(Default)]
    struct GameHost {
        torch: bool,
        paused: bool,
        tick: u64,
    }

    impl Host for GameHost {
        fn hello(&self) -> Hello {
            Hello {
                app: "external-game",
                label: "external-game",
                version: "0.1.0",
                pages: &["notice"],
            }
        }

        fn tree(&mut self, out: &mut Vec<String>) {
            let state = if self.torch { "on" } else { "off" };
            out.push(format!("entry\tgear\ttorch\tflip\ttorch {state}\tF\t-\t-"));
        }

        fn flip(&mut self, label: Option<&str>) -> String {
            if label == Some("torch") {
                self.torch = !self.torch;
                let state = if self.torch { "on" } else { "off" };
                format!("ok\ttorch\ttorch {state}")
            } else {
                err(2, "unknown entry")
            }
        }

        fn hold(&mut self, hold: Hold) -> (bool, u64) {
            self.paused = hold != Hold::Play;
            self.tick += u64::from(hold == Hold::Step);
            (self.paused, self.tick)
        }
    }

    #[derive(Default)]
    struct GameApp {
        host: GameHost,
    }

    impl App for GameApp {
        fn init(&mut self, _gpu: &Gpu) {}

        fn frame(
            &mut self,
            _gpu: &Gpu,
            _input: &Input,
            _dt: f32,
            _surface: &wgpu::TextureView,
        ) -> Flow {
            Flow::Continue
        }
    }

    impl InspectApp for GameApp {
        fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>) {
            session.handle(line, &mut self.host, out);
        }

        fn glance(&self, dt: f32) -> Option<Glance> {
            Some(Glance {
                frame_ms: dt * 1e3,
                main_ms: 1.0,
                bake_ms: None,
                gpu_ms: None,
            })
        }

        fn held(&self) -> Option<(bool, u64)> {
            Some((self.host.paused, self.host.tick))
        }

        fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
            Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
        }

        fn notice(&self) -> Option<&str> {
            None
        }

        fn roles(&self) -> Roles {
            Roles {
                toolbar: &["torch"],
                wheel: &[],
                menus: &[("Run", &[])],
                placement: &[],
                fixed_keys: &[("F", "toggle torch")],
                sim_group: None,
                belt_toggle: None,
                time_entry: None,
            }
        }
    }

    // Construct `Editor<GameApp>` directly without `flythrough`.
    let editor = Editor::new(GameApp::default());
    assert!(!editor.view_has_input());

    // Drive `svet_editor::ui::Model` over `Over<GameHost>`.
    let mut link = Over::new(GameHost::default());
    let mut model = svet_editor::ui::Model::default();
    model.refresh(&mut link);
    assert_eq!(words(&model, "torch"), "torch off");
    let reply = model.click("torch", &mut link).expect("torch entry");
    assert_eq!(reply, ["ok\ttorch\ttorch on"]);
    assert_eq!(words(&model, "torch"), "torch on");
    assert_eq!(link.send("pause"), ["ok\tpaused\t0"]);
    assert_eq!(link.send("step"), ["ok\tpaused\t1"]);
}

/// Minimal headless `InspectApp` used by CPU-only editor interaction and layout tests.
#[derive(Default)]
struct StubInspectApp;

impl svet_app::App for StubInspectApp {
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

impl svet_editor::app::InspectApp for StubInspectApp {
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
        Some((true, 0))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }
}

fn raw_input(screen_px: [u32; 2], ppp: f32, time: f64, events: Vec<egui::Event>) -> egui::RawInput {
    let mut raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(screen_px[0] as f32 / ppp, screen_px[1] as f32 / ppp),
        )),
        time: Some(time),
        events,
        ..Default::default()
    };
    raw.viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(ppp);
    raw
}

/// Plan 0169 Phase 1: HiDPI `ppp = 2.0` `init` matches Frame 1's `scene_px` with zero Frame-1
/// target reallocation.
#[test]
fn hidpi_init_matches_frame_one_without_reallocation() {
    use svet_editor::app::Editor;

    let hidpi_surface = [2560, 1440];
    let mut hidpi_editor = Editor::new(StubInspectApp);
    hidpi_editor.set_scale_factor(2.0);
    let init_size = hidpi_editor.init_layout_for(hidpi_surface);
    let frame1_resize = hidpi_editor.step_ui_cpu(
        raw_input(hidpi_surface, 2.0, 0.0, Vec::new()),
        hidpi_surface,
        1.0 / 60.0,
    );
    let rect = hidpi_editor.scene_rect();
    assert_eq!(
        [rect[2], rect[3]],
        init_size,
        "HiDPI ppp=2.0 init size must match Frame 1 scene_px (full rect={rect:?})"
    );
    assert_eq!(
        frame1_resize, None,
        "HiDPI ppp=2.0 Frame 1 must perform zero target reallocation"
    );
}

/// Plan 0169 Phase 1: a 20-step simulated splitter drag triggers `0` `InspectApp::resized`
/// calls mid-drag and exactly `1` call on mouse release, while UV-cropping the held target.
#[test]
fn splitter_drag_defers_resize_until_release_and_uv_crops() {
    use svet_editor::app::Editor;
    use svet_editor::ui::overlay::viewport_uv_crop;

    let surface = [1280, 720];
    let mut editor = Editor::new(StubInspectApp);
    let start_size = editor.init_layout_for(surface);
    // Warm up one frame so egui populates panel rects and resize handles.
    assert_eq!(
        editor.step_ui_cpu(
            raw_input(surface, 1.0, 0.0, Vec::new()),
            surface,
            1.0 / 60.0
        ),
        None
    );
    let initial_rect = editor.scene_rect();
    assert_eq!([initial_rect[2], initial_rect[3]], start_size);

    let splitter_x = (initial_rect[0] + initial_rect[2]) as f32;
    let splitter_y = (initial_rect[1] + initial_rect[3] / 2) as f32;

    // Hover and press primary button on the right inspector's resize handle.
    let mut time = 0.016;
    let _ = editor.step_ui_cpu(
        raw_input(
            surface,
            1.0,
            time,
            vec![egui::Event::PointerMoved(egui::pos2(
                splitter_x, splitter_y,
            ))],
        ),
        surface,
        1.0 / 60.0,
    );
    time += 0.016;
    let mut resized_calls = 0usize;
    if editor
        .step_ui_cpu(
            raw_input(
                surface,
                1.0,
                time,
                vec![egui::Event::PointerButton {
                    pos: egui::pos2(splitter_x, splitter_y),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
            ),
            surface,
            1.0 / 60.0,
        )
        .is_some()
    {
        resized_calls += 1;
    }

    // 20 drag steps moving the inspector edge left (shrinking the viewport width).
    // Step 1 crosses egui's 6 pt click-vs-drag threshold (`max_click_dist`) so every step drags.
    let mut saw_width_change = false;
    let mut last_x = splitter_x;
    for step in 1..=20 {
        time += 0.016;
        last_x -= if step == 1 { 8.0 } else { 4.0 };
        let resize = editor.step_ui_cpu(
            raw_input(
                surface,
                1.0,
                time,
                vec![egui::Event::PointerMoved(egui::pos2(last_x, splitter_y))],
            ),
            surface,
            1.0 / 60.0,
        );
        assert!(
            editor.splitter_dragging(),
            "splitter drag must stay active on step {step}"
        );
        if resize.is_some() {
            resized_calls += 1;
        }
        let cur = editor.scene_rect();
        if cur[2] < initial_rect[2] {
            saw_width_change = true;
            // Verify UV-crop crops 1:1 horizontally without backdrop when shrinking.
            let r = egui::Rect::from_min_size(
                egui::pos2(cur[0] as f32, cur[1] as f32),
                egui::vec2(cur[2] as f32, cur[3] as f32),
            );
            let (draw_rect, uv, backdrop) = viewport_uv_crop(r, cur, 1.0, start_size);
            assert_eq!(draw_rect, r);
            assert!(uv.max.x < 1.0 && (uv.max.y - 1.0).abs() < 1e-6);
            assert!(!backdrop);
        }
    }
    assert!(saw_width_change, "simulated drag must move the splitter");
    assert_eq!(
        resized_calls, 0,
        "20-step splitter drag must trigger 0 resized calls mid-drag"
    );
    assert_eq!(
        editor.run_size(),
        start_size,
        "held offscreen target must keep start_size until drag release"
    );

    // Expanding beyond held texture size uses 1:1 draw_rect with backdrop.
    let expanded_px = [
        initial_rect[0],
        initial_rect[1],
        start_size[0] + 64,
        start_size[1],
    ];
    let expanded_r = egui::Rect::from_min_size(
        egui::pos2(expanded_px[0] as f32, expanded_px[1] as f32),
        egui::vec2(expanded_px[2] as f32, expanded_px[3] as f32),
    );
    let (draw_rect, uv, backdrop) = viewport_uv_crop(expanded_r, expanded_px, 1.0, start_size);
    assert!(backdrop);
    assert!((draw_rect.width() - start_size[0] as f32).abs() < 1e-4);
    assert!((uv.max.x - 1.0).abs() < 1e-6);

    // Release primary button: triggers exactly 1 resize to the final settled rect.
    time += 0.016;
    let release_resize = editor.step_ui_cpu(
        raw_input(
            surface,
            1.0,
            time,
            vec![egui::Event::PointerButton {
                pos: egui::pos2(last_x, splitter_y),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ),
        surface,
        1.0 / 60.0,
    );
    if release_resize.is_some() {
        resized_calls += 1;
    }
    assert!(!editor.splitter_dragging());
    assert_eq!(
        resized_calls, 1,
        "releasing the splitter drag must trigger exactly 1 resize"
    );
    let final_rect = editor.scene_rect();
    assert_eq!(release_resize, Some([final_rect[2], final_rect[3]]));
    assert_eq!(editor.run_size(), [final_rect[2], final_rect[3]]);
    assert!(final_rect[2] < initial_rect[2]);
}

/// Plan 0169 Phase 1: `svet-editor` defaults active frames to `Pacing::Compositor` unless
/// `--pace` overrides it on the command line.
#[cfg(feature = "flythrough")]
#[test]
fn editor_defaults_to_compositor_pacing_unless_flag_overrides() {
    let args = flythrough::cli::parse_args_from(Vec::<String>::new()).expect("parses");
    let mut fly =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    assert_eq!(fly.pacing(), svet_app::Pacing::Unthrottled);
    fly.set_default_pace(svet_app::Pacing::Compositor);
    assert_eq!(fly.pacing(), svet_app::Pacing::Compositor);

    let explicit_free =
        flythrough::cli::parse_args_from(["--pace", "free"].map(String::from).to_vec())
            .expect("parses");
    let mut fly_free = flythrough::setup::flythrough(flythrough::app::start_clock(), explicit_free)
        .expect("flythrough");
    fly_free.set_default_pace(svet_app::Pacing::Compositor);
    assert_eq!(fly_free.pacing(), svet_app::Pacing::Unthrottled);
}

/// Helper verifying `F11` maximized view focus rules: auto-lock on entry, `Tab` stays locked,
/// `Esc` exits maximized cleanly restoring chrome & `Cursor::Free`, and `F11` toggles out cleanly.
fn assert_f11_maximized_focus_rules(editor: &mut svet_editor::app::Editor<StubInspectApp>) {
    use svet_app::winit::event::ElementState;
    use svet_app::winit::keyboard::KeyCode;
    use svet_app::{App, Cursor};
    use svet_editor::app::ViewportEvent;
    use svet_editor::chrome::ViewInput;

    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::F11,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert!(editor.is_full());
    assert_eq!(editor.cursor(), Cursor::Grabbed);
    assert_eq!(editor.view_input(), ViewInput::Latched);

    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::Tab,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert!(editor.is_full(), "Tab must not exit F11 maximized view");
    assert_eq!(
        editor.cursor(),
        Cursor::Grabbed,
        "Tab must not unfocus engine while in F11 maximized view"
    );

    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::Escape,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert!(!editor.is_full(), "Esc must exit F11 maximized view");
    assert_eq!(
        editor.cursor(),
        Cursor::Free,
        "exiting F11 via Esc must restore Cursor::Free"
    );

    editor.handle_viewport_event(ViewportEvent::Key {
        code: KeyCode::F11,
        state: ElementState::Pressed,
    });
    assert!(editor.is_full() && editor.cursor() == Cursor::Grabbed);
    editor.handle_viewport_event(ViewportEvent::Key {
        code: KeyCode::F11,
        state: ElementState::Pressed,
    });
    assert!(!editor.is_full() && editor.cursor() == Cursor::Free);
}

/// Helper verifying `egui` panels and resizable splitter seams never trigger viewport LMB focus.
fn assert_panels_and_splitters_immune_to_lmb(
    editor: &mut svet_editor::app::Editor<StubInspectApp>,
    surface: [u32; 2],
    [sx, sy, sw, sh]: [u32; 4],
    center: egui::Pos2,
) {
    use svet_app::winit::event::{ElementState, MouseButton};
    use svet_app::{App, Cursor};
    use svet_editor::app::ViewportEvent;

    let immune_points = [
        ("top menu/toolbar", egui::pos2(100.0, 12.0)),
        (
            "inspector panel",
            egui::pos2(surface[0] as f32 - 40.0, center.y),
        ),
        ("hierarchy panel", egui::pos2(40.0, center.y)),
        ("left splitter seam", egui::pos2(sx as f32 + 2.0, center.y)),
        (
            "right splitter seam",
            egui::pos2((sx + sw) as f32 - 2.0, center.y),
        ),
        (
            "bottom splitter seam",
            egui::pos2(center.x, (sy + sh) as f32 - 2.0),
        ),
    ];
    for (name, pt) in immune_points {
        editor.handle_viewport_event(ViewportEvent::CursorMoved(pt));
        assert_eq!(
            editor.handle_viewport_event(ViewportEvent::MouseButton {
                button: MouseButton::Left,
                state: ElementState::Pressed,
            }),
            None,
            "{name} LMB must go to egui, not viewport focus"
        );
        assert_eq!(
            editor.cursor(),
            Cursor::Free,
            "{name} LMB must keep cursor free"
        );
        assert!(!editor.view_has_input());
        let _ = editor.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Left,
            state: ElementState::Released,
        });
    }
}

/// Plan 0169 Phases 2 & 4b:
/// - LMB click inside the bare 3D viewport focuses & grabs (`Cursor::Grabbed`, `ViewInput::Latched`),
///   consuming the focus-entry click while forwarding `WASD`/mouse until `Esc` or `Tab` frees.
/// - RMB hold inside the bare viewport temporarily flies (`ViewInput::RmbFly`) until release;
///   MMB hold pans (`ViewInput::MmbPan`) until release; `Tab` also latches hands-free flight.
/// - Panel splitters (including their inner seam margin), `egui` panels, and viewport overlay
///   controls are strictly immune to viewport focus/grab on LMB/RMB.
/// - `F11` maximized view automatically locks focus, ignores `Tab` unfocus, and exits cleanly
///   on `Esc` (or `F11`) restoring chrome and `Cursor::Free`.
#[test]
fn viewport_lmb_focus_rmb_hold_f11_lock_and_splitter_immunity() {
    use svet_app::winit::event::{ElementState, MouseButton};
    use svet_app::winit::keyboard::KeyCode;
    use svet_app::{App, Cursor};
    use svet_editor::app::{Editor, ViewportEvent};
    use svet_editor::chrome::ViewInput;

    let surface = [1280, 720];
    let mut editor = Editor::new(StubInspectApp);
    editor.init_layout_for(surface);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    let rect @ [sx, sy, sw, sh] = editor.scene_rect();
    let center = egui::pos2(sx as f32 + sw as f32 * 0.5, sy as f32 + sh as f32 * 0.5);

    assert_eq!(editor.cursor(), Cursor::Free);
    assert_panels_and_splitters_immune_to_lmb(&mut editor, surface, rect, center);

    // LMB inside bare 3D viewport focuses & grabs engine, consuming the entry click; Esc frees.
    editor.handle_viewport_event(ViewportEvent::CursorMoved(center));
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Left,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert_eq!(editor.cursor(), Cursor::Grabbed);
    assert_eq!(editor.view_input(), ViewInput::Latched);
    assert!(editor.view_has_input());
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::KeyW,
            state: ElementState::Pressed,
        }),
        Some(false)
    );
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::Escape,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert_eq!(editor.cursor(), Cursor::Free);

    // LMB again focuses & grabs, Tab releases back to Cursor::Free.
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Left,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert_eq!(editor.cursor(), Cursor::Grabbed);
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::Tab,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert_eq!(editor.cursor(), Cursor::Free);

    // RMB press inside bare scene_rect grabs cursor and forwards WASD/QE until release.
    let consumed = editor.handle_viewport_event(ViewportEvent::MouseButton {
        button: MouseButton::Right,
        state: ElementState::Pressed,
    });
    assert_eq!(consumed, Some(false));
    assert_eq!(editor.cursor(), Cursor::Grabbed);
    assert_eq!(editor.view_input(), ViewInput::RmbFly);
    for key in [
        KeyCode::KeyW,
        KeyCode::KeyA,
        KeyCode::KeyS,
        KeyCode::KeyD,
        KeyCode::KeyQ,
        KeyCode::KeyE,
    ] {
        assert_eq!(
            editor.handle_viewport_event(ViewportEvent::Key {
                code: key,
                state: ElementState::Pressed,
            }),
            Some(false)
        );
    }
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Right,
            state: ElementState::Released,
        }),
        Some(true)
    );
    assert_eq!(editor.cursor(), Cursor::Free);
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::KeyW,
            state: ElementState::Pressed,
        }),
        None
    );

    // Middle-button press pans until release.
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Middle,
            state: ElementState::Pressed,
        }),
        Some(false)
    );
    assert_eq!(editor.cursor(), Cursor::Grabbed);
    assert_eq!(editor.view_input(), ViewInput::MmbPan);
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::MouseButton {
            button: MouseButton::Middle,
            state: ElementState::Released,
        }),
        Some(true)
    );
    assert_eq!(editor.cursor(), Cursor::Free);

    // Tab latches Cursor::Grabbed until Esc outside F11.
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::Tab,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert_eq!(editor.cursor(), Cursor::Grabbed);
    assert_eq!(editor.view_input(), ViewInput::Latched);
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::Key {
            code: KeyCode::Escape,
            state: ElementState::Pressed,
        }),
        Some(true)
    );
    assert_eq!(editor.cursor(), Cursor::Free);

    assert_f11_maximized_focus_rules(&mut editor);
}

/// Counting `InspectApp` recording every protocol query for dirty-refresh assertions.
struct CountingInspectApp {
    state_gen: u64,
    queries: Vec<String>,
}

impl svet_app::App for CountingInspectApp {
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

impl svet_editor::app::InspectApp for CountingInspectApp {
    fn inspect_line(
        &mut self,
        _session: &mut svet_runtime::inspect::Session,
        line: &str,
        out: &mut Vec<String>,
    ) {
        self.queries.push(line.to_owned());
        if line.starts_with("hello") {
            out.push("ok\tsvet-inspect\t1\tcounting\t0.1.0\tplace,perf,light".to_owned());
        } else if line == "tree" {
            out.push("entry\tg0\tlamp\tflip\tlamp off\tL\t-\t-".to_owned());
            out.push("end".to_owned());
        } else if line == "scene" {
            out.push("node\trun\t-\trun\trun\tg0".to_owned());
            out.push("end".to_owned());
        } else if line == "files" {
            out.push("end".to_owned());
        } else if let Some(page) = line.strip_prefix("rows\t") {
            out.push(format!("row\t{page}\t1\twhite\tok"));
            out.push("end".to_owned());
        }
    }

    fn glance(&self, _dt: f32) -> Option<svet_runtime::inspect::Glance> {
        None
    }

    fn held(&self) -> Option<(bool, u64)> {
        Some((true, 0))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }

    fn state_generation(&self) -> u64 {
        self.state_gen
    }
}

/// Plan 0169 Phase 2: 120 idle frames with `Readings` closed issue `0` `rows\t*` protocol queries
/// and `0` redundant `tree` re-parses when no host state changed; bumping `state_generation()`
/// refreshes `tree`/`scene` once, and opening `Readings` polls `rows\t*`.
#[test]
fn dirty_driven_refresh_skips_rows_and_redundant_tree_on_idle_frames() {
    use svet_editor::app::Editor;
    use svet_editor::ui::bottom::Tab;

    let surface = [1280, 720];
    let mut editor = Editor::new(CountingInspectApp {
        state_gen: 1,
        queries: Vec::new(),
    });
    editor.init_layout_for(surface);

    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.model().bottom.tab, Tab::Project);
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.as_str() == "tree")
            .count(),
        1
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.starts_with("rows\t"))
            .count(),
        0
    );

    editor.app_mut().queries.clear();
    for frame in 1..=120u32 {
        editor.step_ui_cpu(
            raw_input(surface, 1.0, f64::from(frame) / 60.0, Vec::new()),
            surface,
            1.0 / 60.0,
        );
    }
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.starts_with("rows\t"))
            .count(),
        0,
        "120 idle frames with Readings closed must issue 0 rows queries: {:?}",
        editor.app().queries
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.as_str() == "tree")
            .count(),
        0,
        "120 idle frames with unchanged state_generation must issue 0 redundant tree parses: {:?}",
        editor.app().queries
    );

    editor.app_mut().state_gen = 2;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 121.0 / 60.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.as_str() == "tree")
            .count(),
        1
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.starts_with("rows\t"))
            .count(),
        0
    );

    editor.model_mut().bottom.tab = Tab::Readings;
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 122.0 / 60.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(
        editor
            .app()
            .queries
            .iter()
            .filter(|q| q.starts_with("rows\t"))
            .count(),
        3
    );
}

/// Plan 0169 Phase 3: `Editor::new` calls `InspectApp::set_embedded(true)`, viewport pills draw
/// top-left toolbar, top-right timing pill + axis gizmo and bottom wheel bar without overlapping,
/// and `F11` hides all panels and viewport pills.
#[test]
fn embedded_flag_viewport_pills_and_pure_f11() {
    use svet_app::{App, Flow, Gpu, Input};
    use svet_editor::app::{Editor, InspectApp};
    use svet_runtime::inspect::{Glance, Roles, Session};

    struct PillApp {
        embedded: bool,
    }

    impl App for PillApp {
        fn init(&mut self, _gpu: &Gpu) {}
        fn frame(
            &mut self,
            _gpu: &Gpu,
            _input: &Input,
            _dt: f32,
            _surface: &svet_render::wgpu::TextureView,
        ) -> Flow {
            Flow::Continue
        }
    }

    impl InspectApp for PillApp {
        fn inspect_line(&mut self, _session: &mut Session, line: &str, out: &mut Vec<String>) {
            if line.starts_with("hello") {
                out.push("ok\tsvet-inspect\t1\tpill-app\t0.1.0\t".to_owned());
            } else if line == "tree" {
                out.push("entry\tg0\tmode\tflip\tmode A\tM\t-\t-".to_owned());
                out.push("entry\tg0\tslot next\taction\tslot +\t-\t-\t-".to_owned());
                out.push("end".to_owned());
            } else if line == "scene" || line == "files" {
                out.push("end".to_owned());
            }
        }

        fn glance(&self, _dt: f32) -> Option<Glance> {
            Some(Glance {
                frame_ms: 16.6,
                main_ms: 1.4,
                bake_ms: Some(0.3),
                gpu_ms: Some(2.8),
            })
        }

        fn held(&self) -> Option<(bool, u64)> {
            Some((true, 0))
        }

        fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
            Some([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
        }

        fn notice(&self) -> Option<&str> {
            None
        }

        fn roles(&self) -> Roles {
            Roles {
                toolbar: &["mode"],
                wheel: &["slot next"],
                menus: &[],
                placement: &[],
                fixed_keys: &[],
                sim_group: None,
                belt_toggle: None,
                time_entry: None,
            }
        }

        fn set_embedded(&mut self, embedded: bool) {
            self.embedded = embedded;
        }
    }

    let surface = [1280, 720];
    let mut editor = Editor::new(PillApp { embedded: false });
    assert!(
        editor.app().embedded,
        "Editor::new must call set_embedded(true)"
    );
    editor.init_layout_for(surface);
    // Frame 0 refreshes tree; Frame 1 draws the 1 idle viewport pill (top-right timing;
    // bottom belt pill was removed in Plan 0170 Phase 3 in favour of the contextual placement bar).
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.02, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.pill_rects().len(), 1);
    assert!(editor.timing_pill_rect().is_some());
    assert!(editor.gizmo_rect().is_some());
    // Ensure no two viewport pills overlap, and clicking any pill never focuses/grabs viewport.
    let pills = editor.pill_rects().to_vec();
    for i in 0..pills.len() {
        for j in (i + 1)..pills.len() {
            assert!(
                !pills[i].intersects(pills[j]),
                "viewport pills {i} and {j} must not overlap: {:?} vs {:?}",
                pills[i],
                pills[j]
            );
        }
        editor.handle_viewport_event(svet_editor::app::ViewportEvent::CursorMoved(
            pills[i].center(),
        ));
        assert_eq!(
            editor.handle_viewport_event(svet_editor::app::ViewportEvent::MouseButton {
                button: svet_app::winit::event::MouseButton::Left,
                state: svet_app::winit::event::ElementState::Pressed,
            }),
            None,
            "clicking viewport pill {i} must not hijack viewport focus"
        );
        assert_eq!(editor.cursor(), svet_app::Cursor::Free);
    }

    // F11 hides all side panels AND all viewport pills + gizmo, and locks engine focus.
    editor.toggle_full();
    assert_eq!(editor.cursor(), svet_app::Cursor::Grabbed);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.04, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.scene_rect(), [0, 0, 1280, 720]);
    assert!(editor.pill_rects().is_empty());
    assert!(editor.timing_pill_rect().is_none());
    assert!(editor.gizmo_rect().is_none());

    // Restoring F11 brings panels and pills back with a free cursor.
    editor.toggle_full();
    assert_eq!(editor.cursor(), svet_app::Cursor::Free);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.06, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    assert_eq!(editor.pill_rects().len(), 1);
}

/// Plan 0169 Phase 4: dragging a ranged `Number` slider or picking a `ComboBox` choice sends
/// `set\t<label>\t<value>`.
#[test]
fn slider_drag_and_combobox_pick_send_set_commands() {
    use svet_editor::ui::Model;

    let mut model = Model::default();
    model.tree.entries = vec![
        EntryRow {
            group: "g0".into(),
            label: "radius".into(),
            kind: Kind::Number,
            words: "radius 0.5 m".into(),
            keys: String::new(),
            range: "0.1 m..4 m".into(),
            needs: None,
            choices: Vec::new(),
            meta: String::new(),
        },
        EntryRow {
            group: "g0".into(),
            label: "mode".into(),
            kind: Kind::Flip,
            words: "mode alpha".into(),
            keys: String::new(),
            range: String::new(),
            needs: None,
            choices: vec!["alpha".into(), "beta".into(), "gamma".into()],
            meta: String::new(),
        },
    ];
    model.group = Some("g0".into());

    let ctx = egui::Context::default();
    let surface = [360, 320];
    let mut run_inspector = |time: f64, events: Vec<egui::Event>| -> Vec<String> {
        let mut out = Vec::new();
        let mut full = ctx.run_ui(raw_input(surface, 1.0, time, events), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                out = model.draw(ui);
            });
        });
        full.textures_delta.clear();
        out
    };

    assert!(run_inspector(0.0, Vec::new()).is_empty());

    let mut slider_sent = Vec::new();
    let mut t = 0.02;
    for row_y in (64..140).step_by(8) {
        let start = egui::pos2(110.0, row_y as f32);
        let end = egui::pos2(165.0, row_y as f32);
        slider_sent.extend(run_inspector(
            t,
            vec![
                egui::Event::PointerMoved(start),
                egui::Event::PointerButton {
                    pos: start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ));
        t += 0.02;
        slider_sent.extend(run_inspector(t, vec![egui::Event::PointerMoved(end)]));
        t += 0.02;
        slider_sent.extend(run_inspector(
            t,
            vec![egui::Event::PointerButton {
                pos: end,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ));
        t += 0.02;
        if slider_sent.iter().any(|s| s.starts_with("set\tradius\t")) {
            break;
        }
    }
    assert!(
        slider_sent.iter().any(|s| s.starts_with("set\tradius\t")),
        "dragging a ranged Number slider must emit set\\tradius\\t<value>, got {slider_sent:?}"
    );

    struct RecordLink(Vec<String>);
    impl svet_editor::link::Link for RecordLink {
        fn send(&mut self, line: &str) -> Vec<String> {
            self.0.push(line.to_owned());
            vec!["ok\tmode\tmode gamma".to_owned()]
        }
    }
    let mut link = RecordLink(Vec::new());
    let reply = model
        .pick_choice("mode", "gamma", &mut link)
        .expect("mode entry");
    assert_eq!(link.0, ["set\tmode\tgamma"]);
    assert_eq!(reply, ["ok\tmode\tmode gamma"]);
    assert_eq!(words(&model, "mode"), "mode gamma");
}

/// Plan 0169 Phase 4: spawning 2 entities and 1 light adds 3 selectable instance nodes under
/// `entities` and `lights` in `scene`, and `tree` emits pipe-separated enum choices that `set`
/// accepts (including snapping continuous slider numbers to the nearest step).
#[cfg(feature = "flythrough")]
#[test]
fn live_scene_hierarchy_instances_and_flythrough_choices_and_slider_set() {
    use svet_editor::link::{Link, Over};
    use svet_editor::ui::Model;

    let args = flythrough::cli::parse_args_from(Vec::<String>::new()).expect("parses");
    let (mut modes, view) = flythrough::hud::menu::start_state(&args);
    let mut table = flythrough::cave_materials();
    let (file, _) = flythrough::materials::load(None).expect("materials");
    let names: Vec<String> = flythrough::entities::library::rig_material_names(&args)
        .into_iter()
        .filter_map(|n| {
            let spaced = n.replace('_', " ");
            [n, spaced].into_iter().find(|f| file.row(f).is_some())
        })
        .collect();
    flythrough::materials::append_named(&mut table, &file, names.iter().map(String::as_str));
    modes.walkers = modes
        .walkers
        .with_library(flythrough::entities::library::of_args(&args));

    assert!(
        modes
            .walkers
            .place(&table, [10.0, 20.0, 3.0], [0.0, 0.0, 3.0])
    );
    assert!(
        modes
            .walkers
            .place(&table, [14.0, 22.0, 3.0], [0.0, 0.0, 3.0])
    );
    modes.lights.lights.push(flythrough::lights::TestLight {
        light: svet_render::Light::point([5.0, 6.0, 7.0], 600.0),
        flight: None,
    });
    modes
        .stamped_structures
        .push(("chapel".to_owned(), [4, 8, 2]));

    let mut link = Over::new(flythrough::inspect::Sink::new(modes, view));
    let mut model = Model::default();
    model.refresh(&mut link);

    let entity_nodes: Vec<_> = model
        .tree
        .nodes
        .iter()
        .filter(|n| n.parent.as_deref() == Some("entities"))
        .collect();
    let light_nodes: Vec<_> = model
        .tree
        .nodes
        .iter()
        .filter(|n| n.parent.as_deref() == Some("lights"))
        .collect();
    let structure_nodes: Vec<_> = model
        .tree
        .nodes
        .iter()
        .filter(|n| n.parent.as_deref() == Some("structures") && n.id.starts_with("structure-"))
        .collect();
    assert_eq!(entity_nodes.len(), 2, "{entity_nodes:?}");
    assert_eq!(light_nodes.len(), 1, "{light_nodes:?}");
    assert_eq!(structure_nodes.len(), 1, "{structure_nodes:?}");

    let first_entity_id = entity_nodes[0].id.clone();
    let first_light_id = light_nodes[0].id.clone();
    model.select(&first_entity_id);
    assert_eq!(model.selected.as_deref(), Some(first_entity_id.as_str()));
    assert_eq!(model.group.as_deref(), Some("entities"));
    model.select(&first_light_id);
    assert_eq!(model.selected.as_deref(), Some(first_light_id.as_str()));
    assert_eq!(model.group.as_deref(), Some("lights"));

    let look_entry = model
        .tree
        .entries
        .iter()
        .find(|e| e.label == "look")
        .expect("look entry");
    assert!(
        look_entry.choices.len() >= 2,
        "look must advertise enum choices: {:?}",
        look_entry.choices
    );
    let target_choice = look_entry
        .choices
        .iter()
        .find(|c| *c != "face")
        .expect("non-default choice")
        .clone();
    let reply = model
        .pick_choice("look", &target_choice, &mut link)
        .expect("look pick");
    assert!(
        reply[0].starts_with("ok\tlook\t"),
        "set on ComboBox choice must succeed: {reply:?}"
    );

    let snap_reply = link.send("set\tdig radius\t1.37");
    assert_eq!(
        snap_reply,
        ["ok\tdig radius\tdig radius 1.4 m"],
        "slider value 1.37 must snap to nearest discrete step 1.4 m"
    );
}

#[cfg(feature = "flythrough")]
fn collect_texts_in_band(
    shape: &egui::epaint::Shape,
    min_y: f32,
    max_y: f32,
    out: &mut Vec<String>,
) {
    match shape {
        egui::epaint::Shape::Text(t) if t.pos.y >= min_y && t.pos.y <= max_y => {
            out.push(t.galley.text().to_owned());
        }
        egui::epaint::Shape::Vec(v) => {
            for s in v {
                collect_texts_in_band(s, min_y, max_y, out);
            }
        }
        _ => {}
    }
}

#[cfg(feature = "flythrough")]
fn assert_top_toolbar_and_pickers(
    editor: &mut svet_editor::app::Editor<flythrough::app::Flythrough>,
    surface: [u32; 2],
) {
    use svet_editor::app::InspectApp;

    assert_eq!(editor.app().roles().toolbar, ["source", "profile", "view"]);
    for label in editor.app().roles().toolbar {
        let entry = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == *label)
            .unwrap_or_else(|| panic!("missing toolbar entry {label}"));
        assert!(
            entry.choices.len() >= 2,
            "toolbar entry {label} must be a ComboBox dropdown, got {:?}",
            entry.choices
        );
    }

    let mut toolbar_texts = Vec::new();
    let ctx = egui::Context::default();
    let mut chrome = svet_editor::chrome::Chrome {
        roles: editor.app().roles(),
        ..svet_editor::chrome::Chrome::default()
    };
    chrome.model.tree.entries = editor.model().tree.entries.clone();
    chrome.held = editor.app().held();
    let mut full = ctx.run_ui(raw_input(surface, 1.0, 0.0, Vec::new()), |ui| {
        let _ = chrome.panels(ui, None, surface);
    });
    full.textures_delta.clear();
    let toolbar_max_y = chrome.layout.top + chrome.layout.tools + 2.0;
    let toolbar_min_y = chrome.layout.top - 1.0;
    for clipped in &full.shapes {
        collect_texts_in_band(
            &clipped.shape,
            toolbar_min_y,
            toolbar_max_y,
            &mut toolbar_texts,
        );
    }
    assert!(
        !toolbar_texts
            .iter()
            .any(|t| t.contains("belt next") || t.contains("belt before")),
        "permanent top toolbar must not contain belt next / belt before: {toolbar_texts:?}"
    );
    assert!(
        !toolbar_texts
            .iter()
            .any(|t| t.contains("step one tick") || t.contains("playing, tick")),
        "top toolbar must omit simulation clock clutter while playing: {toolbar_texts:?}"
    );
    // Paused: compact amber badge on top bar; full Simulation clock controls in `entities` tab.
    chrome.held = Some((true, 42));
    chrome.model.group = Some("entities".into());
    let mut paused_full = ctx.run_ui(raw_input(surface, 1.0, 0.016, Vec::new()), |ui| {
        let _ = chrome.panels(ui, None, surface);
    });
    paused_full.textures_delta.clear();
    let (mut paused_toolbar, mut all_paused) = (Vec::new(), Vec::new());
    for c in &paused_full.shapes {
        collect_texts_in_band(&c.shape, toolbar_min_y, toolbar_max_y, &mut paused_toolbar);
        collect_texts_in_band(&c.shape, 0.0, surface[1] as f32, &mut all_paused);
    }
    assert!(
        paused_toolbar
            .iter()
            .any(|t| t.contains("Sim paused (tick 42)"))
    );
    assert!(paused_toolbar.iter().any(|t| t == "Resume"));
    assert!(all_paused.iter().any(|t| t.contains("Simulation: tick 42")));
    assert!(all_paused.iter().any(|t| t == "Step +1 tick"));
    assert!(
        editor.pill_rects().len() <= 2,
        "duplicated top-left toolbar pill must be removed, got {:?}",
        editor.pill_rects()
    );

    let (paused_0, tick_0) = editor.app().held().expect("held state");
    let pause_rep = editor.send_inspect_line(if paused_0 { "play" } else { "pause" });
    assert!(
        pause_rep.first().is_some_and(|r| r.starts_with("ok\t")),
        "{pause_rep:?}"
    );
    assert_ne!(editor.app().held().unwrap().0, paused_0);
    let _ = editor.send_inspect_line("pause");
    let step_rep = editor.send_inspect_line("step");
    assert_eq!(
        step_rep,
        [format!("ok\tpaused\t{}", tick_0 + 1)],
        "step must schedule one tick ahead of {tick_0}"
    );
    let _ = editor.send_inspect_line("play");

    let entity_picker = editor
        .model()
        .tree
        .entries
        .iter()
        .find(|e| e.label == "choose an entity")
        .expect("choose an entity entry");
    assert!(
        entity_picker.choices.iter().any(|c| c == "walker")
            && entity_picker.choices.iter().any(|c| c == "spider"),
        "entities picker must list library entities, got {:?}",
        entity_picker.choices
    );
    let struct_picker = editor
        .model()
        .tree
        .entries
        .iter()
        .find(|e| e.label == "choose a structure")
        .expect("choose a structure entry");
    assert!(
        struct_picker.choices.iter().any(|c| c == "chapel"),
        "structures picker must list library structures, got {:?}",
        struct_picker.choices
    );
}

#[cfg(feature = "flythrough")]
fn widget_command(group: &str, entry: &EntryRow, widget: Widget) -> String {
    use svet_editor::ui::settings::{current_choice, format_number};

    match widget {
        Widget::Check { .. } => format!("flip\t{}", entry.label),
        Widget::Cycle => {
            if !entry.choices.is_empty() {
                let cur = current_choice(entry);
                let target = entry
                    .choices
                    .iter()
                    .find(|c| c.as_str() != cur)
                    .unwrap_or_else(|| {
                        panic!(
                            "cycle `{}` in `{group}` has no alternate choice (cur={cur:?}, choices={:?})",
                            entry.label, entry.choices
                        )
                    });
                format!("set\t{}\t{target}", entry.label)
            } else {
                format!("flip\t{}", entry.label)
            }
        }
        Widget::Number { value, range } => {
            if let (Some(cur), Some((lo, hi))) = (value, range) {
                let (min, max) = if lo <= hi { (lo, hi) } else { (hi, lo) };
                let target = if (max - cur).abs() >= (cur - min).abs() {
                    max
                } else {
                    min
                };
                format!("set\t{}\t{}", entry.label, format_number(target))
            } else {
                format!("step\t{}\t+1", entry.label)
            }
        }
        Widget::Action => {
            if !entry.choices.is_empty() {
                let cur = current_choice(entry);
                let target = entry
                    .choices
                    .iter()
                    .find(|c| c.as_str() != cur)
                    .unwrap_or(&entry.choices[0]);
                format!("set\t{}\t{target}", entry.label)
            } else {
                format!("act\t{}", entry.label)
            }
        }
    }
}

/// Plan 0169 Phase 4b: verifies the top toolbar holds the single `source / profile / view`
/// dropdowns without `belt next` / `belt before`, `entities` and `structures` Inspector tabs
/// present real `egui` entity/structure pickers, and EVERY toolbar button and Inspector entry
/// across all 13 tabs on a real `Flythrough` host is wired with zero enabled silent no-ops.
#[cfg(feature = "flythrough")]
#[test]
fn every_editor_inspector_entry_is_wired_or_disabled() {
    use svet_editor::app::Editor;
    use svet_editor::ui::bottom::Tab;
    use svet_editor::ui::settings;

    let args = flythrough::cli::parse_args_from(["--level"].map(String::from).to_vec())
        .expect("--level parses");
    let mut fly =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    fly.start_cpu_run().expect("cpu run starts");

    let surface = [1280, 720];
    let mut editor = Editor::new(fly);
    editor.init_layout_for(surface);
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.0, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.02, Vec::new()),
        surface,
        1.0 / 60.0,
    );

    assert_top_toolbar_and_pickers(&mut editor, surface);

    let all_panels = settings::panels(&editor.model().tree.entries, "");
    assert_eq!(all_panels.len(), 15, "expected all 15 Inspector tabs");
    let entry_labels: Vec<(String, String)> = all_panels
        .iter()
        .flat_map(|p| {
            p.items
                .iter()
                .map(|i| (p.group.to_owned(), i.entry.label.clone()))
        })
        .collect();

    let mut tested_enabled = 0usize;
    let mut tested_disabled = 0usize;
    for (group, label) in entry_labels {
        let _ = editor.send_inspect_line("tree");
        let entry = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == label)
            .unwrap_or_else(|| panic!("missing live entry `{label}` in tab `{group}`"))
            .clone();
        let widget = settings::widget(&entry);
        if entry.needs.is_some() {
            assert!(
                entry.needs.as_deref().is_some_and(|n| !n.trim().is_empty()),
                "disabled entry `{}` in tab `{group}` must carry a non-empty reason",
                entry.label
            );
            tested_disabled += 1;
            continue;
        }
        tested_enabled += 1;
        let gen_before = editor.app().state_generation();
        let words_before = entry.words.clone();
        let notice_before = editor.app().notice().map(str::to_owned);
        let cmd = widget_command(&group, &entry, widget);
        let replies = editor.send_inspect_line(&cmd);
        assert!(
            replies.first().is_some_and(|r| r.starts_with("ok\t")),
            "enabled entry `{}` in tab `{group}` failed on `{cmd}`: {replies:?}",
            entry.label
        );
        let gen_after = editor.app().state_generation();
        let notice_after = editor.app().notice().map(str::to_owned);
        let words_after = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == entry.label)
            .map(|e| e.words.clone())
            .unwrap_or_default();
        assert!(
            gen_after > gen_before || words_after != words_before || notice_after != notice_before,
            "enabled entry `{}` in tab `{group}` was a silent no-op on `{cmd}` (replies={replies:?})",
            entry.label
        );
        if group == "readings"
            && entry.label.ends_with(" page")
            && replies.first().is_some_and(|r| r.ends_with(" on"))
        {
            assert_eq!(editor.model().bottom.tab, Tab::Readings);
            assert!(editor.model().readings.focus_page.is_some());
        }
    }
    assert!(
        tested_enabled >= 40,
        "expected >= 40 enabled entries, tested {tested_enabled}"
    );
    assert!(
        tested_disabled >= 10,
        "expected >= 10 disabled entries, found {tested_disabled}"
    );

    // Dynamic preconditions become enabled and wired once satisfied (`drop a light` + pickers).
    editor.step_ui_cpu(
        raw_input(surface, 1.0, 0.04, Vec::new()),
        surface,
        1.0 / 60.0,
    );
    for (label, cmd) in [
        ("bounce", "flip\tbounce"),
        ("turn the ghost", "act\tturn the ghost"),
        ("remove the newest", "act\tremove the newest"),
    ] {
        let entry = editor
            .model()
            .tree
            .entries
            .iter()
            .find(|e| e.label == label)
            .unwrap_or_else(|| panic!("missing {label}"));
        assert!(entry.needs.is_none(), "`{label}` should now be enabled");
        let rep = editor.send_inspect_line(cmd);
        assert!(
            rep.first().is_some_and(|r| r.starts_with("ok\t")),
            "`{label}` failed on `{cmd}`: {rep:?}"
        );
    }
}

#[path = "panel_water.rs"]
mod water;
