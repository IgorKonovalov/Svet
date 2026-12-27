//! Protocol-driven `Specimens` dock tab for `svet-editor` (ADR-0141, Plan 0199 Phases 2 & 5).
//!
//! Populates its specimen dropdown, searchable catalog, dynamic category filters, view-mode
//! switcher (`single | lifecycle | gallery`), typed lifecycle/parameter controls and live stats
//! exclusively from `specimen`, `knob` and `stat` protocol replies (`0` hardcoded species,
//! category or knob literals, ADR-0115 part 4).

use crate::line::{EntryRow, KnobKind, KnobRow, Line, SpecimenRow, StatRow};

/// Quick lighting presets shown in the `Tab::Specimens` inline sun bar (`(hour, label)`).
pub const SUN_PRESETS: [(u8, &str); 4] = [(6, "Dawn"), (12, "Noon"), (17, "Golden"), (22, "Night")];

/// Active reply stream being accumulated by [`SpecimensState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    List,
    State,
}

/// Wire studio view modes supported by `specimen\tlayout\t<mode>`.
const STUDIO_VIEWS: [(&str, &str); 3] = [
    ("single", "Single Stage"),
    ("lifecycle", "Lifecycle Row (All 7)"),
    ("gallery", "All Specimens Showcase"),
];

/// Cached state of the protocol-driven `Specimens` dock tab.
#[derive(Debug)]
pub struct SpecimensState {
    /// Registered catalog presets from `specimen\tlist`.
    pub catalog: Vec<SpecimenRow>,
    /// Currently loaded preset id (if any).
    pub active_id: Option<String>,
    /// Active studio view mode (`"single"`, `"lifecycle"`, or `"gallery"`).
    pub view: String,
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
    /// Whether the tab has auto-loaded the first catalog entry on initial population.
    auto_loaded: bool,
    reading: Option<Reading>,
    pending_catalog: Vec<SpecimenRow>,
    pending_knobs: Vec<KnobRow>,
    pending_stats: Vec<StatRow>,
    pending_active: Option<String>,
    pending_view: Option<String>,
}

impl Default for SpecimensState {
    fn default() -> Self {
        Self {
            catalog: Vec::new(),
            active_id: None,
            view: "single".to_owned(),
            knobs: Vec::new(),
            stats: Vec::new(),
            search: String::new(),
            category: None,
            requested_list: false,
            auto_loaded: false,
            reading: None,
            pending_catalog: Vec::new(),
            pending_knobs: Vec::new(),
            pending_stats: Vec::new(),
            pending_active: None,
            pending_view: None,
        }
    }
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

    /// Protocol line to switch the studio layout (`single`, `lifecycle`, `gallery`).
    pub fn view_command(mode: &str) -> String {
        format!("specimen\tlayout\t{mode}")
    }

    /// Protocol line to set the host's sky clock entry (`label`, supplied by `Roles::time_entry`)
    /// to whole-hour `HH:00` (`00:00..=23:00`).
    pub fn time_command(label: &str, hour: u8) -> String {
        format!("set\t{label}\t{:02}:00", hour.min(23))
    }

    /// Parses the hour (`0..=23`) from a host clock entry's words (e.g. `"... 12:00"`).
    pub fn parse_hour(words: &str) -> Option<u8> {
        for tok in words.split_whitespace() {
            if let Some((hh, mm)) = tok.split_once(':')
                && hh.len() == 2
                && mm.len() == 2
                && mm.chars().all(|c| c.is_ascii_digit())
                && let Ok(h) = hh.parse::<u8>()
                && h < 24
            {
                return Some(h);
            }
        }
        None
    }

    /// Begins collecting replies for an outgoing `specimen` command line.
    pub fn begin(&mut self, line: &str) {
        if line == "specimen\tlist" || line == "specimen" {
            self.reading = Some(Reading::List);
            self.pending_catalog.clear();
        } else if line.starts_with("specimen\tload\t")
            || line.starts_with("specimen\tset\t")
            || line.starts_with("specimen\tlayout\t")
            || line == "specimen\treset"
        {
            self.reading = Some(Reading::State);
            self.pending_knobs.clear();
            self.pending_stats.clear();
            self.pending_active = None;
            self.pending_view = None;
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
                if fields.first().map(String::as_str) == Some("specimen") {
                    match fields.get(1).map(String::as_str) {
                        Some("load") | Some("reset") => {
                            if let Some(id) = fields.get(2) {
                                self.pending_active = Some(id.clone());
                            }
                        }
                        Some("layout") => {
                            if let Some(v) = fields.get(2) {
                                self.pending_view = Some(v.clone());
                            }
                        }
                        _ => {}
                    }
                }
            }
            (Reading::State, Line::Knob(k)) => self.pending_knobs.push(k.clone()),
            (Reading::State, Line::Stat(s)) => {
                if s.key == "studio_view" {
                    self.pending_view = Some(s.value.clone());
                }
                self.pending_stats.push(s.clone());
            }
            (Reading::State, Line::End) => {
                self.reading = None;
                if let Some(id) = self.pending_active.take() {
                    self.active_id = Some(id);
                }
                if let Some(v) = self.pending_view.take() {
                    self.view = v;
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
                self.pending_view = None;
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

    /// Display label of the currently loaded catalog entry, if any.
    fn active_label(&self) -> String {
        let Some(id) = self.active_id.as_deref() else {
            return "Select specimen...".to_owned();
        };
        self.catalog.iter().find(|r| r.id == id).map_or_else(
            || id.to_owned(),
            |r| format!("{}  [{}]", r.label, r.category),
        )
    }

    /// Renders the dock tab: top specimen `ComboBox` + studio view-mode switcher (`Single Stage`
    /// / `Lifecycle Row (All 7)` / `All Specimens Showcase`) + optional inline sun/clock bar +
    /// prominent enum/lifecycle selector, followed by left searchable catalog and right live
    /// numeric parameter sliders and stats.
    pub fn draw(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        self.draw_with_time(ui, None, send);
    }

    /// Like [`Self::draw`], additionally rendering an inline sun/clock slider and quick presets
    /// (`Dawn`, `Noon`, `Golden`, `Night`) in the header bar when `time_entry` is available.
    pub fn draw_with_time(
        &mut self,
        ui: &mut egui::Ui,
        time_entry: Option<&EntryRow>,
        send: &mut Vec<String>,
    ) {
        if self.catalog.is_empty() && !self.requested_list {
            self.requested_list = true;
            send.push(Self::list_command());
        } else if self.active_id.is_none()
            && !self.auto_loaded
            && let Some(first) = self.catalog.first()
        {
            self.auto_loaded = true;
            send.push(Self::load_command(&first.id));
        }

        self.draw_top_bar(ui, time_entry, send);
        ui.separator();
        ui.columns(2, |cols| {
            self.draw_catalog(&mut cols[0], send);
            self.draw_inspector(&mut cols[1], send);
        });
    }

    fn draw_top_bar(
        &mut self,
        ui: &mut egui::Ui,
        time_entry: Option<&EntryRow>,
        send: &mut Vec<String>,
    ) {
        let active_label = self.active_label();
        let active_id = self.active_id.clone();
        let cats = self.categories();
        let catalog = self.catalog.clone();

        ui.horizontal_wrapped(|ui| {
            ui.strong("Specimen:");
            egui::ComboBox::from_id_salt("specimens_picker_combo")
                .selected_text(active_label)
                .width(190.0)
                .show_ui(ui, |ui| {
                    for cat in &cats {
                        ui.weak(cat.as_str());
                        for row in catalog.iter().filter(|r| &r.category == cat) {
                            let selected = active_id.as_deref() == Some(row.id.as_str());
                            if ui.selectable_label(selected, row.label.as_str()).clicked() {
                                send.push(Self::load_command(&row.id));
                            }
                        }
                        ui.separator();
                    }
                });

            ui.separator();
            ui.strong("View:");
            for (wire, label) in STUDIO_VIEWS {
                let selected = self.view == wire;
                if ui.selectable_label(selected, label).clicked() && !selected {
                    send.push(Self::view_command(wire));
                }
            }

            if let Some(entry) = time_entry
                && entry.needs.is_none()
            {
                let cur = Self::parse_hour(&entry.words).unwrap_or(12);
                let mut hour = cur;
                ui.separator();
                ui.strong("Sun:");
                ui.spacing_mut().slider_width = 88.0;
                ui.add(
                    egui::Slider::new(&mut hour, 0..=23)
                        .custom_formatter(|v, _| format!("{:02}:00", v.round() as u8)),
                );
                for (preset_h, label) in SUN_PRESETS {
                    let selected = cur == preset_h;
                    if ui.selectable_label(selected, label).clicked() && !selected {
                        hour = preset_h;
                    }
                }
                if hour != cur {
                    send.push(Self::time_command(&entry.label, hour));
                }
            }

            if self.active_id.is_some() {
                ui.separator();
                if ui.small_button("Reset").clicked() {
                    send.push(Self::reset_command());
                }
            }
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
        if !self.stats.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for s in &self.stats {
                    ui.monospace(format!("{}: {}", s.key, s.value));
                    ui.separator();
                }
            });
            ui.separator();
        }
        let knobs = self.knobs.clone();
        egui::ScrollArea::vertical()
            .id_salt("specimens_knobs")
            .show(ui, |ui| {
                // Draw enum/lifecycle selectors prominently at top before numeric sliders.
                for k in knobs.iter().filter(|k| matches!(k.kind, KnobKind::Enum(_))) {
                    if let KnobKind::Enum(choices) = &k.kind {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(k.key.as_str());
                            for ch in choices {
                                let selected = k.value == *ch;
                                if ui.selectable_label(selected, ch.as_str()).clicked() && !selected
                                {
                                    send.push(Self::set_command(&k.key, ch));
                                }
                            }
                        });
                    }
                }
                for k in knobs
                    .iter()
                    .filter(|k| matches!(k.kind, KnobKind::Int { .. }))
                {
                    if let KnobKind::Int { min, max } = k.kind {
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
                }
            });
    }
}
