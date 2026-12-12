//! The log tab: every `notice` the fly-through sent since the connection, with the time it
//! arrived on egui's clock, newest last.

/// The notices, each with the seconds since the window started.
#[derive(Debug, Default)]
pub struct Log {
    pub lines: Vec<(f64, String)>,
}

impl Log {
    /// Files a notice that arrived at `at_s`.
    pub fn push(&mut self, at_s: f64, text: &str) {
        self.lines.push((at_s, text.to_owned()));
    }
}

/// Draws the log, scrolled to its end.
pub fn draw(ui: &mut egui::Ui, log: &Log) {
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for (at, text) in &log.lines {
                ui.monospace(format!("{:>8.1} s  {text}", at));
            }
        });
}
