//! The stats rows split into pages: `place` (where the eye is and what it last did), `perf`
//! (the frame and the GPU passes), `light` (the light store, the queue, the upscaler and the
//! exposure) and `memory` (the upload, the mirror, the pool, the pressure, the world and the
//! RSS, bytes in MB). Every row [`HudStats`] writes has one [`Home`]: a page, or the modes
//! block, which is on no page (it is the inspector's `tree`). The whole dump
//! ([`HudStats::write_rows`]: stdout, `--mode-text`, `run.json`) keeps every row in its order
//! and its bytes in B.

use super::HudStats;
use super::profiler_page;
use std::fmt::{self, Write as _};
use svet_render::hud::HudColor;
use svet_runtime::streaming::PRESSURE_HIGH;

/// A page of the stats rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Place,
    Perf,
    Light,
    Memory,
}

impl Page {
    /// Every page, in the order `F2` walks them.
    pub const ALL: [Self; 4] = [Self::Place, Self::Perf, Self::Light, Self::Memory];

    /// The page's name: `place`, `perf`, `light`, `memory`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Place => "place",
            Self::Perf => "perf",
            Self::Light => "light",
            Self::Memory => "memory",
        }
    }

    /// The page named `name`.
    pub fn of_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// Where a stats row lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    Page(Page),
    /// The modes block: every toggle's mode, on no page.
    Modes,
}

pub(super) const PLACE: Home = Home::Page(Page::Place);
pub(super) const PERF: Home = Home::Page(Page::Perf);
pub(super) const LIGHT: Home = Home::Page(Page::Light);
pub(super) const MEMORY: Home = Home::Page(Page::Memory);

/// Which rows a write gives, and in which byte unit.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sel {
    /// `None` gives every row.
    pub page: Option<Page>,
    /// Bytes in MB, else in B.
    pub mb: bool,
}

impl Sel {
    pub(super) fn admits(self, home: Home) -> bool {
        self.page.is_none_or(|p| home == Home::Page(p))
    }
}

/// A byte count as a row prints it: `3072 MB` (MiB, rounded) on a page, `3221014080 B` in
/// the dump.
pub(super) struct Bytes(pub u64, pub bool);

impl fmt::Display for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self(b, true) => write!(f, "{:.0} MB", *b as f64 / (1024.0 * 1024.0)),
            Self(b, false) => write!(f, "{b} B"),
        }
    }
}

impl HudStats {
    /// Writes `page`'s rows into `out`, one per line, and their colours into `colors`, both
    /// cleared first: the rows the overlay draws for that page, bytes in MB.
    pub fn write_page(&self, page: Page, out: &mut String, colors: &mut Vec<HudColor>) {
        out.clear();
        colors.clear();
        let sel = Sel {
            page: Some(page),
            mb: true,
        };
        let _ = self.rows(sel, out, colors, None);
    }

    /// Writes every row as a page writes it (bytes in MB), with each row's [`Home`] in
    /// `homes`; all three cleared first.
    pub fn write_homes(&self, out: &mut String, colors: &mut Vec<HudColor>, homes: &mut Vec<Home>) {
        out.clear();
        colors.clear();
        homes.clear();
        let sel = Sel {
            page: None,
            mb: true,
        };
        let _ = self.rows(sel, out, colors, Some(homes));
    }
}

/// Writes `page`'s rows into `out` and `colors` (both cleared first): `stats`'s, except the
/// `perf` page while the profiler's page shows (`profiler`, live or frozen), whose two rows
/// stand in its place as the overlay draws them.
pub fn write(
    page: Page,
    stats: &HudStats,
    profiler: Option<&profiler_page::Page>,
    out: &mut String,
    colors: &mut Vec<HudColor>,
) {
    match (page, profiler) {
        (Page::Perf, Some(p)) => {
            out.clear();
            colors.clear();
            p.write(out, colors);
        }
        _ => stats.write_page(page, out, colors),
    }
}

/// How often the `perf` page re-ranks the GPU passes, in ms of fed frame time.
pub const RANK_EVERY_MS: f64 = 500.0;
/// The ranked passes the `perf` page names; the rest sum on one `others` row.
pub const RANKED: usize = 5;

/// The `perf` page's order of the GPU passes, costliest first: each pass's mean over the
/// frames fed since the last re-rank, re-ranked every [`RANK_EVERY_MS`] of fed frame time
/// (and on the first frame), so rows do not swap every frame. FSR 2's passes rank as one
/// `fsr2`. Its buffers are kept, so a steady page allocates nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rank {
    /// Each pass's summed ms since the last re-rank.
    sums: Vec<(&'static str, f64)>,
    fed_ms: f64,
    order: Vec<&'static str>,
}

/// A pass's name as the page ranks it: FSR 2's passes as one `fsr2`.
fn folded(name: &'static str) -> &'static str {
    if name.starts_with("fsr2 ") {
        "fsr2"
    } else {
        name
    }
}

impl Rank {
    /// Feeds one frame's passes (`FRAME_PASSES` names and ms) and its length `dt_ms`.
    pub fn push(&mut self, passes: &[(&'static str, f32)], dt_ms: f64) {
        for &(name, ms) in passes {
            let name = folded(name);
            match self.sums.iter_mut().find(|(n, _)| *n == name) {
                Some(s) => s.1 += f64::from(ms),
                None => self.sums.push((name, f64::from(ms))),
            }
        }
        self.fed_ms += dt_ms;
        if self.order.is_empty() || self.fed_ms >= RANK_EVERY_MS {
            self.sums.sort_by(|a, b| b.1.total_cmp(&a.1));
            self.order.clear();
            self.order.extend(self.sums.iter().map(|&(n, _)| n));
            for s in &mut self.sums {
                s.1 = 0.0;
            }
            self.fed_ms = 0.0;
        }
    }

    /// The passes, costliest first, as last ranked.
    pub fn order(&self) -> &[&'static str] {
        &self.order
    }
}

/// The `perf` page's pass rows through `row`: the [`RANKED`] costliest of `passes` in
/// `rank`'s order with this frame's ms, `1  light  1.85 ms`, then `+N others  0.41 ms`
/// summing the rest; all of them and no `others` row with [`RANKED`] or fewer.
pub(super) fn ranked_rows(
    passes: &[(&'static str, f32)],
    rank: &Rank,
    color: HudColor,
    out: &mut String,
    row: &mut impl FnMut(&mut String, Home, HudColor, fmt::Arguments<'_>) -> fmt::Result,
) -> fmt::Result {
    let ms = |name: &str| -> f32 {
        passes
            .iter()
            .filter(|(n, _)| folded(n) == name)
            .map(|&(_, v)| v)
            .sum()
    };
    let order = rank.order();
    let mut shown = 0.0;
    for (i, &name) in order.iter().take(RANKED).enumerate() {
        let v = ms(name);
        shown += v;
        row(
            out,
            PERF,
            color,
            format_args!("{}  {name}  {v:.2} ms", i + 1),
        )?;
    }
    if order.len() > RANKED {
        let total: f32 = passes.iter().map(|&(_, v)| v).sum();
        row(
            out,
            PERF,
            color,
            format_args!(
                "+{} others  {:.2} ms",
                order.len() - RANKED,
                (total - shown).max(0.0)
            ),
        )?;
    }
    Ok(())
}

/// `used` of `capacity` in percent, rounded.
fn percent(used: f64, capacity: f64) -> f64 {
    if capacity > 0.0 {
        (100.0 * used / capacity).round()
    } else {
        0.0
    }
}

/// White up to [`PRESSURE_HIGH`] of a pool's capacity, yellow past it.
fn fill_color(used: f64, capacity: f64) -> HudColor {
    if capacity > 0.0 && used / capacity > f64::from(PRESSURE_HIGH) {
        HudColor::Yellow
    } else {
        HudColor::White
    }
}

/// The `memory` page's mirror, pool and pressure rows through `row`, each pool as used of its
/// capacity: `mirror 480 / 3072 MB (16 %)` (the pressure's budget its capacity; `mirror 480
/// MB live` with none), `gpu pool 1000 / 4000 slots (25 %)` (live of live and free), and
/// `mirror pressure 92 % of 3072 MB, r_full 15 of 16`.
pub(super) fn capacity_rows(
    s: &HudStats,
    out: &mut String,
    row: &mut impl FnMut(&mut String, Home, HudColor, fmt::Arguments<'_>) -> fmt::Result,
) -> fmt::Result {
    let mb = |b: u64| (b as f64 / (1024.0 * 1024.0)).round();
    match s.pressure.filter(|p| p.budget_bytes > 0) {
        Some(p) => {
            let (used, cap) = (s.mirror_bytes as f64, p.budget_bytes as f64);
            row(
                out,
                MEMORY,
                fill_color(used, cap),
                format_args!(
                    "mirror {:.0} / {:.0} MB ({:.0} %)",
                    mb(s.mirror_bytes),
                    mb(p.budget_bytes),
                    percent(used, cap)
                ),
            )?;
        }
        None => row(
            out,
            MEMORY,
            HudColor::White,
            format_args!("mirror {} live", Bytes(s.mirror_bytes, true)),
        )?,
    }
    let slots = s.pool_live + s.pool_free;
    let (live, cap) = (s.pool_live as f64, slots as f64);
    row(
        out,
        MEMORY,
        fill_color(live, cap),
        format_args!(
            "gpu pool {} / {slots} slots ({:.0} %)",
            s.pool_live,
            percent(live, cap)
        ),
    )?;
    if let Some(p) = s.pressure {
        let color = if p.pressure > PRESSURE_HIGH {
            HudColor::Yellow
        } else {
            HudColor::White
        };
        write!(
            out,
            "mirror pressure {:.0} % of {}",
            (100.0 * p.pressure).round(),
            Bytes(p.budget_bytes, true)
        )?;
        match p.r_full {
            Some([r, max]) => row(out, MEMORY, color, format_args!(", r_full {r} of {max}"))?,
            None => row(out, MEMORY, color, format_args!(""))?,
        }
    }
    Ok(())
}
