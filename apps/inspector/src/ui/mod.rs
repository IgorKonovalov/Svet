//! The window: the connection's state, the glance figures and the tabs at the top; the
//! settings tab's side bar of the tree's groups with a search box and the open group's panel
//! (or, while the search holds a word, every group's matches); the readings tab's pages; the
//! log tab's notices. The title bar carries the first page's rows (the eye's place). Everything
//! it names comes from the lines.

pub mod log;
pub mod readings;
pub mod search;
pub mod settings;

use crate::client::{Client, GlanceRow, Line, VERSION, hello_pages};
use crate::tree::Tree;
use std::time::Duration;

/// How often the window asks for the whole tree again, so keys pressed in the fly-through's
/// window show here.
pub const TREE_EVERY: Duration = Duration::from_secs(1);

/// The window's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Settings,
    Readings,
    Log,
}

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
    /// The group the side bar picked; the first while none is.
    group: Option<String>,
    search: String,
    tab: Tab,
    /// The pages `hello` named; `rows` asks each with the tree.
    pages: Vec<String>,
    readings: readings::Readings,
    log: log::Log,
    /// The title last set, so the viewport is told only of a change.
    title: String,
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
            group: None,
            search: String::new(),
            tab: Tab::Settings,
            pages: Vec::new(),
            readings: readings::Readings::default(),
            log: log::Log::default(),
            title: String::new(),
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
                    .and_then(|()| c.send(&["watch", "glance"]))
                    .and_then(|()| c.send(&["watch", "notices"]));
                self.status = match sent {
                    Ok(()) => format!("connected to {}", self.url),
                    Err(e) => format!("{}: {e}", self.url),
                };
                self.client = Some(c);
                self.asked = None;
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
        let mut changed = false;
        for line in c.poll() {
            match &line {
                Line::Glance(g) => self.glance = Some(*g),
                Line::Err { field, why } => self.last_err = Some(format!("field {field}: {why}")),
                Line::Notice(text) => {
                    self.log.push(now_s, text);
                    changed = true;
                }
                Line::Ok(f) if self.pages.is_empty() => self.pages = hello_pages(f),
                Line::Closed => closed = true,
                _ => {}
            }
            self.tree.take(&line);
            self.readings.take(&line);
        }
        if closed {
            self.status = format!("{} closed", self.url);
            self.client = None;
            return;
        }
        // A notice means a value moved in the run: the tree and the pages are asked again
        // at once.
        if changed
            || self
                .asked
                .is_none_or(|t| now_s - t >= TREE_EVERY.as_secs_f64())
        {
            self.asked = Some(now_s);
            let mut sent = c.send(&["tree"]);
            for p in &self.pages {
                sent = sent.and_then(|()| c.send(&["rows", p]));
            }
            if sent.is_err() {
                self.client = None;
            }
        }
    }

    /// The title: the first page's rows on one line, after the address.
    fn title(&self) -> String {
        let place = self
            .pages
            .first()
            .map(|p| self.readings.page(p))
            .unwrap_or_default()
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        if place.is_empty() {
            format!("inspector {}", self.url)
        } else {
            format!("inspector {}: {place}", self.url)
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
        ui.horizontal(|ui| {
            for (tab, name) in [
                (Tab::Settings, "Settings"),
                (Tab::Readings, "Readings"),
                (Tab::Log, "Log"),
            ] {
                ui.selectable_value(&mut self.tab, tab, name);
            }
        });
    }

    fn side(&mut self, ui: &mut egui::Ui) {
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("search"));
        ui.separator();
        let mut seen: Vec<&str> = Vec::new();
        for e in &self.tree.entries {
            if !seen.contains(&e.group.as_str()) {
                seen.push(&e.group);
            }
        }
        let open = self
            .group
            .clone()
            .or_else(|| seen.first().map(|g| (*g).to_owned()));
        for g in seen {
            if ui.selectable_label(open.as_deref() == Some(g), g).clicked() {
                self.group = Some(g.to_owned());
                self.search.clear();
            }
        }
    }

    fn panels(&mut self, ui: &mut egui::Ui) {
        let mut send = Vec::new();
        let panels = settings::panels(&self.tree.entries, &self.search);
        let searching = !self.search.trim().is_empty();
        let open = self
            .group
            .clone()
            .or_else(|| panels.first().map(|p| p.group.to_owned()));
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
        if let Some(c) = self.client.as_mut() {
            for line in send {
                let fields: Vec<&str> = line.iter().map(String::as_str).collect();
                let _ = c.send(&fields);
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now_s = ui.input(|i| i.time);
        self.read(now_s);
        let title = self.title();
        if title != self.title {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        egui::Panel::top("glance").show(ui, |ui| self.header(ui));
        match self.tab {
            Tab::Settings => {
                egui::Panel::left("groups").show(ui, |ui| self.side(ui));
                egui::CentralPanel::default().show(ui, |ui| self.panels(ui));
            }
            Tab::Readings => {
                egui::CentralPanel::default().show(ui, |ui| readings::draw(ui, &self.readings));
            }
            Tab::Log => {
                egui::CentralPanel::default().show(ui, |ui| log::draw(ui, &self.log));
            }
        }
        // The tree's refresh and the glance arrive as lines, which wake the window; this keeps
        // the once-a-second `tree` asked while nothing else arrives.
        ui.ctx().request_repaint_after(TREE_EVERY);
    }
}
