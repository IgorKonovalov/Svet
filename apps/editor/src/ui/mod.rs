//! The panels' model and their drawing. [`Model`] keeps the tree and the scene the run's
//! `tree` and `scene` answers gave and sends a click's line over a [`Link`], taking each reply
//! back into the tree. [`Model::draw_scene`] is the hierarchy: the scene's nodes, a click
//! selects one. [`Model::draw`] is the inspector, by its arm ([`Arm`]): the selected node's
//! groups as collapsible sections, or a search box, the tree's groups and the open group's
//! entries (while the search holds a word, every group's matches). Everything it names comes
//! from the lines.

pub mod bottom;
pub mod log;
pub mod readings;
pub mod search;
pub mod settings;

use crate::line::{Line, hello_pages, parse};
use crate::link::Link;
use crate::tree::Tree;

/// The frames between two `tree` asks while nothing is clicked, so a key pressed in the view
/// shows in the panel.
pub const TREE_EVERY_FRAMES: u64 = 30;

/// What the inspector shows: an arm of the View menu (Plan 0138 Phase 2), the owner picks one
/// at the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arm {
    /// The selected node's groups, each a collapsible section.
    #[default]
    Selection,
    /// Every group, one open at a time, with a search across them.
    Groups,
}

impl Arm {
    pub const ALL: [Self; 2] = [Self::Selection, Self::Groups];

    /// The arm's row in the View menu.
    pub fn words(self) -> &'static str {
        match self {
            Self::Selection => "inspector: the selection's sections",
            Self::Groups => "inspector: every group, with a search",
        }
    }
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
    pub arm: Arm,
    /// The number field being typed in: its entry's label and its text.
    pub edit: Option<(String, String)>,
    /// Every line a panel or the console sent and each reply, in order; a sent line is `> `
    /// and the line.
    pub console: Vec<String>,
    /// The pages `hello` named, each asked with `rows` at every refresh.
    pub pages: Vec<String>,
    pub readings: readings::Readings,
    pub log: log::Log,
    /// The bottom panels' state: the open tab, the console's input, the glance's place.
    pub bottom: bottom::Bottom,
}

impl Model {
    /// Sends `line` over `link` as a panel's or the console's action: the line and each reply
    /// join the console, and the replies are taken ([`Self::ask`]); gives the replies.
    pub fn send(&mut self, line: &str, link: &mut dyn Link) -> Vec<String> {
        let replies = self.ask(line, link);
        self.console.push(format!("> {line}"));
        self.console.extend(replies.iter().cloned());
        replies
    }

    /// Sends `line` over `link` without the console (the panels' own refresh): each reply into
    /// the tree, the scene, the files and the readings, an `err` kept for the panel; gives the
    /// replies.
    pub fn ask(&mut self, line: &str, link: &mut dyn Link) -> Vec<String> {
        let replies = link.send(line);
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

    /// Asks `link` for the tree, the scene and each page again; the first time also `hello`
    /// (for the pages) and `files`.
    pub fn refresh(&mut self, link: &mut dyn Link) {
        if self.pages.is_empty() {
            let hello = format!("hello\t{}", flythrough::inspect::session::VERSION);
            self.ask(&hello, link);
            self.ask("files", link);
        }
        self.ask("tree", link);
        self.ask("scene", link);
        for p in self.pages.clone() {
            self.ask(&format!("rows\t{p}"), link);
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

    /// The groups the selected node names; none without a selection.
    pub fn selected_groups(&self) -> Vec<&str> {
        self.selected
            .as_deref()
            .and_then(|id| self.tree.nodes.iter().find(|n| n.id == id))
            .map_or_else(Vec::new, |n| n.groups.iter().map(String::as_str).collect())
    }

    /// Draws the hierarchy into `ui`: each node indented under its parent; a click selects it.
    pub fn draw_scene(&mut self, ui: &mut egui::Ui) {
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
        egui::ScrollArea::vertical().show(ui, |ui| {
            for n in nodes {
                ui.horizontal(|ui| {
                    ui.add_space(14.0 * depth(n) as f32);
                    let on = self.selected.as_deref() == Some(n.id.as_str());
                    if ui.selectable_label(on, &n.label).clicked() {
                        picked = Some(n.id.clone());
                    }
                });
            }
        });
        if picked.is_some() {
            self.selected = picked;
        }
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

    /// Draws the inspector panel into `ui` by its arm; gives the lines its clicks send.
    pub fn draw(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        match self.arm {
            Arm::Selection => self.draw_selection(ui),
            Arm::Groups => self.draw_groups(ui),
        }
    }

    /// The selected node's groups, each a collapsible section of its entries.
    fn draw_selection(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        let mut send = Vec::new();
        let groups: Vec<String> = self
            .selected_groups()
            .into_iter()
            .map(str::to_owned)
            .collect();
        let Some(node) = self
            .selected
            .as_deref()
            .and_then(|id| self.tree.nodes.iter().find(|n| n.id == id))
        else {
            ui.weak("select a thing in the scene");
            return send;
        };
        ui.heading(&node.label);
        if let Some(e) = &self.last_err {
            ui.colored_label(egui::Color32::YELLOW, e);
        }
        let panels = settings::panels(&self.tree.entries, "");
        egui::ScrollArea::vertical().show(ui, |ui| {
            for g in &groups {
                let Some(p) = panels.iter().find(|p| p.group == g) else {
                    continue;
                };
                egui::CollapsingHeader::new(g)
                    .default_open(true)
                    .show(ui, |ui| settings::draw(ui, p, &mut self.edit, &mut send));
            }
        });
        send
    }

    /// Every group, the open one's entries, and the search across them.
    fn draw_groups(&mut self, ui: &mut egui::Ui) -> Vec<String> {
        let mut send = Vec::new();
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("search"));
        if let Some(e) = &self.last_err {
            ui.colored_label(egui::Color32::YELLOW, e);
        }
        let panels = settings::panels(&self.tree.entries, &self.search);
        let searching = !self.search.trim().is_empty();
        let open = self
            .group
            .clone()
            .or_else(|| panels.first().map(|p| p.group.to_owned()));
        if !searching {
            ui.horizontal_wrapped(|ui| {
                for p in &panels {
                    if ui
                        .selectable_label(open.as_deref() == Some(p.group), p.group)
                        .clicked()
                    {
                        self.group = Some(p.group.to_owned());
                    }
                }
            });
        }
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for p in &panels {
                if searching {
                    ui.heading(p.group);
                } else if open.as_deref() != Some(p.group) {
                    continue;
                }
                settings::draw(ui, p, &mut self.edit, &mut send);
            }
        });
        send
    }
}
