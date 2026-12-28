//! Subalpine Himalayan planting over [`NepalSource`] (`Plan 0203 Phase 3`, `Plan 0200`,
//! `ADR-0141`):
//! - `StoneField` angular granite moraine boulders and `0.22x` damped-bedding talus scree along
//!   lateral/terminal moraines and tarn shores (`0` floating voxels),
//! - `apps/flora` `Habit::Windswept` subalpine Himalayan krummholz juniper, dwarf rhododendron
//!   woody scrub and alpine cushions strictly below the aspect-modulated `4,200-4,800 m` snowline
//!   (`0` plants on glaciers, tarns or `> 4,850 m` rock walls),
//! - `z`-band culling on [`PlantedNepal`] so upper chunks (`> 4,850 m`) pay `0` scatter overhead.
//!
//! Pure integer math (`0` floats, `0` `HashMap`, `0` wall clock).

#[cfg(any(test, feature = "test-support"))]
use std::cell::Cell;
use std::sync::{Arc, Mutex};

use flora::BarkDetail;
use flora::Habit;
use flora::conifer::{ConiferKind, ConiferOverrides, ConiferRecipe, PineSpec, grow_conifer_recipe};
use flora::rocks::{RockKind, RockOverrides, RockRows, grow_rock};
use flora::undergrowth::{
    UndergrowthKind, UndergrowthOverrides, UndergrowthRows, grow_undergrowth,
};
use svet_world::decorate::Halo;
use svet_world::fixed::FIXED_HALF;
use svet_world::layout::Chunk;
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Item, Layer, Plant, PlantedSource, Planting, Scattered};
use svet_world::scatter::PlantSurface;
use svet_world::{AIR, CHUNK_EDGE, ChunkCoord, MacroSurface, MaterialId, WorldSource};

use crate::amplify::AmplifiedColumn;
use crate::{NepalSource, Rows, shots};

/// Scatter layer indices in [`shared_layers`].
pub const LAYER_MORAINES: u8 = 0;
pub const LAYER_SCREE: u8 = 1;
pub const LAYER_KRUMMHOLZ: u8 = 2;
pub const LAYER_SCRUB_CUSHIONS: u8 = 3;

/// Maps a flattened [`Plant::item`] index back to its scatter layer (`LAYER_*`).
pub const fn layer_of_item(item: u32) -> u8 {
    match item {
        0..6 => LAYER_MORAINES,
        6..10 => LAYER_SCREE,
        10..14 => LAYER_KRUMMHOLZ,
        _ => LAYER_SCRUB_CUSHIONS,
    }
}

/// Hard upper elevation ceiling for all subalpine planting and boulders (`8,500` voxels =
/// `4,850 m` ASL; `0` plants on glaciers, tarns or `> 4,850 m` rock walls).
pub const PLANT_MAX_Z: i32 = 8_500;
/// Lower bound of the aspect-modulated botanical snowline (`4,200 m` ASL on north-facing walls).
pub const BOTANICAL_SNOWLINE_NORTH_Z: i32 = 2_000;
/// Upper bound of the aspect-modulated botanical snowline (`4,800 m` ASL on sunlit south slopes).
pub const BOTANICAL_SNOWLINE_SOUTH_Z: i32 = 8_000;

const LAYER_CACHE_LIMIT: usize = 8;

type LayersCacheEntry = ((u64, Rows), Arc<[Layer]>);
static LAYERS_CACHE: Mutex<Vec<LayersCacheEntry>> = Mutex::new(Vec::new());

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static SCATTER_SAMPLES: Cell<usize> = const { Cell::new(0) };
}

/// Resets the thread-local scatter surface evaluation counter (proves `0` overhead above `4,850 m`).
#[cfg(any(test, feature = "test-support"))]
pub fn reset_scatter_samples() {
    SCATTER_SAMPLES.with(|c| c.set(0));
}

/// Returns the number of `NepalSurface::sample` evaluations on this thread since reset.
#[cfg(any(test, feature = "test-support"))]
pub fn scatter_samples() -> usize {
    SCATTER_SAMPLES.with(Cell::get)
}

/// Builds and caches the four shared `(Arc<Prefab>, Rot)` Khumbu scatter layers for `(seed, rows)`.
pub fn shared_layers(seed: u64, rows: &Rows) -> Arc<[Layer]> {
    let key = (seed, *rows);
    {
        let mut cache = LAYERS_CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(pos) = cache.iter().rposition(|(k, _)| *k == key) {
            let last = cache.len() - 1;
            if pos != last {
                let entry = cache.remove(pos);
                cache.push(entry);
            }
            return Arc::clone(&cache[last].1);
        }
    }

    // determinism: results independent of thread order, asserted by tests/cpu.rs::nepal_determinism_1t_vs_4t_and_pinned_vectors
    let (moraines, scree, krummholz, scrub_cushions) = std::thread::scope(|s| {
        let h_moraines = s.spawn(|| build_moraine_boulders(seed, rows));
        let h_scree = s.spawn(|| build_talus_scree(seed, rows));
        let h_krummholz = s.spawn(|| build_krummholz_junipers(seed, rows));
        let scrub_cushions = build_rhododendron_and_cushions(seed, rows);
        (
            h_moraines.join().expect("moraine boulder builder"),
            h_scree.join().expect("talus scree builder"),
            h_krummholz.join().expect("krummholz juniper builder"),
            scrub_cushions,
        )
    });

    let built: Arc<[Layer]> = Arc::from(vec![
        // Layer 0: Angular granite moraine boulders & tarn shore boulders.
        Layer {
            cell_log2: 6,
            radius: 32,
            cross: Vec::new(),
            items: moraines,
            mixes: Vec::new(),
        },
        // Layer 1: Damped-bedding (0.22x) talus scree clusters.
        Layer {
            cell_log2: 5,
            radius: 22,
            cross: vec![(LAYER_MORAINES, 16)],
            items: scree,
            mixes: Vec::new(),
        },
        // Layer 2: Wind-sheared subalpine Himalayan krummholz juniper (Habit::Windswept).
        Layer {
            cell_log2: 6,
            radius: 42,
            cross: vec![(LAYER_MORAINES, 22)],
            items: krummholz,
            mixes: Vec::new(),
        },
        // Layer 3: Dwarf Himalayan rhododendron woody bushes (mix 0) & alpine cushions (mix 1).
        Layer {
            cell_log2: 5,
            radius: 24,
            cross: vec![(LAYER_KRUMMHOLZ, 20), (LAYER_MORAINES, 16)],
            items: scrub_cushions,
            mixes: vec![
                // Mix 0: lower subalpine (< 4,600 m): dwarf rhododendron + alpine cushions.
                vec![4, 4, 4, 4, 2, 2, 2, 2],
                // Mix 1: high alpine (4,600..4,800 m): hardy wind-clipped cushions only.
                vec![0, 0, 0, 0, 4, 4, 4, 4],
            ],
        },
    ]);

    let mut cache = LAYERS_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, existing)) = cache.iter().find(|(k, _)| *k == key) {
        return Arc::clone(existing);
    }
    if cache.len() >= LAYER_CACHE_LIMIT {
        cache.remove(0);
    }
    cache.push((key, Arc::clone(&built)));
    built
}

fn rock_rows(rows: &Rows) -> RockRows {
    RockRows {
        primary: rows.moraine,
        band: rows.granite,
        moss: rows.cushion,
    }
}

fn build_moraine_boulders(seed: u64, rows: &Rows) -> Vec<Item> {
    let r = rock_rows(rows);
    let mut items = Vec::with_capacity(6);
    for v in 0..4usize {
        let g = grow_rock(
            RockKind::ErraticBoulder,
            seed ^ 0x4E45_5042_4F55_4C44,
            v,
            r,
            RockOverrides {
                moss_cap: false,
                ..RockOverrides::default()
            },
        );
        items.push(g.item.with_footing(8));
    }
    for v in 0..2usize {
        let g = grow_rock(
            RockKind::ShoreBoulder,
            seed ^ 0x4E45_5053_484F_5245,
            v,
            r,
            RockOverrides {
                moss_cap: false,
                ..RockOverrides::default()
            },
        );
        items.push(g.item.with_footing(8));
    }
    items
}

fn build_talus_scree(seed: u64, rows: &Rows) -> Vec<Item> {
    let r = RockRows {
        primary: rows.scree,
        band: rows.moraine,
        moss: rows.cushion,
    };
    (0..4usize)
        .map(|v| {
            grow_rock(
                RockKind::TalusScree,
                seed ^ 0x4E45_5053_4352_4545,
                v,
                r,
                RockOverrides {
                    moss_cap: false,
                    ..RockOverrides::default()
                },
            )
            .item
            .with_footing(8)
        })
        .collect()
}

fn build_krummholz_junipers(seed: u64, rows: &Rows) -> Vec<Item> {
    let recipe = ConiferRecipe {
        name: "himalayan-juniper",
        kind: ConiferKind::Pine(PineSpec {
            dead_stubs: 2,
            trunk_crook: 5,
            wind_bias_q8: 185,
            base_pitch_q8: 36,
            top_pitch_q8: 118,
            profile_exp_q8: 180,
            forks: 2,
            fork_leader: true,
            pipe_tip: FIXED_HALF,
            tuft_radius_xy: 5,
            tuft_thickness_z: 3,
            tuft_roughness: 165,
        }),
        height: (24, 38),
        radius: (14, 22),
        parts: (5, 8),
        crown_from_q8: 72,
        lean_deg: 24,
        trunk_cap: (2, 3),
        footing: 4,
        weight: 4,
        leaves: [rows.juniper_leaf, rows.juniper_sun, rows.juniper_leaf],
        bark: rows.juniper_bark,
        detail: BarkDetail::default(),
    };
    (0..4usize)
        .map(|v| {
            grow_conifer_recipe(
                &recipe,
                seed ^ 0x4E45_504A_554E_4950 ^ (v as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15),
                Habit::Windswept,
                ConiferOverrides::default(),
            )
            .item
            .with_footing(8)
        })
        .collect()
}

fn build_rhododendron_and_cushions(seed: u64, rows: &Rows) -> Vec<Item> {
    let urows = UndergrowthRows {
        bark: rows.rhodo_bark,
        bush_leaves: [rows.rhodo_leaf, rows.rhodo_bloom, rows.rhodo_leaf],
        fern_stem: rows.rhodo_bark,
        fern_frond: rows.rhodo_leaf,
        tussock_blade: rows.turf,
        tussock_plume: rows.cushion_bloom,
        cushion_foliage: rows.cushion,
        cushion_bloom: rows.cushion_bloom,
    };
    let mut items = Vec::with_capacity(8);
    for v in 0..4usize {
        items.push(
            grow_undergrowth(
                UndergrowthKind::WoodyBush,
                seed ^ 0x4E45_5052_484F_444F,
                v,
                urows,
                UndergrowthOverrides {
                    height: Some(9 + (v as u32 % 3) * 2),
                    radius: Some(8 + (v as u32 % 3) * 2),
                    lean_vox: Some(3),
                    ..UndergrowthOverrides::default()
                },
            )
            .item,
        );
    }
    for v in 0..4usize {
        items.push(
            grow_undergrowth(
                UndergrowthKind::AlpineCushion,
                seed ^ 0x4E45_5043_5553_4849,
                v,
                urows,
                UndergrowthOverrides::default(),
            )
            .item,
        );
    }
    items
}

/// Aspect-modulated botanical snowline in voxels (`4,200 m` = `2,000` on cold north slopes up to
/// `4,800 m` = `8,000` on sunlit south slopes) derived from `dem.grad_q8[1]`.
#[inline]
pub fn botanical_snowline_z(grad_y_q8: i32, slope_q8: i32) -> i32 {
    let south_q8 = if slope_q8 > 0 {
        ((grad_y_q8 * 256) / slope_q8).clamp(-256, 256)
    } else {
        0
    };
    // Maps south_q8 in [-256, +256] -> [2_000 (4,200 m), 8_000 (4,800 m)].
    let mid = (BOTANICAL_SNOWLINE_NORTH_Z + BOTANICAL_SNOWLINE_SOUTH_Z) / 2;
    let half = (BOTANICAL_SNOWLINE_SOUTH_Z - BOTANICAL_SNOWLINE_NORTH_Z) / 2;
    (mid + ((south_q8 * half) >> 8)).clamp(BOTANICAL_SNOWLINE_NORTH_Z, BOTANICAL_SNOWLINE_SOUTH_Z)
}

/// [`PlantSurface`] placing moraine boulders, damped-bedding scree, windswept krummholz juniper,
/// dwarf rhododendron scrub and alpine cushions below `4,850 m` ASL with `0` floating voxels and
/// clear shot camera eyes.
#[derive(Clone, Debug)]
pub struct NepalSurface {
    pub source: NepalSource,
    shot_eyes: [[i32; 2]; 4],
}

impl NepalSurface {
    pub fn new(source: NepalSource) -> Self {
        let all = shots::all(&source);
        Self {
            source,
            shot_eyes: all.map(|s| [s.eye[0], s.eye[1]]),
        }
    }

    #[inline]
    fn near_shot_eye(&self, xy: [i32; 2], r: i32) -> bool {
        let r2 = i64::from(r) * i64::from(r);
        self.shot_eyes.iter().any(|e| {
            let dx = i64::from(xy[0] - e[0]);
            let dy = i64::from(xy[1] - e[1]);
            dx * dx + dy * dy <= r2
        })
    }

    /// Checks that a footprint of radius `r` around `(x, y)` is strictly dry (no tarn water),
    /// free of glaciers/snow, and reasonably level (`span <= max_span`) so resting boulders and
    /// plants leave `0` floating voxels.
    fn footprint_dry_and_level(
        &self,
        xy: [i32; 2],
        center_col: &AmplifiedColumn,
        r: i32,
        max_span: i32,
    ) -> bool {
        let (mut lo, mut hi) = (center_col.solid_z, center_col.solid_z);
        for [ox, oy] in [[-r, 0], [r, 0], [0, -r], [0, r]] {
            let c = self.source.amplified_column(xy[0] + ox, xy[1] + oy);
            if c.water_z > c.solid_z || c.glacier.ice_q8 > 0 {
                return false;
            }
            lo = lo.min(c.solid_z);
            hi = hi.max(c.solid_z);
        }
        hi - lo <= max_span
    }
}

impl PlantSurface for NepalSurface {
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        #[cfg(any(test, feature = "test-support"))]
        SCATTER_SAMPLES.with(|c| c.set(c.get() + 1));

        let [x, y] = xy;
        // Quick DEM elevation cull before amplified column evaluation: nothing plants above 4,850 m.
        let dem = self.source.dem_sample(x, y);
        if dem.z_vox > PLANT_MAX_Z + 120 {
            return None;
        }
        if self.near_shot_eye(xy, 48) {
            return None;
        }

        let col = self.source.amplified_column(x, y);
        // Never plant on glaciers, in tarn water, on snowfields or above 4,850 m rock walls.
        if col.solid_z > PLANT_MAX_Z
            || col.water_z > col.solid_z
            || col.glacier.ice_q8 > 0
            || col.snow_q8 > 0
        {
            return None;
        }

        match layer {
            LAYER_MORAINES => {
                // Lateral/terminal moraine aprons and tarn shores up to 4,850 m (`slope <= 39 deg`).
                if col.slope_q8 > 205 || col.moraine_q8 < 40 {
                    return None;
                }
                if !self.footprint_dry_and_level(xy, &col, 8, 6) {
                    return None;
                }
                let d = (u32::from(col.moraine_q8 as u16) * 190).min(46_000) as u16;
                (d >= 8_000).then_some((col.solid_z, d))
            }
            LAYER_SCREE => {
                // Damped-bedding talus scree aprons & moraine flanks (`slope <= 41 deg`).
                if col.slope_q8 > 220 || col.moraine_q8 < 48 {
                    return None;
                }
                if !self.footprint_dry_and_level(xy, &col, 5, 6) {
                    return None;
                }
                let d = (u32::from(col.moraine_q8 as u16) * 210).min(52_000) as u16;
                (d >= 10_000).then_some((col.solid_z, d))
            }
            LAYER_KRUMMHOLZ => {
                // Wind-sheared subalpine Himalayan juniper strictly below the aspect-modulated
                // botanical snowline (`<= min(botanical_snowline, 4,550 m)`).
                let max_z = botanical_snowline_z(dem.grad_q8[1], col.slope_q8).min(5_500);
                if col.solid_z > max_z || col.slope_q8 > 175 {
                    return None;
                }
                if !self.footprint_dry_and_level(xy, &col, 6, 6) {
                    return None;
                }
                let alt_q8 = ((max_z - col.solid_z) * 256 / 1_400).clamp(40, 256);
                let slope_q8_keep = ((180 - col.slope_q8) * 256 / 120).clamp(40, 256);
                let d = (((alt_q8 * slope_q8_keep) >> 8) * 185).clamp(0, 48_000) as u16;
                (d >= 6_000).then_some((col.solid_z, d))
            }
            LAYER_SCRUB_CUSHIONS => {
                // Dwarf Himalayan rhododendron scrub (< 4,600 m) and wind-clipped alpine cushions
                // up to the aspect-modulated 4,200-4,800 m botanical snowline.
                let max_z = botanical_snowline_z(dem.grad_q8[1], col.slope_q8);
                if col.solid_z > max_z || col.slope_q8 > 185 {
                    return None;
                }
                if !self.footprint_dry_and_level(xy, &col, 4, 5) {
                    return None;
                }
                let alt_q8 = ((max_z - col.solid_z) * 256 / 1_600).clamp(48, 256);
                let d = (alt_q8 * 195).clamp(0, 50_000) as u16;
                (d >= 6_000).then_some((col.solid_z, d))
            }
            _ => None,
        }
    }

    fn mix(&self, layer: u8, xy: [i32; 2]) -> u8 {
        if layer == LAYER_SCRUB_CUSHIONS {
            let z = self.source.dem_sample(xy[0], xy[1]).z_vox;
            // Below 4,600 m (`z <= 6,000`): dwarf rhododendron + cushions; above: cushions only.
            if z > 6_000 { 1 } else { 0 }
        } else {
            0
        }
    }

    fn is_ground(&self, m: MaterialId) -> bool {
        m != AIR && m != self.source.rows.water
    }
}

/// Inner [`PlantedSource`] before `z`-band snowline early-out culling.
pub type InnerPlanted = PlantedSource<NepalSource, Scattered<NepalSurface>>;

/// Complete Upper Khumbu Himalayan [`WorldSource`]: NASADEM bicubic backbone + sub-`30 m` crags,
/// glaciers and tarns + `StoneField` moraines and `apps/flora` subalpine krummholz with `z`-band
/// culling (`0` scatter overhead on upper chunks above `4,850 m`).
#[derive(Clone, Debug)]
pub struct PlantedNepal {
    base: NepalSource,
    planted: InnerPlanted,
    max_reach: i32,
    max_up: i32,
    max_down: i32,
}

/// Wraps `source` in its deterministic moraine boulder, scree and subalpine flora planting.
pub fn planted(source: NepalSource) -> PlantedNepal {
    let layers = shared_layers(source.seed, &source.rows);
    let scatter = Scattered::new(
        source.seed,
        layers.to_vec(),
        NepalSurface::new(source.clone()),
    )
    .expect("every cross radius names an earlier layer");
    let mut max_reach = 0i32;
    let mut max_up = 0i32;
    let mut max_down = 4i32;
    for item in layers.iter().flat_map(|l| &l.items) {
        max_reach = max_reach.max(item.reach() + 8);
        max_up = max_up.max(item.prefab.size()[2] as i32 - item.anchor[2] + 8);
        max_down = max_down.max(item.anchor[2] + i32::from(item.footing.unwrap_or(0)) + 4);
    }
    PlantedNepal {
        base: source.clone(),
        planted: PlantedSource::new(source, scatter),
        max_reach,
        max_up,
        max_down,
    }
}

impl PlantedNepal {
    pub const fn base(&self) -> &NepalSource {
        &self.base
    }

    /// Exposes planted Khumbu items in `[xy_min, xy_max]` for headless CPU verification.
    pub fn plants_in(&self, xy_min: [i32; 2], xy_max: [i32; 2]) -> Vec<Plant> {
        self.planted.plants(xy_min, xy_max)
    }

    /// All registered items across Khumbu scatter layers.
    pub fn items(&self) -> &[Item] {
        self.planted.planting().items()
    }

    /// Total bit-plane `Prefab` + `FarCopy` RAM bytes held by the shared Khumbu item table.
    pub fn table_bytes(&self) -> usize {
        self.items()
            .iter()
            .map(|i| {
                let far: usize = [1u8, 2, 3]
                    .into_iter()
                    .filter_map(|l| i.far_copy(l, svet_world::Rot::IDENTITY))
                    .map(|c| c.cells.bytes())
                    .sum();
                i.prefab.bytes() + far
            })
            .sum()
    }

    /// `z`-band cull: returns `false` immediately for any chunk strictly above `PLANT_MAX_Z + max_up`
    /// (`> 4,850 m` rock walls, hanging glaciers and sky) or strictly outside the widened terrain
    /// height envelope, so upper chunks pay `0` scatter overhead.
    #[inline]
    fn band_has_plants(&self, lo_xy: [i32; 2], hi_xy: [i32; 2], z0: i32, z1: i32) -> bool {
        if z0 > PLANT_MAX_Z + self.max_up {
            return false;
        }
        let (fz_lo, fz_hi) = self.base.footprint_z_bounds(
            [lo_xy[0] - self.max_reach, lo_xy[1] - self.max_reach],
            [hi_xy[0] + self.max_reach, hi_xy[1] + self.max_reach],
        );
        // If even the lowest terrain across the widened footprint sits above `PLANT_MAX_Z`,
        // no subalpine boulder or plant can root anywhere in this footprint.
        if fz_lo > PLANT_MAX_Z {
            return false;
        }
        z0 <= fz_hi.min(PLANT_MAX_Z) + self.max_up && z1 >= fz_lo - self.max_down
    }
}

impl WorldSource for PlantedNepal {
    fn macro_surface(&self, xy: [i32; 2], cell_voxels: i32) -> Option<MacroSurface> {
        self.base.macro_surface(xy, cell_voxels)
    }

    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.base.water_tint(chunk_xy)
    }

    fn direct_column(&self) -> bool {
        self.planted.direct_column()
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        if z.is_empty() || !self.band_has_plants(xy, xy, z.start, z.end - 1) {
            self.base.column(xy, z, out);
        } else {
            self.planted.column(xy, z, out);
        }
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let lo = coord.min_voxel().0;
        let hi = lo.map(|c| c + CHUNK_EDGE - 1);
        if !self.band_has_plants([lo[0], lo[1]], [hi[0], hi[1]], lo[2], hi[2]) {
            self.base.chunk(coord, out);
        } else {
            self.planted.chunk(coord, out);
        }
    }

    fn halo(&self, out: &mut Halo) {
        let lo = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return;
        }
        let hi = [0, 1, 2].map(|k| lo[k] + size[k] - 1);
        if !self.band_has_plants([lo[0], lo[1]], [hi[0], hi[1]], lo[2], hi[2]) {
            self.base.halo(out);
        } else {
            self.planted.halo(out);
        }
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = at.cell_edge();
        let cmin = at.chunk.0.map(|c| c * CHUNK_EDGE);
        let vlo = cmin.map(|c| c * e);
        let vhi = cmin.map(|c| (c + CHUNK_EDGE) * e - 1);
        if !self.band_has_plants([vlo[0], vlo[1]], [vhi[0], vhi[1]], vlo[2], vhi[2]) {
            self.base.coarse_chunk(at, rule, out)
        } else {
            self.planted.coarse_chunk(at, rule, out)
        }
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        let e = at.cell_edge();
        let lo = out.min().0;
        let size = out.size();
        if size.contains(&0) {
            return ClipFill::Cells;
        }
        let vlo = lo.map(|c| c * e);
        let vhi = [0, 1, 2].map(|k| (lo[k] + size[k]) * e - 1);
        if !self.band_has_plants([vlo[0], vlo[1]], [vhi[0], vhi[1]], vlo[2], vhi[2]) {
            self.base.coarse_halo(at, rule, out)
        } else {
            self.planted.coarse_halo(at, rule, out)
        }
    }
}
