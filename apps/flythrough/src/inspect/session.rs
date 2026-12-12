//! One client's session: a line in, its reply lines out, over a [`Host`] (the run, or a
//! [`Sink`] in the tests). The same code runs with or without the socket's threads.

use super::tree::{entry_row, field};
use super::verbs::{act, entry_at, flip, set, step};
use crate::hud::menu::{Activated, RunView, entries};
use crate::hud::pages::{self, Page};
use crate::hud::{HudStats, Modes};
use crate::toggles::{Act, press};
use svet_render::hud::HudColor;

/// The protocol's version: `hello` checks it, and a change of a verb or a field bumps it.
pub const VERSION: u32 = 1;

/// The verbs a session answers, in the order an unknown verb's error names them.
pub const VERBS: &[&str] = &[
    "hello", "tree", "scene", "get", "flip", "step", "set", "act", "watch", "unwatch", "rows",
    "files", "open", "pause", "play",
];

/// The first words of the lines a session sends: the protocol's own vocabulary, which a
/// client names (a page may share one: `notice`).
pub const REPLIES: &[&str] = &[
    "ok", "err", "entry", "node", "file", "value", "glance", "notice", "row", "end",
];

/// The streams a client may watch.
pub const STREAMS: &[&str] = &["glance", "notices"];

/// The pages `rows` answers.
pub const PAGES: &[&str] = &["place", "perf", "light", "memory", "notice"];

/// What a session reads and changes: the modes, the run's flags beside them, the menu's
/// activations as the run takes them, and the notice the window shows.
pub trait Host {
    fn modes(&self) -> &Modes;
    fn view(&self) -> RunView;
    /// The menu's `Enter` (or an arrow's step) on an entry, as the run takes it.
    fn activate(&mut self, a: Activated);
    /// The notice row the window shows now, if any.
    fn notice(&self) -> Option<&str>;
    /// Shows `text` in the window's notice row from now, as a change the session made to the
    /// entry `label` (the run names a toggle's change as a key press does).
    fn show(&mut self, label: &str, text: String);
    /// Writes `page`'s rows as the window draws them into `text`, one per line, and their
    /// colours into `colors`, both cleared first.
    fn page(&mut self, page: Page, text: &mut String, colors: &mut Vec<HudColor>);
    /// Restarts the run with `kind`'s flag set to `value` (`open`): `Err` with the reason when
    /// the run's flags refuse it.
    fn open(&mut self, kind: super::files::Kind, value: &str) -> Result<(), String>;
    /// Holds the run's tick and time of day, lets them go, or lets one tick through (and
    /// holds); gives whether the run is held and the tick it is at or will stop at.
    fn hold(&mut self, hold: Hold) -> (bool, u64);
}

/// What `pause`, `play` and a bare `step` ask of the run's tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Pause,
    Play,
    /// One tick, then held.
    Step,
}

/// `ok paused TICK` or `ok playing TICK`: the run's hold and its tick.
fn held(host: &mut dyn Host, hold: Hold) -> String {
    let (paused, tick) = host.hold(hold);
    let state = if paused { "paused" } else { "playing" };
    format!("ok\t{state}\t{tick}")
}

/// The frame's figures a `glance` line carries, in ms: the frame's wall time, the render
/// thread's CPU from the frame's start to its submit (`main`), the bake thread's step (none
/// while it is off) and the GPU passes' total (none while the pass timer is off).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glance {
    pub frame_ms: f32,
    pub main_ms: f32,
    pub bake_ms: Option<f32>,
    pub gpu_ms: Option<f32>,
}

impl Glance {
    /// `glance FRAME MAIN BAKE GPU FPS`, one decimal, `-` for a figure absent this frame.
    pub fn line(&self) -> String {
        let opt = |v: Option<f32>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.1}"));
        let fps = if self.frame_ms > 0.0 {
            format!("{:.1}", 1000.0 / self.frame_ms)
        } else {
            "-".to_owned()
        };
        format!(
            "glance\t{:.1}\t{:.1}\t{}\t{}\t{fps}",
            self.frame_ms,
            self.main_ms,
            opt(self.bake_ms),
            opt(self.gpu_ms)
        )
    }
}

/// One client's state: what it watches, and the last notice it was sent.
#[derive(Debug, Default)]
pub struct Session {
    glance: bool,
    notices: bool,
    /// The last notice seen and when it was set (the run's clock, ms).
    seen: Option<(String, f64)>,
    /// Reused buffers: a page's rows and their colours.
    text: String,
    colors: Vec<HudColor>,
}

pub(super) fn err(at: usize, why: impl std::fmt::Display) -> String {
    format!("err\t{at}\t{why}")
}

impl Session {
    /// Answers one line from the client into `out`, one reply line each push.
    pub fn handle(&mut self, line: &str, host: &mut dyn Host, out: &mut Vec<String>) {
        let line = line.trim_end_matches(['\r', '\n']);
        let fields: Vec<&str> = line.split('\t').collect();
        let arg = |i: usize| fields.get(i).copied().filter(|f| !f.is_empty());
        match fields[0] {
            "hello" => out.push(hello(arg(1))),
            "tree" => {
                let (m, v) = (host.modes(), host.view());
                out.extend(entries().map(|e| entry_row(&e, m, &v)));
                out.push("end".to_owned());
            }
            "scene" => {
                let (m, v) = (host.modes(), host.view());
                out.extend(
                    super::scene::nodes(m, &v)
                        .iter()
                        .map(super::scene::node_row),
                );
                out.push("end".to_owned());
            }
            "get" => match entry_at(arg(1)) {
                Ok(e) => out.push(format!(
                    "value\t{}\t{}",
                    e.label,
                    field(&e.words(host.modes(), &host.view()))
                )),
                Err(e) => out.push(e),
            },
            "flip" => out.push(flip(arg(1), host)),
            "step" if fields.len() == 1 => out.push(held(host, Hold::Step)),
            "step" => out.push(step(arg(1), arg(2), host)),
            "pause" => out.push(held(host, Hold::Pause)),
            "play" => out.push(held(host, Hold::Play)),
            "set" => out.push(set(arg(1), arg(2), host)),
            "act" => out.push(act(arg(1), host)),
            "watch" | "unwatch" => out.push(self.watch(fields[0] == "watch", arg(1))),
            "rows" => self.rows(arg(1), host, out),
            "files" => super::files::files(arg(1), out),
            "open" => out.push(match super::files::target(arg(1)) {
                Ok((kind, value)) => match host.open(kind, &value) {
                    Ok(()) => format!("ok\topen\t{}\t{}", kind.name(), field(&value)),
                    Err(why) => err(2, why),
                },
                Err(line) => line,
            }),
            "" => out.push(err(1, format!("empty line; verbs: {}", VERBS.join(", ")))),
            verb => out.push(err(
                1,
                format!("no verb \"{verb}\"; verbs: {}", VERBS.join(", ")),
            )),
        }
    }

    /// The watched streams' lines for this frame into `out`: the frame's `glance` (none on a
    /// frame with no figures), and `notice TEXT` when the window's notice changed since the
    /// last frame (`notice` its text and when it was set).
    pub fn frame(
        &mut self,
        glance: Option<&Glance>,
        notice: Option<(&str, f64)>,
        out: &mut Vec<String>,
    ) {
        if self.glance
            && let Some(g) = glance
        {
            out.push(g.line());
        }
        if let Some((text, at)) = notice
            && self
                .seen
                .as_ref()
                .is_none_or(|(t, a)| *a != at || t != text)
        {
            self.seen = Some((text.to_owned(), at));
            if self.notices {
                out.push(format!("notice\t{}", field(text)));
            }
        }
    }

    /// `rows PAGE`: the page's rows as the window draws them, `row PAGE N COLOUR TEXT` from
    /// `N` 1, then `end`.
    fn rows(&mut self, page: Option<&str>, host: &mut dyn Host, out: &mut Vec<String>) {
        match page {
            Some("notice") => {
                if let Some(n) = host.notice() {
                    out.push(format!("row\tnotice\t1\twhite\t{}", field(n)));
                }
                out.push("end".to_owned());
            }
            Some(p) => match Page::of_name(p) {
                Some(page) => {
                    host.page(page, &mut self.text, &mut self.colors);
                    for (n, (line, &c)) in self.text.lines().zip(&self.colors).enumerate() {
                        out.push(format!(
                            "row\t{p}\t{}\t{}\t{}",
                            n + 1,
                            color_name(c),
                            field(line)
                        ));
                    }
                    out.push("end".to_owned());
                }
                None => out.push(err(
                    2,
                    format!("no page \"{p}\"; pages: {}", PAGES.join(", ")),
                )),
            },
            None => out.push(err(
                2,
                format!("rows needs a page; pages: {}", PAGES.join(", ")),
            )),
        }
    }

    fn watch(&mut self, on: bool, stream: Option<&str>) -> String {
        let verb = if on { "watch" } else { "unwatch" };
        match stream {
            Some("glance") => {
                self.glance = on;
                format!("ok\t{verb}\tglance")
            }
            Some("notices") => {
                self.notices = on;
                format!("ok\t{verb}\tnotices")
            }
            Some(s) => err(
                2,
                format!("no stream \"{s}\"; streams: {}", STREAMS.join(", ")),
            ),
            None => err(
                2,
                format!("{verb} needs a stream; streams: {}", STREAMS.join(", ")),
            ),
        }
    }
}

fn hello(version: Option<&str>) -> String {
    let speaks = format!("this fly-through speaks {VERSION}");
    match version.map(str::parse::<u32>) {
        Some(Ok(VERSION)) => format!(
            "ok\tsvet-inspect\t{VERSION}\tflythrough\t{}\t{}",
            env!("CARGO_PKG_VERSION"),
            PAGES.join(",")
        ),
        Some(Ok(n)) => err(2, format!("protocol {n}; {speaks}")),
        Some(Err(_)) => err(
            2,
            format!("protocol \"{}\"; {speaks}", version.unwrap_or("")),
        ),
        None => err(2, format!("hello needs a version; {speaks}")),
    }
}

/// The name a row's colour goes by on the line.
fn color_name(c: HudColor) -> &'static str {
    match c {
        HudColor::White => "white",
        HudColor::Yellow => "yellow",
        HudColor::Red => "red",
        HudColor::Gray => "gray",
    }
}

/// A host over modes alone: a toggle flips and a number steps as the run's would, an action
/// is kept in [`Sink::acts`] in place of the run's, and the notice is what the session shows.
/// The tests' host.
pub struct Sink {
    pub modes: Modes,
    pub view: RunView,
    pub acts: Vec<Act>,
    pub notice: Option<String>,
    /// The run's clock the flips read, ms.
    pub now_ms: f64,
    /// The stats the pages are written from: [`HudStats::fixed`] to start.
    pub stats: HudStats,
    /// Each `open` taken, its kind's name and value, in place of the run's restart.
    pub opens: Vec<(&'static str, String)>,
    /// `pause`'s hold and the tick a `step` moves, in place of the run's.
    pub paused: bool,
    pub tick: u64,
}

impl Sink {
    pub fn new(modes: Modes, view: RunView) -> Self {
        Self {
            modes,
            view,
            acts: Vec::new(),
            notice: None,
            now_ms: 0.0,
            stats: HudStats::fixed(),
            opens: Vec::new(),
            paused: false,
            tick: 0,
        }
    }
}

impl Host for Sink {
    fn modes(&self) -> &Modes {
        &self.modes
    }

    fn view(&self) -> RunView {
        self.view
    }

    fn activate(&mut self, a: Activated) {
        match a {
            Activated::Toggle(t) => {
                press(t, &mut self.modes, self.now_ms);
            }
            Activated::Step(t, d) => {
                if let Some(n) = t.number {
                    (n.step)(&mut self.modes, d);
                }
            }
            Activated::Action(act) => self.acts.push(act),
            Activated::Refused(_) | Activated::Choose { .. } | Activated::Assign { .. } => {}
        }
    }

    fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    fn show(&mut self, _label: &str, text: String) {
        self.notice = Some(text);
    }

    fn page(&mut self, page: Page, text: &mut String, colors: &mut Vec<HudColor>) {
        pages::write(page, &self.stats, None, text, colors);
    }

    fn open(&mut self, kind: super::files::Kind, value: &str) -> Result<(), String> {
        self.opens.push((kind.name(), value.to_owned()));
        Ok(())
    }

    fn hold(&mut self, hold: Hold) -> (bool, u64) {
        self.paused = hold != Hold::Play;
        self.tick += u64::from(hold == Hold::Step);
        (self.paused, self.tick)
    }
}
