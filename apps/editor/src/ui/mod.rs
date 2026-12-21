//! The panels' model and their drawing. [`Model`] keeps the tree and the scene the run's
//! `tree` and `scene` answers gave and sends a click's line over a [`Link`], taking each reply
//! back into the tree. [`Model::draw_scene`] is the hierarchy: the scene's nodes, a click
//! selects one and opens its first group. [`Model::draw`] is the inspector: a search box, the
//! tree's groups and the open group's entries, or while the search holds a word every group's
//! matches ([`Model::shown`]). Everything it names comes from the lines.

pub mod bottom;
pub mod import;
pub mod log;
pub mod overlay;
pub mod profiler;
pub mod readings;
pub mod search;
pub mod settings;

use crate::line::{EntryRow, Line, hello_pages, parse};
use crate::link::Link;
use crate::tree::Tree;
use svet_runtime::inspect::Roles;

/// The frames between two `tree` asks while nothing is clicked, so a key pressed in the view
/// shows in the panel.
pub const TREE_EVERY_FRAMES: u64 = 30;

/// Active 3D placement mode read from `Roles::placement` and the host's `tree` entries
/// (Plan 0170 Phase 3, ADR-0115 part 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivePlacement {
    /// Label of the active placement picker entry (from `Roles::placement`).
    pub picker: &'static str,
    /// Currently selected non-`"none"` value of that picker.
    pub value: String,
    /// Control entry labels advertised for this placement mode (from `Roles::placement`).
    pub controls: &'static [&'static str],
}

/// The panels' state.
#[derive(Debug, Default)]
pub struct Model {
    pub tree: Tree,
    /// The search box's text.
    pub search: String,
    /// The group the panel opened; the tree's first while none is.
    pub group: Option<String>,
    /// The last `err` reply and the line that drew it, shown over the entries.
    pub last_err: Option<String>,
    /// The hierarchy's selected node, by id.
    pub selected: Option<String>,
    /// The number field being typed in: its entry's label and its text.
    pub edit: Option<(String, String)>,
    /// Every line a panel or the console sent and each reply, in order; a sent line is `> `
    /// and the line.
    pub console: Vec<String>,
    /// The pages `hello` named, each asked with `rows` at every refresh.
    pub pages: Vec<String>,
    pub readings: readings::Readings,
    pub log: log::Log,
    /// In-editor frame profiler tab state (Plan 0171, ADR-0126).
    pub profiler: profiler::ProfilerUi,
    /// The bottom panels' state: the open tab, the console's input, the glance's place.
    pub bottom: bottom::Bottom,
    /// Whether `hello` and `files` have completed against a live run.
    hello_done: bool,
}

impl Model {
    /// Sends `line` over `link` as a panel's or the console's action: the line and each reply
    /// join the console, and the replies are taken ([`Self::ask`]); gives the replies.
    pub fn send(&mut self, line: &str, link: &mut dyn Link) -> Vec<String> {
        let replies = self.ask(line, link);
        self.console.push(format!("> {line}"));
        self.console.extend(replies.iter().cloned());
        if let Some(page) = self.activated_readings_page(line, &replies) {
            self.bottom.tab = bottom::Tab::Readings;
            self.readings.focus_page = Some(page);
        }
        replies
    }

    /// Detects when an `act` command enabled one of the host's readings pages (e.g. `<page> page`
    /// -> `ok\t<page> page\t... on`), so the embedded editor opens the `Readings` dock tab and
    /// promotes that page even though the host's bitmap HUD overlay is suppressed.
    fn activated_readings_page(&self, line: &str, replies: &[String]) -> Option<String> {
        let label = line.strip_prefix("act\t")?;
        let head = label.strip_suffix(" page")?;
        let turned_on = replies
            .iter()
            .any(|r| r.starts_with("ok\t") && r.ends_with(" on"));
        if !turned_on {
            return None;
        }
        if let Some(page) = self.pages.iter().find(|p| p.as_str() == head) {
            return Some(page.clone());
        }
        // Any other `<name> page` action still opens Readings on the first advertised page.
        self.pages.first().cloned()
    }

    /// Sends `line` over `link` without the console (the panels' own refresh): each reply into
    /// the tree, the scene, the files and the readings, an `err` kept for the panel; gives the
    /// replies.
    pub fn ask(&mut self, line: &str, link: &mut dyn Link) -> Vec<String> {
        let replies = link.send(line);
        self.tree.begin(line);
        for r in &replies {
            let l = parse(r);
            match &l {
                Line::Err { field, why } => {
                    self.last_err = Some(format!("{line}: field {field}: {why}"));
                }
                Line::Ok(f) if line.starts_with("hello") => self.pages = hello_pages(f),
                _ => {}
            }
            self.tree.take(&l);
            self.readings.take(&l);
        }
        replies
    }

    /// Whether the `Readings` dock tab is currently active.
    pub fn readings_open(&self) -> bool {
        self.bottom.tab == bottom::Tab::Readings
    }

    /// Whether the `Profiler` dock tab is currently active (ADR-0126).
    pub fn profiler_open(&self) -> bool {
        self.bottom.tab == bottom::Tab::Profiler
    }

    /// Asks `link` for `hello` + `files` (once a run is ready) and `tree` + `scene`, skipping
    /// `rows\t*` queries. Returns `false` if the host replied `err\t1\tno run yet` so the caller
    /// retries on the next frame once startup finishes.
    pub fn refresh_tree_and_scene(&mut self, link: &mut dyn Link) -> bool {
        if !self.hello_done {
            let hello = format!("hello\t{}", svet_runtime::inspect::VERSION);
            let replies = self.ask(&hello, link);
            if replies.iter().any(|r| r == "err\t1\tno run yet") {
                return false;
            }
            self.hello_done = true;
            self.ask("files", link);
        }
        let tree_replies = self.ask("tree", link);
        if tree_replies.iter().any(|r| r == "err\t1\tno run yet") {
            return false;
        }
        self.ask("scene", link);
        true
    }

    /// Polls `rows\t<page>` for every page announced by `hello`.
    pub fn refresh_readings(&mut self, link: &mut dyn Link) {
        for p in self.pages.clone() {
            self.ask(&format!("rows\t{p}"), link);
        }
    }

    /// Asks `link` for the tree, the scene and each page again; the first time also `hello`
    /// (for the pages) and `files`.
    pub fn refresh(&mut self, link: &mut dyn Link) {
        if self.refresh_tree_and_scene(link) {
            self.refresh_readings(link);
        }
    }

    /// The labels of the tree that complete `input`'s last field (after its last tab), in the
    /// tree's order.
    pub fn complete(&self, input: &str) -> Vec<String> {
        let last = input.rsplit('\t').next().unwrap_or_default();
        let mut out: Vec<String> = Vec::new();
        for e in &self.tree.entries {
            if e.label.starts_with(last) && !out.contains(&e.label) {
                out.push(e.label.clone());
            }
        }
        out
    }

    /// `input` with its last field replaced by `label`: a completion taken.
    pub fn completed(input: &str, label: &str) -> String {
        match input.rfind('\t') {
            Some(i) => format!("{}\t{label}", &input[..i]),
            None => label.to_owned(),
        }
    }

    /// The badge's count: the fields edited off the profile, read as the `+N` that ends a row of
    /// the first page; `None` without one.
    pub fn off_profile(&self) -> Option<u32> {
        let first = self.pages.first()?;
        self.readings
            .page(first)
            .iter()
            .find_map(|r| r.text.rsplit(' ').next()?.strip_prefix('+')?.parse().ok())
    }

    /// A number field of the entry labelled `label` typed to `text` and `Enter`:
    /// [`settings::typed`]'s line sent over `link`; `None` when the tree has no such entry.
    pub fn type_number(
        &mut self,
        label: &str,
        text: &str,
        link: &mut dyn Link,
    ) -> Option<Vec<String>> {
        let line = settings::typed(self.tree.entries.iter().find(|e| e.label == label)?, text);
        Some(self.send(&line, link))
    }

    /// Returns the currently active 3D placement mode from `roles.placement` and the tree's
    /// entries, if any (ADR-0115: names no host-specific entries).
    pub fn active_placement(&self, roles: &Roles) -> Option<ActivePlacement> {
        for &(picker, controls) in roles.placement {
            let Some(e) = self.tree.entries.iter().find(|e| e.label == picker) else {
                continue;
            };
            let cur = settings::current_choice(e);
            if !cur.is_empty() && !cur.eq_ignore_ascii_case("none") && cur != e.label {
                return Some(ActivePlacement {
                    picker,
                    value: cur.to_owned(),
                    controls,
                });
            }
        }
        None
    }

    /// Protocol line to exit the currently active placement mode, if any (Plan 0170 Phase 3).
    pub fn exit_placement_command(&self, roles: &Roles) -> Option<String> {
        let active = self.active_placement(roles)?;
        Some(format!("set\t{}\tnone", active.picker))
    }

    /// Switches the open Inspector tab to `next`; when changing tabs while placement mode is
    /// active, returns the exit-placement command so the previous ghost clears immediately
    /// (Plan 0170 Phase 3, folded Plan 0169 Phase 5 tweak).
    pub fn switch_group(&mut self, next: String, roles: &Roles) -> Option<String> {
        let current = self.shown().first().map(|p| p.group.to_owned());
        let changed = current.as_deref() != Some(next.as_str());
        self.group = Some(next);
        if changed {
            self.exit_placement_command(roles)
        } else {
            None
        }
    }

    /// Selects the hierarchy's node `id`: the inspector opens the first group it names and the
    /// search empties, so the node's settings are what the panel shows.
    pub fn select(&mut self, id: &str) {
        let first = self
            .tree
            .nodes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| n.groups.first().cloned());
        self.selected = Some(id.to_owned());
        if first.is_some() {
            self.group = first;
            self.search.clear();
        }
    }

    /// Picks `choice` on a `ComboBox` entry labelled `label` (`set\t<label>\t<choice>`).
    pub fn pick_choice(
        &mut self,
        label: &str,
        choice: &str,
        link: &mut dyn Link,
    ) -> Option<Vec<String>> {
        let line =
            settings::set_choice(self.tree.entries.iter().find(|e| e.label == label)?, choice);
        Some(self.send(&line, link))
    }

    /// Draws the hierarchy into `ui`: each node indented under its parent; a click selects it
    /// (auto-exiting active placement if the Inspector group changes) and a double-click (or the
    /// `Focus` button on a selected leaf instance) sends `focus\t<id>`.
    pub fn draw_scene_with_roles(&mut self, ui: &mut egui::Ui, roles: &Roles) -> Vec<String> {
        let mut send = Vec::new();
        let nodes = &self.tree.nodes;
        let depth = |n: &crate::line::NodeRow| {
            let mut n = n;
            let mut d = 0;
            while let Some(p) = n
                .parent
                .as_deref()
                .and_then(|p| nodes.iter().find(|x| x.id == p))
            {
                d += 1;
                n = p;
            }
            d
        };
        let mut picked = None;
        let mut focus_id = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for n in nodes {
                let d = depth(n);
                ui.horizontal(|ui| {
                    ui.add_space(14.0 * d as f32);
                    let on = self.selected.as_deref() == Some(n.id.as_str());
                    let resp = ui.selectable_label(on, &n.label);
                    if resp.clicked() {
                        picked = Some(n.id.clone());
                    }
                    if resp.double_clicked() && d >= 2 {
                        picked = Some(n.id.clone());
                        focus_id = Some(n.id.clone());
                    }
                    if on && d >= 2 && ui.small_button("Focus").clicked() {
                        focus_id = Some(n.id.clone());
                    }
                });
            }
        });
        if let Some(id) = picked {
            let prev = self.shown().first().map(|p| p.group.to_owned());
            self.select(&id);
            let now = self.shown().first().map(|p| p.group.to_owned());
            if prev != now
                && let Some(exit) = self.exit_placement_command(roles)
            {
                send.push(exit);
            }
        }
        if let Some(id) = focus_id {
            send.push(format!("focus\t{id}"));
        }
        send
    }

    /// Draws the hierarchy into `ui` with default roles (see [`Self::draw_scene_with_roles`]).
    pub fn draw_scene(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        self.draw_scene_with_roles(ui, &Roles::default())
    }

    /// A plain click on the entry labelled `label` ([`settings::click`]'s line, sent over
    /// `link`); `None` when the tree has no such entry.
    pub fn click(&mut self, label: &str, link: &mut dyn Link) -> Option<Vec<String>> {
        let line = {
            let panels = settings::panels(&self.tree.entries, "");
            let item = panels
                .iter()
                .flat_map(|p| &p.items)
                .find(|i| i.entry.label == label)?;
            settings::click(item)
        };
        Some(self.send(&line, link))
    }

    /// The panels the inspector draws: while the search holds a word, every group's matches;
    /// else the open group's (the tree's first while none is open).
    pub fn shown(&self) -> Vec<settings::Panel<'_>> {
        shown(&self.tree.entries, &self.search, self.group.as_deref())
    }

    /// Draws the inspector into `ui` with `roles` (so switching tabs auto-exits active placement).
    pub fn draw_with_roles(&mut self, ui: &mut egui::Ui, roles: &Roles) -> Vec<String> {
        let mut send = Vec::new();
        // The panel's width, not egui's default field width, which is wider than a narrow
        // inspector and would push it past the window's edge.
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("search")
                .desired_width(f32::INFINITY),
        );
        if let Some(e) = &self.last_err {
            ui.colored_label(egui::Color32::YELLOW, e);
        }
        let searching = !self.search.trim().is_empty();
        if !searching {
            let open = self.shown().first().map(|p| p.group.to_owned());
            let mut clicked = None;
            ui.horizontal_wrapped(|ui| {
                for p in settings::panels(&self.tree.entries, "") {
                    if ui
                        .selectable_label(open.as_deref() == Some(p.group), p.group)
                        .clicked()
                    {
                        clicked = Some(p.group.to_owned());
                    }
                }
            });
            if let Some(next) = clicked
                && let Some(exit) = self.switch_group(next, roles)
            {
                send.push(exit);
            }
        }
        ui.separator();
        let shown = shown(&self.tree.entries, &self.search, self.group.as_deref());
        egui::ScrollArea::vertical().show(ui, |ui| {
            for p in &shown {
                if searching {
                    ui.heading(p.group);
                }
                settings::draw(ui, p, &mut self.edit, &mut send);
            }
        });
        send
    }

    /// Draws the inspector into `ui` with default roles (see [`Self::draw_with_roles`]).
    pub fn draw(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        self.draw_with_roles(ui, &Roles::default())
    }
}

/// [`Model::shown`] over the tree's `entries`, the search box's `search` and the open `group`.
fn shown<'a>(
    entries: &'a [EntryRow],
    search: &str,
    group: Option<&str>,
) -> Vec<settings::Panel<'a>> {
    let mut panels = settings::panels(entries, search);
    if search.trim().is_empty() {
        let open = group
            .filter(|g| panels.iter().any(|p| p.group == *g))
            .or_else(|| panels.first().map(|p| p.group))
            .map(str::to_owned);
        panels.retain(|p| open.as_deref() == Some(p.group));
    }
    panels
}
