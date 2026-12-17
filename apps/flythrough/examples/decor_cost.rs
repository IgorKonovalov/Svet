//! The split of a decorated chunk's cost (Plan 0121 Phase 1): what the decoration pass
//! (ADR-0097) spends on the inner source's halo, on its rules, and on the anchor search with
//! its stamp, on the hills with vines and on the ruins' canyon with its overgrowth.
//!
//! ```text
//! cargo run -p flythrough --example decor_cost -- time [--runs N] [--scene mouth|surface|canyon]
//! cargo run -p flythrough --example decor_cost -- orders
//! cargo run -p flythrough --example decor_cost -- residency [--vined] [--workers N]
//! cargo run -p flythrough --example decor_cost -- residency --scene canyon [--overgrown] [--workers N]
//! cargo run -p flythrough --example decor_cost -- counts [--threads N]
//! cargo run -p flythrough --example decor_cost -- bricks
//! cargo run -p flythrough --example decor_cost -- split
//! cargo run -p flythrough --example decor_cost -- order FILE [--workers N]
//! cargo run -p flythrough --example decor_cost -- cache FILE
//! ```
//!
//! **Scenes.** `mouth`: the hills of seed 1, the 32 chunks `[-2, -2, 7]..[2, 2, 9]` around the
//! tunnel's mouth, under the vines. `surface`: the same hills and vines over 64 surface chunks
//! around the forest spawn (one per 64-voxel column, at its surface height). `canyon`: the
//! ruins of seed 1, the 64 chunks `[43, 19, 3]..[47, 23, 7]`, under moss, stain and tufts.
//!
//! `time` (one thread, under the perf lock) reads per chunk, each arm three times interleaved
//! chunk by chunk, the median of the three: `plain` the inner source's chunk; `halo` the inner
//! source's halo over the pass's inner box; `rules` the chunk decorated from a prebuilt halo by
//! the same passes without the prefab table; `anchored` the same with the table (the rules,
//! the anchor search at every voxel, [`DecoratedSource::without_sites`], and the stamp);
//! `sites` the same with the anchors sought from the rules' sites (Plan 0115 Phase 4b); `whole`
//! the decorated chunk, with its sites. It prints the mean and the median over the chunks per
//! arm, each as a ratio to `plain`, "anchors and stamp" of both searches (`anchored` and
//! `sites` less `rules`) and their ratio, then the engine's counts of both.
//!
//! `residency` (under the perf lock) streams the hills' default residency (r_full 16, r_lod 24,
//! h 1, the `outside` spawn), bare or with `--vined`, on `--workers` (4) workers until idle,
//! and prints the time, the resident chunks and the bricks' census (`Full` bricks of the full
//! chunks and of the LOD-only chunks' mips, and their payload bytes). Cap it from outside
//! (`timeout`). With `--scene canyon` it streams the ruins of seed 1 instead, bare or with
//! `--overgrown` (moss, stain and tufts), around the `canyon` shot's eye.
//!
//! `orders` (no clock) runs `order_check` on 4 threads over the canyon's 64 chunks.
//!
//! `counts` (no clock) sums the engine's counts per pass ([`svet_world::decorate::PassCounts`]) and
//! reads the presence pre-test's projected reach: per pass, of the tiles the pass decides (or
//! searches for anchors), those whose box grown by the reach holds none of the rule's trigger
//! materials in the 8³ cells it meets, and of those, the ones whose rule changed nothing (or
//! anchored nothing), which the pre-test may skip.
//!
//! `split` (one thread, under the perf lock) times, per chunk from one prebuilt halo (median
//! of three), each pass configuration with its counts, so a cost per `decide` and per
//! `anchors` call can be read: the vines without and with their table; the canyon's moss
//! alone, moss and stain, both without the table, and the whole overgrowth. It also times the
//! calls the presence pre-test would skip: `decide` and `anchors` over the tiles whose grown
//! box's cells hold no trigger (through `Neighborhood::new`, which checks the reach once).
//!
//! `bricks` (one thread, under the perf lock) times the hills' halo brick by brick over each
//! scene's inner boxes, a one-brick halo at a time less its 64 column heights (timed apart),
//! split by the brick's outcome: one material and built in under 1 µs past its heights (an
//! early-out), one material built voxel by voxel, and mixed.
//!
//! `order` streams the bare hills' default residency (r_full 16, r_lod 24, h 1, the `outside`
//! spawn) on `--workers` (4) workers until idle, and writes every full chunk the source is
//! asked for, in the order asked, with its bytes (`flythrough::chunk_ram`), to FILE. `cache`
//! replays FILE offline against a least-recently-used cache of inner chunks: each decorated
//! chunk looks up every inner chunk its box meets (today's cube, margin 32; the shaped box of
//! Plan 0121's worked example, `[-6, -6, -16]` from the chunk's minimum, 76 x 76 x 96), and
//! prints the hit rate and the largest bytes held per capacity.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use flythrough::outdoor::vines::{Vines, vined};
use flythrough::outdoor::{GRASS, MOUTH, OutdoorSource, SOIL, Spawn};
use flythrough::{RESIDENCY, chunk_ram, now, outdoor_materials};
use ruins::{Moss, RuinsSource, Stain, overgrown};
use svet_world::hash::mix64;

use svet_world::{
    AIR, BRICK_EDGE, ChunkCoord, MaterialId, StreamConfig, Streamer, VoxelCoord, World,
    WorldSource, decorate::DecoratedSource, decorate::Decoration, decorate::Halo,
    decorate::Neighborhood, decorate::PassCount, decorate::PassCounts, layout::Chunk,
    lod::ClipCoord, lod::ClipFill, lod::MipRule, persist::PersistConfig,
};

const SEED: u64 = 1;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .map(|v| v.parse::<usize>().expect("a number"))
    };
    match args.first().map(String::as_str) {
        Some("time") => {
            let scene = args
                .iter()
                .position(|a| a == "--scene")
                .and_then(|i| args.get(i + 1))
                .map(String::as_str);
            time(flag("--runs").unwrap_or(1), scene)
        }
        Some("residency") if args.windows(2).any(|w| w == ["--scene", "canyon"]) => {
            canyon_residency(
                args.iter().any(|a| a == "--overgrown"),
                flag("--workers").unwrap_or(4),
            )
        }
        Some("residency") => residency(
            args.iter().any(|a| a == "--vined"),
            flag("--workers").unwrap_or(4),
        ),
        Some("orders") => {
            let canyon = overgrown(RuinsSource::standalone(SEED));
            let extent = svet_world::ChunkExtent::new([43, 19, 3], [47, 23, 7]);
            let r = svet_world::decorate::order_check(extent, &canyon, 4);
            println!(
                "canyon order_check over {} chunks: {r:?}",
                extent.coords().len()
            );
        }
        Some("counts") => counts(flag("--threads").unwrap_or(4)),
        Some("bricks") => bricks(),
        Some("split") => split(),
        Some("order") => order(&args[1], flag("--workers").unwrap_or(4)),
        Some("cache") => cache(&args[1]),
        _ => {
            eprintln!(
                "usage: decor_cost time [--runs N] [--scene S] | residency [--vined] [--workers N] | residency --scene canyon [--overgrown] [--workers N] | orders | counts [--threads N] | bricks | order FILE [--workers N] | cache FILE"
            );
            std::process::exit(2);
        }
    }
}

fn extent(lo: [i32; 3], hi: [i32; 3]) -> Vec<ChunkCoord> {
    let mut v = Vec::new();
    for z in lo[2]..hi[2] {
        for y in lo[1]..hi[1] {
            for x in lo[0]..hi[0] {
                v.push(ChunkCoord([x, y, z]));
            }
        }
    }
    v
}

fn mouth_chunks() -> Vec<ChunkCoord> {
    let [mx, my] = MOUTH;
    let c = [mx.div_euclid(64), my.div_euclid(64)];
    extent([c[0] - 2, c[1] - 2, 7], [c[0] + 2, c[1] + 2, 9])
}

/// The 64 surface chunks around the forest spawn Plan 0116's `chunk_cost` reading read.
fn surface_chunks(hills: &OutdoorSource) -> Vec<ChunkCoord> {
    let [fx, fy] = flythrough::outdoor::FOREST;
    let mut coords = Vec::new();
    for dy in -4..4 {
        for dx in -4..4 {
            let x = fx + dx * 64 + 32;
            let y = fy + dy * 64 + 32;
            let g = hills.height(x, y);
            coords.push(ChunkCoord([
                x.div_euclid(64),
                y.div_euclid(64),
                g.div_euclid(64),
            ]));
        }
    }
    coords
}

fn canyon_chunks() -> Vec<ChunkCoord> {
    extent([43, 19, 3], [47, 23, 7])
}

/// The vines without their table: the rule run alone.
fn vines_rules(hills: OutdoorSource) -> DecoratedSource<OutdoorSource, Vines> {
    DecoratedSource::new(hills, Vines::new(SEED).0, SEED)
}

fn canyon_rules(src: RuinsSource) -> DecoratedSource<RuinsSource, Moss, Stain> {
    let rows = src.rows;
    DecoratedSource::new(src, Moss::new(SEED, rows), SEED).then(Stain::new(SEED, rows))
}

fn halo_of<S: WorldSource, R: Decoration, R2: Decoration>(
    pass: &DecoratedSource<S, R, R2>,
    c: ChunkCoord,
) -> Halo {
    let (min, size) = pass.inner_box(c);
    let mut h = Halo::with_box(min, size);
    pass.inner().halo(&mut h);
    h
}

/// The tile `[a, b)` grown by the read box of `R`: every voxel its voxels read.
fn grown<R: Decoration>(a: [i32; 3], b: [i32; 3]) -> ([i32; 3], [i32; 3]) {
    let r = R::READS;
    (
        [0, 1, 2].map(|k| a[k] + i32::from(r.lo[k])),
        [0, 1, 2].map(|k| b[k] + i32::from(r.hi[k])),
    )
}

/// The anchor region of chunk `c` for per-axis extents `e`: `[c - (e - 1), c + 64)`.
fn anchor_region(c: ChunkCoord, e: [u8; 3]) -> ([i32; 3], [i32; 3]) {
    let cmin = c.min_voxel().0;
    (
        [0, 1, 2].map(|k| cmin[k] + 1 - i32::from(e[k].max(1))),
        cmin.map(|v| v + 64),
    )
}

fn add(a: &mut PassCounts, b: &PassCounts) {
    for (x, y) in a.passes.iter_mut().zip(&b.passes) {
        x.tiles_uniform += y.tiles_uniform;
        x.tiles_skipped += y.tiles_skipped;
        x.tiles_decided += y.tiles_decided;
        x.decides += y.decides;
        x.changed += y.changed;
        x.anchor_tiles_uniform += y.anchor_tiles_uniform;
        x.anchor_tiles_skipped += y.anchor_tiles_skipped;
        x.anchor_tiles_searched += y.anchor_tiles_searched;
        x.site_tests += y.site_tests;
        x.sites += y.sites;
        x.anchor_calls += y.anchor_calls;
        x.anchors += y.anchors;
    }
    a.changed += b.changed;
}

fn print_counts(name: &str, n: usize, c: &PassCounts) {
    for (i, p) in c.passes.iter().enumerate() {
        if *p == PassCount::default() {
            continue;
        }
        println!(
            "  {name} pass {}: tiles uniform {} skipped {} decided {} ({:.1} %), decides {}, changed {}; anchor tiles uniform {} skipped {} searched {}, site tests {}, sites {}, anchor calls {}, anchors {}",
            i + 1,
            p.tiles_uniform,
            p.tiles_skipped,
            p.tiles_decided,
            100.0 * p.tiles_decided as f64
                / (p.tiles_uniform + p.tiles_skipped + p.tiles_decided).max(1) as f64,
            p.decides,
            p.changed,
            p.anchor_tiles_uniform,
            p.anchor_tiles_skipped,
            p.anchor_tiles_searched,
            p.site_tests,
            p.sites,
            p.anchor_calls,
            p.anchors
        );
    }
    println!(
        "  {name}: {n} chunks, voxels changed from the inner source {} ({:.0} a chunk)",
        c.changed,
        c.changed as f64 / n as f64
    );
}

fn ms(start: std::time::Instant) -> f64 {
    (now() - start).as_secs_f64() * 1e3
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

const ARMS: [&str; 6] = ["plain", "halo", "rules", "anchored", "sites", "whole"];

/// The six arms over `coords`, three times interleaved per chunk; per arm the mean and the
/// median over chunks of each chunk's median of three. `full` seeks its anchors from its
/// rules' sites; `anchored` is `full` without them. Prints the engine's counts too.
fn time_scene<S: WorldSource + Clone, R: Decoration + Clone, R2: Decoration + Clone>(
    name: &str,
    full: &DecoratedSource<S, R, R2>,
    rules: &DecoratedSource<S, R, R2>,
    coords: &[ChunkCoord],
) {
    let every = full.clone().without_sites();
    let mut per = vec![[[0f64; 3]; 6]; coords.len()];
    let (mut counts, mut every_counts) = (PassCounts::default(), PassCounts::default());
    #[allow(
        clippy::needless_range_loop,
        reason = "the repetition indexes each chunk's arm, interleaved chunk by chunk"
    )]
    for rep in 0..3 {
        for (i, &c) in coords.iter().enumerate() {
            let mut out = Chunk::default();
            let t = now();
            full.inner().chunk(c, &mut out);
            per[i][0][rep] = ms(t);
            let (min, size) = full.inner_box(c);
            let mut h = Halo::with_box(min, size);
            let t = now();
            full.inner().halo(&mut h);
            per[i][1][rep] = ms(t);
            let mut out = Chunk::default();
            let t = now();
            rules.chunk_from_halo(c, &h, &mut out);
            per[i][2][rep] = ms(t);
            let mut out = Chunk::default();
            let t = now();
            let k = every.chunk_from_halo(c, &h, &mut out);
            per[i][3][rep] = ms(t);
            let mut out = Chunk::default();
            let t = now();
            let ks = full.chunk_from_halo(c, &h, &mut out);
            per[i][4][rep] = ms(t);
            if rep == 0 {
                add(&mut every_counts, &k);
                add(&mut counts, &ks);
            }
            let mut out = Chunk::default();
            let t = now();
            full.chunk(c, &mut out);
            per[i][5][rep] = ms(t);
        }
    }
    let arm = |a: usize| -> (f64, f64) {
        let mut m: Vec<f64> = per.iter().map(|p| median(&mut p[a].clone())).collect();
        let mean = m.iter().sum::<f64>() / m.len() as f64;
        (mean, median(&mut m))
    };
    let plain = arm(0);
    println!(
        "{name}: {} chunks, inner box {:?} ({:.3}x the chunk), pass 2 input {:?}",
        coords.len(),
        full.inner_box(coords[0]).1,
        full.inner_box(coords[0])
            .1
            .iter()
            .map(|&s| s as f64 / 64.0)
            .product::<f64>(),
        full.second_input_box(coords[0]).map(|b| b.1)
    );
    for (a, label) in ARMS.iter().enumerate() {
        let (mean, med) = arm(a);
        println!(
            "  {label:9} mean {mean:8.3} ms ({:6.2}x)   median {med:8.3} ms ({:6.2}x)",
            mean / plain.0,
            med / plain.1
        );
    }
    let ((rm, rmed), (am, amed), (sm, smed)) = (arm(2), arm(3), arm(4));
    let rule_calls: u64 = counts.passes.iter().map(|p| p.decides).sum();
    println!(
        "  derived: anchors and stamp {:.3} ms a chunk at every voxel (anchored less rules), {:.3} ms from the sites (sites less rules), {:.3}x; medians {:.3} and {:.3} ms, {:.3}x; decides per chunk {:.0}",
        am - rm,
        sm - rm,
        (sm - rm) / (am - rm),
        amed - rmed,
        smed - rmed,
        (smed - rmed) / (amed - rmed),
        rule_calls as f64 / coords.len() as f64
    );
    print_counts(
        &format!("{name} (every voxel)"),
        coords.len(),
        &every_counts,
    );
    print_counts(&format!("{name} (sites)"), coords.len(), &counts);
}

fn time(runs: usize, scene: Option<&str>) {
    let hills = OutdoorSource::new(SEED);
    let vined = vined(hills, SEED);
    let vrules = vines_rules(hills);
    let canyon = overgrown(RuinsSource::standalone(SEED));
    let crules = canyon_rules(RuinsSource::standalone(SEED));
    let (mouth, surface, cchunks) = (mouth_chunks(), surface_chunks(&hills), canyon_chunks());
    // Warm the caches and the allocator once.
    for &c in &mouth[..2] {
        let mut out = Chunk::default();
        vined.chunk(c, &mut out);
    }
    for run in 1..=runs {
        println!("run {run}");
        let on = |name: &str| scene.is_none_or(|s| s == name);
        if on("mouth") {
            time_scene("mouth", vined.pass(), &vrules, &mouth);
        }
        if on("surface") {
            time_scene("surface", vined.pass(), &vrules, &surface);
        }
        if on("canyon") {
            time_scene("canyon", &canyon, &crules, &cchunks);
        }
    }
}

/// Bit `id & 63` per material: the presence mask Plan 0121 Phase 3 keeps per 8³ cell.
fn bit(m: MaterialId) -> u64 {
    1u64 << (m & 63)
}

/// The presence masks of the halo's 8³ cells of the world lattice.
struct Masks<'a> {
    halo: &'a Halo,
    lo: [i32; 3],
    size: [i32; 3],
    mask: Vec<u64>,
}

impl<'a> Masks<'a> {
    fn new(halo: &'a Halo) -> Self {
        let min = halo.min().0;
        let hs = halo.size();
        let lo = min.map(|c| c.div_euclid(BRICK_EDGE));
        let hi = [0, 1, 2].map(|k| (min[k] + hs[k] - 1).div_euclid(BRICK_EDGE));
        let size = [0, 1, 2].map(|k| hi[k] - lo[k] + 1);
        let mut mask = vec![0u64; size.iter().map(|&s| s as usize).product()];
        for z in 0..hs[2] {
            for y in 0..hs[1] {
                for x in 0..hs[0] {
                    let v = [min[0] + x, min[1] + y, min[2] + z];
                    let c = [0, 1, 2].map(|k| v[k].div_euclid(BRICK_EDGE) - lo[k]);
                    let i = c[0] + size[0] * (c[1] + size[1] * c[2]);
                    mask[i as usize] |= bit(halo.get(VoxelCoord(v)));
                }
            }
        }
        Self {
            halo,
            lo,
            size,
            mask,
        }
    }

    /// The OR of the masks of the cells `[a, b)` meets.
    fn present(&self, a: [i32; 3], b: [i32; 3]) -> u64 {
        let clo = a.map(|c| c.div_euclid(BRICK_EDGE));
        let chi = b.map(|c| (c - 1).div_euclid(BRICK_EDGE));
        let mut m = 0;
        for z in clo[2]..=chi[2] {
            for y in clo[1]..=chi[1] {
                for x in clo[0]..=chi[0] {
                    let l = [x - self.lo[0], y - self.lo[1], z - self.lo[2]];
                    m |= self.mask[(l[0] + self.size[0] * (l[1] + self.size[1] * l[2])) as usize];
                }
            }
        }
        m
    }

    /// Whether the halo's voxels in `[a, b)` are one material.
    fn uniform(&self, a: [i32; 3], b: [i32; 3]) -> bool {
        let first = self.halo.get(VoxelCoord(a));
        for z in a[2]..b[2] {
            for y in a[1]..b[1] {
                for x in a[0]..b[0] {
                    if self.halo.get(VoxelCoord([x, y, z])) != first {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// The tiles of the 8³ lattice over `[lo, hi)`, each clipped to it.
fn tiles(lo: [i32; 3], hi: [i32; 3]) -> Vec<([i32; 3], [i32; 3])> {
    let a = lo.map(|c| c.div_euclid(BRICK_EDGE));
    let b = hi.map(|c| (c - 1).div_euclid(BRICK_EDGE));
    let mut v = Vec::new();
    for z in a[2]..=b[2] {
        for y in a[1]..=b[1] {
            for x in a[0]..=b[0] {
                let t = [x, y, z].map(|c| c * BRICK_EDGE);
                let p = [0, 1, 2].map(|k| t[k].max(lo[k]));
                let q = [0, 1, 2].map(|k| (t[k] + BRICK_EDGE).min(hi[k]));
                v.push((p, q));
            }
        }
    }
    v
}

/// The pre-test's projected reach for one pass's decide tiles or anchor tiles.
#[derive(Clone, Copy, Default)]
struct Reach {
    /// Tiles the pass decides (or searches): the box grown by the reach is mixed.
    tiles: u64,
    /// Of those, tiles whose grown box's cells hold no trigger.
    no_trigger: u64,
    /// Of those, tiles where the rule changed (or anchored) something: a trigger set too
    /// narrow for the contract.
    no_trigger_acting: u64,
}

impl Reach {
    fn add(&mut self, o: Reach) {
        self.tiles += o.tiles;
        self.no_trigger += o.no_trigger;
        self.no_trigger_acting += o.no_trigger_acting;
    }
}

/// `rule`'s decide tiles over `[lo, hi)` reading `masks`' halo, writing the decided voxels to
/// `out` when given (a box over `[lo, hi)`).
fn decide_reach<R: Decoration>(
    masks: &Masks<'_>,
    rule: &R,
    seed: u64,
    (lo, hi): ([i32; 3], [i32; 3]),
    trigger: &dyn Fn(u64) -> bool,
    mut out: Option<&mut Halo>,
) -> Reach {
    let mut reach = Reach::default();
    for (a, b) in tiles(lo, hi) {
        let (ga, gb) = grown::<R>(a, b);
        let uniform = masks.uniform(ga, gb);
        let skippable = !uniform && !trigger(masks.present(ga, gb));
        let mut acted = false;
        for z in a[2]..b[2] {
            for y in a[1]..b[1] {
                for x in a[0]..b[0] {
                    let v = VoxelCoord([x, y, z]);
                    let own = masks.halo.get(v);
                    let m = if uniform || (!skippable && out.is_none()) {
                        own
                    } else {
                        rule.decide(&Neighborhood::reading(masks.halo, R::READS, seed, v), v)
                    };
                    acted |= m != own;
                    if let Some(o) = out.as_deref_mut() {
                        o.set(v, m);
                    }
                }
            }
        }
        if !uniform {
            reach.tiles += 1;
            if skippable {
                reach.no_trigger += 1;
                reach.no_trigger_acting += u64::from(acted);
            }
        }
    }
    reach
}

/// `rule`'s anchor tiles for chunk `c` with anchor extents `e`, reading `masks`' halo.
fn anchor_reach<R: Decoration>(
    masks: &Masks<'_>,
    rule: &R,
    seed: u64,
    (c, e): (ChunkCoord, [u8; 3]),
    trigger: &dyn Fn(u64) -> bool,
) -> Reach {
    let mut reach = Reach::default();
    let (lo, hi) = anchor_region(c, e);
    for (a, b) in tiles(lo, hi) {
        let (ga, gb) = grown::<R>(a, b);
        if masks.uniform(ga, gb) {
            continue;
        }
        reach.tiles += 1;
        if trigger(masks.present(ga, gb)) {
            continue;
        }
        reach.no_trigger += 1;
        let mut acted = false;
        'tile: for z in a[2]..b[2] {
            for y in a[1]..b[1] {
                for x in a[0]..b[0] {
                    let v = VoxelCoord([x, y, z]);
                    let n = Neighborhood::reading(masks.halo, R::READS, seed, v);
                    if rule.anchors(&n, v).is_some() {
                        acted = true;
                        break 'tile;
                    }
                }
            }
        }
        reach.no_trigger_acting += u64::from(acted);
    }
    reach
}

fn print_reach(label: &str, r: Reach) {
    println!(
        "  {label}: tiles {} , no trigger {} ({:.1} %), of which acting {}",
        r.tiles,
        r.no_trigger,
        100.0 * r.no_trigger as f64 / r.tiles.max(1) as f64,
        r.no_trigger_acting
    );
}

/// Runs `f` over `coords` on `threads` threads and folds the results.
fn par<T: Send + Default, F: Fn(ChunkCoord) -> T + Sync>(
    coords: &[ChunkCoord],
    threads: usize,
    f: F,
    fold: impl Fn(&mut T, T) + Sync,
) -> T {
    // Each thread takes every `threads`-th chunk; the fold is a sum, so order is free.
    let parts: Vec<T> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|t| {
                let f = &f;
                let fold = &fold;
                s.spawn(move || {
                    let mut acc = T::default();
                    for &c in coords.iter().skip(t).step_by(threads) {
                        fold(&mut acc, f(c));
                    }
                    acc
                })
            })
            .collect();
        hs.into_iter()
            .map(|h| h.join().expect("a worker"))
            .collect()
    });
    let mut acc = T::default();
    for p in parts {
        fold(&mut acc, p);
    }
    acc
}

#[derive(Default)]
struct SceneCounts {
    counts: PassCounts,
    reach: [Reach; 4],
}

fn fold_scene(a: &mut SceneCounts, b: SceneCounts) {
    add(&mut a.counts, &b.counts);
    for (x, y) in a.reach.iter_mut().zip(b.reach) {
        x.add(y);
    }
}

fn counts(threads: usize) {
    let hills = OutdoorSource::new(SEED);
    let v = vined(hills, SEED);
    let pass = v.pass();
    let e = pass.anchor_extents()[0];
    // Vines: a tile without air, or without grass or soil, hangs nothing.
    let vine_trigger = |m: u64| m & bit(AIR) != 0 && m & (bit(GRASS) | bit(SOIL)) != 0;
    for (name, coords) in [
        ("mouth", mouth_chunks()),
        ("surface", surface_chunks(&hills)),
    ] {
        let s = par(
            &coords,
            threads,
            |c| {
                let h = halo_of(pass, c);
                let mut out = Chunk::default();
                let counts = pass.chunk_from_halo(c, &h, &mut out);
                let masks = Masks::new(&h);
                let cmin = c.min_voxel().0;
                let chunk_box = (cmin, cmin.map(|v| v + 64));
                let d = decide_reach(&masks, pass.rule(), SEED, chunk_box, &vine_trigger, None);
                let a = anchor_reach(&masks, pass.rule(), SEED, (c, e), &vine_trigger);
                SceneCounts {
                    counts,
                    reach: [d, a, Reach::default(), Reach::default()],
                }
            },
            fold_scene,
        );
        println!("{name} (vines):");
        print_counts(name, coords.len(), &s.counts);
        print_reach("pass 1 decide tiles", s.reach[0]);
        print_reach("pass 1 anchor tiles", s.reach[1]);
    }

    let canyon = overgrown(RuinsSource::standalone(SEED));
    let rows = canyon.inner().rows;
    let [e, e2] = canyon.anchor_extents();
    // Moss: a tile without air, or without stone or sand, grows nothing; stain needs air,
    // stone and moss together.
    let moss_trigger =
        move |m: u64| m & bit(AIR) != 0 && m & (bit(rows.stone) | bit(rows.sand)) != 0;
    let stain_trigger =
        move |m: u64| m & bit(AIR) != 0 && m & bit(rows.stone) != 0 && m & bit(rows.moss) != 0;
    let coords = canyon_chunks();
    let s = par(
        &coords,
        threads,
        |c| {
            let h = halo_of(&canyon, c);
            let mut out = Chunk::default();
            let counts = canyon.chunk_from_halo(c, &h, &mut out);
            let masks = Masks::new(&h);
            let cmin = c.min_voxel().0;
            // Pass 1 over pass 2's input box, as the engine evaluates it.
            let (mid_min, mid_size) = canyon.second_input_box(c).expect("two passes");
            let mid_box = (mid_min.0, [0, 1, 2].map(|k| mid_min.0[k] + mid_size[k]));
            let mut mid = Halo::with_box(mid_min, mid_size);
            let d1 = decide_reach(
                &masks,
                canyon.rule(),
                SEED,
                mid_box,
                &moss_trigger,
                Some(&mut mid),
            );
            let a1 = anchor_reach(&masks, canyon.rule(), SEED, (c, e), &moss_trigger);
            let mid_masks = Masks::new(&mid);
            let chunk_box = (cmin, cmin.map(|v| v + 64));
            let seed2 = mix64(SEED);
            let d2 = decide_reach(
                &mid_masks,
                canyon.second(),
                seed2,
                chunk_box,
                &stain_trigger,
                None,
            );
            let a2 = if e2 == [0; 3] {
                Reach::default()
            } else {
                anchor_reach(&mid_masks, canyon.second(), seed2, (c, e2), &stain_trigger)
            };
            SceneCounts {
                counts,
                reach: [d1, a1, d2, a2],
            }
        },
        fold_scene,
    );
    println!("canyon (moss, stain, tufts):");
    print_counts("canyon", coords.len(), &s.counts);
    print_reach("pass 1 decide tiles", s.reach[0]);
    print_reach("pass 1 anchor tiles", s.reach[1]);
    print_reach("pass 2 decide tiles", s.reach[2]);
    print_reach("pass 2 anchor tiles", s.reach[3]);
}

fn bricks() {
    let hills = OutdoorSource::new(SEED);
    let v = vined(hills, SEED);
    let pass = v.pass();
    for (name, coords) in [
        ("mouth", mouth_chunks()),
        ("surface", surface_chunks(&hills)),
    ] {
        // [count, ns past heights] per class: early-out uniform, built uniform, mixed.
        let mut class = [(0u64, 0f64); 3];
        let (mut heights_ns, mut whole_ms, mut cols_ms) = (0f64, 0f64, 0f64);
        for &c in &coords {
            let (min, size) = pass.inner_box(c);
            let mut h = Halo::with_box(min, size);
            let t = now();
            hills.halo(&mut h);
            whole_ms += ms(t);
            let t = now();
            let mut sink = 0i64;
            for y in 0..size[1] {
                for x in 0..size[0] {
                    sink += i64::from(hills.height(min.0[0] + x, min.0[1] + y));
                }
            }
            cols_ms += ms(t);
            std::hint::black_box(sink);
            let nb = size.map(|s| s / BRICK_EDGE);
            for bz in 0..nb[2] {
                for by in 0..nb[1] {
                    for bx in 0..nb[0] {
                        let b = [bx, by, bz].map(|k| k * BRICK_EDGE);
                        let lo = [0, 1, 2].map(|k| min.0[k] + b[k]);
                        let t = now();
                        let mut sink = 0i64;
                        for y in 0..BRICK_EDGE {
                            for x in 0..BRICK_EDGE {
                                sink += i64::from(hills.height(lo[0] + x, lo[1] + y));
                            }
                        }
                        let th = (now() - t).as_secs_f64() * 1e9;
                        std::hint::black_box(sink);
                        let mut one = Halo::with_box(VoxelCoord(lo), [BRICK_EDGE; 3]);
                        let t = now();
                        hills.halo(&mut one);
                        let tb = (now() - t).as_secs_f64() * 1e9;
                        let past = (tb - th).max(0.0);
                        heights_ns += th;
                        let first = one.get(VoxelCoord(lo));
                        let uniform = (0..BRICK_EDGE).all(|z| {
                            (0..BRICK_EDGE).all(|y| {
                                (0..BRICK_EDGE).all(|x| {
                                    one.get(VoxelCoord([lo[0] + x, lo[1] + y, lo[2] + z])) == first
                                })
                            })
                        });
                        let k = match (uniform, past < 1000.0) {
                            (true, true) => 0,
                            (true, false) => 1,
                            (false, _) => 2,
                        };
                        class[k].0 += 1;
                        class[k].1 += past;
                    }
                }
            }
        }
        let n = coords.len() as f64;
        println!(
            "{name}: {} chunks; the whole halo {:.3} ms a chunk; its columns' heights once {:.3} ms",
            coords.len(),
            whole_ms / n,
            cols_ms / n
        );
        let total: f64 = class.iter().map(|c| c.1).sum();
        for (label, (k, ns)) in ["uniform, early-out", "uniform, built", "mixed"]
            .iter()
            .zip(class)
        {
            println!(
                "  {label:18} bricks {:8.1} a chunk, {:8.3} ms a chunk past heights ({:5.1} %)",
                k as f64 / n,
                ns / 1e6 / n,
                100.0 * ns / total.max(1.0)
            );
        }
        println!(
            "  per-brick heights (64 columns each, timed apart): {:.3} ms a chunk",
            heights_ns / 1e6 / n
        );
    }
}

/// Each full chunk asked for, in order, with its bytes.
type Order = Arc<Mutex<Vec<([i32; 3], u64)>>>;

/// The bare hills, logging each full chunk the streamer asks for.
struct Logged {
    hills: OutdoorSource,
    log: Order,
}

impl WorldSource for Logged {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.hills.chunk(coord, out);
        let bytes = chunk_ram(out);
        self.log.lock().expect("the log").push((coord.0, bytes));
    }

    fn halo(&self, out: &mut Halo) {
        self.hills.halo(out);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        self.hills.coarse_chunk(at, rule, out)
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        self.hills.coarse_halo(at, rule, out)
    }
}

fn residency(vined_on: bool, workers: usize) {
    let hills = OutdoorSource::new(SEED);
    if vined_on {
        stream_to_idle(vined(hills, SEED), &hills, workers, "vined");
    } else {
        stream_to_idle(hills, &hills, workers, "bare");
    }
}

fn canyon_residency(overgrown_on: bool, workers: usize) {
    let src = RuinsSource::standalone(SEED);
    let shot = src
        .shot("canyon")
        .expect("seed 1 has a lake near the origin");
    let spawn = VoxelCoord(shot.eye);
    let table = ruins::materials();
    if overgrown_on {
        stream_from(overgrown(src), &table, spawn, workers, "overgrown canyon");
    } else {
        stream_from(src, &table, spawn, workers, "bare canyon");
    }
}

fn stream_to_idle<S: WorldSource + Send + Sync + 'static>(
    source: S,
    hills: &OutdoorSource,
    workers: usize,
    label: &str,
) {
    let spawn = hills.spawn(Spawn::Outside).0;
    stream_from(
        source,
        &outdoor_materials(),
        spawn,
        workers,
        &format!("{label} hills"),
    );
}

/// Streams `source`'s default residency around `spawn` on `workers` workers until idle and
/// prints the time, the resident chunks and the bricks' census.
fn stream_from<S: WorldSource + Send + Sync + 'static>(
    source: S,
    table: &svet_world::MaterialTable,
    spawn: VoxelCoord,
    workers: usize,
    label: &str,
) {
    let (_, mut res) = World::new(table).into_writer();
    let world = std::sync::Arc::clone(res.world());
    let mut streamer = Streamer::new(
        Arc::new(source),
        StreamConfig {
            residency: RESIDENCY,
            workers,
            persist: PersistConfig::default(),
        },
    );
    let t = now();
    streamer.update(&[spawn]);
    streamer.wait_idle(&mut res);
    let secs = (now() - t).as_secs_f64();
    let st = streamer.stats();
    let census = world.brick_census();
    let full = |b: &svet_world::layout::BrickCensus| b.full_by_materials.iter().sum::<u64>();
    println!(
        "{} residency, {workers} workers, spawn {:?}: idle in {secs:.1} s, {} full + {} LOD resident, {} generated; Full bricks {} (full chunks) + {} (mips), payload {} + {} B",
        label,
        spawn.0,
        st.resident_full,
        st.resident_lod,
        st.generated_chunks,
        full(&census.bricks),
        full(&census.mip_bricks),
        census.bricks.payload_today,
        census.mip_bricks.payload_today,
    );
}

fn order(path: &str, workers: usize) {
    let hills = OutdoorSource::new(SEED);
    let log = Arc::new(Mutex::new(Vec::new()));
    let source = Logged {
        hills,
        log: Arc::clone(&log),
    };
    let (_, mut res) = World::new(&outdoor_materials()).into_writer();
    let mut streamer = Streamer::new(
        Arc::new(source),
        StreamConfig {
            residency: RESIDENCY,
            workers,
            persist: PersistConfig::default(),
        },
    );
    let spawn = hills.spawn(Spawn::Outside).0;
    let t = now();
    streamer.update(&[spawn]);
    streamer.wait_idle(&mut res);
    let secs = (now() - t).as_secs_f64();
    let st = streamer.stats();
    let log = log.lock().expect("the log");
    let text: String = log
        .iter()
        .map(|(c, b)| format!("{} {} {} {b}\n", c[0], c[1], c[2]))
        .collect();
    std::fs::write(path, text).expect("write the order");
    println!(
        "bare hills residency, {workers} workers, spawn {:?}: idle in {secs:.1} s, {} full + {} LOD resident, {} full chunks logged",
        spawn.0,
        st.resident_full,
        st.resident_lod,
        log.len()
    );
}

/// A least-recently-used set of chunks with their bytes.
struct Lru {
    cap: usize,
    tick: u64,
    at: HashMap<[i32; 3], (u64, u64)>,
    by_tick: BTreeMap<u64, [i32; 3]>,
    bytes: u64,
    max_bytes: u64,
}

impl Lru {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            tick: 0,
            at: HashMap::new(),
            by_tick: BTreeMap::new(),
            bytes: 0,
            max_bytes: 0,
        }
    }

    /// Whether `c` was held; it is held after, as the most recent.
    fn touch(&mut self, c: [i32; 3], bytes: u64) -> bool {
        self.tick += 1;
        let hit = if let Some((t, b)) = self.at.remove(&c) {
            self.by_tick.remove(&t);
            self.bytes -= b;
            true
        } else {
            false
        };
        self.at.insert(c, (self.tick, bytes));
        self.by_tick.insert(self.tick, c);
        self.bytes += bytes;
        while self.at.len() > self.cap {
            let (&t, &old) = self.by_tick.iter().next().expect("not empty");
            self.by_tick.remove(&t);
            let (_, b) = self.at.remove(&old).expect("held");
            self.bytes -= b;
        }
        self.max_bytes = self.max_bytes.max(self.bytes);
        hit
    }
}

fn cache(path: &str) {
    let text = std::fs::read_to_string(path).expect("read the order");
    let order: Vec<([i32; 3], u64)> = text
        .lines()
        .map(|l| {
            let v: Vec<i64> = l.split(' ').map(|w| w.parse().expect("a number")).collect();
            ([v[0] as i32, v[1] as i32, v[2] as i32], v[3] as u64)
        })
        .collect();
    let sizes: HashMap<[i32; 3], u64> = order.iter().copied().collect();
    let mean = sizes.values().sum::<u64>() / sizes.len().max(1) as u64;
    println!(
        "{} decorated chunks in order, {} distinct, mean bare chunk {mean} B",
        order.len(),
        sizes.len()
    );
    // Boxes relative to the chunk's minimum: (offset, size).
    let boxes = [
        ("cube margin 32", [-32; 3], [128; 3]),
        ("shaped (vines)", [-6, -6, -16], [76, 76, 96]),
    ];
    for (label, off, size) in boxes {
        for cap in [512usize, 2048, 8192] {
            let mut lru = Lru::new(cap);
            let (mut hits, mut looks) = (0u64, 0u64);
            for &(c, _) in &order {
                let lo = [0, 1, 2].map(|k| c[k] * 64 + off[k]);
                let hi = [0, 1, 2].map(|k| lo[k] + size[k] - 1);
                for z in lo[2].div_euclid(64)..=hi[2].div_euclid(64) {
                    for y in lo[1].div_euclid(64)..=hi[1].div_euclid(64) {
                        for x in lo[0].div_euclid(64)..=hi[0].div_euclid(64) {
                            let k = [x, y, z];
                            looks += 1;
                            hits += u64::from(lru.touch(k, *sizes.get(&k).unwrap_or(&mean)));
                        }
                    }
                }
            }
            println!(
                "  {label:15} capacity {cap:5}: {looks} lookups, hit rate {:.1} %, at most {:.1} MiB held",
                100.0 * hits as f64 / looks as f64,
                lru.max_bytes as f64 / (1 << 20) as f64
            );
        }
    }
}

/// Median of three of `f`, in ms.
fn med3(mut f: impl FnMut()) -> f64 {
    let mut t = [0f64; 3];
    for x in &mut t {
        let start = now();
        f();
        *x = ms(start);
    }
    median(&mut t)
}

/// The tiles over `[lo, hi)` whose box grown by `R`'s read box is mixed and whose cells hold
/// no trigger.
fn no_trigger_tiles<R: Decoration>(
    masks: &Masks<'_>,
    (lo, hi): ([i32; 3], [i32; 3]),
    trigger: &dyn Fn(u64) -> bool,
) -> Vec<([i32; 3], [i32; 3])> {
    tiles(lo, hi)
        .into_iter()
        .filter(|&(a, b)| {
            let (ga, gb) = grown::<R>(a, b);
            !masks.uniform(ga, gb) && !trigger(masks.present(ga, gb))
        })
        .collect()
}

/// `decide` (or, with `anchors`, `anchors`) over every voxel of `tiles`, timed (median of 3).
fn time_calls<R: Decoration>(
    halo: &Halo,
    rule: &R,
    seed: u64,
    tiles: &[([i32; 3], [i32; 3])],
    anchors: bool,
) -> f64 {
    med3(|| {
        let mut sink = 0u64;
        for &(a, b) in tiles {
            for z in a[2]..b[2] {
                for y in a[1]..b[1] {
                    for x in a[0]..b[0] {
                        let v = VoxelCoord([x, y, z]);
                        let n = Neighborhood::reading(halo, R::READS, seed, v);
                        sink += if anchors {
                            u64::from(rule.anchors(&n, v).is_some())
                        } else {
                            u64::from(rule.decide(&n, v))
                        };
                    }
                }
            }
        }
        std::hint::black_box(sink);
    })
}

fn split_line(label: &str, n: usize, ms_sum: f64, c: &PassCounts) {
    let p = |k: usize| c.passes[k];
    println!(
        "  {label:22} {:8.3} ms a chunk; decides {:9.0} + {:9.0}, anchor calls {:9.0} + {:9.0} a chunk",
        ms_sum / n as f64,
        p(0).decides as f64 / n as f64,
        p(1).decides as f64 / n as f64,
        p(0).anchor_calls as f64 / n as f64,
        p(1).anchor_calls as f64 / n as f64,
    );
}

fn split() {
    let hills = OutdoorSource::new(SEED);
    let v = vined(hills, SEED);
    let full = v.pass();
    let rules = vines_rules(hills);
    let e = full.anchor_extents()[0];
    let vine_trigger = |m: u64| m & bit(AIR) != 0 && m & (bit(GRASS) | bit(SOIL)) != 0;
    for (name, coords) in [
        ("mouth", mouth_chunks()),
        ("surface", surface_chunks(&hills)),
    ] {
        let (mut t, mut k) = ([0f64; 4], [PassCounts::default(); 2]);
        for &c in &coords {
            let h = halo_of(full, c);
            let mut out = Chunk::default();
            t[0] += med3(|| {
                rules.chunk_from_halo(c, &h, &mut out);
            });
            add(&mut k[0], &rules.chunk_from_halo(c, &h, &mut out));
            t[1] += med3(|| {
                full.chunk_from_halo(c, &h, &mut out);
            });
            add(&mut k[1], &full.chunk_from_halo(c, &h, &mut out));
            let masks = Masks::new(&h);
            let cmin = c.min_voxel().0;
            let chunk_box = (cmin, cmin.map(|x| x + 64));
            let dt = no_trigger_tiles::<Vines>(&masks, chunk_box, &vine_trigger);
            let at = no_trigger_tiles::<Vines>(&masks, anchor_region(c, e), &vine_trigger);
            t[2] += time_calls(&h, full.rule(), SEED, &dt, false);
            t[3] += time_calls(&h, full.rule(), SEED, &at, true);
        }
        let n = coords.len();
        println!("{name} (vines), {n} chunks:");
        split_line("rules (no table)", n, t[0], &k[0]);
        split_line("rules, anchors, stamp", n, t[1], &k[1]);
        println!(
            "  no-trigger tiles: decide {:.3} ms, anchors {:.3} ms a chunk",
            t[2] / n as f64,
            t[3] / n as f64
        );
    }

    let src = RuinsSource::standalone(SEED);
    let rows = src.rows;
    let full = overgrown(src);
    let rules = canyon_rules(src);
    let moss = DecoratedSource::new(src, Moss::new(SEED, rows), SEED);
    let e2 = full.anchor_extents()[1];
    let stain_trigger =
        move |m: u64| m & bit(AIR) != 0 && m & bit(rows.stone) != 0 && m & bit(rows.moss) != 0;
    let coords = canyon_chunks();
    let (mut t, mut k) = ([0f64; 5], [PassCounts::default(); 3]);
    for &c in &coords {
        let h = halo_of(&full, c);
        let mut out = Chunk::default();
        t[0] += med3(|| {
            moss.chunk_from_halo(c, &h, &mut out);
        });
        add(&mut k[0], &moss.chunk_from_halo(c, &h, &mut out));
        t[1] += med3(|| {
            rules.chunk_from_halo(c, &h, &mut out);
        });
        add(&mut k[1], &rules.chunk_from_halo(c, &h, &mut out));
        t[2] += med3(|| {
            full.chunk_from_halo(c, &h, &mut out);
        });
        add(&mut k[2], &full.chunk_from_halo(c, &h, &mut out));
        // Pass 2's input, as the engine builds it with the table.
        let cmin = c.min_voxel().0;
        let (mid_min, mid_size) = full.second_input_box(c).expect("two passes");
        let mid_box = (mid_min.0, [0, 1, 2].map(|k| mid_min.0[k] + mid_size[k]));
        let mut mid = Halo::with_box(mid_min, mid_size);
        let masks = Masks::new(&h);
        decide_reach(
            &masks,
            full.rule(),
            SEED,
            mid_box,
            &|_| true,
            Some(&mut mid),
        );
        let mid_masks = Masks::new(&mid);
        let chunk_box = (cmin, cmin.map(|x| x + 64));
        let dt = no_trigger_tiles::<Stain>(&mid_masks, chunk_box, &stain_trigger);
        let at = if e2 == [0; 3] {
            Vec::new()
        } else {
            no_trigger_tiles::<Stain>(&mid_masks, anchor_region(c, e2), &stain_trigger)
        };
        t[3] += time_calls(&mid, full.second(), mix64(SEED), &dt, false);
        t[4] += time_calls(&mid, full.second(), mix64(SEED), &at, true);
    }
    let n = coords.len();
    println!("canyon, {n} chunks:");
    split_line("moss (no table)", n, t[0], &k[0]);
    split_line("moss, stain (no table)", n, t[1], &k[1]);
    split_line("moss, stain, tufts", n, t[2], &k[2]);
    println!(
        "  pass 2 no-trigger tiles: decide {:.3} ms, anchors {:.3} ms a chunk",
        t[3] / n as f64,
        t[4] / n as f64
    );
}
