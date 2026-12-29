//! One client's `svet-inspect` session: a tab-separated command line in, its reply lines out,
//! over any [`Host`]. Runs identically in-process (for `svet-editor`) or behind
//! [`super::Server`].

use svet_render::hud::HudColor;

/// The protocol's version: `hello` checks it, and a change of a verb or field bumps it.
pub const VERSION: u32 = 1;

/// The verbs a session answers, in the order an unknown verb's error names them.
pub const VERBS: &[&str] = &[
    "hello",
    "tree",
    "scene",
    "get",
    "flip",
    "step",
    "set",
    "act",
    "watch",
    "unwatch",
    "rows",
    "files",
    "open",
    "import",
    "pause",
    "play",
    "contour",
    "focus",
    "dump-profile",
    "belt",
    "specimen",
    "media",
];

/// The first words of the lines a session sends: the protocol's own vocabulary.
pub const REPLIES: &[&str] = &[
    "ok", "err", "entry", "node", "file", "value", "glance", "notice", "row", "contour", "slot",
    "specimen", "knob", "stat", "media", "end",
];

/// Default sample grid size and voxel spacing for `contour [SIZE] [STEP]`.
pub const CONTOUR_DEFAULT_SIZE: u32 = 48;
/// Default horizontal voxel spacing between adjacent contour samples.
pub const CONTOUR_DEFAULT_STEP: u32 = 8;

/// Top-down elevation sample grid returned by `contour [SIZE] [STEP]` over `svet-inspect`.
/// Each entry holds the top solid voxel `z` coordinate (`None` when a column has no solid hit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElevationGrid {
    /// Grid side length (`size x size`, `>= 1`).
    pub size: u32,
    /// Horizontal spacing between adjacent samples, in voxels (`>= 1`).
    pub step: u32,
    /// Horizontal world origin `[x0, y0]` of sample `(0, 0)`, in voxels.
    pub origin: [i32; 2],
    /// Minimum and maximum valid `z` present in `heights` (`[0, 0]` when all empty).
    pub range: [i32; 2],
    /// Row-major (`y * size + x`) top solid voxel `z` per column.
    pub heights: Vec<Option<i32>>,
}

impl ElevationGrid {
    /// Encodes the grid as tab-separated `contour` reply lines (excluding the trailing `end`).
    pub fn write_reply_lines(&self, out: &mut Vec<String>) {
        out.push(format!(
            "contour\t{}\t{}\t{}\t{}\t{}\t{}",
            self.size, self.step, self.origin[0], self.origin[1], self.range[0], self.range[1]
        ));
        let side = self.size as usize;
        let mut row = String::new();
        for y in 0..side {
            row.clear();
            let base = y * side;
            for x in 0..side {
                if x > 0 {
                    row.push(',');
                }
                match self.heights.get(base + x).copied().flatten() {
                    Some(z) => {
                        use std::fmt::Write as _;
                        let _ = write!(row, "{z}");
                    }
                    None => row.push('-'),
                }
            }
            out.push(format!("contour\trow\t{y}\t{row}"));
        }
    }

    /// Decodes a `contour` reply sequence into an [`ElevationGrid`]; returns `None` on malformed
    /// or error replies.
    pub fn parse_reply_lines(lines: &[String]) -> Option<Self> {
        let mut header: Option<(u32, u32, [i32; 2], [i32; 2])> = None;
        let mut heights: Vec<Option<i32>> = Vec::new();
        let mut rows_seen = 0usize;
        for line in lines {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.first().copied() != Some("contour") {
                continue;
            }
            if fields.get(1).copied() == Some("row") {
                let (size, _, _, _) = header?;
                let side = size as usize;
                let y: usize = fields.get(2)?.parse().ok()?;
                if y >= side {
                    return None;
                }
                let vals: Vec<&str> = fields.get(3)?.split(',').collect();
                if vals.len() != side {
                    return None;
                }
                for (x, v) in vals.into_iter().enumerate() {
                    heights[y * side + x] = if v == "-" {
                        None
                    } else {
                        Some(v.parse().ok()?)
                    };
                }
                rows_seen += 1;
            } else if fields.len() == 7 {
                let size: u32 = fields[1].parse().ok()?;
                let step: u32 = fields[2].parse().ok()?;
                let x0: i32 = fields[3].parse().ok()?;
                let y0: i32 = fields[4].parse().ok()?;
                let z_min: i32 = fields[5].parse().ok()?;
                let z_max: i32 = fields[6].parse().ok()?;
                if size == 0 || step == 0 {
                    return None;
                }
                header = Some((size, step, [x0, y0], [z_min, z_max]));
                heights = vec![None; (size as usize).checked_mul(size as usize)?];
            }
        }
        let (size, step, origin, range) = header?;
        if rows_seen != size as usize {
            return None;
        }
        Some(Self {
            size,
            step,
            origin,
            range,
            heights,
        })
    }
}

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
    /// Contextual placement pickers and the control entry labels shown in the viewport placement
    /// bar while that picker is active (non-`"none"`): `(picker_label, &[control_labels])`.
    pub placement: &'static [(&'static str, &'static [&'static str])],
    /// Static key-binding help rows shown in the Help -> Keys window: `(key, description)`.
    pub fixed_keys: &'static [(&'static str, &'static str)],
    /// Inspector group name that hosts the simulation clock (`Pause`/`Play` + `Step +1 tick`),
    /// if any (e.g. `entities`), keeping editor source free of host group literals (ADR-0115).
    pub sim_group: Option<&'static str>,
    /// Optional host toggle entry label controlling visibility of the 9-slot creative belt
    /// (e.g. `"show belt"`), keeping editor source free of host entry literals (ADR-0115).
    pub belt_toggle: Option<&'static str>,
    /// Optional host number entry label controlling the sky clock / time of day (e.g. `"time"`),
    /// keeping editor source free of host entry literals (ADR-0115).
    pub time_entry: Option<&'static str>,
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
    /// Monotonic generation bumped whenever the host's `tree`, `scene`, or `files` state changes,
    /// allowing editors to skip redundant refreshes on clean frames (ADR-0124).
    fn state_generation(&self) -> u64 {
        0
    }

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

    /// Handles `import PATH [copy]`, importing a `.vox` live without reloading the world
    /// (ADR-0125), returning `ok\timport\tNAME\tINDEX\t+ROWS` or an `err` line.
    fn import(&mut self, _path: Option<&str>, _copy: bool) -> String {
        err(2, "import not supported")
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

    /// Handles `focus ID`, aiming or selecting a live scene hierarchy instance (ADR-0124).
    fn focus(&mut self, _id: Option<&str>) -> String {
        err(2, "focus not supported")
    }

    /// Samples a top-down elevation grid (`size x size` cells spaced by `step` voxels) around the
    /// active camera for `contour [SIZE] [STEP]`; returns `None` when unsupported.
    fn contour(&mut self, _size: u32, _step: u32) -> Option<ElevationGrid> {
        None
    }

    /// Handles `dump-profile [ROOT]`, atomically writing the latest spike bundle
    /// (`trace.json`, `tree.txt`, `frame.png`, `pose.json`) into `live/profiles/latest/` (or
    /// `ROOT/latest/`), returning `ok\tdump-profile\t<dir>` or an `err` line (Plan 0193 Phase 1).
    fn dump_profile(&mut self, _root: Option<&str>) -> String {
        err(1, "dump-profile not supported")
    }

    /// Pushes `slot\t<1..9>\t<item_id|none>\t<label>\t<kind>\t<tile_id|none>\t<armed|holstered>`
    /// rows for `belt` (`Session` appends `end`; Plan 0198 Phase 4).
    fn belt(&mut self, _out: &mut Vec<String>) {}

    /// Handles `belt\tassign\t<1..9>\t<item|none>`: assigns or clears belt slot `slot` (1-based)
    /// without entering world placement.
    fn belt_assign(&mut self, _slot: u32, _item: Option<&str>) -> String {
        err(1, "belt not supported")
    }

    /// Handles `belt\tselect\t<1..9|off>`: arms 1-based slot `Some(n)` or holsters (`None`).
    fn belt_select(&mut self, _slot: Option<u32>) -> String {
        err(1, "belt not supported")
    }

    /// Handles `belt\tpick`: triggers world eyedropper pick onto the belt.
    fn belt_pick(&mut self) -> String {
        err(1, "belt not supported")
    }

    /// Pushes `specimen\t<id>\t<category>\t<label>` rows for `specimen\tlist` (`Session` appends
    /// `end`; ADR-0141, Plan 0199 Phase 2).
    fn specimen_list(&mut self, _out: &mut Vec<String>) {}

    /// Handles `specimen\tload\t<id>`: frames the specimen stage, loads preset `id`, and pushes
    /// `ok\tspecimen\tload\t<id>`, typed `knob` rows and `stat` rows (or an `err` line).
    fn specimen_load(&mut self, _id: &str, out: &mut Vec<String>) {
        out.push(err(1, "specimen not supported"));
    }

    /// Handles `specimen\tset\t<key>\t<val>`: mutates knob `key`, regrows and restamps the stage,
    /// and pushes `ok\tspecimen\tset\t<key>\t<val>`, updated `knob` and `stat` rows (or `err`).
    fn specimen_set(&mut self, _key: &str, _val: &str, out: &mut Vec<String>) {
        out.push(err(1, "specimen not supported"));
    }

    /// Handles `specimen\treset`: restores default knobs for the active specimen, restamps the
    /// stage, and pushes `ok\tspecimen\treset\t<id>`, updated `knob` and `stat` rows (or `err`).
    fn specimen_reset(&mut self, out: &mut Vec<String>) {
        out.push(err(1, "specimen not supported"));
    }

    /// Switches studio layout between isolated single-specimen stage, 7-stage lifecycle
    /// comparison row, and full showcase gallery.
    fn specimen_view(&mut self, _mode: &str, out: &mut Vec<String>) {
        out.push(err(1, "specimen not supported"));
    }

    /// Pushes `media\t<id>\t<kind>\t<x>\t<y>\t<z>\t<density>\t<r,g,b>\t<peak_temp_k>\t<buoyancy>\t<radius>\t<height>\t<coupled_light>`
    /// rows for `media\tlist` (`Session` appends `end`; ADR-0133, Plan 0181 Phase 3).
    fn media_list(&mut self, _out: &mut Vec<String>) {}

    /// Handles `media\tadd\t<fog|smoke|fire>[\t<x>\t<y>\t<z>[\t...]]`.
    fn media_add(&mut self, _args: &[&str], out: &mut Vec<String>) {
        out.push(err(1, "media not supported"));
    }

    /// Handles `media\tmove\t<id>\t<x>\t<y>\t<z>`.
    fn media_move(&mut self, _args: &[&str], out: &mut Vec<String>) {
        out.push(err(1, "media not supported"));
    }

    /// Handles `media\tset\t<id>\t<key>\t<val>`.
    fn media_set(&mut self, _args: &[&str], out: &mut Vec<String>) {
        out.push(err(1, "media not supported"));
    }

    /// Handles `media\tremove\t<id>`.
    fn media_remove(&mut self, _id: &str, out: &mut Vec<String>) {
        out.push(err(1, "media not supported"));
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
            "import" => match arg(2) {
                None => out.push(host.import(arg(1), false)),
                Some("copy") => out.push(host.import(arg(1), true)),
                Some(other) => out.push(err(2, format!("import: unexpected option \"{other}\""))),
            },
            "contour" => self.contour(arg(1), arg(2), host, out),
            "focus" => out.push(host.focus(arg(1))),
            "dump-profile" => out.push(host.dump_profile(arg(1))),
            "belt" => self.belt(arg(1), arg(2), arg(3), host, out),
            "specimen" => self.specimen(arg(1), arg(2), arg(3), host, out),
            "media" => self.media(&fields[1..], host, out),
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

    fn contour(
        &mut self,
        size_arg: Option<&str>,
        step_arg: Option<&str>,
        host: &mut dyn Host,
        out: &mut Vec<String>,
    ) {
        let size = match size_arg {
            Some(s) => match s.parse::<u32>() {
                Ok(n) if (4..=128).contains(&n) => n,
                _ => {
                    out.push(err(2, "contour size must be 4..=128"));
                    return;
                }
            },
            None => CONTOUR_DEFAULT_SIZE,
        };
        let step = match step_arg {
            Some(s) => match s.parse::<u32>() {
                Ok(n) if (1..=64).contains(&n) => n,
                _ => {
                    out.push(err(3, "contour step must be 1..=64"));
                    return;
                }
            },
            None => CONTOUR_DEFAULT_STEP,
        };
        match host.contour(size, step) {
            Some(grid) => {
                grid.write_reply_lines(out);
                out.push("end".to_owned());
            }
            None => out.push(err(1, "contour not supported")),
        }
    }

    fn belt(
        &mut self,
        sub: Option<&str>,
        a: Option<&str>,
        b: Option<&str>,
        host: &mut dyn Host,
        out: &mut Vec<String>,
    ) {
        match sub {
            None => {
                host.belt(out);
                out.push("end".to_owned());
            }
            Some("assign") => match a.and_then(|s| s.parse::<u32>().ok()) {
                Some(slot) if (1..=9).contains(&slot) => out.push(host.belt_assign(slot, b)),
                _ => out.push(err(3, "belt assign needs slot 1..9")),
            },
            Some("select") => match a {
                Some("off" | "none") => out.push(host.belt_select(None)),
                Some(s) => match s.parse::<u32>() {
                    Ok(slot) if (1..=9).contains(&slot) => out.push(host.belt_select(Some(slot))),
                    _ => out.push(err(3, "belt select needs slot 1..9 or off")),
                },
                None => out.push(err(3, "belt select needs slot 1..9 or off")),
            },
            Some("pick") => out.push(host.belt_pick()),
            Some(other) => out.push(err(
                2,
                format!("no belt action \"{other}\"; use assign, select, pick"),
            )),
        }
    }

    fn specimen(
        &mut self,
        sub: Option<&str>,
        a: Option<&str>,
        b: Option<&str>,
        host: &mut dyn Host,
        out: &mut Vec<String>,
    ) {
        let finish = |out: &mut Vec<String>, start: usize| {
            let has_err = out[start..].iter().any(|l| l.starts_with("err\t"));
            if !has_err {
                out.push("end".to_owned());
            }
        };
        match sub {
            None | Some("list") => {
                host.specimen_list(out);
                out.push("end".to_owned());
            }
            Some("load") => match a {
                Some(id) => {
                    let start = out.len();
                    host.specimen_load(id, out);
                    finish(out, start);
                }
                None => out.push(err(3, "specimen load needs a preset id")),
            },
            Some("set") => match (a, b) {
                (Some(key), Some(val)) => {
                    let start = out.len();
                    host.specimen_set(key, val, out);
                    finish(out, start);
                }
                (None, _) => out.push(err(3, "specimen set needs a knob key")),
                (Some(_), None) => out.push(err(4, "specimen set needs a value")),
            },
            Some("reset") => {
                let start = out.len();
                host.specimen_reset(out);
                finish(out, start);
            }
            Some("view" | "layout") => match a {
                Some(mode) => {
                    let start = out.len();
                    host.specimen_view(mode, out);
                    finish(out, start);
                }
                None => out.push(err(3, "specimen view needs single, lifecycle or gallery")),
            },
            Some(other) => out.push(err(
                2,
                format!("no specimen action \"{other}\"; use list, load, set, reset, layout"),
            )),
        }
    }

    fn media(&mut self, rest: &[&str], host: &mut dyn Host, out: &mut Vec<String>) {
        let sub = rest.first().copied().filter(|s| !s.is_empty());
        let args = if rest.len() > 1 { &rest[1..] } else { &[] };
        match sub {
            None | Some("list") => {
                host.media_list(out);
                out.push("end".to_owned());
            }
            Some("add") => host.media_add(args, out),
            Some("move") => host.media_move(args, out),
            Some("set") => host.media_set(args, out),
            Some("remove") => match args.first().copied().filter(|s| !s.is_empty()) {
                Some(id) => host.media_remove(id, out),
                None => out.push(err(3, "media remove needs a volume id")),
            },
            Some(other) => out.push(err(
                2,
                format!("no media action \"{other}\"; use add, move, set, remove, list"),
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
        HudColor::Amber => "yellow",
        HudColor::Red => "red",
        HudColor::Gray => "gray",
        HudColor::Cyan => "cyan",
        HudColor::Green => "green",
        HudColor::Slate => "slate",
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

        fn contour(&mut self, size: u32, step: u32) -> Option<ElevationGrid> {
            let mut heights = Vec::with_capacity((size * size) as usize);
            for y in 0..size {
                for x in 0..size {
                    heights.push(if x == 0 && y == 0 {
                        None
                    } else {
                        Some((x + y) as i32)
                    });
                }
            }
            Some(ElevationGrid {
                size,
                step,
                origin: [-8, -8],
                range: [1, (2 * size - 2) as i32],
                heights,
            })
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
        let reply = ask("contour\t4\t2");
        assert_eq!(reply.last().map(String::as_str), Some("end"));
        let decoded = ElevationGrid::parse_reply_lines(&reply).expect("valid contour reply");
        assert_eq!(decoded.size, 4);
        assert_eq!(decoded.step, 2);
        assert_eq!(decoded.origin, [-8, -8]);
        assert_eq!(decoded.range, [1, 6]);
        assert_eq!(decoded.heights[0], None);
        assert_eq!(decoded.heights[1], Some(1));
        assert_eq!(decoded.heights[15], Some(6));
        assert_eq!(
            ask("contour\t2\t2"),
            ["err\t2\tcontour size must be 4..=128"]
        );

        assert_eq!(ask("watch\tglance"), ["ok\twatch\tglance"]);
        assert_eq!(ask("belt"), ["end"]);
        assert_eq!(
            ask("belt\tassign\t0\tx"),
            ["err\t3\tbelt assign needs slot 1..9"]
        );
        assert_eq!(
            ask("belt\tselect\t99"),
            ["err\t3\tbelt select needs slot 1..9 or off"]
        );
        assert_eq!(ask("belt\tpick"), ["err\t1\tbelt not supported"]);
        assert_eq!(ask("specimen\tlist"), ["end"]);
        assert_eq!(
            ask("specimen\tload"),
            ["err\t3\tspecimen load needs a preset id"]
        );
        assert_eq!(
            ask("specimen\tload\toak"),
            ["err\t1\tspecimen not supported"]
        );
        assert_eq!(
            ask("specimen\tset\theight"),
            ["err\t4\tspecimen set needs a value"]
        );
        assert_eq!(
            ask("specimen\tset\theight\t150"),
            ["err\t1\tspecimen not supported"]
        );
        assert_eq!(ask("specimen\treset"), ["err\t1\tspecimen not supported"]);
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
