//! Frame profiler collector and allocation counter (`feature = "profiler"`, ADR-0077):
//! [`Counting`] global allocator and puffin frame reader / Chrome trace dump helpers usable by
//! any application built on `svet-runtime`.

pub mod alloc;

pub use alloc::{Allocs, Counting};

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// Where a scope came from (`trace.json`'s `cat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeCategory {
    /// Engine crate (`svet-*`).
    Engine,
    /// `wgpu` internals.
    Wgpu,
    /// Application or game code.
    App,
}

impl ScopeCategory {
    /// Classifies a puffin scope by its source file path without allocating.
    pub fn of_file(file: &str) -> Self {
        if file.contains("wgpu") {
            Self::Wgpu
        } else if file.contains("svet-") || file.contains("svet_") {
            Self::Engine
        } else {
            Self::App
        }
    }

    /// Category string written in Chrome Trace Event JSON.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Engine => "engine",
            Self::Wgpu => "wgpu",
            Self::App => "app",
        }
    }
}

/// Raw scope unpacked from a puffin thread stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuffinScope {
    /// Thread index into the collector's `threads` list.
    pub tid: u32,
    /// Scope display name.
    pub name: String,
    /// Scope source category classified from puffin's `file_path`.
    pub cat: ScopeCategory,
    /// Scope start timestamp in nanoseconds on puffin's clock.
    pub start_ns: i64,
    /// Scope end timestamp in nanoseconds on puffin's clock.
    pub end_ns: i64,
    /// Nesting depth (`0` for outermost scope on a thread).
    pub depth: u32,
}

/// One unpacked puffin frame with its time range, scopes and allocation delta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PuffinFrame {
    /// Puffin frame index.
    pub index: u64,
    /// Earliest scope timestamp in nanoseconds.
    pub start_ns: i64,
    /// Latest scope timestamp in nanoseconds.
    pub end_ns: i64,
    /// Closed scopes across all threads, in stream order.
    pub scopes: Vec<PuffinScope>,
    /// Process-wide allocations recorded for this frame, if [`alloc::frame`] ran.
    pub allocs: Option<Allocs>,
}

/// Unpacks one `puffin::FrameData`, updating `scope_defs` and `threads` in place and returning
/// `(start_ns, end_ns, scopes)`.
pub fn unpack_puffin_frame(
    scope_defs: &mut puffin::ScopeCollection,
    threads: &mut Vec<puffin::ThreadInfo>,
    frame: &puffin::FrameData,
) -> (i64, i64, Vec<PuffinScope>) {
    for s in &frame.scope_delta {
        scope_defs.insert(Arc::clone(s));
    }
    let Ok(data) = frame.unpacked();
    let (start_ns, end_ns) = data.range_ns();
    let mut scopes = Vec::new();
    for (info, stream) in &data.thread_streams {
        let tid = match threads.iter().position(|t| t == info) {
            Some(i) => i,
            None => {
                threads.push(info.clone());
                threads.len() - 1
            }
        };
        let reader = puffin::Reader::from_start(&stream.stream);
        read_stream(
            scope_defs,
            &stream.stream,
            reader,
            tid as u32,
            0,
            &mut scopes,
        );
    }
    (start_ns, end_ns, scopes)
}

fn read_stream(
    scope_defs: &puffin::ScopeCollection,
    stream: &puffin::Stream,
    reader: puffin::Reader<'_>,
    tid: u32,
    depth: u32,
    out: &mut Vec<PuffinScope>,
) {
    for scope in reader {
        let Ok(scope) = scope else {
            return;
        };
        let (name, cat) = match scope_defs.fetch_by_id(&scope.id) {
            Some(d) => (d.name().to_string(), ScopeCategory::of_file(&d.file_path)),
            None => (format!("scope {}", scope.id.0), ScopeCategory::App),
        };
        out.push(PuffinScope {
            tid,
            name,
            cat,
            start_ns: scope.record.start_ns,
            end_ns: scope.record.stop_ns(),
            depth,
        });
        if let Ok(children) = puffin::Reader::with_offset(stream, scope.child_begin_position) {
            read_stream(scope_defs, stream, children, tid, depth + 1, out);
        }
    }
}

/// Snapshot of collected puffin frames and thread names ready to export.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PuffinDump {
    /// Captured frames, oldest first.
    pub frames: Vec<PuffinFrame>,
    /// Thread names indexed by [`PuffinScope::tid`].
    pub threads: Vec<String>,
}

impl PuffinDump {
    /// Formats a Chrome Trace Event JSON array (readable by Perfetto and `chrome://tracing`).
    pub fn chrome_trace(&self, pid: u32) -> String {
        let origin = self.frames.iter().map(|f| f.start_ns).min().unwrap_or(0);
        let mut out = String::from("[\n");
        let mut first = true;
        let mut sep = |buf: &mut String| {
            if !first {
                buf.push_str(",\n");
            }
            first = false;
        };
        for (tid, name) in self.threads.iter().enumerate() {
            sep(&mut out);
            let _ = write!(
                out,
                r#"  {{"ph":"M","pid":{pid},"tid":{tid},"name":"thread_name","args":{{"name":"#
            );
            write_json_str(&mut out, name);
            out.push_str("}}");
        }
        for frame in &self.frames {
            for s in &frame.scopes {
                sep(&mut out);
                let ts = (s.start_ns - origin) as f64 / 1e3;
                let dur = (s.end_ns - s.start_ns).max(0) as f64 / 1e3;
                let cat = s.cat.name();
                out.push_str(r#"  {"ph":"X","name":"#);
                write_json_str(&mut out, &s.name);
                let _ = write!(
                    out,
                    r#","cat":"{cat}","pid":{pid},"tid":{},"ts":{ts:.3},"dur":{dur:.3}}}"#,
                    s.tid
                );
            }
        }
        out.push_str("\n]\n");
        out
    }

    /// Writes `dir/trace.json`, creating `dir` if needed, and returns its path.
    ///
    /// # Errors
    /// Returns any filesystem error creating `dir` or writing `trace.json`.
    pub fn write_trace(&self, dir: &Path) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("trace.json");
        std::fs::write(&path, self.chrome_trace(std::process::id()))?;
        Ok(path)
    }
}

/// Standalone puffin frame collector keeping a bounded ring of the latest frames.
pub struct PuffinCollector {
    ring: Arc<Mutex<Ring>>,
    sink: puffin::FrameSinkId,
}

struct Ring {
    cap: usize,
    frames: VecDeque<PuffinFrame>,
    scopes: puffin::ScopeCollection,
    threads: Vec<puffin::ThreadInfo>,
    paused: bool,
}

impl PuffinCollector {
    /// Starts collecting puffin frames, keeping the last `ring_cap` frames (minimum 1).
    pub fn start(ring_cap: usize) -> Self {
        let ring = Arc::new(Mutex::new(Ring {
            cap: ring_cap.max(1),
            frames: VecDeque::new(),
            scopes: puffin::ScopeCollection::default(),
            threads: Vec::new(),
            paused: false,
        }));
        let into = Arc::clone(&ring);
        let mut global = puffin::GlobalProfiler::lock();
        let sink = global.add_sink(Box::new(move |frame| {
            let mut guard = into.lock().unwrap_or_else(PoisonError::into_inner);
            let r = &mut *guard;
            let (start_ns, end_ns, scopes) =
                unpack_puffin_frame(&mut r.scopes, &mut r.threads, &frame);
            if r.paused {
                return;
            }
            if r.frames.len() == r.cap {
                r.frames.pop_front();
            }
            r.frames.push_back(PuffinFrame {
                index: frame.frame_index(),
                start_ns,
                end_ns,
                scopes,
                allocs: alloc::last(),
            });
        }));
        global.emit_scope_snapshot();
        drop(global);
        puffin::set_scopes_on(true);
        Self { ring, sink }
    }

    /// Pauses or resumes frame capture without dropping existing buffered frames.
    pub fn pause(&self, paused: bool) {
        self.ring
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .paused = paused;
    }

    /// Closes the in-flight frame and returns a [`PuffinDump`] of all buffered frames.
    pub fn dump(&self) -> PuffinDump {
        alloc::frame();
        puffin::GlobalProfiler::lock().new_frame();
        self.snapshot()
    }

    /// Returns a [`PuffinDump`] of currently buffered frames without closing the in-flight frame.
    pub fn snapshot(&self) -> PuffinDump {
        let r = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        PuffinDump {
            frames: r.frames.iter().cloned().collect(),
            threads: r.threads.iter().map(|t| t.name.clone()).collect(),
        }
    }
}

impl Drop for PuffinCollector {
    fn drop(&mut self) {
        puffin::set_scopes_on(false);
        puffin::GlobalProfiler::lock().remove_sink(self.sink);
    }
}

fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocs_display_and_since() {
        let a = Allocs {
            count: 10,
            bytes: 2048,
        };
        let b = Allocs {
            count: 14,
            bytes: 3072,
        };
        assert_eq!(a.to_string(), "allocs/frame 10 (2048 B)");
        assert_eq!(
            b.since(a),
            Allocs {
                count: 4,
                bytes: 1024
            }
        );
    }

    #[test]
    fn puffin_collector_captures_scope_and_formats_chrome_trace() {
        let collector = PuffinCollector::start(8);
        {
            profiling::scope!("stream: request chunks");
            std::hint::black_box(42);
        }
        let dump = collector.dump();
        assert!(
            dump.frames
                .iter()
                .any(|f| { f.scopes.iter().any(|s| s.name == "stream: request chunks") }),
            "captured scope in dump: {:?}",
            dump.frames
        );
        let json = dump.chrome_trace(1);
        assert!(json.contains("stream: request chunks"));
        assert!(json.starts_with('[') && json.trim_end().ends_with(']'));
    }
}
