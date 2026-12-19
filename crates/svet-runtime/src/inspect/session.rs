//! One client's `svet-inspect` session: a tab-separated command line in, its reply lines out,
//! over any [`Host`]. Runs identically in-process (for `svet-editor`) or behind
//! [`super::Server`].

use svet_render::hud::HudColor;

/// The protocol's version: `hello` checks it, and a change of a verb or field bumps it.
pub const VERSION: u32 = 1;

/// The verbs a session answers, in the order an unknown verb's error names them.
pub const VERBS: &[&str] = &[
    "hello", "tree", "scene", "get", "flip", "step", "set", "act", "watch", "unwatch", "rows",
    "files", "open", "pause", "play",
];

/// The first words of the lines a session sends: the protocol's own vocabulary.
pub const REPLIES: &[&str] = &[
    "ok", "err", "entry", "node", "file", "value", "glance", "notice", "row", "end",
];

/// The streams a client may watch.
pub const STREAMS: &[&str] = &["glance", "notices"];

/// Identity and reading-page list advertised by [`Host::hello`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hello {
    /// Application identifier written in the `ok svet-inspect V APP VER PAGES` reply.
    pub app: &'static str,
    /// Human-readable host name used in version mismatch errors (`this {label} speaks {VERSION}`).
    pub label: &'static str,
    /// Application version string written in the `hello` reply.
    pub version: &'static str,
    /// Reading pages `rows` answers (advertised comma-separated in `hello`).
    pub pages: &'static [&'static str],
}

impl Default for Hello {
    fn default() -> Self {
        Self {
            app: "svet",
            label: "host",
            version: env!("CARGO_PKG_VERSION"),
            pages: &[],
        }
    }
}

/// Static UI role hints a host supplies to an editor (ADR-0115): toolbar entries, scroll-wheel
/// actions, main-menu group lists and fixed key-help rows.
///
/// An editor renders whatever [`Roles`] a host supplies without naming any game-specific entry,
/// group or page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Roles {
    /// Entry labels shown as one-click buttons on the toolbar.
    pub toolbar: &'static [&'static str],
    /// Entry labels representing the mouse wheel's actions as buttons.
    pub wheel: &'static [&'static str],
    /// Main menu sections between File and Help: `(menu_title, &[group_names])`.
    pub menus: &'static [(&'static str, &'static [&'static str])],
    /// Static key-binding help rows shown in the Help -> Keys window: `(key, description)`.
    pub fixed_keys: &'static [(&'static str, &'static str)],
}

/// What `pause`, `play` and a bare `step` ask of the host's simulation tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Freeze the simulation tick.
    Pause,
    /// Resume the simulation tick.
    Play,
    /// Advance one tick, then hold paused.
    Step,
}

/// The frame's figures a `glance` line carries, in ms: wall time, main-thread CPU (`main`),
/// bake thread step (`bake`, `None` when off) and GPU passes total (`gpu`, `None` when off).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glance {
    /// Frame wall time in milliseconds.
    pub frame_ms: f32,
    /// Render-thread CPU time from frame start to submit, in milliseconds.
    pub main_ms: f32,
    /// Bake-thread step time in milliseconds, when running.
    pub bake_ms: Option<f32>,
    /// GPU pass timer total in milliseconds, when enabled.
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

/// Encodes `text` as a single tab-separated field: tabs and line breaks become spaces, and an
/// empty field becomes `-`.
pub fn field(text: &str) -> String {
    if text.is_empty() {
        return "-".to_owned();
    }
    text.replace(['\t', '\n', '\r'], " ")
}

/// Formats a protocol error reply pointing at 1-based field `at`.
pub fn err(at: usize, why: impl std::fmt::Display) -> String {
    format!("err\t{at}\t{why}")
}

/// Game-agnostic host trait answered by [`Session`] (ADR-0107, ADR-0115).
///
/// Every method has a minimal default so a game only implements the verbs it exposes.
pub trait Host {
    /// Application identity and reading pages for `hello`.
    fn hello(&self) -> Hello {
        Hello::default()
    }

    /// Pushes `entry\tGROUP\tLABEL\tKIND\tWORDS\tKEYS\tRANGE\tNEEDS` rows for `tree`
    /// (`Session` appends `end`).
    fn tree(&mut self, _out: &mut Vec<String>) {}

    /// Pushes `node\t...` hierarchy rows for `scene` (`Session` appends `end`).
    fn scene(&mut self, _out: &mut Vec<String>) {}

    /// Handles `files [DIR]`, pushing `file\tKIND\tPATH` rows plus `end`, or an `err` line.
    fn files(&mut self, _dir: Option<&str>, out: &mut Vec<String>) {
        out.push("end".to_owned());
    }

    /// Handles `open TARGET`, returning `ok\topen\tKIND\tVALUE` or an `err` line.
    fn open(&mut self, _target: Option<&str>) -> String {
        err(2, "open not supported")
    }

    /// Handles `get LABEL`, returning `value\tLABEL\tWORDS` or an `err` line.
    fn get(&mut self, _label: Option<&str>) -> String {
        err(2, "get not supported")
    }

    /// Handles `flip LABEL`, returning `ok\tLABEL\tWORDS` or an `err` line.
    fn flip(&mut self, _label: Option<&str>) -> String {
        err(2, "flip not supported")
    }

    /// Handles `step LABEL DIR`, returning `ok\tLABEL\tWORDS\tRANGE[\theld]` or an `err` line.
    fn step(&mut self, _label: Option<&str>, _dir: Option<&str>) -> String {
        err(2, "step not supported")
    }

    /// Handles `set LABEL WORDS`, returning `ok\tLABEL\tWORDS` or an `err` line.
    fn set(&mut self, _label: Option<&str>, _want: Option<&str>) -> String {
        err(2, "set not supported")
    }

    /// Handles `act LABEL`, returning `ok\tLABEL[\tWORDS]` or an `err` line.
    fn act(&mut self, _label: Option<&str>) -> String {
        err(2, "act not supported")
    }

    /// The current notice row shown by the host, if any (`rows notice`).
    fn notice(&self) -> Option<&str> {
        None
    }

    /// Writes `page`'s rows into `text` (one per line) and their colors into `colors`,
    /// returning `true` when `page` is known and `false` otherwise.
    fn page(&mut self, _page: &str, _text: &mut String, _colors: &mut Vec<HudColor>) -> bool {
        false
    }

    /// Applies `hold` (`pause`, `play`, or single-tick `step`) and returns `(paused, tick)`.
    fn hold(&mut self, _hold: Hold) -> (bool, u64) {
        (false, 0)
    }
}

/// One client's protocol state: watched streams, last seen notice, and reused page buffers.
#[derive(Debug, Default)]
pub struct Session {
    glance: bool,
    notices: bool,
    seen: Option<(String, f64)>,
    text: String,
    colors: Vec<HudColor>,
}

impl Session {
    /// Answers one client line into `out`, pushing one reply line per element.
    pub fn handle(&mut self, line: &str, host: &mut dyn Host, out: &mut Vec<String>) {
        let line = line.trim_end_matches(['\r', '\n']);
        let fields: Vec<&str> = line.split('\t').collect();
        let arg = |i: usize| fields.get(i).copied().filter(|f| !f.is_empty());
        match fields[0] {
            "hello" => out.push(hello(host.hello(), arg(1))),
            "tree" => {
                host.tree(out);
                out.push("end".to_owned());
            }
            "scene" => {
                host.scene(out);
                out.push("end".to_owned());
            }
            "get" => out.push(host.get(arg(1))),
            "flip" => out.push(host.flip(arg(1))),
            "step" if fields.len() == 1 => out.push(held(host, Hold::Step)),
            "step" => out.push(host.step(arg(1), arg(2))),
            "pause" => out.push(held(host, Hold::Pause)),
            "play" => out.push(held(host, Hold::Play)),
            "set" => out.push(host.set(arg(1), arg(2))),
            "act" => out.push(host.act(arg(1))),
            "watch" | "unwatch" => out.push(self.watch(fields[0] == "watch", arg(1))),
            "rows" => self.rows(arg(1), host, out),
            "files" => host.files(arg(1), out),
            "open" => out.push(host.open(arg(1))),
            "" => out.push(err(1, format!("empty line; verbs: {}", VERBS.join(", ")))),
            verb => out.push(err(
                1,
                format!("no verb \"{verb}\"; verbs: {}", VERBS.join(", ")),
            )),
        }
    }

    /// Emits watched-stream lines for this frame into `out`: `glance` when watching glance and
    /// figures exist, and `notice TEXT` when the notice changed since the previous frame.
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

    fn rows(&mut self, page: Option<&str>, host: &mut dyn Host, out: &mut Vec<String>) {
        let pages = host.hello().pages;
        match page {
            Some("notice") => {
                if let Some(n) = host.notice() {
                    out.push(format!("row\tnotice\t1\twhite\t{}", field(n)));
                }
                out.push("end".to_owned());
            }
            Some(p) => {
                self.text.clear();
                self.colors.clear();
                if host.page(p, &mut self.text, &mut self.colors) {
                    for (n, (line, &c)) in self.text.lines().zip(&self.colors).enumerate() {
                        out.push(format!(
                            "row\t{p}\t{}\t{}\t{}",
                            n + 1,
                            color_name(c),
                            field(line)
                        ));
                    }
                    out.push("end".to_owned());
                } else {
                    out.push(err(
                        2,
                        format!("no page \"{p}\"; pages: {}", pages.join(", ")),
                    ));
                }
            }
            None => out.push(err(
                2,
                format!("rows needs a page; pages: {}", pages.join(", ")),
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

fn held(host: &mut dyn Host, hold: Hold) -> String {
    let (paused, tick) = host.hold(hold);
    let state = if paused { "paused" } else { "playing" };
    format!("ok\t{state}\t{tick}")
}

fn hello(h: Hello, version: Option<&str>) -> String {
    let speaks = format!("this {} speaks {VERSION}", h.label);
    match version.map(str::parse::<u32>) {
        Some(Ok(VERSION)) => format!(
            "ok\tsvet-inspect\t{VERSION}\t{}\t{}\t{}",
            h.app,
            h.version,
            h.pages.join(",")
        ),
        Some(Ok(n)) => err(2, format!("protocol {n}; {speaks}")),
        Some(Err(_)) => err(
            2,
            format!("protocol \"{}\"; {speaks}", version.unwrap_or("")),
        ),
        None => err(2, format!("hello needs a version; {speaks}")),
    }
}

fn color_name(c: HudColor) -> &'static str {
    match c {
        HudColor::White => "white",
        HudColor::Yellow => "yellow",
        HudColor::Red => "red",
        HudColor::Gray => "gray",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestHost {
        paused: bool,
        tick: u64,
        on: bool,
    }

    impl Host for TestHost {
        fn hello(&self) -> Hello {
            Hello {
                app: "demo",
                label: "demo",
                version: "1.0.0",
                pages: &["stats", "notice"],
            }
        }

        fn tree(&mut self, out: &mut Vec<String>) {
            let state = if self.on { "on" } else { "off" };
            out.push(format!("entry\tmain\tflag\tflip\tflag {state}\t-\t-\t-"));
        }

        fn flip(&mut self, label: Option<&str>) -> String {
            if label == Some("flag") {
                self.on = !self.on;
                let state = if self.on { "on" } else { "off" };
                format!("ok\tflag\tflag {state}")
            } else {
                err(2, "unknown entry")
            }
        }

        fn page(&mut self, page: &str, text: &mut String, colors: &mut Vec<HudColor>) -> bool {
            if page == "stats" {
                text.push_str("fps 60\n");
                colors.push(HudColor::White);
                true
            } else {
                false
            }
        }

        fn hold(&mut self, hold: Hold) -> (bool, u64) {
            self.paused = hold != Hold::Play;
            self.tick += u64::from(hold == Hold::Step);
            (self.paused, self.tick)
        }
    }

    #[test]
    fn session_speaks_hello_tree_flip_hold_rows_and_watch() {
        let mut host = TestHost {
            paused: false,
            tick: 0,
            on: false,
        };
        let mut session = Session::default();
        let mut ask = |line: &str| {
            let mut out = Vec::new();
            session.handle(line, &mut host, &mut out);
            out
        };
        assert_eq!(
            ask("hello\t1"),
            ["ok\tsvet-inspect\t1\tdemo\t1.0.0\tstats,notice"]
        );
        assert_eq!(ask("hello\t9"), ["err\t2\tprotocol 9; this demo speaks 1"]);
        assert_eq!(
            ask("tree"),
            ["entry\tmain\tflag\tflip\tflag off\t-\t-\t-", "end"]
        );
        assert_eq!(ask("flip\tflag"), ["ok\tflag\tflag on"]);
        assert_eq!(ask("pause"), ["ok\tpaused\t0"]);
        assert_eq!(ask("step"), ["ok\tpaused\t1"]);
        assert_eq!(ask("play"), ["ok\tplaying\t1"]);
        assert_eq!(ask("rows\tstats"), ["row\tstats\t1\twhite\tfps 60", "end"]);
        assert_eq!(ask("watch\tglance"), ["ok\twatch\tglance"]);
        let mut stream = Vec::new();
        let g = Glance {
            frame_ms: 10.0,
            main_ms: 3.5,
            bake_ms: None,
            gpu_ms: Some(4.2),
        };
        session.frame(Some(&g), None, &mut stream);
        assert_eq!(stream, ["glance\t10.0\t3.5\t-\t4.2\t100.0"]);
    }
}
