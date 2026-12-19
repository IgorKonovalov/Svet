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
                fixed_keys: &[("F", "toggle torch")],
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
