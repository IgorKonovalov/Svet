//! Four-tier `10 cm` undergrowth builders: multi-stem woody bushes, basal-rosette pinnate
//! woodland ferns, parabolic `q = sqrt(i / N)` sedge/tussock plumes and wind-clipped
//! alpine/coastal cushions (ADR-0141, Plan 0200).
//!
//! Pure integer math (`0` floats, `0` `HashMap`). Every archetype rests flush at local `z = 0`.

use std::sync::Arc;

use svet_world::fixed::isqrt;
use svet_world::grow::SparseBricks;
use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::Item;
use svet_world::shape::frond::{FrondSpec, paint_frond};
use svet_world::{MaterialId, Prefab};

use crate::{CANOPY_RULE, TRIG_ONE, crown_remaps, dir256, pick_range};

/// Golden angle in `1/256`ths of a turn (`137.508 deg` -> `98 / 256`).
const GOLDEN_256: i32 = 98;

const BUSH_SALT: u64 = 0xB05B_1000_0000_0001;
const FERN_SALT: u64 = 0xFE44_2000_0000_0002;
const TUSSOCK_SALT: u64 = 0x7055_3000_0000_0003;
const CUSHION_SALT: u64 = 0xC05B_4000_0000_0004;

/// Material rows required by undergrowth builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UndergrowthRows {
    /// Woody shrub stem bark.
    pub bark: MaterialId,
    /// Three-shade woody bush leaf palette (`[mid, sunlit, shade]`).
    pub bush_leaves: [MaterialId; 3],
    /// Dark woodland fern rachis/stem.
    pub fern_stem: MaterialId,
    /// Woodland fern pinna/frond green.
    pub fern_frond: MaterialId,
    /// Sedge / tussock grass blade.
    pub tussock_blade: MaterialId,
    /// Central tussock seed plume.
    pub tussock_plume: MaterialId,
    /// Low alpine / coastal cushion foliage.
    pub cushion_foliage: MaterialId,
    /// Optional alpine flower fleck on cushion tops.
    pub cushion_bloom: MaterialId,
}

/// Four distinct `10 cm` undergrowth archetypes (Plan 0200).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndergrowthKind {
    /// Multi-stem crooked woody bush with clustered leaf pads and visible interior twigs.
    WoodyBush,
    /// Basal-rosette pinnate woodland fern built from arched [`FrondSpec`] fronds.
    WoodlandFern,
    /// Parabolic `q = sqrt(i / N)` tussock mound with taller central seed plumes.
    SedgeTussock,
    /// Low wind-clipped hemispherical alpine or coastal cushion.
    AlpineCushion,
}

/// Optional live-inspector knob overrides for undergrowth builds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UndergrowthOverrides {
    /// Override overall height in voxels.
    pub height: Option<u32>,
    /// Override horizontal spread radius in voxels.
    pub radius: Option<u32>,
    /// Override stem / frond / plume count.
    pub count: Option<u32>,
    /// Override wind lean in voxels.
    pub lean_vox: Option<i32>,
    /// Override frond/blade droop bias (`-180..=180`).
    pub droop_q8: Option<i32>,
}

/// Output of growing one undergrowth specimen.
#[derive(Clone, Debug)]
pub struct GrownUndergrowth {
    /// Plantable [`Item`] with footing/resting and optional L1..L3 far copies.
    pub item: Item,
    /// Rasterised prefab resting flush at local `z = 0`.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates (`[cx, cy, 0]`).
    pub anchor: [i32; 3],
    /// Deterministic recipe hash.
    pub spec_hash: u64,
}

/// Grows one undergrowth specimen with L1..L3 far copies.
pub fn grow_undergrowth(
    kind: UndergrowthKind,
    seed: u64,
    variant: usize,
    rows: UndergrowthRows,
    ov: UndergrowthOverrides,
) -> GrownUndergrowth {
    grow_undergrowth_opts(kind, seed, variant, rows, ov, true)
}

/// Like [`grow_undergrowth`] but skips L1..L3 far copies for live `Specimens` stage tuning.
pub fn grow_undergrowth_near(
    kind: UndergrowthKind,
    seed: u64,
    variant: usize,
    rows: UndergrowthRows,
    ov: UndergrowthOverrides,
) -> GrownUndergrowth {
    grow_undergrowth_opts(kind, seed, variant, rows, ov, false)
}

fn grow_undergrowth_opts(
    kind: UndergrowthKind,
    seed: u64,
    variant: usize,
    rows: UndergrowthRows,
    ov: UndergrowthOverrides,
    with_far: bool,
) -> GrownUndergrowth {
    match kind {
        UndergrowthKind::WoodyBush => build_woody_bush(seed, variant, rows, ov, with_far),
        UndergrowthKind::WoodlandFern => build_woodland_fern(seed, variant, rows, ov, with_far),
        UndergrowthKind::SedgeTussock => build_sedge_tussock(seed, variant, rows, ov, with_far),
        UndergrowthKind::AlpineCushion => build_alpine_cushion(seed, variant, rows, ov, with_far),
    }
}

/// Multi-stem crooked woody shrub (`3..=6` radiating woody stems + forked twigs + clustered
/// leaf pads leaving visible interior stems and air gaps).
fn build_woody_bush(
    seed: u64,
    variant: usize,
    rows: UndergrowthRows,
    ov: UndergrowthOverrides,
    with_far: bool,
) -> GrownUndergrowth {
    let s = mix64(seed ^ BUSH_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    let height = ov
        .height
        .map_or(11 + (variant as i32 % 4) * 2 + pick(0, 0, 2), |h| {
            h.clamp(8, 28) as i32
        });
    let radius = ov
        .radius
        .map_or(9 + (variant as i32 % 4) * 2 + pick(1, 0, 2), |r| {
            r.clamp(6, 24) as i32
        });
    let stems = ov
        .count
        .map_or(4 + (variant % 3) as i32, |c| c.clamp(3, 8) as i32);
    let lean = ov.lean_vox.unwrap_or(0).clamp(0, 12);

    let pad = radius + lean + 6;
    let lo = [-pad, -pad, 0];
    let box_sz = [
        (2 * pad + 1) as u32,
        (2 * pad + 1) as u32,
        (height + 8) as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    // Root collar anchor at `(0, 0, 0..=1)`.
    for dx in -1..=1 {
        for dy in -1..=1 {
            if dx * dx + dy * dy <= 1 {
                sparse.set([dx, dy, 0], rows.bark);
            }
        }
    }

    let phase = pick(2, 0, 255);
    let mut leaf_centers: Vec<([i32; 3], i32, u64)> = Vec::new();
    for i in 0..stems {
        let az = (phase + (i * 256) / stems + pick(10 + i, -16, 16)).rem_euclid(256);
        let [fx, fy] = dir256(az);
        let stem_len = (radius * pick(20 + i, 68, 100)) / 100;
        let stem_h = (height * pick(30 + i, 72, 100)) / 100;
        let steps = stem_len.max(stem_h).max(6);
        let mut tip = [0, 0, 0];
        for step in 0..=steps {
            let t = step * 256 / steps;
            let curve = (t * (512 - t)) / 256; // quick outward splay then upward rise
            let r_d = (i64::from(stem_len) * i64::from(curve)) / 512;
            let x = ((r_d * fx) / TRIG_ONE) as i32 + (lean * t) / 256;
            let y = ((r_d * fy) / TRIG_ONE) as i32;
            let z = ((stem_h * t) / 256).max(0);
            tip = [x, y, z];
            sparse.set(tip, rows.bark);
            // Mid-stem lateral fork on taller stems.
            if step == steps / 2 && stems <= 6 {
                let fork_az = (az + if i % 2 == 0 { 42 } else { -42 }).rem_euclid(256);
                let [kx, ky] = dir256(fork_az);
                let flen = (stem_len / 2).max(3);
                let mut ftip = tip;
                for fs in 1..=flen {
                    ftip = [
                        tip[0] + ((i64::from(fs) * kx) / TRIG_ONE) as i32,
                        tip[1] + ((i64::from(fs) * ky) / TRIG_ONE) as i32,
                        tip[2] + (fs * 2) / 3,
                    ];
                    sparse.set(ftip, rows.bark);
                }
                leaf_centers.push((
                    ftip,
                    (radius / 3).clamp(2, 4),
                    mix64(s ^ (i as u64 * 97 + 1)),
                ));
            }
        }
        leaf_centers.push((
            tip,
            (radius / 3).clamp(2, 5),
            mix64(s ^ (i as u64 * 131 + 7)),
        ));
    }

    // Clothe outer twig tips with airy clustered leaf pads (never overwriting stem wood).
    for (c, pr, ls) in leaf_centers {
        let pz_r = (pr * 3 / 4).max(2);
        for dz in -pz_r..=pz_r {
            let vz = c[2] + dz;
            if vz < 2 {
                continue;
            }
            for dy in -pr..=pr {
                for dx in -pr..=pr {
                    let v = [c[0] + dx, c[1] + dy, vz];
                    if sparse.get(v).is_some() {
                        continue;
                    }
                    let d2 = dx * dx * pz_r * pz_r + dy * dy * pz_r * pz_r + dz * dz * pr * pr;
                    let lim = pr * pr * pz_r * pz_r;
                    let h = hash3(ls, v);
                    if d2 * 100 <= lim * (88 + (h % 28) as i32) && (h & 7) != 0 {
                        let mat = if dz > 0 {
                            rows.bush_leaves[1]
                        } else if dz < 0 {
                            rows.bush_leaves[2]
                        } else {
                            rows.bush_leaves[(h as usize) % 3]
                        };
                        sparse.set(v, mat);
                    }
                }
            }
        }
    }

    finish_undergrowth(
        sparse,
        lo,
        box_sz,
        s,
        with_far,
        true,
        Some(rows.bush_leaves),
        Some(vec![rows.bark]),
    )
}

/// Basal-rosette pinnate woodland fern built from `8..=12` arched [`FrondSpec`] fronds.
fn build_woodland_fern(
    seed: u64,
    variant: usize,
    rows: UndergrowthRows,
    ov: UndergrowthOverrides,
    with_far: bool,
) -> GrownUndergrowth {
    let s = mix64(seed ^ FERN_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    let height = ov
        .height
        .map_or(6 + (variant as i32 % 3) + pick(0, 0, 2), |h| {
            h.clamp(4, 18) as i32
        });
    let radius = ov
        .radius
        .map_or(9 + (variant as i32 % 4) + pick(1, 0, 2), |r| {
            r.clamp(5, 22) as i32
        });
    let frond_count = ov
        .count
        .map_or(8 + (variant % 4) as i32, |c| c.clamp(5, 16) as i32);
    let droop_bias = ov.droop_q8.unwrap_or(0) / 32;

    let pad = radius + 6;
    let lo = [-pad, -pad, 0];
    let box_sz = [
        (2 * pad + 1) as u32,
        (2 * pad + 1) as u32,
        (height + 8) as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    // Compact basal crown at `(0, 0, 0)`.
    sparse.set([0, 0, 0], rows.fern_stem);
    let phase = pick(2, 0, 255);
    let outer_n = (frond_count * 2 / 3).max(4);
    for i in 0..frond_count {
        let inner = i >= outer_n;
        let az = (phase + i * GOLDEN_256 + pick(10 + i, -10, 10)).rem_euclid(256);
        let len = if inner {
            (radius * pick(20 + i, 56, 76) / 100).max(4)
        } else {
            (radius * pick(20 + i, 84, 108) / 100).max(5)
        };
        let arch = if inner {
            (height * pick(30 + i, 95, 118) / 100).max(4)
        } else {
            (height * pick(30 + i, 68, 92) / 100).max(3)
        };
        let droop = if inner {
            (arch / 3 + droop_bias).clamp(1, arch)
        } else {
            ((arch * 3) / 4 + droop_bias).clamp(2, arch + 1)
        };
        let spec = FrondSpec {
            seed: mix64(s ^ (i as u64 * 173)),
            length: len as u32,
            arch_height: arch as u32,
            tip_droop: droop,
            azimuth_256: az,
            pinna_width: if len >= 9 { 3 } else { 2 },
            pinna_step: 2,
            v_bank_q8: 64,
            spine_material: rows.fern_stem,
            blade_material: rows.fern_frond,
        };
        paint_frond(&spec, [0, 0, 0], &mut sparse);
    }

    finish_undergrowth(
        sparse,
        lo,
        box_sz,
        s,
        with_far,
        true,
        None,
        Some(vec![rows.fern_stem]),
    )
}

/// Parabolic `q = sqrt(i / N)` sedge/tussock mound sending up taller central seed plumes.
fn build_sedge_tussock(
    seed: u64,
    variant: usize,
    rows: UndergrowthRows,
    ov: UndergrowthOverrides,
    with_far: bool,
) -> GrownUndergrowth {
    let s = mix64(seed ^ TUSSOCK_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    let mound_h = ov
        .height
        .map_or(8 + (variant as i32 % 3) * 2 + pick(0, 0, 2), |h| {
            h.clamp(5, 22) as i32
        });
    let radius = ov
        .radius
        .map_or(7 + (variant as i32 % 4) + pick(1, 0, 2), |r| {
            r.clamp(4, 18) as i32
        });
    let blades = ov
        .count
        .map_or(30 + (variant % 3) as i32 * 6, |c| c.clamp(16, 64) as i32);
    let plume_h = (mound_h * 155 / 100).max(mound_h + 4);
    let lean = ov.lean_vox.unwrap_or(0).clamp(0, 10);

    let pad = radius + lean + 5;
    let lo = [-pad, -pad, 0];
    let box_sz = [
        (2 * pad + 1) as u32,
        (2 * pad + 1) as u32,
        (plume_h + 6) as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    // Compact basal turf seat at `z = 0`.
    let base_r = (radius / 3).clamp(1, 3);
    for dy in -base_r..=base_r {
        for dx in -base_r..=base_r {
            if dx * dx + dy * dy <= base_r * base_r {
                sparse.set([dx, dy, 0], rows.tussock_blade);
            }
        }
    }

    let phase = pick(2, 0, 255);
    for i in 0..blades {
        // Parabolic radial rank `q = sqrt(i / N)` in Q8 (`0..=256`).
        let q_q8 = isqrt(((i64::from(i) * 65536) / i64::from(blades.max(1))) as u128) as i32;
        let az = (phase + i * GOLDEN_256 + pick(10 + i, -6, 6)).rem_euclid(256);
        let [fx, fy] = dir256(az);
        let is_plume = q_q8 <= 112 && (i % 2 == 0 || i < 4);

        if is_plume {
            // Tall slender central culm fanning gracefully above the parabolic mound with a
            // distinct golden seed plume head.
            let ch = (plume_h * pick(30 + i, 86, 104) / 100).max(mound_h + 3);
            let reach = (radius * (72 + q_q8 / 2) / 256).clamp(2, (radius * 2 / 3).max(2));
            let steps = ch.max(6);
            for st in 0..=steps {
                let t = st * 256 / steps;
                let r_d = (i64::from(reach) * i64::from(t * t)) / (256 * 256);
                let x = ((r_d * fx) / TRIG_ONE) as i32 + (lean * t) / 256;
                let y = ((r_d * fy) / TRIG_ONE) as i32;
                let z = (ch * t) / 256;
                let mat = if st >= steps - 2 {
                    rows.tussock_plume
                } else {
                    rows.tussock_blade
                };
                sparse.set([x, y, z], mat);
            }
        } else {
            // Fountain-arching tussock blade sloping lower as `q` approaches 1.
            let reach = ((radius * (110 + (q_q8 * 146) / 256)) / 256).max(3);
            let arch = ((mound_h * (280 - (q_q8 * 140) / 256)) / 256).max(2);
            let base_off = (base_r * q_q8) / 256;
            let ox = ((i64::from(base_off) * fx) / TRIG_ONE) as i32;
            let oy = ((i64::from(base_off) * fy) / TRIG_ONE) as i32;
            let spec = FrondSpec {
                seed: mix64(s ^ (i as u64 * 211)),
                length: reach as u32,
                arch_height: arch as u32,
                tip_droop: arch - 1,
                azimuth_256: az,
                pinna_width: 0,
                pinna_step: 1,
                v_bank_q8: 0,
                spine_material: rows.tussock_blade,
                blade_material: rows.tussock_blade,
            };
            paint_frond(&spec, [ox, oy, 0], &mut sparse);
        }
    }

    finish_undergrowth(
        sparse,
        lo,
        box_sz,
        s,
        with_far,
        true,
        None,
        Some(vec![rows.tussock_blade]),
    )
}

/// Low wind-clipped hemispherical alpine / coastal cushion built from `3..=5` overlapping
/// tight pillow lobes resting flush at `z = 0`.
fn build_alpine_cushion(
    seed: u64,
    variant: usize,
    rows: UndergrowthRows,
    ov: UndergrowthOverrides,
    with_far: bool,
) -> GrownUndergrowth {
    let s = mix64(seed ^ CUSHION_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    let height = ov
        .height
        .map_or(4 + (variant as i32 % 3) + pick(0, 0, 1), |h| {
            h.clamp(3, 12) as i32
        });
    let radius = ov
        .radius
        .map_or(7 + (variant as i32 % 4) + pick(1, 0, 2), |r| {
            r.clamp(4, 18) as i32
        });
    let lobes = ov
        .count
        .map_or(3 + (variant % 3) as i32, |c| c.clamp(2, 6) as i32);
    let lean = ov.lean_vox.unwrap_or(0).clamp(0, 6);

    let pad = radius + lean + 4;
    let lo = [-pad, -pad, 0];
    let box_sz = [
        (2 * pad + 1) as u32,
        (2 * pad + 1) as u32,
        (height + 4) as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    let phase = pick(2, 0, 255);
    let mut centers: Vec<([i32; 2], i32, i32)> = Vec::with_capacity(lobes as usize);
    // Primary central dome + offset peripheral hummocks.
    centers.push(([0, 0], (radius * 78) / 100, height));
    for i in 1..lobes {
        let az = (phase + (i * 256) / (lobes - 1).max(1) + pick(10 + i, -18, 18)).rem_euclid(256);
        let [fx, fy] = dir256(az);
        let dist = (radius * pick(20 + i, 32, 54)) / 100;
        let cx = ((i64::from(dist) * fx) / TRIG_ONE) as i32;
        let cy = ((i64::from(dist) * fy) / TRIG_ONE) as i32;
        let lr = (radius * pick(30 + i, 44, 66) / 100).max(3);
        let lh = (height * pick(40 + i, 65, 92) / 100).max(2);
        centers.push(([cx, cy], lr, lh));
    }

    for ([cx, cy], lr, lh) in centers {
        for z in 0..=lh {
            let shear = (lean * z) / lh.max(1);
            for dy in -lr..=lr {
                for dx in -lr..=lr {
                    let d2 = dx * dx * lh * lh + dy * dy * lh * lh + z * z * lr * lr;
                    if d2 <= lr * lr * lh * lh {
                        sparse.set([cx + dx + shear, cy + dy, z], rows.cushion_foliage);
                    }
                }
            }
        }
    }

    // Sparse alpine bloom flecks on upper exposed faces (`~5%` of top voxels).
    let mut blooms = Vec::new();
    for z in (height / 2).max(1)..=height {
        for y in -pad..=pad {
            for x in -pad..=pad {
                if sparse.get([x, y, z]).is_some()
                    && sparse.get([x, y, z + 1]).is_none()
                    && (hash3(s ^ 0xB100_0001, [x, y, z]) & 31) == 0
                {
                    blooms.push([x, y, z]);
                }
            }
        }
    }
    for v in blooms {
        sparse.set(v, rows.cushion_bloom);
    }

    finish_undergrowth(
        sparse,
        lo,
        box_sz,
        s,
        with_far,
        false,
        None,
        Some(vec![rows.cushion_foliage]),
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "undergrowth finaliser binds bounds, hash, far/footing flags, leaf remaps and basal fill filter"
)]
fn finish_undergrowth(
    sparse: SparseBricks,
    lo: [i32; 3],
    box_sz: [u32; 3],
    spec_hash: u64,
    with_far: bool,
    footing_mode: bool,
    leaf_palette: Option<[MaterialId; 3]>,
    fill_materials: Option<Vec<MaterialId>>,
) -> GrownUndergrowth {
    let raw = sparse.prefab(lo, box_sz);
    let mut b_lo = [i32::MAX; 3];
    let mut b_hi = [i32::MIN; 3];
    raw.for_each_written(|l, _| {
        for k in 0..3 {
            let v = l[k] as i32;
            b_lo[k] = b_lo[k].min(v);
            b_hi[k] = b_hi[k].max(v);
        }
    });
    if b_lo[0] > b_hi[0] {
        let prefab = Prefab::from_fn([1, 1, 1], |_| Some(1));
        let item = Item::new(Arc::new(prefab.clone()), [0, 0, 0], 1);
        return GrownUndergrowth {
            item,
            prefab,
            anchor: [0, 0, 0],
            spec_hash,
        };
    }
    let tight_from = [0, 1, 2].map(|k| lo[k] + b_lo[k]);
    let tight_sz = [0, 1, 2].map(|k| (b_hi[k] - b_lo[k] + 1) as u32);
    let prefab = sparse.prefab(tight_from, tight_sz);
    let anchor = [
        (-tight_from[0]).clamp(0, tight_sz[0] as i32 - 1),
        (-tight_from[1]).clamp(0, tight_sz[1] as i32 - 1),
        0,
    ];
    let mut item = Item::new(Arc::new(prefab.clone()), anchor, 1);
    if with_far {
        let rule = if footing_mode {
            CANOPY_RULE
        } else {
            MipRule::Half
        };
        item = item.with_far(rule);
    }
    item = if footing_mode {
        item.with_footing(2)
    } else {
        item.resting().with_footing(2)
    };
    if let Some(mats) = fill_materials {
        item = item.with_fill_materials(mats);
    }
    if let Some(leaves) = leaf_palette {
        item = item.with_remaps(crown_remaps(leaves));
    }
    GrownUndergrowth {
        item,
        prefab,
        anchor,
        spec_hash,
    }
}
