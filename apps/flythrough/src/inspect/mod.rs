//! The inspector's protocol (ADR-0093): `--inspect [ADDR]` opens a loopback port whose clients
//! speak tab-separated lines whose words are the key table's (`tree`, `get`, `flip`, `step`,
//! `set`, `act`, `watch`, `rows`), and `--inspector` also starts the `inspector` app beside the fly-through. A client
//! line is the menu's own move on an entry, taken in the frame that drains it
//! ([`Run::inspect_step`], at the frame's input step), so a `flip` is the menu's `Enter`.
//!
//! [`session`] answers one line at a time over a [`Host`] with no thread; `verbs` moves an
//! entry as the menu would; [`server`] holds the socket's threads; [`tree`] writes the rows
//! over `hud::menu::entries`.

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

/// Why a `--tester` run refuses `--inspect` and `--inspector`: the tester's build opens no
/// port (ADR-0093), and its archive ships no inspector.
pub const TESTER_REFUSAL: &str =
    "--tester opens no port; it does not take --inspect or --inspector";

/// The port `--inspect` opens with no address.
pub const DEFAULT_PORT: u16 = 8586;

/// `--inspect` and `--inspector`: the address to open, and whether to start the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InspectArgs {
    pub addr: Option<SocketAddr>,
    pub launch: bool,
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
        flags: vec![
            Flag::optional(
                &["--inspect"],
                "ADDR",
                "open a loopback port for the inspector and agents: tab-separated lines (tree, \
                 get, flip, step, set, act, watch glance|notices, rows notice); port 0 takes a \
                 free one and prints it [127.0.0.1:8586]",
                |p: &mut Parsing, v| {
                    p.args.inspect.addr = Some(match v {
                        Some(v) => parse_addr(v.text).map_err(|e| format!("{}: {e}", v.flag))?,
                        None => default_addr(),
                    });
                    Ok(())
                },
            ),
            Flag::switch(
                &["--inspector"],
                "--inspect at its address, and start the inspector app beside the fly-through",
                |p: &mut Parsing| {
                    p.args.inspect.launch = true;
                    p.args.inspect.addr.get_or_insert_with(default_addr);
                },
            ),
        ],
    }]
}

/// The run's server for `--inspect`: `None` without the flag, or with the reason printed
/// when the port does not open. Prints `inspector: listening on ADDR`, and under
/// `--inspector` starts the app.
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
    if args.launch {
        launch(server.addr());
    }
    Some(server)
}

/// Starts the `inspector` binary beside the fly-through's with `--url ADDR`, or prints why not.
fn launch(addr: SocketAddr) {
    let exe = std::env::current_exe().ok().and_then(|e| {
        let name = format!("inspector{}", std::env::consts::EXE_SUFFIX);
        Some(e.parent()?.join(name))
    });
    let Some(exe) = exe.filter(|e| e.is_file()) else {
        println!(
            "inspector: no inspector binary beside the fly-through (cargo build -p inspector)"
        );
        return;
    };
    match std::process::Command::new(&exe)
        .args(["--url", &addr.to_string()])
        .spawn()
    {
        Ok(child) => println!("inspector: started {} (pid {})", exe.display(), child.id()),
        Err(e) => println!("inspector: {} did not start ({e})", exe.display()),
    }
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
        // The first frame's delta spans startup, not a frame: no figures to send.
        let glance = (self.frame > 0).then(|| Glance {
            frame_ms: dt * 1e3,
            main_ms: self.hud.cpu_ms,
            bake_ms: self
                .args
                .bake_thread()
                .then_some(self.queue.line_step_p50 as f32),
            gpu_ms: self.hud.march_ms,
        });
        let notice = self.notice.as_ref().map(|(t, at)| (t.as_str(), *at));
        server.frame(glance.as_ref(), notice);
        self.inspect = Some(server);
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
}

#[cfg(test)]
mod tester_tests {
    use crate::test_support::argv;

    /// Plan 0118 Phase 5: `--tester --inspect` and `--tester --inspector` are refused at parse
    /// with the reason (the binary exits 2 on a parse error); without `--tester` both parse.
    #[test]
    fn a_tester_run_opens_no_port() {
        let base = ["--path", "cave", "--tester"];
        for flag in ["--inspect", "--inspector"] {
            let mut v = base.to_vec();
            v.push(flag);
            let e = crate::cli::parse_args_from(argv(&v))
                .err()
                .expect("refused");
            assert_eq!(e, super::TESTER_REFUSAL, "{flag}");
            assert!(e.contains("--tester opens no port"));
            let plain = crate::cli::parse_args_from(argv(&["--path", "cave", flag]));
            assert!(plain.is_ok(), "{flag}: {:?}", plain.err());
        }
    }
}
