//! The settings panels: the tree's entries by group, in the tree's order, each drawn by its
//! kind. [`panels`] is the model the tests read; [`draw`] puts it on screen and gives the
//! lines the clicks send, [`click`] the line of an item's plain click.

use super::search::matches;
use crate::line::{EntryRow, Kind, MediaRow};

/// How an entry draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Widget {
    /// A switch: its words end in `on` or `off`.
    Check { on: bool },
    /// A cycle of more states: a button showing its words, a click the next.
    Cycle,
    /// A number: a slider within its range when both read as numbers, else `-` and `+`.
    Number {
        value: Option<f64>,
        range: Option<(f64, f64)>,
    },
    /// An action: a button that runs it once.
    Action,
}

/// One entry as its panel draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Item<'a> {
    pub entry: &'a EntryRow,
    pub widget: Widget,
    /// Whether the run can act on it now; a disabled item's reason is [`EntryRow::needs`].
    pub enabled: bool,
}

/// A group's panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel<'a> {
    pub group: &'a str,
    pub items: Vec<Item<'a>>,
}

/// Cached index-based item pointing into `Tree::entries` so steady UI frames avoid rebuilding
/// and re-parsing widgets on every frame (Plan 0189 Phase 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CachedItem {
    pub index: usize,
    pub widget: Widget,
    pub enabled: bool,
}

/// Cached index-based group panel pointing into `Tree::entries`.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedPanel {
    pub group: String,
    pub items: Vec<CachedItem>,
}

/// Builds index-based [`CachedPanel`]s of `entries` matching `query` once per tree/query change.
pub fn cached_panels(entries: &[EntryRow], query: &str) -> Vec<CachedPanel> {
    let mut out: Vec<CachedPanel> = Vec::new();
    for (index, e) in entries.iter().enumerate() {
        let i = match out.iter().position(|p| p.group == e.group) {
            Some(i) => i,
            None => {
                out.push(CachedPanel {
                    group: e.group.clone(),
                    items: Vec::new(),
                });
                out.len() - 1
            }
        };
        if matches(e, query) {
            out[i].items.push(CachedItem {
                index,
                widget: widget(e),
                enabled: e.needs.is_none(),
            });
        }
    }
    out.retain(|p| !p.items.is_empty());
    out
}

/// Draws a [`CachedPanel`]'s items by indexing into `entries` without rebuilding [`Panel`]s.
pub fn draw_cached(
    ui: &mut egui::Ui,
    entries: &[EntryRow],
    panel: &CachedPanel,
    edit: &mut Option<(String, String)>,
    send: &mut Vec<String>,
) {
    for c in &panel.items {
        let Some(e) = entries.get(c.index) else {
            continue;
        };
        let item = Item {
            entry: e,
            widget: c.widget,
            enabled: c.enabled,
        };
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(item.enabled, |ui| draw_item(ui, &item, edit, send))
                .response
                .on_disabled_hover_text(e.needs.as_deref().unwrap_or_default());
            if !e.meta.is_empty() {
                ui.weak(&e.meta);
            }
            if !e.keys.is_empty() {
                ui.weak(&e.keys);
            }
        });
    }
}

/// The first number in `text`: `0.5` of `dig radius 0.5 m`, `-3` of `trim -3 dB`,
/// `1e-3` of `bias 1e-3`, `-2.5e4` of `-2.5E+4`.
pub fn first_number(text: &str) -> Option<f64> {
    numbers(text).next()
}

/// Scans finite decimal and scientific-notation numbers in `text` without splitting exponents.
struct Numbers<'a> {
    text: &'a str,
    pos: usize,
}

impl Iterator for Numbers<'_> {
    type Item = f64;

    fn next(&mut self) -> Option<f64> {
        let b = self.text.as_bytes();
        while self.pos < b.len() {
            let start = self.pos;
            let mut i = start;
            if matches!(b[i], b'+' | b'-') {
                i += 1;
            }
            let int_start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let int_digits = i - int_start;
            let mut frac_digits = 0;
            // Do not consume `..` range separators as a decimal point.
            if i < b.len() && b[i] == b'.' && b.get(i + 1) != Some(&b'.') {
                i += 1;
                let frac_start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                frac_digits = i - frac_start;
            }
            if int_digits == 0 && frac_digits == 0 {
                self.pos = start + 1;
                continue;
            }
            // Consume an optional `e`/`E` exponent only when followed by at least one digit.
            if i < b.len() && matches!(b[i], b'e' | b'E') {
                let mut e = i + 1;
                if e < b.len() && matches!(b[e], b'+' | b'-') {
                    e += 1;
                }
                let exp_start = e;
                while e < b.len() && b[e].is_ascii_digit() {
                    e += 1;
                }
                if e > exp_start {
                    i = e;
                }
            }
            self.pos = i;
            if let Ok(v) = self.text[start..i].parse::<f64>()
                && v.is_finite()
            {
                return Some(v);
            }
        }
        None
    }
}

/// The numbers in `text`, in order: optional sign, decimal digits/fraction and optional exponent.
fn numbers(text: &str) -> impl Iterator<Item = f64> + '_ {
    Numbers { text, pos: 0 }
}

/// A range in words as two numbers: `0.1 m..4 m` is `(0.1, 4.0)`.
pub fn range_of(range: &str) -> Option<(f64, f64)> {
    let (lo, hi) = range.split_once("..")?;
    Some((first_number(lo)?, first_number(hi)?))
}

/// Whether `choices` is purely a two-state boolean toggle (`["on", "off"]` / `["off", "on"]`).
fn is_boolean_choices(choices: &[String]) -> bool {
    choices.len() == 2
        && choices.iter().any(|c| c.eq_ignore_ascii_case("on"))
        && choices.iter().any(|c| c.eq_ignore_ascii_case("off"))
}

/// How `e` draws. Multi-option choice entries (`!choices.is_empty()` and not purely boolean
/// `on`/`off`) always render as [`Widget::Cycle`] (`ComboBox` dropdown) even when their current
/// value ends in `"off"` or `"on"`, so dropdowns never morph into checkboxes.
pub fn widget(e: &EntryRow) -> Widget {
    match e.kind {
        Kind::Flip => {
            if !e.choices.is_empty() && !is_boolean_choices(&e.choices) {
                return Widget::Cycle;
            }
            match e.words.rsplit(' ').next() {
                Some("on") => Widget::Check { on: true },
                Some("off") => Widget::Check { on: false },
                _ => Widget::Cycle,
            }
        }
        Kind::Number => {
            let value = e
                .words
                .strip_prefix(&e.label)
                .map_or_else(|| numbers(&e.words).last(), first_number);
            Widget::Number {
                value,
                range: range_of(&e.range),
            }
        }
        Kind::Action => Widget::Action,
    }
}

/// The panels of `entries` that `query` leaves: a panel per group in the order the tree first
/// names it, its entries in the tree's order; a group with no entry left has no panel.
pub fn panels<'a>(entries: &'a [EntryRow], query: &str) -> Vec<Panel<'a>> {
    let mut out: Vec<Panel<'a>> = Vec::new();
    for e in entries {
        let i = match out.iter().position(|p| p.group == e.group) {
            Some(i) => i,
            None => {
                out.push(Panel {
                    group: &e.group,
                    items: Vec::new(),
                });
                out.len() - 1
            }
        };
        if matches(e, query) {
            out[i].items.push(Item {
                entry: e,
                widget: widget(e),
                enabled: e.needs.is_none(),
            });
        }
    }
    out.retain(|p| !p.items.is_empty());
    out
}

/// The line `verb LABEL EXTRA...` on `e`, tab-separated.
fn line(verb: &str, e: &EntryRow, extra: &[&str]) -> String {
    let mut l = vec![verb, e.label.as_str()];
    l.extend_from_slice(extra);
    l.join("\t")
}

/// The line a plain click on `item` sends: `flip` for a switch or a cycle, `act` for an
/// action, `step +1` for a number (its `+`).
pub fn click(item: &Item<'_>) -> String {
    match item.widget {
        Widget::Check { .. } | Widget::Cycle => line("flip", item.entry, &[]),
        Widget::Action => line("act", item.entry, &[]),
        Widget::Number { .. } => line("step", item.entry, &["+1"]),
    }
}

/// The line a one-click button on `e` sends, by its kind: `flip`, `act`, or `step +1`.
pub fn press(e: &EntryRow) -> String {
    match e.kind {
        crate::line::Kind::Flip => line("flip", e, &[]),
        crate::line::Kind::Action => line("act", e, &[]),
        crate::line::Kind::Number => line("step", e, &["+1"]),
    }
}

/// The line a number field typed to `text` sends: `set LABEL TEXT`.
pub fn typed(e: &EntryRow, text: &str) -> String {
    line("set", e, &[text.trim()])
}

/// The line a `ComboBox` choice selection sends: `set LABEL CHOICE`.
pub fn set_choice(e: &EntryRow, choice: &str) -> String {
    line("set", e, &[choice])
}

/// Formats a numeric slider/drag value cleanly without trailing fractional zeroes (`0.7000` -> `0.7`).
pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let rounded = (value * 10_000.0).round() / 10_000.0;
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let mut s = format!("{rounded:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

/// Current selected choice text of `e` (stripped of its label prefix when present).
pub fn current_choice(e: &EntryRow) -> &str {
    e.words
        .strip_prefix(&e.label)
        .map(str::trim_start)
        .map(|s| s.strip_prefix(':').map_or(s, str::trim_start))
        .filter(|s| !s.is_empty())
        .unwrap_or(&e.words)
}

/// Trailing unit word of a numeric entry (`"m"` of `"dig radius 0.5 m"`), if any.
fn unit_of(e: &EntryRow) -> Option<&str> {
    e.words.rsplit(' ').next().filter(|u| {
        u.parse::<f64>().is_err() && *u != e.label && !u.chars().any(|c| c.is_ascii_digit())
    })
}

/// Draws `panel`'s items into `ui` and pushes the line each click sends into `send`: `flip`
/// for a switch or a cycle, `step +1` or `-1` for a number's `-` and `+`, `set` for a number
/// typed into its field and `Enter`, `act` for an action. `edit` holds the field being typed
/// in, its label and text.
pub fn draw(
    ui: &mut egui::Ui,
    panel: &Panel<'_>,
    edit: &mut Option<(String, String)>,
    send: &mut Vec<String>,
) {
    for item in &panel.items {
        let e = item.entry;
        // Wrapped, so a long row stays inside the panel's width rather than widening it.
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(item.enabled, |ui| draw_item(ui, item, edit, send))
                .response
                .on_disabled_hover_text(e.needs.as_deref().unwrap_or_default());
            if !e.meta.is_empty() {
                ui.weak(&e.meta);
            }
            if !e.keys.is_empty() {
                ui.weak(&e.keys);
            }
        });
    }
}

fn draw_item(
    ui: &mut egui::Ui,
    item: &Item<'_>,
    edit: &mut Option<(String, String)>,
    send: &mut Vec<String>,
) {
    let e = item.entry;
    match item.widget {
        Widget::Check { on } => {
            let mut v = on;
            if ui.checkbox(&mut v, &e.words).changed() {
                send.push(click(item));
            }
        }
        Widget::Cycle => {
            if !e.choices.is_empty() {
                draw_combo(ui, e, "inspector_combo", true, send);
            } else if ui.button(&e.words).clicked() {
                send.push(click(item));
            }
        }
        Widget::Action => {
            if !e.choices.is_empty() {
                draw_combo(ui, e, "inspector_combo", true, send);
            } else if ui.button(&e.words).clicked() {
                send.push(click(item));
            }
        }
        Widget::Number { value, range } => {
            draw_number(ui, item, value, range, edit, send);
        }
    }
}

/// Draws a `ComboBox` for `e`'s pipe-separated choices and pushes `set\t<label>\t<choice>` on
/// selection (used by both the Inspector and the top toolbar).
pub fn draw_combo(
    ui: &mut egui::Ui,
    e: &EntryRow,
    salt: &str,
    show_label: bool,
    send: &mut Vec<String>,
) {
    if show_label {
        ui.label(&e.label);
    }
    let current = current_choice(e);
    let shown = if show_label {
        if current == e.label {
            "select..."
        } else {
            current
        }
    } else {
        e.words.as_str()
    };
    egui::ComboBox::from_id_salt((salt, &e.label))
        .selected_text(shown)
        .width(if show_label { 124.0 } else { 110.0 })
        .show_ui(ui, |ui| {
            for choice in &e.choices {
                let selected =
                    choice == current || current.split_whitespace().next() == Some(choice.as_str());
                if ui.selectable_label(selected, choice).clicked()
                    && (!selected || e.kind == Kind::Action)
                {
                    send.push(set_choice(e, choice));
                }
            }
        });
}

fn draw_number(
    ui: &mut egui::Ui,
    item: &Item<'_>,
    value: Option<f64>,
    range: Option<(f64, f64)>,
    edit: &mut Option<(String, String)>,
    send: &mut Vec<String>,
) {
    let e = item.entry;
    ui.label(&e.label);
    let unit = unit_of(e);
    match (value, range) {
        (Some(cur), Some((lo, hi))) => {
            let (min, max) = if lo <= hi { (lo, hi) } else { (hi, lo) };
            let mut v = cur.clamp(min, max);
            ui.spacing_mut().slider_width = 96.0;
            let mut slider = egui::Slider::new(&mut v, min..=max).max_decimals(3);
            if let Some(u) = unit {
                slider = slider.suffix(format!(" {u}"));
            }
            let r = ui.add(slider);
            if r.changed() && (v - cur).abs() > 1e-6 {
                send.push(typed(e, &format_number(v)));
            }
        }
        (Some(cur), None) => {
            let mut v = cur;
            let mut drag = egui::DragValue::new(&mut v).speed(0.1).max_decimals(3);
            if let Some(u) = unit {
                drag = drag.suffix(format!(" {u}"));
            }
            let r = ui.add(drag);
            if r.changed() && (v - cur).abs() > 1e-6 {
                send.push(typed(e, &format_number(v)));
            }
        }
        (None, _) => {
            if ui.small_button("-").clicked() {
                send.push(line("step", e, &["-1"]));
            }
            let mut text = match edit.as_ref() {
                Some((l, t)) if *l == e.label => t.clone(),
                _ => String::new(),
            };
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(56.0));
            if r.has_focus() {
                *edit = Some((e.label.clone(), text.clone()));
            }
            if r.lost_focus() {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    send.push(typed(e, &text));
                }
                *edit = None;
            }
            if ui.small_button("+").clicked() {
                send.push(click(item));
            }
            if let Some(u) = unit {
                ui.label(u);
            }
        }
    }
}

/// Formats one `media\tset\t<id>\t<key>\t<val>` command (`Plan 0181` Phase 3).
pub fn media_set_cmd(id: u32, key: &str, value: f64) -> String {
    format!("media\tset\t{id}\t{key}\t{}", format_number(value))
}

/// Draws protocol-driven Inspector sliders for a live participating-media volume (`density`,
/// `albedo`, `peak_temp_k`, `buoyancy`, `radius`, `height`, `coupled_light`) plus `Remove`,
/// emitting `media\tset` / `media\tremove` commands without naming any host entries (`ADR-0115`).
pub fn draw_media_inspector(ui: &mut egui::Ui, vol: &MediaRow, send: &mut Vec<String>) {
    ui.horizontal(|ui| {
        ui.strong(format!("Media #{} ({})", vol.id, vol.kind));
        if ui.small_button("Remove").clicked() {
            send.push(format!("media\tremove\t{}", vol.id));
        }
    });
    ui.weak(format!(
        "pos {:.2}, {:.2}, {:.2} m",
        vol.center_m[0], vol.center_m[1], vol.center_m[2]
    ));
    let mut slider_row =
        |key: &str, label: &str, cur: f32, range: std::ops::RangeInclusive<f32>, unit: &str| {
            ui.horizontal(|ui| {
                ui.label(label);
                let mut v = cur.clamp(*range.start(), *range.end());
                ui.spacing_mut().slider_width = 110.0;
                let mut s = egui::Slider::new(&mut v, range).max_decimals(2);
                if !unit.is_empty() {
                    s = s.suffix(format!(" {unit}"));
                }
                if ui.add(s).changed() && (v - cur).abs() > 1e-4 {
                    send.push(media_set_cmd(vol.id, key, f64::from(v)));
                }
            });
        };
    slider_row("density", "density", vol.density, 0.0..=5.0, "m^-1");
    slider_row(
        "peak_temp_k",
        "peak_temp_k",
        vol.peak_temp_k,
        0.0..=4500.0,
        "K",
    );
    slider_row("buoyancy", "buoyancy", vol.buoyancy, 0.0..=12.0, "m/s");
    slider_row("radius", "radius", vol.radius, 0.05..=16.0, "m");
    slider_row("height", "height", vol.height, 0.10..=24.0, "m");
    slider_row(
        "coupled_light",
        "coupled_light",
        vol.coupled_light,
        0.0..=2400.0,
        "",
    );
    ui.horizontal(|ui| {
        ui.label("albedo");
        let mut rgb = vol.albedo;
        if ui.color_edit_button_rgb(&mut rgb).changed() {
            send.push(format!(
                "media\tset\t{}\talbedo\t{},{},{}",
                vol.id,
                format_number(f64::from(rgb[0])),
                format_number(f64::from(rgb[1])),
                format_number(f64::from(rgb[2])),
            ));
        }
    });
    ui.separator();
}
