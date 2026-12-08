//! Tracy, the profiler's deep view (ADR-0099): under the `profiler-tracy` feature the `profiling`
//! facade's scopes, the engine's, the fly-through's and wgpu's, go to Tracy's client, which a
//! Tracy viewer (`tracy-profiler`) or `tracy-capture` reads over TCP on localhost (port 8086,
//! Tracy's default). Tracy marks each frame at `profiling::finish_frame!`. Beside the scopes this
//! module sends:
//! - a plot of each frame's wall time ([`FRAME_PLOT`], [`frame`]);
//! - the frame timer's pass durations and the bake's GPU time as two Tracy GPU contexts,
//!   [`super::gpu::LANE`] and [`super::gpu::BAKE_LANE`], each set placed end to end from the
//!   moment it is handed over (or the last span's end, if later), on the CPU's clock as the
//!   puffin lanes are ([`hand_over`]);
//! - a message on the timeline for every settings change: the line a key or the menu prints
//!   ([`message`]), and `field = value` for each render setting that changed since the last
//!   frame, the first frame's naming the profile and every field the run starts off it
//!   ([`frame`]).
//!
//! The client starts in `main` once the flags are read ([`start`]), before any scope runs or
//! any thread is spawned: Tracy's scope macros expect a running client (the build takes
//! `tracy-client`'s `manual-lifetime`, so nothing of Tracy runs before `main`). Before it starts,
//! [`start`] sets Tracy's runtime switches: call-stack sampling, context switches and system
//! tracing stay off unless `--profiler-tracy-sampling` asks for them, so a capture holds our
//! zones and threads, not `[unknown]` ghost zones and the driver's threads. Without a viewer
//! connected the client keeps the run's events until one connects. Every function here is a
//! no-op in a build without the feature. The feature excludes `profiler` (puffin): the facade
//! takes one collector.

use svet_render::{Profile, RenderSettings};

/// Whether this build streams to Tracy: the `profiler-tracy` feature.
pub const BUILT: bool = cfg!(feature = "profiler-tracy");

/// The plot of each frame's wall time, in ms.
pub const FRAME_PLOT: &str = "frame ms";

/// The environment switch Tracy's client reads as it starts: `1` turns off its system tracing,
/// which carries the call-stack sampling, the context switches and the vsync capture.
pub const NO_SYS_TRACE: &str = "TRACY_NO_SYS_TRACE";

/// `--profiler-tracy-sampling`'s row: Tracy's sampling and system tracing on; refused in a build
/// without the feature.
pub(crate) fn sampling_flag() -> crate::cli::table::Flag<crate::cli::flags::Parsing> {
    const NAMES: &[&str] = &["--profiler-tracy-sampling"];
    if !BUILT {
        return crate::cli::table::Flag::refused(NAMES, |_| {
            "profiler-tracy: built without the feature".to_owned()
        });
    }
    crate::cli::table::Flag::switch(
        NAMES,
        "turn on Tracy's call-stack sampling, context switches and system tracing, off by default (feature `profiler-tracy`)",
        |p: &mut crate::cli::flags::Parsing| p.args.profiler_tracy_sampling = true,
    )
}

/// The prefix of a render setting's message: `setting: <field> = <value>`.
pub const SETTING: &str = "setting: ";

/// The messages for a change of the render settings from `before` to `now`: the profile when
/// it changed, then each field whose value changed, in [`RenderSettings::FIELDS`]' order.
pub fn changes(before: (Profile, &RenderSettings), now: (Profile, &RenderSettings)) -> Vec<String> {
    let mut out = Vec::new();
    if before.0 != now.0 {
        out.push(format!("{SETTING}profile = {}", now.0.name()));
    }
    if before.1 != now.1 {
        let table = now.1.table();
        for name in before.1.changed_fields(now.1) {
            let value = table
                .iter()
                .find(|(n, _, _)| *n == name)
                .map_or("", |(_, _, v)| v.as_str());
            out.push(format!("{SETTING}{name} = {value}"));
        }
    }
    out
}

/// The messages of the first frame: the profile, then every field the run starts off the
/// profile's own value (its flags, or the fly-through's own defaults), each marked
/// `(at start)`.
pub fn at_start(profile: Profile, now: &RenderSettings) -> Vec<String> {
    let base = RenderSettings::profile(profile);
    let mut out = vec![format!("{SETTING}profile = {} (at start)", profile.name())];
    out.extend(
        changes((profile, &base), (profile, now))
            .into_iter()
            .map(|m| format!("{m} (at start)")),
    );
    out
}

/// Starts Tracy's client, its sampling and system tracing on only when `sampling`; call it in
/// `main` before any scope runs and before any thread is spawned (it sets the process's
/// environment).
pub fn start(sampling: bool) {
    #[cfg(feature = "profiler-tracy")]
    live::start(sampling);
    #[cfg(not(feature = "profiler-tracy"))]
    let _ = sampling;
}

/// Puts `text` on Tracy's timeline as a message, on the calling thread.
pub fn message(text: &str) {
    #[cfg(feature = "profiler-tracy")]
    live::message(text);
    #[cfg(not(feature = "profiler-tracy"))]
    let _ = text;
}

/// The frame loop's per-frame call: plots the frame's wall time `wall_ms` and sends the
/// messages of the settings `settings` reads ([`changes`], [`at_start`] on the first call).
/// `settings` runs only in a build with the feature.
pub fn frame(wall_ms: f64, settings: impl FnOnce() -> (Profile, RenderSettings)) {
    #[cfg(feature = "profiler-tracy")]
    live::frame(wall_ms, settings());
    #[cfg(not(feature = "profiler-tracy"))]
    let _ = (wall_ms, settings);
}

/// The frame loop's GPU hand-over ([`super::gpu::hand_over`]): the sets it files go to the GPU
/// contexts.
pub fn hand_over(h: super::gpu::HandOver<'_>) {
    #[cfg(feature = "profiler-tracy")]
    live::hand_over(h);
    #[cfg(not(feature = "profiler-tracy"))]
    let _ = h;
}

#[cfg(feature = "profiler-tracy")]
mod live {
    use super::super::gpu::{BAKE_LANE, BAKE_SPAN, Feed, HandOver, LANE, Pending};
    use super::{FRAME_PLOT, at_start, changes};
    use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
    use std::time::Instant;
    use svet_render::{FRAME_PASSES, Profile, RenderSettings};
    use tracy_client::{Client, GpuContext, GpuContextType, PlotConfiguration, PlotFormat};

    // Sampled frames' Rust symbols read demangled in the viewer (`v0` names otherwise).
    tracy_client::register_demangler!();

    /// The GPU contexts' type. Tracy's viewer refuses `Invalid` (its server asserts on it and
    /// the track reads `Invalid context N`); the type decides only the track's tooltip and that
    /// a span is filed under the thread that sent it. The spans are the app's own placement of
    /// the frame timer's readings on the CPU's clock, on every backend.
    const CONTEXT_TYPE: GpuContextType = GpuContextType::Vulkan;

    /// The GPU clock the contexts read: nanoseconds since the client started, so a span's
    /// timestamps are on the CPU's clock, as Tracy maps them from each context's creation.
    static BASE: OnceLock<Instant> = OnceLock::new();

    fn now_ns() -> i64 {
        let base = *BASE.get_or_init(
            #[allow(
                clippy::disallowed_methods,
                reason = "the GPU contexts' clock origin, read once; the app, not the simulation"
            )]
            Instant::now,
        );
        #[allow(
            clippy::disallowed_methods,
            reason = "places the GPU spans at their hand-over; the app, not the simulation"
        )]
        let ns = base.elapsed().as_nanos();
        i64::try_from(ns).unwrap_or(i64::MAX)
    }

    /// The lanes' state: the feed that files a set under its frame, the two contexts (made on
    /// their first set) and where each lane's last span ended.
    struct Lanes {
        feed: Feed,
        gpu: Option<(GpuContext, i64)>,
        bake: Option<(GpuContext, i64)>,
    }

    static LANES: Mutex<Lanes> = Mutex::new(Lanes {
        feed: Feed::new(),
        gpu: None,
        bake: None,
    });

    fn lanes() -> MutexGuard<'static, Lanes> {
        LANES.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The render settings of the last frame, `None` before the first.
    static LAST: Mutex<Option<(Profile, RenderSettings)>> = Mutex::new(None);

    pub(super) fn start(sampling: bool) {
        if !sampling && std::env::var_os(super::NO_SYS_TRACE).is_none() {
            // SAFETY: `start` runs in `main` before the fly-through spawns a thread and before
            // Tracy's client starts its own, so no other thread reads the environment.
            unsafe { std::env::set_var(super::NO_SYS_TRACE, "1") };
        }
        // The main thread keeps the OS's name (Tracy shows it as `Main thread`): a name set here
        // would be copied to every thread the main thread spawns unnamed, as the driver's are.
        let client = Client::start();
        client.plot_config(
            tracy_client::plot_name!("frame ms"),
            PlotConfiguration::default().format(PlotFormat::Number),
        );
        debug_assert_eq!(FRAME_PLOT, "frame ms");
        let _ = now_ns();
    }

    pub(super) fn message(text: &str) {
        if let Some(c) = Client::running() {
            c.message(text, 0);
        }
    }

    pub(super) fn frame(wall_ms: f64, now: (Profile, RenderSettings)) {
        let Some(c) = Client::running() else { return };
        c.plot(tracy_client::plot_name!("frame ms"), wall_ms);
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        let lines = match last.as_ref() {
            None => at_start(now.0, &now.1),
            Some(before) if *before != now => changes((before.0, &before.1), (now.0, &now.1)),
            Some(_) => return,
        };
        for line in &lines {
            c.message(line, 0);
        }
        *last = Some(now);
    }

    /// A context named `name`, its clock now.
    fn context(c: &Client, name: &str) -> Option<(GpuContext, i64)> {
        let t = now_ns();
        let ctx = c
            .clone()
            .new_gpu_context(Some(name), CONTEXT_TYPE, t, 1.0)
            .ok()?;
        Some((ctx, t))
    }

    /// Sends `spans` end to end on `lane`, from now or the lane's last end if later.
    fn send<'a>(lane: &mut (GpuContext, i64), spans: impl Iterator<Item = (&'a str, f64)>) {
        let mut t = now_ns().max(lane.1);
        for (name, ms) in spans {
            let end = t + (ms * 1e6).round() as i64;
            if let Ok(mut span) = lane.0.span_alloc(name, "gpu", "gpu timer", 0) {
                span.end_zone();
                span.upload_timestamp_start(t);
                span.upload_timestamp_end(end);
            }
            t = end;
        }
        lane.1 = t;
    }

    /// The pass names, `gpu:<pass>` in `FRAME_PASSES` order, made once.
    fn pass_names() -> &'static [String] {
        static NAMES: OnceLock<Vec<String>> = OnceLock::new();
        NAMES.get_or_init(|| FRAME_PASSES.iter().map(|p| format!("gpu:{p}")).collect())
    }

    pub(super) fn hand_over(h: HandOver<'_>) {
        let Some(c) = Client::running() else { return };
        let mut l = lanes();
        let pending = l.feed.take(h);
        for p in pending {
            match p {
                Pending::Passes { ms, .. } => {
                    if l.gpu.is_none() {
                        l.gpu = context(&c, LANE);
                    }
                    if let Some(lane) = l.gpu.as_mut() {
                        let names = pass_names().iter().map(String::as_str);
                        send(lane, names.zip(*ms));
                    }
                }
                Pending::Bake { ms } => {
                    if l.bake.is_none() {
                        l.bake = context(&c, BAKE_LANE);
                    }
                    if let Some(lane) = l.bake.as_mut() {
                        send(lane, std::iter::once((BAKE_SPAN, ms)));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A changed field and a changed profile each read as one message, the profile first; the
    /// same settings read none; the start names the profile and marks the fields the run starts off it.
    #[test]
    fn a_settings_change_reads_as_field_equals_value() {
        let floor = RenderSettings::profile(Profile::Floor);
        let mut grain = floor.clone();
        grain.look.cutaway = !floor.look.cutaway;
        assert!(changes((Profile::Floor, &floor), (Profile::Floor, &floor)).is_empty());
        let got = changes((Profile::Floor, &floor), (Profile::Floor, &grain));
        assert_eq!(
            got,
            [format!("setting: look.cutaway = {}", grain.look.cutaway)]
        );
        let other = Profile::ALL[1];
        let got = changes((Profile::Floor, &floor), (other, &grain));
        assert_eq!(got[0], format!("setting: profile = {}", other.name()));
        assert_eq!(got.len(), 2);
        let start = at_start(Profile::Floor, &grain);
        assert_eq!(
            start,
            [
                "setting: profile = floor (at start)".to_owned(),
                format!("setting: look.cutaway = {} (at start)", grain.look.cutaway),
            ]
        );
    }
}
