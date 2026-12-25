//! The frozen frame: the HUD's `profiler freeze` entry ([`KEY_FREEZE`]) arms a freeze on the
//! next frame over the frame's budget line; pressed while armed it freezes at once, and while
//! frozen it lets the collector run again. A freeze pauses the session's collector and takes
//! its ring's last [`crate::hud::STRIP_MS`] of frames as a [`Frozen`] snapshot: the ticker's
//! bars (each frame's length) and a pick over them that `Left` and `Right` move. The
//! `profiler page` ([`crate::hud::profiler_page`]) reads the picked frame of the engine view
//! (wgpu's scopes folded, the GPU lanes after the CPU threads) while frozen, and the live
//! ring's last frames otherwise. `profiler dump` writes the ring as it stands (the frozen
//! frames while frozen) to a `profile-<secs>` directory at once.
//!
//! The snapshot compiles in every build, so the HUD's view is testable on frames built by
//! hand; pausing and reading a collector needs the feature.

use super::Dump;
use crate::hud::menu::Group;
use crate::hud::profiler_page::{Page, Shown};
use crate::toggles::{Act, Action, Bind, Needs};
use std::path::{Path, PathBuf};
use svet_app::KeyCode;

/// The `profiler freeze` entry's shortcut (ADR-0061: an accelerator on the entry).
pub const KEY_FREEZE: KeyCode = KeyCode::F3;
/// [`KEY_FREEZE`] as the page's state row names it.
pub const KEY_NAME: &str = "F3";

/// The readings page's `profiler page` entry (menu only, ADR-0061): the stats overlay shows
/// the profiler's page in place of its rows; its row reads `on` or `off`, grey with
/// [`super::NOT_BUILT`] in a build without the feature.
pub const PAGE: Action = Action {
    binds: &[],
    label: "profiler page",
    group: Group::Readings,
    mode: Some(|m, _| if m.diag.profiler_page { "on" } else { "off" }.to_owned()),
    act: Act::ProfilerPage,
    needs: Some(Needs::Profiler),
    range: None,
};

/// The debug page's `profiler freeze` entry, on [`KEY_FREEZE`]: its row reads `off`, `armed`
/// or `frozen at frame N`, grey with [`super::NOT_BUILT`] in a build without the feature.
pub const FREEZE: Action = Action {
    binds: &[Bind::Key(KEY_FREEZE)],
    label: "profiler freeze",
    group: Group::Debug,
    mode: Some(|m, _| mode_words(m.diag.profiler_frozen, m.diag.profiler_armed)),
    act: Act::ProfilerFreeze,
    needs: Some(Needs::Profiler),
    range: None,
};

/// The debug page's `profiler dump` entry: writes the ring as it stands at once
/// ([`dump_now`]).
pub const DUMP: Action = Action {
    binds: &[],
    label: "profiler dump",
    group: Group::Debug,
    mode: None,
    act: Act::ProfilerDump,
    needs: Some(Needs::Profiler),
    range: None,
};

/// A frozen ring: the engine view of its frames, the ticker's bars and the pick.
#[derive(Clone, Debug)]
pub struct Frozen {
    view: Dump,
    bars: Vec<f32>,
    pick: usize,
}

impl Frozen {
    /// The snapshot of `dump`'s newest frames whose lengths sum to at most
    /// [`crate::hud::STRIP_MS`] (the page's strip), the pick on the newest; `None` for a dump
    /// without a frame.
    pub fn of(dump: &Dump) -> Option<Self> {
        let mut view = dump.engine_view();
        let mut bars: Vec<f32> = view
            .frames
            .iter()
            .map(|f| ((f.end_ns - f.start_ns) as f64 / 1e6) as f32)
            .collect();
        let from = crate::hud::strip_start(bars.iter().copied(), crate::hud::STRIP_MS);
        bars.drain(..from);
        view.frames.drain(..from);
        let pick = bars.len().checked_sub(1)?;
        Some(Self { view, bars, pick })
    }

    /// The newest frozen frame's index (the collector's frame counter): `frozen at frame N`.
    pub fn at(&self) -> u64 {
        self.view.frames.last().map_or(0, |f| f.index)
    }

    /// Each frozen frame's length in ms, oldest first: the ticker's bars.
    pub fn bars(&self) -> &[f32] {
        &self.bars
    }

    /// The picked bar's place in [`Frozen::bars`].
    pub fn pick(&self) -> usize {
        self.pick
    }

    /// The picked frame's index and length in ms.
    pub fn picked_frame(&self) -> (u64, f32) {
        (self.view.frames[self.pick].index, self.bars[self.pick])
    }

    /// Reads the picked frame into the profiler page, as shown frozen.
    pub fn read_page(&self, page: &mut Page) {
        let (index, _) = self.picked_frame();
        page.read(
            std::iter::once(&self.view.frames[self.pick]),
            self.view.threads.iter().map(String::as_str),
            Shown::Frozen {
                index,
                bar: self.pick,
                of: self.bars.len(),
            },
        );
    }

    /// Moves the pick to the tallest bar, the newest of equals: the spike a headless still
    /// shows (`--profiler-freeze-at`).
    pub fn pick_tallest(&mut self) {
        let mut best = self.pick;
        for (k, &b) in self.bars.iter().enumerate() {
            if b >= self.bars[best] {
                best = k;
            }
        }
        self.pick = best;
    }

    /// Moves the pick to the newest bar over `line_ms` (the frame the armed freeze waited
    /// for); `false`, the pick unmoved, when no bar is over it.
    pub fn pick_newest_over(&mut self, line_ms: f32) -> bool {
        match self.bars.iter().rposition(|&b| b > line_ms) {
            Some(k) => {
                self.pick = k;
                true
            }
            None => false,
        }
    }

    /// Moves the pick `by` bars (negative is older, `Left`), held to the ring.
    pub fn step(&mut self, by: i32) {
        self.pick =
            (self.pick as i64 + i64::from(by)).clamp(0, self.bars.len() as i64 - 1) as usize;
    }
}

/// The `profiler freeze` entry's mode in words: `off`, `armed` (freezing on the next frame
/// over the line), or `frozen at frame N`.
pub fn mode_words(frozen: Option<u64>, armed: bool) -> String {
    match frozen {
        Some(n) => format!("frozen at frame {n}"),
        None if armed => "armed".to_owned(),
        None => "off".to_owned(),
    }
}

/// Whether the profiler's entries act in a build with (`built`) or without the feature: the
/// reason they are grey otherwise.
pub fn needs(built: bool) -> Result<(), &'static str> {
    if built { Ok(()) } else { Err(super::NOT_BUILT) }
}

/// The banner's row while frozen: `profiler: frozen at frame N`.
pub fn write_banner(out: &mut String, at: u64) {
    use std::fmt::Write as _;
    let _ = write!(out, "profiler: frozen at frame {at}");
}

/// Default directory holding manual `profile-<secs>/` dumps and the overwritten `latest/` spike
/// bundle (Plan 0193 Phase 1).
pub const DEFAULT_PROFILES_ROOT: &str = svet_runtime::profiler::DEFAULT_PROFILES_ROOT;

/// Width in pixels of the placeholder/thumbnail `frame.png` written into profile bundles.
pub const BUNDLE_THUMB_WIDTH: u32 = 320;
/// Height in pixels of the placeholder/thumbnail `frame.png` written into profile bundles.
pub const BUNDLE_THUMB_HEIGHT: u32 = 180;

/// Profiles root directory: `--profiler-dump`'s directory when set, else `live/profiles/`.
pub fn profiles_root(base: Option<&Path>) -> PathBuf {
    base.unwrap_or(Path::new(DEFAULT_PROFILES_ROOT))
        .to_path_buf()
}

/// Where `profiler dump` writes: `profile-<secs>` under `--profiler-dump`'s directory, or
/// under `live/profiles/` without one.
pub fn dump_dir(base: Option<&Path>, secs: u64) -> PathBuf {
    profiles_root(base).join(format!("profile-{secs}"))
}

/// Metadata attached alongside `trace.json` and `tree.txt` when writing a self-contained spike
/// or export bundle (`pose.json` + `frame.png`, Plan 0193 Phase 1).
pub struct BundleMeta<'a> {
    pub frame_index: u64,
    pub wall_ms: f32,
    pub source: &'a str,
    pub pose: svet_runtime::profiler::FramePose,
    pub cli_flags: &'a [String],
    /// Optional tightly packed RGBA8 thumbnail `(pixels, width, height)`. When `None`, writes a
    /// valid solid-black `320x180` PNG so all four bundle files are always present.
    pub thumb_rgba: Option<(&'a [u8], u32, u32)>,
}

/// Active `--profiler-dump` base directory, if a collector session was started with one.
pub fn active_dump_root() -> Option<PathBuf> {
    #[cfg(feature = "profiler")]
    {
        super::with_active(|a| a.dir.clone()).flatten()
    }
    #[cfg(not(feature = "profiler"))]
    None
}

/// Active trace export flags (`--profiler-dump-wgpu` / `--profiler-dump-all`).
pub fn active_export() -> super::Export {
    #[cfg(feature = "profiler")]
    {
        super::with_active(|a| a.export).unwrap_or_default()
    }
    #[cfg(not(feature = "profiler"))]
    super::Export::default()
}

/// Writes `{trace.json, tree.txt, frame.png, pose.json}` into `dir`, returning `dir/trace.json`.
pub fn write_bundle(
    dir: &Path,
    dump: &Dump,
    export: super::Export,
    meta: &BundleMeta<'_>,
) -> std::io::Result<PathBuf> {
    let trace = dump.write(dir, export)?;
    let pose_json = meta.pose.to_json(
        meta.frame_index,
        meta.wall_ms,
        meta.source,
        meta.cli_flags,
        meta.thumb_rgba.is_some(),
    );
    std::fs::write(dir.join("pose.json"), pose_json)?;
    let (rgb, w, h) = match meta.thumb_rgba {
        Some((rgba, w, h)) if rgba.len() == (w as usize) * (h as usize) * 4 => {
            (crate::run::still::rgb(rgba, false), w, h)
        }
        _ => (
            vec![0u8; (BUNDLE_THUMB_WIDTH * BUNDLE_THUMB_HEIGHT * 3) as usize],
            BUNDLE_THUMB_WIDTH,
            BUNDLE_THUMB_HEIGHT,
        ),
    };
    crate::run::still::write_png(&dir.join("frame.png"), &rgb, w, h)
        .map_err(std::io::Error::other)?;
    Ok(trace)
}

/// Atomically overwrites `<root>/latest/{trace.json, tree.txt, frame.png, pose.json}` without
/// leaving sibling directories behind (Plan 0193 Phase 1).
pub fn write_latest_bundle(
    root: &Path,
    dump: &Dump,
    export: super::Export,
    meta: &BundleMeta<'_>,
) -> std::io::Result<PathBuf> {
    svet_runtime::profiler::write_latest_bundle_atomic(root, |tmp| {
        write_bundle(tmp, dump, export, meta)?;
        Ok(())
    })
}

/// Seconds since the Unix epoch, which names a dump's directory.
pub fn epoch_secs() -> u64 {
    #[allow(
        clippy::disallowed_methods,
        reason = "names a profile dump's directory; no simulation reads it"
    )]
    let now = std::time::SystemTime::now();
    now.duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Pauses the session's collector and gives its ring; `None` without a collecting session
/// (a build without the feature).
pub fn freeze() -> Option<Dump> {
    #[cfg(feature = "profiler")]
    {
        super::with_active(|a| {
            a.collector.pause(true);
            a.collector.snapshot()
        })
    }
    #[cfg(not(feature = "profiler"))]
    None
}

/// Lets the session's collector keep frames again.
pub fn resume() {
    #[cfg(feature = "profiler")]
    super::with_active(|a| a.collector.pause(false));
}

/// Clears the session collector's buffered frames and skips `skip_frames` wake transition frames.
pub fn clear_and_skip(skip_frames: u8) {
    #[cfg(feature = "profiler")]
    super::with_active(|a| a.collector.clear_and_skip(skip_frames));
    #[cfg(not(feature = "profiler"))]
    let _ = skip_frames;
}

/// Writes the session's ring as it stands (the frozen frames while frozen) to
/// [`dump_dir`] at `secs`, and gives the trace's path; the reason in words otherwise.
pub fn dump_now(secs: u64) -> Result<PathBuf, String> {
    #[cfg(feature = "profiler")]
    {
        let (dump, dir, export) = super::with_active(|a| {
            let dir = dump_dir(a.dir.as_deref(), secs);
            (a.collector.snapshot(), dir, a.export)
        })
        .ok_or_else(|| "profiler: no collector".to_owned())?;
        dump.write(&dir, export)
            .map_err(|e| format!("profiler: writing {}: {e}", dir.display()))
    }
    #[cfg(not(feature = "profiler"))]
    {
        let _ = secs;
        Err(super::NOT_BUILT.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiler::{Category, FrameRecord, ScopeRecord};

    fn frame(index: u64, ms: i64) -> FrameRecord {
        let s = |tid, name: &str, start: i64, end: i64, depth| ScopeRecord {
            tid,
            name: name.into(),
            cat: Category::Engine,
            start_ns: start * 1_000_000,
            end_ns: end * 1_000_000,
            depth,
        };
        FrameRecord {
            index,
            start_ns: 0,
            end_ns: ms * 1_000_000,
            scopes: vec![
                s(0, "frame", 0, ms, 0),
                s(0, "sync", 0, ms / 2, 1),
                s(1, "bake step", 0, 3, 0),
            ],
            gpu_ms: None,
            bake_gpu_ms: None,
            allocs: None,
            counters: Vec::new(),
        }
    }

    /// The pick starts on the newest bar, steps are held to the ring, and the page reads the
    /// picked frame: frame 8's glance is `frame 20.00`, `main 20.00` and `bake 3.00`.
    #[test]
    fn the_pick_starts_newest_and_holds_to_the_ring() {
        let dump = Dump {
            frames: vec![frame(7, 10), frame(8, 20), frame(9, 30)],
            threads: vec!["main".to_owned(), "svet bake".to_owned()],
            marks: Vec::new(),
        };
        let mut f = Frozen::of(&dump).expect("three frames");
        assert_eq!(f.bars(), [10.0, 20.0, 30.0]);
        assert_eq!((f.pick(), f.at(), f.picked_frame()), (2, 9, (9, 30.0)));
        f.step(5);
        assert_eq!(f.pick(), 2);
        f.step(-1);
        assert_eq!(f.picked_frame(), (8, 20.0));
        let mut page = Page::default();
        f.read_page(&mut page);
        assert_eq!(
            [0, 1, 2].map(|k| page.glance_ms(k)),
            [Some(20.0), Some(20.0), Some(3.0)]
        );
        f.pick_tallest();
        assert_eq!(f.pick(), 2);
        f.step(-9);
        assert_eq!(f.pick(), 0);
        assert!(f.pick_newest_over(15.0));
        assert_eq!(f.pick(), 2);
        assert!(!f.pick_newest_over(30.0));
        assert_eq!(f.pick(), 2);
        assert!(Frozen::of(&Dump::default()).is_none());
    }

    /// The snapshot keeps the newest frames whose lengths sum to at most 2 s: of 300 frames
    /// of 10 ms, the last 200 (frames 100 to 299), and of one 2.5 s frame, that frame.
    #[test]
    fn the_snapshot_keeps_the_last_two_seconds() {
        let dump = Dump {
            frames: (0..300).map(|k| frame(k, 10)).collect(),
            threads: vec!["main".to_owned()],
            marks: Vec::new(),
        };
        let f = Frozen::of(&dump).expect("frames");
        assert_eq!(f.bars().len(), 200);
        assert_eq!((f.pick(), f.at()), (199, 299));
        let long = Dump {
            frames: vec![frame(0, 10), frame(1, 2500)],
            threads: vec!["main".to_owned()],
            marks: Vec::new(),
        };
        assert_eq!(Frozen::of(&long).expect("a frame").bars(), [2500.0]);
    }

    /// The menu's words, the reason without the feature, the banner and the dump's directory.
    #[test]
    fn the_words_the_reason_and_the_dump_dir() {
        assert_eq!(mode_words(None, false), "off");
        assert_eq!(mode_words(None, true), "armed");
        assert_eq!(mode_words(Some(1842), true), "frozen at frame 1842");
        assert_eq!(needs(true), Ok(()));
        assert_eq!(needs(false), Err("profiler: built without the feature"));
        let mut out = String::new();
        write_banner(&mut out, 1842);
        assert_eq!(out, "profiler: frozen at frame 1842");
        assert_eq!(
            dump_dir(None, 12),
            Path::new(DEFAULT_PROFILES_ROOT).join("profile-12")
        );
        assert_eq!(
            dump_dir(Some(Path::new("/tmp/d")), 12),
            Path::new("/tmp/d/profile-12")
        );
    }
}
