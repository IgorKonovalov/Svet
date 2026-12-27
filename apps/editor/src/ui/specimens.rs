//! Protocol-driven `Specimens` dock tab for `svet-editor` (ADR-0141, Plan 0199 Phase 2).
//!
//! Populates its searchable catalog, dynamic category filters, typed parameter sliders/enums
//! and live stats exclusively from `specimen`, `knob` and `stat` protocol replies (`0` hardcoded
//! species, category or knob literals, ADR-0115 part 4).

use crate::line::{KnobKind, KnobRow, Line, SpecimenRow, StatRow};

/// Active reply stream being accumulated by [`SpecimensState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    List,
    State,
}

/// Cached state of the protocol-driven `Specimens` dock tab.
#[derive(Debug, Default)]
pub struct SpecimensState {
    /// Registered catalog presets from `specimen\tlist`.
    pub catalog: Vec<SpecimenRow>,
    /// Currently loaded preset id (if any).
    pub active_id: Option<String>,
    /// Typed parameter knobs for the active specimen.
    pub knobs: Vec<KnobRow>,
    /// Measured stats (`voxels`, `bricks`, `bytes`, `build_us`, ...) for the active specimen.
    pub stats: Vec<StatRow>,
    /// Live search query filtering `catalog` by id, category or label.
    pub search: String,
    /// Optional active category filter pill (`None` = all).
    pub category: Option<String>,
    /// Whether the tab has already requested an initial `specimen\tlist`.
    requested_list: bool,
    reading: Option<Reading>,
    pending_catalog: Vec<SpecimenRow>,
    pending_knobs: Vec<KnobRow>,
    pending_stats: Vec<StatRow>,
    pending_active: Option<String>,
}

impl SpecimensState {
    /// Protocol line to enumerate all registered presets.
    pub fn list_command() -> String {
        "specimen\tlist".to_owned()
    }

    /// Protocol line to load preset `id` onto the active stage.
    pub fn load_command(id: &str) -> String {
        format!("specimen\tload\t{id}")
    }

    /// Protocol line to update one parameter knob.
    pub fn set_command(key: &str, val: &str) -> String {
        format!("specimen\tset\t{key}\t{val}")
    }

    /// Protocol line to restore the active preset's defaults.
    pub fn reset_command() -> String {
        "specimen\treset".to_owned()
    }

    /// Begins collecting replies for an outgoing `specimen` command line.
    pub fn begin(&mut self, line: &str) {
        if line == "specimen\tlist" || line == "specimen" {
            self.reading = Some(Reading::List);
            self.pending_catalog.clear();
        } else if line.starts_with("specimen\tload\t")
            || line.starts_with("specimen\tset\t")
            || line == "specimen\treset"
        {
            self.reading = Some(Reading::State);
            self.pending_knobs.clear();
            self.pending_stats.clear();
            self.pending_active = None;
        }
    }

    /// Consumes one parsed protocol line.
    pub fn take(&mut self, line: &Line) {
        let Some(mode) = self.reading else {
            return;
        };
        match (mode, line) {
            (Reading::List, Line::Specimen(row)) => self.pending_catalog.push(row.clone()),
            (Reading::List, Line::End) => {
                self.reading = None;
                self.catalog = std::mem::take(&mut self.pending_catalog);
            }
            (Reading::State, Line::Ok(fields)) => {
                if fields.first().map(String::as_str) == Some("specimen")
                    && matches!(
                        fields.get(1).map(String::as_str),
                        Some("load") | Some("reset")
                    )
                    && let Some(id) = fields.get(2)
                {
                    self.pending_active = Some(id.clone());
                }
            }
            (Reading::State, Line::Knob(k)) => self.pending_knobs.push(k.clone()),
            (Reading::State, Line::Stat(s)) => self.pending_stats.push(s.clone()),
            (Reading::State, Line::End) => {
                self.reading = None;
                if let Some(id) = self.pending_active.take() {
                    self.active_id = Some(id);
                }
                if !self.pending_knobs.is_empty() {
                    self.knobs = std::mem::take(&mut self.pending_knobs);
                }
                if !self.pending_stats.is_empty() {
                    self.stats = std::mem::take(&mut self.pending_stats);
                }
            }
            (_, Line::Err { .. }) => {
                self.reading = None;
                self.pending_catalog.clear();
                self.pending_knobs.clear();
                self.pending_stats.clear();
                self.pending_active = None;
            }
            _ => {}
        }
    }

    /// Distinct categories advertised by `self.catalog`, preserving host order.
    pub fn categories(&self) -> Vec<String> {
        let mut out = Vec::new();
        for row in &self.catalog {
            if !out.contains(&row.category) {
                out.push(row.category.clone());
            }
        }
        out
    }

    /// Catalog entries matching `self.search` and `self.category`.
    pub fn filtered_catalog(&self) -> Vec<&SpecimenRow> {
        let q = self.search.trim().to_ascii_lowercase();
        self.catalog
            .iter()
            .filter(|row| {
                self.category
                    .as_deref()
                    .is_none_or(|c| c == row.category.as_str())
                    && (q.is_empty()
                        || row.id.to_ascii_lowercase().contains(&q)
                        || row.label.to_ascii_lowercase().contains(&q)
                        || row.category.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }

    /// Looks up a current stat value by protocol key.
    pub fn stat(&self, key: &str) -> Option<&str> {
        self.stats
            .iter()
            .find(|s| s.key == key)
            .map(|s| s.value.as_str())
    }

    /// Looks up a current knob value by protocol key.
    pub fn knob(&self, key: &str) -> Option<&str> {
        self.knobs
            .iter()
            .find(|k| k.key == key)
            .map(|k| k.value.as_str())
    }

    /// Renders the dock tab: left searchable catalog, right live parameter sliders/selectors and
    /// stats bar. Returns any outgoing `specimen` protocol lines triggered by user edits.
    pub fn draw(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        if self.catalog.is_empty() && !self.requested_list {
            self.requested_list = true;
            send.push(Self::list_command());
        }
        ui.columns(2, |cols| {
            self.draw_catalog(&mut cols[0], send);
            self.draw_inspector(&mut cols[1], send);
        });
    }

    fn draw_catalog(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Filter catalog...")
                    .desired_width(140.0),
            );
            if ui.small_button("Refresh").clicked() {
                send.push(Self::list_command());
            }
        });
        let cats = self.categories();
        if !cats.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(self.category.is_none(), "All")
                    .clicked()
                {
                    self.category = None;
                }
                for c in cats {
                    let selected = self.category.as_deref() == Some(c.as_str());
                    if ui.selectable_label(selected, c.as_str()).clicked() {
                        self.category = Some(c);
                    }
                }
            });
        }
        ui.separator();
        let active = self.active_id.clone();
        let rows: Vec<(String, String, String)> = self
            .filtered_catalog()
            .into_iter()
            .map(|r| (r.id.clone(), r.label.clone(), r.category.clone()))
            .collect();
        egui::ScrollArea::vertical()
            .id_salt("specimens_catalog")
            .show(ui, |ui| {
                for (id, label, cat) in rows {
                    let selected = active.as_deref() == Some(id.as_str());
                    let text = format!("{label}  [{cat}]");
                    if ui.selectable_label(selected, text).clicked() {
                        send.push(Self::load_command(&id));
                    }
                }
            });
    }

    fn draw_inspector(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        ui.horizontal(|ui| {
            let title = self.active_id.as_deref().unwrap_or("No item loaded");
            ui.strong(title);
            if self.active_id.is_some() && ui.small_button("Reset").clicked() {
                send.push(Self::reset_command());
            }
        });
        if !self.stats.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for s in &self.stats {
                    ui.monospace(format!("{}: {}", s.key, s.value));
                    ui.separator();
                }
            });
        }
        ui.separator();
        let knobs = self.knobs.clone();
        egui::ScrollArea::vertical()
            .id_salt("specimens_knobs")
            .show(ui, |ui| {
                for k in knobs {
                    match k.kind {
                        KnobKind::Int { min, max } => {
                            let mut val = k.value.parse::<i32>().unwrap_or(min).clamp(min, max);
                            let prev = val;
                            ui.horizontal(|ui| {
                                ui.label(k.key.as_str());
                                ui.add(egui::Slider::new(&mut val, min..=max));
                            });
                            if val != prev {
                                send.push(Self::set_command(&k.key, &val.to_string()));
                            }
                        }
                        KnobKind::Enum(choices) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(k.key.as_str());
                                for ch in choices {
                                    let selected = k.value == ch;
                                    if ui.selectable_label(selected, ch.as_str()).clicked()
                                        && !selected
                                    {
                                        send.push(Self::set_command(&k.key, &ch));
                                    }
                                }
                            });
                        }
                    }
                }
            });
    }
}
