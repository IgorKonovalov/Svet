//! The line protocol (ADR-0093, kept by ADR-0115): `--inspect [ADDR]` opens a loopback port
//! whose clients speak tab-separated lines whose words are the key table's (`hello`, `tree`,
//! `scene`, `files`, `open`, `get`, `flip`, `step`, `set`, `act`, `pause`, `play`, `watch`,
//! `rows`); the editor's panels speak the same lines in process ([`crate::app::Flythrough::inspect_line`]). A client line is the menu's own move on
//! an entry, taken in the frame that drains it ([`Run::inspect_step`], at the frame's input
//! step), so a `flip` is the menu's `Enter`.
//!
//! [`session`] answers one line at a time over a [`Host`] with no thread; `verbs` moves an
//! entry as the menu would; [`server`] holds the socket's threads; [`tree`] writes the rows
//! over `hud::menu::entries`.

pub mod files;
pub mod roles;
pub mod scene;
pub mod server;
pub mod session;
pub mod tree;
mod verbs;

#[cfg(all(test, feature = "profiler"))]
mod tests;

pub use server::Server;
pub use session::{Glance, Host, Session, Sink};

use crate::cli::flags::Parsing;
use crate::cli::table::{Flag, Section};
use crate::hud::Modes;
use crate::hud::menu::{Activated, RunView};
use crate::hud::pages::Page;
use crate::run::Run;
use std::net::SocketAddr;
use svet_render::hud::HudColor;

/// Why a `--tester` run refuses `--inspect`: the tester's build opens no port (ADR-0054,
/// ADR-0115).
pub const TESTER_REFUSAL: &str = "--tester opens no port; it does not take --inspect";

/// The port `--inspect` opens with no address.
pub const DEFAULT_PORT: u16 = 8586;

/// `--inspect`: the address to open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InspectArgs {
    pub addr: Option<SocketAddr>,
}

/// The default address, `127.0.0.1:8586`.
pub fn default_addr() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT))
}

/// `ADDR` as a loopback socket address: `IP:PORT`, the IP a loopback one.
pub fn parse_addr(text: &str) -> Result<SocketAddr, String> {
    let addr: SocketAddr = text
        .parse()
        .map_err(|e| format!("\"{text}\" is no IP:PORT ({e})"))?;
    if !addr.ip().is_loopback() {
        return Err(format!(
            "{addr} is not loopback; the inspector listens on 127.0.0.1 only"
        ));
    }
    Ok(addr)
}

/// The inspector's rows of `--help`.
pub(crate) fn sections() -> Vec<Section<Parsing>> {
    vec![Section {
        title: "Inspector",
        flags: vec![Flag::optional(
            &["--inspect"],
            "ADDR",
            "open a loopback port for agents: tab-separated lines (hello, \
                 tree, scene, files, open, get, flip, step, set, act, pause, play, watch \
                 glance|notices, rows PAGE); port 0 takes a free one and prints it \
                 [127.0.0.1:8586]",
            |p: &mut Parsing, v| {
                p.args.inspect.addr = Some(match v {
                    Some(v) => parse_addr(v.text).map_err(|e| format!("{}: {e}", v.flag))?,
                    None => default_addr(),
                });
                Ok(())
            },
        )],
    }]
}

/// The run's server for `--inspect`: `None` without the flag, or with the reason printed
/// when the port does not open. Prints `inspector: listening on ADDR`.
pub(crate) fn open(args: &InspectArgs) -> Option<Server> {
    let addr = args.addr?;
    let server = match Server::bind(addr) {
        Ok(s) => s,
        Err(e) => {
            println!("inspector: {addr} did not open ({e})");
            return None;
        }
    };
    println!("inspector: listening on {}", server.addr());
    Some(server)
}

impl Run {
    /// The inspector's turn in the frame, after the menu's step: every client line answered
    /// over the run, then the watched streams with the last frame's figures (`dt` its wall).
    pub(crate) fn inspect_step(&mut self, dt: f32) {
        let Some(mut server) = self.inspect.take() else {
            return;
        };
        profiling::scope!("inspector serve");
        server.serve(self);
        let glance = self.glance(dt);
        let notice = self.notice.as_ref().map(|(t, at)| (t.as_str(), *at));
        server.frame(glance.as_ref(), notice);
        self.inspect = Some(server);
    }
}

impl Run {
    /// The last frame's figures for a `glance` line, `dt` its wall time in seconds; `None` on
    /// the first frame, whose delta spans the start-up.
    pub(crate) fn glance(&self, dt: f32) -> Option<Glance> {
        (self.frame > 0).then(|| Glance {
            frame_ms: dt * 1e3,
            main_ms: self.hud.cpu_ms,
            bake_ms: self
                .args
                .bake_thread()
                .then_some(self.queue.line_step_p50 as f32),
            gpu_ms: self.hud.march_ms,
        })
    }
}

impl Host for Run {
    fn modes(&self) -> &Modes {
        &self.modes
    }

    fn view(&self) -> RunView {
        self.run_view()
    }

    /// The menu's activation, through [`Run::menu_act`]: what the menu's `Enter` does.
    fn activate(&mut self, a: Activated) {
        self.menu_act(a);
    }

    fn notice(&self) -> Option<&str> {
        let now = crate::app::ms_since(self.start);
        self.notice
            .as_ref()
            .filter(|(_, at)| now - at < crate::hud::BANNER_MS)
            .map(|(l, _)| l.as_str())
    }

    /// The notice row from now, unprinted: the menu's own line already printed the change. A
    /// toggle's reads as a key press's ([`Run::show_change`]).
    fn show(&mut self, label: &str, text: String) {
        self.show_change(label, text);
    }

    /// The page from the HUD's values: refreshed first while the stats overlay is hidden (a
    /// shown one refreshed them this frame); the `perf` page is the profiler's while that
    /// page shows, as in the window.
    fn page(&mut self, page: Page, text: &mut String, colors: &mut Vec<HudColor>) {
        if !self.hud.visible {
            let g = self
                .gfx
                .as_ref()
                .map(|g| crate::setup::GfxSample::of(g, None));
            self.refresh_hud_stats(g);
        }
        let h = &self.hud;
        let profiler = (h.frozen.is_some() || h.profiler_page).then_some(&h.page);
        crate::hud::pages::write(page, &h.stats, profiler, text, colors);
    }

    /// The run restarted on `kind`'s flag set to `value`, through the source switch: the
    /// run's own flags with that one replaced, parsed as at the start.
    fn open(&mut self, kind: files::Kind, value: &str) -> Result<(), String> {
        let argv = files::argv_with(&self.args.argv, kind, value);
        let args = crate::cli::parse_args_from(argv)?;
        self.opened = Some(args);
        self.switch = true;
        Ok(())
    }

    /// The hold on the server's tick and the clock (`run::hold`); the tick a held run stops
    /// at counts the steps still to come.
    fn hold(&mut self, hold: session::Hold) -> (bool, u64) {
        let (paused, steps) = self.held.take(hold);
        let tick = self.net.as_ref().map_or(0, |n| n.server.current_tick());
        (paused, tick + u64::from(steps))
    }
}

#[cfg(test)]
mod tester_tests {
    use crate::test_support::argv;

    /// Plan 0118 Phase 5: `--tester --inspect` is refused at parse with the reason (the
    /// binary exits 2 on a parse error); without `--tester` it parses. Plan 0138 Phase 1:
    /// `--inspector` is no flag.
    #[test]
    fn a_tester_run_opens_no_port() {
        let e = crate::cli::parse_args_from(argv(&["--path", "cave", "--tester", "--inspect"]))
            .err()
            .expect("refused");
        assert_eq!(e, super::TESTER_REFUSAL);
        assert!(e.contains("--tester opens no port"));
        let plain = crate::cli::parse_args_from(argv(&["--path", "cave", "--inspect"]));
        assert!(plain.is_ok(), "{:?}", plain.err());
        let gone = crate::cli::parse_args_from(argv(&["--path", "cave", "--inspector"]));
        assert!(gone.is_err(), "--inspector parses");
    }
}
