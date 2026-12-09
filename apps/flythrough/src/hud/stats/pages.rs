//! The stats rows split into pages: `place` (where the eye is and what it last did), `perf`
//! (the frame and the GPU passes), `light` (the light store, the queue, the upscaler and the
//! exposure) and `memory` (the upload, the mirror, the pool, the pressure, the world and the
//! RSS, bytes in MB). Every row [`HudStats`] writes has one [`Home`]: a page, or the modes
//! block, which is on no page (it is the inspector's `tree`). The whole dump
//! ([`HudStats::write_rows`]: stdout, `--mode-text`, `run.json`) keeps every row in its order
//! and its bytes in B.

use super::HudStats;
use super::profiler_page;
use std::fmt;
use svet_render::hud::HudColor;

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
