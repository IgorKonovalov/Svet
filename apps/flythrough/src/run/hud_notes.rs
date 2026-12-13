//! The banner's and the HUD's note writers the run's feed uses: the pacing row, the live
//! queue's banner row, and the queue row's reach, budget and depth parts. Each appends to a
//! buffer without allocating.

use crate::cli::Args;
use crate::hud;
use std::fmt::Write as _;
use svet_app::Pacing;

/// Appends the banner's pacing row, `pace free`, to `out` as a banner row (`hud::start_row`)
/// for [`hud::BANNER_MS`] after the start (`now_ms` on the frame loop's clock); `false`, and
/// nothing written, after that.
pub(crate) fn write_pace_banner(pace: Pacing, now_ms: f64, out: &mut String) -> bool {
    let shows = now_ms < hud::BANNER_MS;
    if shows {
        hud::start_row(out);
        out.push_str("pace ");
        out.push_str(pace.word());
    }
    shows
}

/// The full-first radius in words, written without allocating: `off` or the radius, `2`.
pub(crate) struct FullFirstWords(pub(crate) Option<i32>);

impl std::fmt::Display for FullFirstWords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(r) => write!(f, "{r}"),
            None => f.write_str("off"),
        }
    }
}

/// Appends the HUD queue row's reach part to `out`: `; reach full`, or `; reach partial (N
/// partial)` with the chunks whose block was baked from a partial reach.
pub(crate) fn write_reach_note(
    out: &mut String,
    reach: svet_render::bake::ReachMode,
    partial: u64,
) {
    let _ = write!(out, "; reach {}", reach.name());
    if reach == svet_render::bake::ReachMode::Partial {
        let _ = write!(out, " ({partial} partial)");
    }
}

/// Appends the HUD queue row's budget part to `out`: `; budget frame:1.5`, and the last step's
/// slice under a per-second budget, `; budget second:150,0.25 (slice 2.31 ms)`.
pub(crate) fn write_budget_note(
    out: &mut String,
    budget: svet_render::bake::Budget,
    slice_ms: f64,
) {
    let _ = write!(out, "; budget {budget}");
    if matches!(budget, svet_render::bake::Budget::PerSecond { .. }) {
        let _ = write!(out, " (slice {slice_ms:.2} ms)");
    }
}

/// Appends the live queue's banner row to `out`: the mode, its settings and slice, then
/// `words` (its order and withdrawal) and its keys. The bricks' samples are the run's tiers
/// (`Args::bake`'s: the profile's, `--bake-tiers`, or the profile the menu switched to), near,
/// mid and far, as `bricks 8/4096,1024,256`.
pub(crate) fn write_queue_banner_row(out: &mut String, args: &Args, words: &str) {
    let [near, mid, far] = args.bake.tiers;
    let _ = write!(
        out,
        "light: live queue, bricks {}/{near},{mid},{far}, ",
        svet_render::debug::BRICK_CELL,
    );
    if args.bake.coarse > 0 {
        let _ = write!(
            out,
            "coarse {}/{} first, near {} at {near}",
            svet_render::debug::BRICK_CELL,
            args.bake.coarse,
            args.bake.near,
        );
    } else {
        let _ = write!(out, "no coarse pass, near {}", args.bake.near);
    }
    let _ = write!(
        out,
        ", full first {}, budget {}, missing light {}, reach {}, digs +{} ms{}, ring 3 {}, pre-roll {}, bake thread {}; {words} (Tab: the light queue page)",
        FullFirstWords(args.full_first()),
        args.bake.budget,
        args.bake.missing_light.name(),
        args.bake.reach.name(),
        args.bake.edit_ms,
        StretchWords(args.bake.ring1_stretch, ", "),
        if args.bake.dig_reach { "on" } else { "off" },
        args.pre_roll().name(),
        if args.bake_thread() { "on" } else { "off" },
    );
}

/// The ring-1 stretch as the HUD and the banner name it: `stretch 1.0` after `sep` whenever
/// it is not the default ([`svet_render::settings::QueueSettings::DEFAULT_RING1_STRETCH`], `--bake-ring1-stretch`),
/// nothing at the default.
pub(crate) struct StretchWords(pub(crate) f64, pub(crate) &'static str);

impl std::fmt::Display for StretchWords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 == svet_render::settings::QueueSettings::DEFAULT_RING1_STRETCH {
            Ok(())
        } else {
            // `{:?}` keeps the point: `stretch 1.0`, `stretch 1.25`.
            write!(f, "{}stretch {:?}", self.1, self.0)
        }
    }
}

/// Appends the HUD store row's queue part to `out`: `, queue depth N, coarse C, jobs J, slice
/// X ms` and `, pool full P` when the pool refused any; nothing without the queue's stats.
pub(crate) fn write_queue_note(out: &mut String, stats: Option<svet_render::bake::QueueStats>) {
    if let Some(st) = stats {
        let _ = write!(
            out,
            ", queue depth {}, coarse {}, jobs {}, slice {:.2} ms",
            st.depth, st.coarse, st.jobs, st.ms
        );
        if st.pool_full > 0 {
            let _ = write!(out, ", pool full {}", st.pool_full);
        }
    }
}
