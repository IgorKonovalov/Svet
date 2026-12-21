//! The readings tab: the pages `rows` answers, each a block of text rows in a monospace font,
//! coloured as the fly-through's overlay colours them. The page names come from the window's
//! asks; the rows from the lines.

use crate::line::{Line, RowLine};

/// The pages' last answers, in the order first asked.
#[derive(Debug, Default)]
pub struct Readings {
    pub pages: Vec<(String, Vec<RowLine>)>,
    /// Optional page promoted to the top of the Readings dock when selected from the Inspector.
    pub focus_page: Option<String>,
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

/// Draws every page, a heading and its rows each, promoting `readings.focus_page` to the top.
pub fn draw(ui: &mut egui::Ui, readings: &Readings) {
    let draw_page = |ui: &mut egui::Ui, page: &str, rows: &[RowLine]| {
        ui.heading(page);
        for r in rows {
            ui.label(
                egui::RichText::new(&r.text)
                    .monospace()
                    .color(color(&r.color)),
            );
        }
        ui.separator();
    };
    egui::ScrollArea::vertical().show(ui, |ui| {
        if let Some(focus) = readings.focus_page.as_deref()
            && let Some((page, rows)) = readings.pages.iter().find(|(p, _)| p == focus)
        {
            draw_page(ui, page, rows);
        }
        for (page, rows) in &readings.pages {
            if readings.focus_page.as_deref() == Some(page.as_str()) {
                continue;
            }
            draw_page(ui, page, rows);
        }
    });
}
