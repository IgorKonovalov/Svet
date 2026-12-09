//! The window: the connection's state and the glance figures at the top, the tree's entries
//! below, a button per entry the run can flip. Everything it names comes from the lines.

use crate::client::{Client, GlanceRow, Kind, Line, VERSION};
use crate::tree::Tree;
use std::time::Duration;

/// How often the window asks for the whole tree again, so keys pressed in the fly-through's
/// window show here.
pub const TREE_EVERY: Duration = Duration::from_secs(1);

/// The window's state.
pub struct App {
    url: String,
    client: Option<Client>,
    status: String,
    glance: Option<GlanceRow>,
    tree: Tree,
    /// When the tree was last asked for, on egui's clock (s).
    asked: Option<f64>,
    last_err: Option<String>,
}

impl App {
    /// The window over a connection to `url`, waking `ctx` as lines arrive.
    pub fn new(url: String, ctx: &egui::Context) -> Self {
        let mut app = Self {
            url,
            client: None,
            status: String::new(),
            glance: None,
            tree: Tree::default(),
            asked: None,
            last_err: None,
        };
        app.connect(ctx);
        app
    }

    fn connect(&mut self, ctx: &egui::Context) {
        let wake = ctx.clone();
        match Client::connect(&self.url, move || wake.request_repaint()) {
            Ok(mut c) => {
                let version = VERSION.to_string();
                let sent = c
                    .send(&["hello", &version])
                    .and_then(|()| c.send(&["watch", "glance"]));
                self.status = match sent {
                    Ok(()) => format!("connected to {}", self.url),
                    Err(e) => format!("{}: {e}", self.url),
                };
                self.client = Some(c);
            }
            Err(e) => {
                self.status = format!("no fly-through at {} ({e})", self.url);
                self.client = None;
            }
        }
    }

    fn read(&mut self, now_s: f64) {
        let Some(c) = self.client.as_mut() else {
            return;
        };
        let mut closed = false;
        for line in c.poll() {
            match &line {
                Line::Glance(g) => self.glance = Some(*g),
                Line::Err { field, why } => self.last_err = Some(format!("field {field}: {why}")),
                Line::Closed => closed = true,
                _ => {}
            }
            self.tree.take(&line);
        }
        if closed {
            self.status = format!("{} closed", self.url);
            self.client = None;
            return;
        }
        if self
            .asked
            .is_none_or(|t| now_s - t >= TREE_EVERY.as_secs_f64())
        {
            self.asked = Some(now_s);
            if c.send(&["tree"]).is_err() {
                self.client = None;
            }
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.status);
            if self.client.is_none() && ui.button("connect").clicked() {
                let ctx = ui.ctx().clone();
                self.connect(&ctx);
            }
        });
        let ms = |v: Option<f32>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.1}"));
        if let Some(g) = self.glance {
            ui.monospace(format!(
                "frame {:.1}  main {:.1}  bake {}  gpu {} ms   {} fps",
                g.frame_ms,
                g.main_ms,
                ms(g.bake_ms),
                ms(g.gpu_ms),
                ms(g.fps)
            ));
        }
        if let Some(e) = &self.last_err {
            ui.colored_label(egui::Color32::YELLOW, e);
        }
    }

    fn entries(&mut self, ui: &mut egui::Ui) {
        let mut flip = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for e in &self.tree.entries {
                ui.horizontal(|ui| {
                    let on = e.needs.is_none();
                    let r = match e.kind {
                        Kind::Flip => ui.add_enabled(on, egui::Button::new(&e.words)),
                        Kind::Number | Kind::Action => {
                            ui.add_enabled(false, egui::Label::new(&e.words))
                        }
                    };
                    if r.clicked() {
                        flip = Some(e.label.clone());
                    }
                    if let Some(n) = &e.needs {
                        r.on_disabled_hover_text(n);
                    }
                    if !e.keys.is_empty() {
                        ui.weak(&e.keys);
                    }
                });
            }
        });
        if let (Some(label), Some(c)) = (flip, self.client.as_mut()) {
            let _ = c.send(&["flip", &label]);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now_s = ui.input(|i| i.time);
        self.read(now_s);
        egui::CentralPanel::default().show(ui, |ui| {
            self.header(ui);
            ui.separator();
            self.entries(ui);
        });
        // The tree's refresh and the glance arrive as lines, which wake the window; this keeps
        // the once-a-second `tree` asked while nothing else arrives.
        ui.ctx().request_repaint_after(TREE_EVERY);
    }
}
