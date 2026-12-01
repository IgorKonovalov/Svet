//! The live view (ADR-0092): `--profiler-serve [ADDR]` starts a puffin_http server on the
//! session's puffin frames at launch, so `puffin_viewer --url ADDR` shows them live in its own
//! window, every thread's scopes and the GPU lanes ([`super::gpu::report_live`]) as threads.
//! `--profiler-viewer` serves too (at [`DEFAULT_ADDR`] unless `--profiler-serve` names one)
//! and starts `puffin_viewer` as a child process when it is on the `PATH`, once the first frame
//! is served; otherwise it prints the pinned install line ([`INSTALL`]) at launch. The viewer
//! repaints on its own only while it holds frames, so started before the loading ends it would
//! sit on "No profiling data" until its window gets input. It is left running at exit, so its
//! recorded frames stay readable after the run.
//!
//! The stream is puffin's own frames: neither the dump's fold nor its wgpu filter applies.
//!
//! The server's sink is not puffin's: the collector's sink hands each frame on to it
//! ([`forward`]) after reading it. puffin calls its sinks in no fixed order, and a frame the
//! server has packed is unpacked under a puffin scope, whose end takes the global profiler's
//! lock that the sinks run under: the frame loop deadlocked on it.

/// The address `--profiler-serve` binds without a value: puffin_http's default port, on
/// loopback only.
pub const DEFAULT_ADDR: &str = "127.0.0.1:8585";

/// The viewer's executable name, looked up on the `PATH`.
pub const VIEWER: &str = "puffin_viewer";

/// The pinned install line `--profiler-viewer` prints when the viewer is not on the `PATH`
/// (also `scripts/install-profiler-viewer.sh`).
pub const INSTALL: &str = "cargo install puffin_viewer --version =0.23.0 --locked";

/// What `--profiler-serve` and `--profiler-viewer` asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    /// `--profiler-serve`: `Some` with the flag, holding its address or [`DEFAULT_ADDR`].
    pub serve: Option<String>,
    /// `--profiler-viewer`.
    pub viewer: bool,
}

impl Live {
    /// The address the server binds: `--profiler-serve`'s, else [`DEFAULT_ADDR`] when the
    /// viewer is asked for, else none (no server).
    pub fn addr(&self) -> Option<&str> {
        match (&self.serve, self.viewer) {
            (Some(a), _) => Some(a),
            (None, true) => Some(DEFAULT_ADDR),
            (None, false) => None,
        }
    }
}

/// The two rows, refused in a build without the feature.
pub(crate) fn flags() -> [crate::cli::table::Flag<crate::cli::flags::Parsing>; 2] {
    use crate::cli::table::Flag;
    const SERVE: &[&str] = &["--profiler-serve"];
    const VIEW: &[&str] = &["--profiler-viewer"];
    if !super::BUILT {
        return [
            Flag::refused(SERVE, |_| super::NOT_BUILT.to_owned()),
            Flag::refused(VIEW, |_| super::NOT_BUILT.to_owned()),
        ];
    }
    [
        Flag::optional(
            SERVE,
            "[ADDR]",
            "stream the frame profiler to puffin_viewer --url ADDR, live (default 127.0.0.1:8585; feature `profiler`)",
            |p: &mut crate::cli::flags::Parsing, v| {
                p.args.profiler_live.serve =
                    Some(v.map_or_else(|| DEFAULT_ADDR.to_owned(), |v| v.string()));
                Ok(())
            },
        ),
        Flag::switch(
            VIEW,
            "serve as --profiler-serve does and start puffin_viewer beside the run when it is on the PATH (feature `profiler`)",
            |p: &mut crate::cli::flags::Parsing| p.args.profiler_live.viewer = true,
        ),
    ]
}

/// `name`'s path in a directory of `path` (a `PATH` value), with the platform's executable
/// suffix; `None` when no directory holds it.
pub fn find_on(path: &std::ffi::OsStr, name: &str) -> Option<std::path::PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(path)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

/// The running server and the viewer it started, kept for the session.
#[cfg(feature = "profiler")]
pub struct Serving {
    /// Held for its lifetime: dropping it sends the frames queued and closes the port.
    _server: puffin_http::Server,
    pub addr: String,
}

#[cfg(feature = "profiler")]
impl Serving {
    /// Starts what `live` asks for and prints a line for each: where the server listens,
    /// the viewer's process id, or why there is none (the install line). A bind that fails is
    /// printed and serves nothing.
    pub fn start(live: &Live) -> Option<Self> {
        let addr = live.addr()?.to_owned();
        let server = match puffin_http::Server::new_custom(&addr, install, remove) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("profiler: serving on {addr}: {e:#}");
                return None;
            }
        };
        super::gpu::serving(true);
        println!("profiler: serving on {addr}; view with `{VIEWER} --url {addr}`");
        if live.viewer {
            let found = std::env::var_os("PATH").and_then(|p| find_on(&p, VIEWER));
            match found {
                Some(exe) => *viewer_at() = Some((exe, addr.clone())),
                None => {
                    println!("profiler: {VIEWER} is not on the PATH; install it with `{INSTALL}`")
                }
            }
        }
        Some(Self {
            _server: server,
            addr,
        })
    }
}

#[cfg(feature = "profiler")]
impl Drop for Serving {
    fn drop(&mut self) {
        super::gpu::serving(false);
    }
}

/// The server's sink, which the collector's sink calls after reading each frame.
#[cfg(feature = "profiler")]
static FORWARD: std::sync::Mutex<Option<puffin::FrameSink>> = std::sync::Mutex::new(None);

#[cfg(feature = "profiler")]
fn forwarding() -> std::sync::MutexGuard<'static, Option<puffin::FrameSink>> {
    FORWARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Hands `frame` to the server's sink, when one is installed; the collector's sink calls it
/// (under puffin's lock, after its own read of the frame).
#[cfg(feature = "profiler")]
pub(super) fn forward(frame: std::sync::Arc<puffin::FrameData>) {
    if let Some(sink) = forwarding().as_ref() {
        sink(frame);
    }
    // The first frame served starts the viewer, on a thread of its own: the sink runs under
    // puffin's lock.
    if let Some((exe, addr)) = viewer_at().take() {
        let started = std::thread::Builder::new()
            .name("profiler viewer".to_owned())
            .spawn(move || spawn_viewer(&exe, &addr));
        if let Err(e) = started {
            eprintln!("profiler: starting {VIEWER}: {e}");
        }
    }
}

/// The viewer `--profiler-viewer` found on the `PATH` and the address it connects to, until
/// [`forward`] starts it.
#[cfg(feature = "profiler")]
static VIEWER_AT: std::sync::Mutex<Option<(std::path::PathBuf, String)>> =
    std::sync::Mutex::new(None);

#[cfg(feature = "profiler")]
fn viewer_at() -> std::sync::MutexGuard<'static, Option<(std::path::PathBuf, String)>> {
    VIEWER_AT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The server's install: its sink is kept for [`forward`], and puffin gets a sink that drops
/// every frame, whose id the server removes at its drop.
#[cfg(feature = "profiler")]
fn install(sink: puffin::FrameSink) -> puffin::FrameSinkId {
    *forwarding() = Some(sink);
    puffin::GlobalProfiler::lock().add_sink(Box::new(|_| {}))
}

#[cfg(feature = "profiler")]
fn remove(id: puffin::FrameSinkId) {
    *forwarding() = None;
    puffin::GlobalProfiler::lock().remove_sink(id);
}

/// Starts `exe --url addr`, detached from the run's lifetime, and prints its process id.
#[cfg(feature = "profiler")]
fn spawn_viewer(exe: &std::path::Path, addr: &str) {
    match std::process::Command::new(exe)
        .args(["--url", addr])
        // Its own output goes nowhere: a run piped into a log (the live runner's `tee`) ends
        // when the run does, not when the viewer closes.
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => println!(
            "profiler: started {} (pid {}), connecting to {addr}",
            exe.display(),
            child.id()
        ),
        Err(e) => eprintln!("profiler: starting {}: {e}", exe.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address: the flag's, else the default when only the viewer is asked for, else none.
    #[test]
    fn the_address_is_the_flags_or_the_default_with_the_viewer() {
        let at = |serve: Option<&str>, viewer| {
            Live {
                serve: serve.map(str::to_owned),
                viewer,
            }
            .addr()
            .map(str::to_owned)
        };
        assert_eq!(at(None, false), None);
        assert_eq!(at(None, true).as_deref(), Some(DEFAULT_ADDR));
        assert_eq!(
            at(Some("0.0.0.0:9000"), true).as_deref(),
            Some("0.0.0.0:9000")
        );
    }

    /// `--profiler-serve` takes the next argument unless it is a flag or there is none; the
    /// rows are refused without the feature.
    #[test]
    fn the_serve_flags_value_is_optional() {
        let parse = |argv: &[&str]| {
            crate::cli::parse_args_from(argv.iter().map(|a| (*a).to_owned()))
                .map(|a| a.profiler_live().clone())
        };
        if !crate::profiler::BUILT {
            assert_eq!(
                parse(&["--profiler-serve"]),
                Err(crate::profiler::NOT_BUILT.to_owned())
            );
            assert_eq!(
                parse(&["--profiler-viewer"]),
                Err(crate::profiler::NOT_BUILT.to_owned())
            );
            return;
        }
        let live = |serve: Option<&str>, viewer| Live {
            serve: serve.map(str::to_owned),
            viewer,
        };
        assert_eq!(parse(&[]), Ok(live(None, false)));
        assert_eq!(
            parse(&["--profiler-serve"]),
            Ok(live(Some(DEFAULT_ADDR), false))
        );
        assert_eq!(
            parse(&["--profiler-serve", "--profiler-viewer"]),
            Ok(live(Some(DEFAULT_ADDR), true))
        );
        assert_eq!(
            parse(&["--profiler-serve", "127.0.0.1:9001", "--level"]).map(|l| l.serve),
            Ok(Some("127.0.0.1:9001".to_owned()))
        );
        assert_eq!(parse(&["--profiler-viewer"]), Ok(live(None, true)));
    }

    /// The lookup finds the executable in the second of two directories and nothing in an
    /// empty `PATH`.
    #[test]
    fn the_viewer_is_found_in_a_path_directory() {
        let root = std::env::temp_dir().join(format!("flythrough-serve-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let exe = b.join(format!("{VIEWER}{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&exe, b"").unwrap();
        let path = std::env::join_paths([&a, &b]).unwrap();
        assert_eq!(find_on(&path, VIEWER), Some(exe));
        assert_eq!(find_on(std::ffi::OsStr::new(""), VIEWER), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
