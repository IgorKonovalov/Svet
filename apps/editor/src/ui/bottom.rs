//! The dock under the scene and the status bar (Plan 0138 Phase 3). The dock's tabs: Project
//! (the files `files` named, by kind; a double click sends `open PATH`), Console (every line a
//! panel sent and its replies, and a line to type with completion from the tree), Log (the
//! notices) and Readings (the pages `rows` answers). The status bar carries the last notice and
//! the `N off profile` badge; the glance row is over the view (`chrome.rs`).

use super::{Model, log, readings};

/// The dock's open tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Project,
    Console,
    Log,
    Readings,
    Profiler,
    Specimens,
}

impl Tab {
    pub const ALL: [Self; 6] = [
        Self::Project,
        Self::Console,
        Self::Log,
        Self::Readings,
        Self::Profiler,
        Self::Specimens,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Console => "Console",
            Self::Log => "Log",
            Self::Readings => "Readings",
            Self::Profiler => "Profiler",
            Self::Specimens => "Specimens",
        }
    }
}

/// The dock's state.
#[derive(Debug, Default)]
pub struct Bottom {
    pub tab: Tab,
    /// The console's line being typed.
    pub input: String,
}

impl Model {
    /// The dock for one frame; gives the lines its clicks and the console send.
    pub fn draw_dock(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        self.draw_dock_with_roles(ui, &svet_runtime::inspect::Roles::default())
    }

    /// The dock for one frame with host [`svet_runtime::inspect::Roles`] (used by
    /// `Tab::Specimens` to wire its inline sun/clock bar without hardcoding host entry names).
    pub fn draw_dock_with_roles(
        &mut self,
        ui: &mut egui::Ui,
        roles: &svet_runtime::inspect::Roles,
    ) -> Vec<String> {
        let mut send = Vec::new();
        ui.horizontal(|ui| {
            for t in Tab::ALL {
                ui.selectable_value(&mut self.bottom.tab, t, t.name());
            }
        });
        ui.separator();
        match self.bottom.tab {
            Tab::Project => self.draw_project(ui, &mut send),
            Tab::Console => self.draw_console(ui, &mut send),
            Tab::Log => log::draw(ui, &self.log),
            Tab::Readings => readings::draw(ui, &self.readings),
            Tab::Profiler => self.profiler.draw(ui),
            Tab::Specimens => {
                let time_entry = roles
                    .time_entry
                    .and_then(|label| self.tree.entries.iter().find(|e| e.label == label));
                self.specimens.draw_with_time(ui, time_entry, &mut send);
            }
        }
        send
    }

    /// The files by kind, each kind a section; `.vox` entries import live on click without
    /// restarting the world (Plan 0170 Phase 3), while dragging any asset row onto belt slots
    /// `1..=9` assigns that slot without entering `Latched` placement (Plan 0198 Phase 4).
    fn draw_project(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        let files = self.tree.files.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let mut kind = "";
            for (k, path) in &files {
                if k != kind {
                    kind = k;
                    ui.strong(k.as_str());
                }
                let p = std::path::Path::new(path.as_str());
                let is_vox = super::import::is_vox_path(p);
                let resp = ui.add(
                    egui::Button::selectable(false, path.as_str())
                        .sense(egui::Sense::click_and_drag()),
                );
                if resp.drag_started() {
                    self.belt.dragging = Some(path.clone());
                } else if is_vox {
                    if resp.clicked() {
                        send.push(super::import::import_command(p, false));
                    }
                } else if resp.double_clicked() {
                    send.push(format!("open\t{path}"));
                }
            }
        });
    }

    /// The console's rows, then the line to type and its completions.
    fn draw_console(&mut self, ui: &mut egui::Ui, send: &mut Vec<String>) {
        let rows = (ui.available_height() - 2.0 * ui.spacing().interact_size.y).max(0.0);
        egui::ScrollArea::vertical()
            .max_height(rows)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for l in &self.console {
                    ui.monospace(l.replace('\t', "  "));
                }
            });
        // A single-line field gives Tab to the focus; the console takes it: a completion, or
        // the next field.
        let id = ui.make_persistent_id("console input");
        let tab = ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
        if tab {
            self.bottom.input = self.tab(&self.bottom.input);
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                let end = egui::text::CCursor::new(self.bottom.input.chars().count());
                st.cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(end)));
                st.store(ui.ctx(), id);
            }
        }
        let field = egui::TextEdit::singleline(&mut self.bottom.input)
            .id(id)
            .lock_focus(true)
            .hint_text("a line: verb, Tab, label ... (Tab completes)")
            .desired_width(f32::INFINITY)
            .font(egui::TextStyle::Monospace);
        let r = ui.add(field);
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let line = std::mem::take(&mut self.bottom.input);
            if !line.is_empty() {
                send.push(line);
            }
            r.request_focus();
        }
        let input = self.bottom.input.clone();
        if input.contains('\t') {
            ui.horizontal_wrapped(|ui| {
                for label in self.complete(&input).into_iter().take(12) {
                    if ui.small_button(&label).clicked() {
                        self.bottom.input = Self::completed(&input, &label);
                    }
                }
            });
        }
    }

    /// `input` after a Tab: the verb ends with a field break; a label part becomes the one
    /// label it starts, or the longest start its labels share; a whole label ends with a break.
    pub fn tab(&self, input: &str) -> String {
        let last = input.rsplit('\t').next().unwrap_or_default();
        if !input.contains('\t') || last.is_empty() {
            return format!("{input}\t");
        }
        let found = self.complete(input);
        if found.len() == 1 && found[0] == last {
            return format!("{input}\t");
        }
        let Some(first) = found.first() else {
            return input.to_owned();
        };
        let mut shared = first.clone();
        for f in &found[1..] {
            let n = shared
                .char_indices()
                .zip(f.chars())
                .find(|((_, a), b)| a != b)
                .map_or(shared.len().min(f.len()), |((i, _), _)| i);
            shared.truncate(n);
        }
        Self::completed(input, &shared)
    }

    /// The status bar: the last notice and the badge, then `status`, the last line sent.
    pub fn draw_status(&self, ui: &mut egui::Ui, status: &str) {
        ui.horizontal(|ui| {
            if let Some((_, n)) = self.log.lines.last() {
                ui.label(n.as_str());
                ui.separator();
            }
            if let Some(n) = self.off_profile() {
                ui.colored_label(egui::Color32::YELLOW, format!("{n} off profile"));
                ui.separator();
            }
            ui.weak(status);
        });
    }
}
