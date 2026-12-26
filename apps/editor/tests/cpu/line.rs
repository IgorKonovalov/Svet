//! The protocol's replies parsed (Plan 0118 Phase 1, moved with the editor in Plan 0138
//! Phase 1): a `tree` answer into the tree's entries, a `glance` line, and a flip's `ok`
//! writing its entry's new words. CPU only.

use svet_editor::line::{EntryRow, GlanceRow, Kind, Line, parse};
use svet_editor::tree::Tree;

/// A `tree` answer: a flip entry, a number with its range, an unavailable action.
const TREE: &[&str] = &[
    "entry\tg one\ta\tflip\ta on\tF7\t-\t-",
    "entry\tg one\tb\tnumber\tb 0.5 m\t-\t0.1 m..4 m\t-",
    "entry\tg two\tc\taction\tc\tpad East\t-\tneeds --x",
    "end",
];

#[test]
fn the_lines_parse_into_the_tree_and_a_glance() {
    let mut tree = Tree::default();
    for l in TREE {
        tree.take(&parse(l));
    }
    assert_eq!(
        tree.entries,
        [
            EntryRow {
                group: "g one".into(),
                label: "a".into(),
                kind: Kind::Flip,
                words: "a on".into(),
                keys: "F7".into(),
                range: String::new(),
                needs: None,
                choices: Vec::new(),
                meta: String::new(),
            },
            EntryRow {
                group: "g one".into(),
                label: "b".into(),
                kind: Kind::Number,
                words: "b 0.5 m".into(),
                keys: String::new(),
                range: "0.1 m..4 m".into(),
                needs: None,
                choices: Vec::new(),
                meta: String::new(),
            },
            EntryRow {
                group: "g two".into(),
                label: "c".into(),
                kind: Kind::Action,
                words: "c".into(),
                keys: "pad East".into(),
                range: String::new(),
                needs: Some("needs --x".into()),
                choices: Vec::new(),
                meta: String::new(),
            },
        ]
    );
    assert_eq!(
        parse("ok\twatch\tglance"),
        Line::Ok(vec!["watch".into(), "glance".into()])
    );
    assert_eq!(
        parse("glance\t16.8\t9.1\t-\t7.2\t59.5"),
        Line::Glance(GlanceRow {
            frame_ms: 16.8,
            main_ms: 9.1,
            bake_ms: None,
            gpu_ms: Some(7.2),
            fps: Some(59.5),
        })
    );
    // A flip's answer writes the entry's new words.
    tree.take(&parse("ok\ta\ta off"));
    assert_eq!(tree.entries[0].words, "a off");
}

/// An empty `files` response (`end` with zero `Line::File` rows) clears stale `tree.files`,
/// while unrelated `tree`, `scene` and `rows` ends leave `tree.files` intact.
#[test]
fn an_empty_files_response_clears_stale_files() {
    let mut tree = Tree::default();
    tree.begin("files");
    tree.take(&parse("file\tmodel\ta.rig"));
    tree.take(&parse("file\tstructure\tb.vox"));
    tree.take(&parse("end"));
    assert_eq!(
        tree.files,
        [
            ("model".into(), "a.rig".into()),
            ("structure".into(), "b.vox".into()),
        ]
    );

    // Non-files responses ending in `end` keep `tree.files`.
    tree.begin("rows\tstats");
    tree.take(&parse("end"));
    assert_eq!(tree.files.len(), 2);

    // An empty `files` response clears `tree.files`.
    tree.begin("files");
    tree.take(&parse("end"));
    assert!(tree.files.is_empty(), "{:?}", tree.files);

    // Through Model::ask as well.
    struct EmptyFiles;
    impl svet_editor::link::Link for EmptyFiles {
        fn send(&mut self, line: &str) -> Vec<String> {
            if line == "files" {
                vec!["end".into()]
            } else {
                vec!["file\tmodel\tc.rig".into(), "end".into()]
            }
        }
    }
    let mut model = svet_editor::ui::Model::default();
    model.ask("files\tall", &mut EmptyFiles);
    assert_eq!(model.tree.files, [("model".into(), "c.rig".into())]);
    model.ask("files", &mut EmptyFiles);
    assert!(model.tree.files.is_empty(), "{:?}", model.tree.files);
}

/// Plan 0169 Phase 4: `entry` lines accept an optional 9th tab field of pipe-separated enum
/// choices while remaining backward-compatible with 8-field `entry` lines.
#[test]
fn entry_parses_optional_pipe_separated_choices() {
    let Line::Entry(with_choices) =
        parse("entry\tlook\tlook\tflip\tlook face\tF7\t-\t-\tface|smooth|corner")
    else {
        panic!("expected Entry");
    };
    assert_eq!(with_choices.choices, ["face", "smooth", "corner"]);

    let Line::Entry(plain) = parse("entry\tlook\tlamp\tflip\tlamp off\tL\t-\t-") else {
        panic!("expected Entry");
    };
    assert!(plain.choices.is_empty());

    let Line::Entry(dash_choices) = parse("entry\tlook\tlamp\tflip\tlamp off\tL\t-\t-\t-") else {
        panic!("expected Entry");
    };
    assert!(dash_choices.choices.is_empty());
    assert!(dash_choices.meta.is_empty());
}

/// Plan 0073: `entry` lines accept an optional 10th tab field of `[metres]` / `[source]`
/// metadata without altering `words`, so widget classification (checkboxes, sliders, combos)
/// stays intact and `settings::draw` renders the metadata cleanly.
#[test]
fn entry_parses_optional_tenth_metadata_column_and_keeps_widget_kind() {
    use svet_editor::ui::settings::{Widget, draw, panels, widget};

    let Line::Entry(flag_check) =
        parse("entry\tlighting\tlamp\tflip\tlamp on\tF7\t-\t-\t-\t[flag]")
    else {
        panic!("expected Entry");
    };
    assert_eq!(flag_check.words, "lamp on");
    assert!(flag_check.choices.is_empty());
    assert_eq!(flag_check.meta, "[flag]");
    assert_eq!(widget(&flag_check), Widget::Check { on: true });

    let Line::Entry(with_choices_and_meta) = parse(
        "entry\tlook\twater reflection\tflip\twater reflection full\t-\t-\t-\toff|sky|coarse|full\t[file]",
    ) else {
        panic!("expected Entry");
    };
    assert_eq!(with_choices_and_meta.words, "water reflection full");
    assert_eq!(
        with_choices_and_meta.choices,
        ["off", "sky", "coarse", "full"]
    );
    assert_eq!(with_choices_and_meta.meta, "[file]");
    assert_eq!(widget(&with_choices_and_meta), Widget::Cycle);

    let Line::Entry(meters_row) =
        parse("entry\tbake\tfull-first\tflip\tfull-first 2\t-\t-\t-\t-\t[13 m] [file]")
    else {
        panic!("expected Entry");
    };
    assert_eq!(meters_row.meta, "[13 m] [file]");

    // Drawing panels with metadata rows completes cleanly in headless egui.
    let entries = vec![flag_check, with_choices_and_meta, meters_row];
    let ps = panels(&entries, "");
    let ctx = egui::Context::default();
    let mut edit = None;
    let mut send = Vec::new();
    let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            for p in &ps {
                draw(ui, p, &mut edit, &mut send);
            }
        });
    });
    full.textures_delta.clear();
    assert!(send.is_empty());
}

/// Plan 0193 post-window fix: multi-option choice entries (`bloom`, `voxel grain`, etc.) stay
/// `Widget::Cycle` (`ComboBox` dropdown) even when their current words end in `"off"` or `"on"`,
/// while purely boolean `on`/`off` toggles remain `Widget::Check`.
#[test]
fn multi_option_choices_never_morph_to_checkbox_on_off_or_on() {
    use svet_editor::ui::settings::{Widget, widget};

    let bloom_choices = vec!["off".into(), "3".into(), "5".into()];
    for words in ["bloom: off", "bloom: 3", "bloom: 5"] {
        let row = EntryRow {
            group: "look".into(),
            label: "bloom".into(),
            kind: Kind::Flip,
            words: words.into(),
            keys: String::new(),
            range: String::new(),
            needs: None,
            choices: bloom_choices.clone(),
            meta: String::new(),
        };
        assert_eq!(
            widget(&row),
            Widget::Cycle,
            "multi-option bloom (`{words}`) must stay a dropdown (Widget::Cycle)"
        );
    }

    let grain_choices = vec!["off".into(), "4@8-16px".into(), "8@16-32px".into()];
    for words in [
        "voxel grain off",
        "voxel grain 4@8-16px",
        "voxel grain 8@16-32px",
    ] {
        let row = EntryRow {
            group: "look".into(),
            label: "voxel grain".into(),
            kind: Kind::Flip,
            words: words.into(),
            keys: String::new(),
            range: String::new(),
            needs: None,
            choices: grain_choices.clone(),
            meta: String::new(),
        };
        assert_eq!(
            widget(&row),
            Widget::Cycle,
            "multi-option voxel grain (`{words}`) must stay a dropdown (Widget::Cycle)"
        );
    }

    // Purely boolean choices (`["on", "off"]` / empty choices) still render as checkboxes.
    for (words, choices, want) in [
        (
            "lamp off",
            vec!["on".into(), "off".into()],
            Widget::Check { on: false },
        ),
        (
            "lamp on",
            vec!["off".into(), "on".into()],
            Widget::Check { on: true },
        ),
        ("lamp off", Vec::new(), Widget::Check { on: false }),
    ] {
        let row = EntryRow {
            group: "look".into(),
            label: "lamp".into(),
            kind: Kind::Flip,
            words: words.into(),
            keys: String::new(),
            range: String::new(),
            needs: None,
            choices,
            meta: String::new(),
        };
        assert_eq!(widget(&row), want);
    }
}
