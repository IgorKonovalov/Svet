//! The readings tab: the pages `rows` answers, each a block of text rows in a monospace font,
//! coloured as the fly-through's overlay colours them. The page names come from the window's
//! asks; the rows from the lines.

use crate::client::{Line, RowLine};

/// The pages' last answers, in the order first asked.
#[derive(Debug, Default)]
pub struct Readings {
    pub pages: Vec<(String, Vec<RowLine>)>,
    /// Rows of the answers being read, keyed by page, until their `end`.
    reading: Vec<(String, Vec<RowLine>)>,
}

impl Readings {
    /// Takes one line: a `row` joins its page's answer being read, and `end` makes every page
    /// read since the last `end` the shown one.
    pub fn take(&mut self, line: &Line) {
        match line {
            Line::Row(r) => match self.reading.iter_mut().find(|(p, _)| *p == r.page) {
                Some((_, rows)) => rows.push(r.clone()),
                None => self.reading.push((r.page.clone(), vec![r.clone()])),
            },
            Line::End => {
                for (page, rows) in self.reading.drain(..) {
                    match self.pages.iter_mut().find(|(p, _)| *p == page) {
                        Some((_, old)) => *old = rows,
                        None => self.pages.push((page, rows)),
                    }
                }
            }
            _ => {}
        }
    }

    /// The rows of `page`'s last answer.
    pub fn page(&self, page: &str) -> &[RowLine] {
        self.pages
            .iter()
            .find(|(p, _)| p == page)
            .map_or(&[], |(_, rows)| rows.as_slice())
    }
}

/// The colour a row's colour name draws in.
pub fn color(name: &str) -> egui::Color32 {
    match name {
        "yellow" => egui::Color32::YELLOW,
        "red" => egui::Color32::RED,
        "gray" => egui::Color32::GRAY,
        _ => egui::Color32::WHITE,
    }
}

/// Draws every page, a heading and its rows each.
pub fn draw(ui: &mut egui::Ui, readings: &Readings) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (page, rows) in &readings.pages {
            ui.heading(page);
            for r in rows {
                ui.label(
                    egui::RichText::new(&r.text)
                        .monospace()
                        .color(color(&r.color)),
                );
            }
            ui.separator();
        }
    });
}
