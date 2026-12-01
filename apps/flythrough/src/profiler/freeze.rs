//! The frozen frame: the HUD's `profiler freeze` entry pauses the session's collector and takes
//! its ring of the last [`super::RING`] frames as a [`Frozen`] snapshot: the ticker's bars
//! (each frame's length), a pick over them that `Left` and `Right` move, and the picked
//! frame's rows per thread, its top [`TOP`] engine scopes by self time (the engine view:
//! wgpu's scopes folded, the GPU lanes after the CPU threads). `profiler dump` writes the
//! ring as it stands (the frozen frames while frozen) to a `profile-<secs>` directory at once.
//!
//! The snapshot and its rows compile in every build, so the HUD's view is testable on frames
//! built by hand; pausing and reading a collector needs the feature.

use super::{Dump, tree};
use crate::hud::menu::Group;
use crate::toggles::{Act, Action, Needs};
use std::path::{Path, PathBuf};

/// The scopes a thread's rows name under the pick.
pub const TOP: usize = 8;

/// The debug page's `profiler freeze` entry (menu only, ADR-0061): its row reads `off` or
/// `frozen at frame N`, grey with [`super::NOT_BUILT`] in a build without the feature.
pub const FREEZE: Action = Action {
    binds: &[],
    label: "profiler freeze",
    group: Group::Debug,
    mode: Some(|m, _| mode_words(m.diag.profiler_frozen)),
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

/// One scope of the picked frame on one thread: its name (the path's last), its self and total
/// time in the frame, and its calls.
#[derive(Clone, Debug, PartialEq)]
pub struct ScopeRow {
    pub name: String,
    pub self_ms: f64,
    pub total_ms: f64,
    pub calls: u64,
}

/// The picked frame's rows on one thread: its name and its top [`TOP`] scopes by self time,
/// largest first.
#[derive(Clone, Debug, PartialEq)]
pub struct ThreadRows {
    pub thread: String,
    pub scopes: Vec<ScopeRow>,
}

/// A frozen ring: the engine view of its frames, the ticker's bars, the pick and the picked
/// frame's rows (remade when the pick moves, never per drawn frame).
#[derive(Clone, Debug)]
pub struct Frozen {
    view: Dump,
    bars: Vec<f32>,
    pick: usize,
    picked: Vec<ThreadRows>,
}

impl Frozen {
    /// The snapshot of `dump`'s frames, the pick on the newest; `None` for a dump without a
    /// frame.
    pub fn of(dump: &Dump) -> Option<Self> {
        let view = dump.engine_view();
        let bars: Vec<f32> = view
            .frames
            .iter()
            .map(|f| ((f.end_ns - f.start_ns) as f64 / 1e6) as f32)
            .collect();
        let pick = bars.len().checked_sub(1)?;
        let picked = rows_of(&view, pick);
        Some(Self {
            view,
            bars,
            pick,
            picked,
        })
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

    /// The picked frame's rows per thread, threads in the dump's order, those with no scope
    /// in the frame left out.
    pub fn rows(&self) -> &[ThreadRows] {
        &self.picked
    }

    /// Moves the pick `by` bars (negative is older, `Left`), held to the ring, and remakes the
    /// picked frame's rows when it moved.
    pub fn step(&mut self, by: i32) {
        let to = (self.pick as i64 + i64::from(by)).clamp(0, self.bars.len() as i64 - 1) as usize;
        if to != self.pick {
            self.pick = to;
            self.picked = rows_of(&self.view, to);
        }
    }
}

/// Frame `k` of `view` aggregated alone ([`tree::Aggregate`]): per thread, its scope paths by
/// self time, the top [`TOP`].
fn rows_of(view: &Dump, k: usize) -> Vec<ThreadRows> {
    let one = Dump {
        frames: vec![view.frames[k].clone()],
        threads: view.threads.clone(),
        marks: Vec::new(),
    };
    let agg = tree::Aggregate::of(&one);
    let ms = |ns: i64| ns as f64 / 1e6;
    (0..agg.threads.len() as u32)
        .filter_map(|tid| {
            let mut rows: Vec<&tree::Row> = agg.rows.iter().filter(|r| r.tid == tid).collect();
            if rows.is_empty() {
                return None;
            }
            rows.sort_by(|a, b| b.self_ns.cmp(&a.self_ns).then_with(|| a.path.cmp(&b.path)));
            let scopes = rows
                .into_iter()
                .take(TOP)
                .map(|r| ScopeRow {
                    name: r.leaf().to_owned(),
                    self_ms: ms(r.self_ns),
                    total_ms: ms(r.total_ns),
                    calls: r.calls,
                })
                .collect();
            Some(ThreadRows {
                thread: agg.threads[tid as usize].clone(),
                scopes,
            })
        })
        .collect()
}

/// The `profiler freeze` entry's mode in words: `off`, or `frozen at frame N`.
pub fn mode_words(frozen: Option<u64>) -> String {
    frozen.map_or_else(|| "off".to_owned(), |n| format!("frozen at frame {n}"))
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

/// Where `profiler dump` writes: `profile-<secs>` under `--profiler-dump`'s directory, or
/// under the working directory without one.
pub fn dump_dir(base: Option<&Path>, secs: u64) -> PathBuf {
    base.unwrap_or(Path::new("."))
        .join(format!("profile-{secs}"))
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
            name: name.to_owned(),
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

    /// The pick starts on the newest bar, steps are held to the ring, and each step remakes
    /// the rows: frame 1's are `frame` and `sync` at 10 ms self each on `main`, `bake step`
    /// at 3 on `svet bake`.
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
        let rows = f.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].thread, "main");
        let main: Vec<(&str, f64, f64, u64)> = rows[0]
            .scopes
            .iter()
            .map(|s| (s.name.as_str(), s.self_ms, s.total_ms, s.calls))
            .collect();
        assert_eq!(main, [("frame", 10.0, 20.0, 1), ("sync", 10.0, 10.0, 1)]);
        assert_eq!(rows[1].thread, "svet bake");
        assert_eq!(rows[1].scopes[0].self_ms, 3.0);
        f.step(-9);
        assert_eq!(f.pick(), 0);
        assert!(Frozen::of(&Dump::default()).is_none());
    }

    /// The menu's words, the reason without the feature, the banner and the dump's directory.
    #[test]
    fn the_words_the_reason_and_the_dump_dir() {
        assert_eq!(mode_words(None), "off");
        assert_eq!(mode_words(Some(1842)), "frozen at frame 1842");
        assert_eq!(needs(true), Ok(()));
        assert_eq!(needs(false), Err("profiler: built without the feature"));
        let mut out = String::new();
        write_banner(&mut out, 1842);
        assert_eq!(out, "profiler: frozen at frame 1842");
        assert_eq!(dump_dir(None, 12), Path::new(".").join("profile-12"));
        assert_eq!(
            dump_dir(Some(Path::new("/tmp/d")), 12),
            Path::new("/tmp/d/profile-12")
        );
    }
}
