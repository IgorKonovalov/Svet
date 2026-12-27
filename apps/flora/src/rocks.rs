//! Erratic boulders, moss-capped woodland rocks, horizontal-bedding outcrops, damped-bedding
//! (`0.22x`) talus scree clusters and wave-rounded shoreline cobbles built on
//! `svet_world::shape::stone` (ADR-0141, Plan 0200).
//!
//! Pure integer math (`0` floats, `0` `HashMap`). Every built rock rests flush at local `z = 0`.

use std::sync::Arc;

use svet_world::grow::SparseBricks;
use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::Item;
use svet_world::prefab::Rot;
use svet_world::shape::{StoneSpec, stone_boulder};
use svet_world::{MaterialId, Prefab};

use crate::{TRIG_ONE, dir256, pick_range};

const ERRATIC_SALT: u64 = 0x40C4_1000_0000_0001;
const OUTCROP_SALT: u64 = 0x40C4_2000_0000_0002;
const SCREE_SALT: u64 = 0x40C4_3000_0000_0003;
const SHORE_SALT: u64 = 0x40C4_4000_0000_0004;

/// Damped secondary strata weight (`56 / 256 ≈ 0.22x`) for rotated talus scree blocks so
/// tilted clasts never read visually as sawn wood grain (`treegen-native-survey-2026-12.md` §4).
pub const SCREE_STRATA_WEIGHT_Q8: u8 = 56;

/// Material rows required by rock builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RockRows {
    /// Primary stone row.
    pub primary: MaterialId,
    /// Secondary stratum / clast band row.
    pub band: MaterialId,
    /// Top-face (`normal.z > 0`) moss cap row for damp woodland / canyon sites.
    pub moss: MaterialId,
}

/// Rock archetype kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RockKind {
    /// Angular planar-faceted erratic boulder (`cuts = 5..=8`), optionally moss-capped.
    ErraticBoulder,
    /// Horizontal-bedding stepped outcrop (`strata_weight_q8 = 255`), optionally moss-capped.
    StratifiedOutcrop,
    /// Multi-clast talus scree cluster with `0.22x` damped bedding resting flush at `z = 0`.
    TalusScree,
    /// Wave-rounded low shoreline boulder (`cuts = 0..=2`) for lake/beach littoral belts.
    ShoreBoulder,
}

/// Optional live-inspector knob overrides for rock builds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RockOverrides {
    /// Override vertical height (diameter `~ 2 * rz`) in voxels.
    pub height: Option<u32>,
    /// Override horizontal radius in voxels.
    pub radius: Option<u32>,
    /// Override fracture cut count (`0..=12`) or clast count on scree.
    pub cuts: Option<u8>,
    /// Apply organic top-face (`normal.z > 0`) moss cap.
    pub moss_cap: bool,
}

/// Output of building one rock specimen.
#[derive(Clone, Debug)]
pub struct GrownRock {
    /// Plantable [`Item`] marked `.resting()` with `MipRule::Half` far copies.
    pub item: Item,
    /// Rasterised prefab resting flush at local `z = 0`.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates (`[cx, cy, 0]`).
    pub anchor: [i32; 3],
    /// Deterministic recipe hash.
    pub spec_hash: u64,
}

/// Builds one rock specimen with L1..L3 `MipRule::Half` far copies.
pub fn grow_rock(
    kind: RockKind,
    seed: u64,
    variant: usize,
    rows: RockRows,
    ov: RockOverrides,
) -> GrownRock {
    grow_rock_opts(kind, seed, variant, rows, ov, true)
}

/// Like [`grow_rock`] but skips L1..L3 far copies for fast `Specimens` stage restamping.
pub fn grow_rock_near(
    kind: RockKind,
    seed: u64,
    variant: usize,
    rows: RockRows,
    ov: RockOverrides,
) -> GrownRock {
    grow_rock_opts(kind, seed, variant, rows, ov, false)
}

fn grow_rock_opts(
    kind: RockKind,
    seed: u64,
    variant: usize,
    rows: RockRows,
    ov: RockOverrides,
    with_far: bool,
) -> GrownRock {
    let (mut prefab, spec_hash) = match kind {
        RockKind::ErraticBoulder => build_erratic(seed, variant, rows, ov),
        RockKind::StratifiedOutcrop => build_outcrop(seed, variant, rows, ov),
        RockKind::TalusScree => build_scree_cluster(seed, variant, rows, ov),
        RockKind::ShoreBoulder => build_shore_boulder(seed, variant, rows, ov),
    };
    if ov.moss_cap {
        prefab = apply_top_face_moss(&prefab, spec_hash, rows.moss);
    }
    let sz = prefab.size();
    let anchor = [(sz[0] / 2) as i32, (sz[1] / 2) as i32, 0];
    let mut item = Item::new(Arc::new(prefab.clone()), anchor, 1)
        .resting()
        .with_footing(3)
        .with_fill_materials(vec![rows.primary, rows.band]);
    if with_far {
        item = item.with_far(MipRule::Half);
    }
    GrownRock {
        item,
        prefab,
        anchor,
        spec_hash,
    }
}

fn build_erratic(seed: u64, variant: usize, rows: RockRows, ov: RockOverrides) -> (Prefab, u64) {
    let s = mix64(seed ^ ERRATIC_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as u32
    };
    let rx = ov
        .radius
        .map_or(7 + (variant as u32 % 4) * 2 + pick(0, 0, 3), |r| {
            r.clamp(4, 24)
        });
    let ry = (rx * pick(1, 75, 100) / 100).max(4);
    let rz = ov.height.map_or((rx * pick(2, 58, 86) / 100).max(3), |h| {
        (h / 2).clamp(3, 20)
    });
    let cuts = ov.cuts.unwrap_or(5 + (variant as u8 % 4));
    let spec = StoneSpec {
        seed: s,
        radii: [rx, ry, rz],
        cuts,
        strata_period: 0,
        strata_ledge_q8: 0,
        strata_weight_q8: 0,
        primary: rows.primary,
        band: Some(rows.band),
    };
    (stone_boulder(&spec), s)
}

fn build_outcrop(seed: u64, variant: usize, rows: RockRows, ov: RockOverrides) -> (Prefab, u64) {
    let s = mix64(seed ^ OUTCROP_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as u32
    };
    let rx = ov
        .radius
        .map_or(11 + (variant as u32 % 4) * 2 + pick(0, 0, 3), |r| {
            r.clamp(6, 26)
        });
    let ry = (rx * pick(1, 72, 95) / 100).max(5);
    let rz = ov.height.map_or((rx * pick(2, 52, 74) / 100).max(4), |h| {
        (h / 2).clamp(4, 18)
    });
    let cuts = ov.cuts.unwrap_or(2 + (variant as u8 % 3));
    let spec = StoneSpec {
        seed: s,
        radii: [rx, ry, rz],
        cuts,
        strata_period: 3 + (variant as u8 % 2),
        strata_ledge_q8: 44,
        strata_weight_q8: 255,
        primary: rows.primary,
        band: Some(rows.band),
    };
    (stone_boulder(&spec), s)
}

/// Composes `3..=5` damped-bedding (`0.22x`) angular scree clasts resting flush at `z = 0`.
fn build_scree_cluster(
    seed: u64,
    variant: usize,
    rows: RockRows,
    ov: RockOverrides,
) -> (Prefab, u64) {
    let s = mix64(seed ^ SCREE_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    let count = ov
        .cuts
        .map_or(3 + (variant % 3), |c| c.clamp(2, 6) as usize);
    let spread = ov
        .radius
        .map_or(8 + (variant as i32 % 4) * 2, |r| r.clamp(5, 20) as i32);
    let max_clast_z = ov
        .height
        .map_or(5 + (variant as i32 % 3), |h| (h as i32 / 2).clamp(3, 12));

    let pad = spread + 10;
    let lo = [-pad, -pad, 0];
    let box_sz = [
        (2 * pad + 1) as u32,
        (2 * pad + 1) as u32,
        (max_clast_z * 2 + 8) as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    let all_rots: Vec<Rot> = Rot::all().collect();
    let phase = pick(1, 0, 255);
    let mut b_lo = [i32::MAX; 3];
    let mut b_hi = [i32::MIN; 3];

    for i in 0..count {
        let cs = mix64(s ^ ((i as u64 + 1) * 0x9E37_79B9));
        let rx = pick(10 + i as i32, 3, (spread / 2).clamp(4, 7)) as u32;
        let ry = pick(20 + i as i32, 3, rx.max(3) as i32) as u32;
        let rz = pick(30 + i as i32, 2, max_clast_z.clamp(3, 5)) as u32;
        let clast = stone_boulder(&StoneSpec {
            seed: cs,
            radii: [rx, ry, rz],
            cuts: 5,
            strata_period: 3,
            strata_ledge_q8: 32,
            strata_weight_q8: SCREE_STRATA_WEIGHT_Q8,
            primary: rows.primary,
            band: Some(rows.band),
        });
        // Rotate each clast arbitrarily (24-way) to simulate tumbled talus, then settle to `z = 0`.
        let rot = all_rots[(cs as usize) % all_rots.len()];
        let turned = clast.rotated(rot);
        let tsz = turned.size().map(|v| v as i32);

        let (ox, oy) = if i == 0 {
            (-tsz[0] / 2, -tsz[1] / 2)
        } else {
            let az = (phase
                + ((i as i32 - 1) * 256) / (count as i32 - 1).max(1)
                + pick(40 + i as i32, -20, 20))
            .rem_euclid(256);
            let [fx, fy] = dir256(az);
            let dist = pick(50 + i as i32, (spread / 3).max(3), (spread * 3 / 4).max(4));
            let cx = ((i64::from(dist) * fx) / TRIG_ONE) as i32;
            let cy = ((i64::from(dist) * fy) / TRIG_ONE) as i32;
            (cx - tsz[0] / 2, cy - tsz[1] / 2)
        };
        turned.for_each_written(|l, m| {
            let v = [ox + l[0] as i32, oy + l[1] as i32, l[2] as i32];
            sparse.set(v, m);
            for k in 0..3 {
                b_lo[k] = b_lo[k].min(v[k]);
                b_hi[k] = b_hi[k].max(v[k]);
            }
        });
    }

    if b_lo[0] > b_hi[0] {
        return (Prefab::from_fn([1, 1, 1], |_| Some(rows.primary)), s);
    }
    b_lo[2] = 0;
    let tight = [0, 1, 2].map(|k| (b_hi[k] - b_lo[k] + 1) as u32);
    (sparse.prefab(b_lo, tight), s)
}

fn build_shore_boulder(
    seed: u64,
    variant: usize,
    rows: RockRows,
    ov: RockOverrides,
) -> (Prefab, u64) {
    let s = mix64(seed ^ SHORE_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as u32
    };
    let rx = ov
        .radius
        .map_or(6 + (variant as u32 % 4) * 2 + pick(0, 0, 2), |r| {
            r.clamp(4, 20)
        });
    let ry = (rx * pick(1, 72, 96) / 100).max(4);
    let rz = ov.height.map_or((rx * pick(2, 42, 62) / 100).max(2), |h| {
        (h / 2).clamp(2, 12)
    });
    let cuts = ov.cuts.unwrap_or((variant as u8) % 2);
    let spec = StoneSpec {
        seed: s,
        radii: [rx, ry, rz],
        cuts,
        strata_period: 0,
        strata_ledge_q8: 0,
        strata_weight_q8: 0,
        primary: rows.primary,
        band: None,
    };
    (stone_boulder(&spec), s)
}

/// Applies organic moss exclusively to upward-facing surface voxels (`normal.z > 0`: voxel above
/// is air) on the upper two-thirds of `prefab`.
pub fn apply_top_face_moss(prefab: &Prefab, seed: u64, moss: MaterialId) -> Prefab {
    let sz = prefab.size();
    let min_moss_z = (sz[2] / 3).max(1);
    let ms = mix64(seed ^ 0xA055_0000_0000_0001);
    Prefab::from_fn(sz, |l| {
        let p = l.map(|v| v as i32);
        let cur = prefab.get(p)?;
        let top_open = prefab.get([p[0], p[1], p[2] + 1]).is_none();
        if top_open && l[2] >= min_moss_z {
            // Coarse-cell organic moss patchiness (~75% coverage on top horizontal surfaces).
            let h = hash3(ms, [p[0] >> 1, p[1] >> 1, p[2] >> 1]) & 15;
            let keep = l[2] * 2 >= sz[2] || h < 11;
            if keep && h < 13 {
                return Some(moss);
            }
        }
        Some(cur)
    })
}
