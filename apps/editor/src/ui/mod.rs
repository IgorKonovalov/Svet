//! The panels' model and their drawing. [`Model`] keeps the tree the run's `tree` answer gave
//! and sends a click's line over a [`Link`], taking each reply back into the tree; its
//! [`Model::draw`] is the inspector panel: a search box, the tree's groups and the open
//! group's entries (or, while the search holds a word, every group's matches). Everything it
//! names comes from the lines.

pub mod log;
pub mod readings;
pub mod search;
pub mod settings;

use crate::line::{Line, parse};
use crate::link::Link;
use crate::tree::Tree;

/// The frames between two `tree` asks while nothing is clicked, so a key pressed in the view
/// shows in the panel.
pub const TREE_EVERY_FRAMES: u64 = 30;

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
}

impl Model {
    /// Sends `line` over `link` and takes each reply into the tree; gives the replies.
    pub fn send(&mut self, line: &str, link: &mut dyn Link) -> Vec<String> {
        let replies = link.send(line);
        for r in &replies {
            let l = parse(r);
            if let Line::Err { field, why } = &l {
                self.last_err = Some(format!("{line}: field {field}: {why}"));
            }
            self.tree.take(&l);
        }
        replies
    }

    /// Asks `link` for the whole tree again.
    pub fn refresh(&mut self, link: &mut dyn Link) {
        self.send("tree", link);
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

    /// Draws the inspector panel into `ui`; gives the lines its clicks send.
    pub fn draw(&mut self, ui: &mut egui::Ui) -> Vec<String> {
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
                settings::draw(ui, p, &mut send);
            }
        });
        send
    }
}
