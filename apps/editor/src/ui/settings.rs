//! The settings panels: the tree's entries by group, in the tree's order, each drawn by its
//! kind. [`panels`] is the model the tests read; [`draw`] puts it on screen and gives the
//! lines the clicks send, [`click`] the line of an item's plain click.

use super::search::matches;
use crate::line::{EntryRow, Kind};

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

/// How `e` draws.
pub fn widget(e: &EntryRow) -> Widget {
    match e.kind {
        Kind::Flip => match e.words.rsplit(' ').next() {
            Some("on") => Widget::Check { on: true },
            Some("off") => Widget::Check { on: false },
            _ => Widget::Cycle,
        },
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
            if ui.button(&e.words).clicked() {
                send.push(click(item));
            }
        }
        Widget::Action => {
            if ui.button(&e.words).clicked() {
                send.push(click(item));
            }
        }
        Widget::Number { value, .. } => {
            ui.label(&e.label);
            if ui.small_button("-").clicked() {
                send.push(line("step", e, &["-1"]));
            }
            let mut text = match edit.as_ref() {
                Some((l, t)) if *l == e.label => t.clone(),
                _ => value.map_or_else(String::new, |v| v.to_string()),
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
            if let Some(unit) = e
                .words
                .rsplit(' ')
                .next()
                .filter(|u| u.parse::<f64>().is_err())
            {
                ui.label(unit);
            }
            if !e.range.is_empty() {
                ui.weak(&e.range);
            }
        }
    }
}
