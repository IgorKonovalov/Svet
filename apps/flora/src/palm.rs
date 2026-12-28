//! Coconut palm (`Cocos nucifera`) and coastal littoral scrub recipes with basal root bulb,
//! dry brown hanging frond skirts, ecological [`Habit`] transforms and L3 crown-retaining
//! [`FarCopy`] mips (ADR-0141, Plan 0183, Plan 0199).
//!
//! Pure integer math throughout (`0` floats). Every terrestrial palm/scrub voxel sits strictly
//! at local `z >= 0` (`z >= 4` for fronds/skirts) so anchoring at `local z = 2` on dry sand
//! (`top >= 5`) guarantees `plo[2] >= 3 > SEA_LEVEL_Z`.

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_world::grow::SparseBricks;
use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::{FarCopy, Item};
use svet_world::{MaterialId, Prefab};

use crate::habit::{Habit, scale_u32_q8, wind_dir};
use crate::{CANOPY_RULE, dir64, lowest_z, pick_range};

const PALM_SALT: u64 = 0xC0C0_9A1B_0000_0001;
const SCRUB_SALT: u64 = 0x5C4B_7000_0000_0002;

/// Material rows required by palm and coastal scrub builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PalmRows {
    /// Ringed palm bark.
    pub palm_bark: MaterialId,
    /// Bleached bark for [`Habit::DeadSnag`].
    pub bleached_bark: MaterialId,
    /// Sunlit upper/mid frond green.
    pub frond_sun: MaterialId,
    /// Shaded lower/inner frond green.
    pub frond_shade: MaterialId,
    /// Dry hanging brown dead frond skirt beneath the green crown.
    pub dry_frond: MaterialId,
    /// Coastal littoral scrub foliage.
    pub scrub: MaterialId,
}

/// Optional live-inspector knob overrides for a single palm build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PalmOverrides {
    /// Override trunk height in voxels.
    pub height: Option<u32>,
    /// Override frond reach (crown radius) in voxels.
    pub radius: Option<u32>,
    /// Override horizontal lean magnitude in voxels.
    pub lean_vox: Option<i32>,
    /// Override frond droop strength (`100` = default).
    pub droop_q8: Option<i32>,
    /// Override basal root bulb flare (`0..=6`).
    pub flare: Option<u8>,
}

/// Result of growing one palm or coastal scrub specimen.
#[derive(Clone, Debug)]
pub struct GrownPalm {
    /// Plantable [`Item`] with crown-retaining L1..L3 [`FarCopy`] mips.
    pub item: Item,
    /// Rasterised prefab.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates.
    pub anchor: [i32; 3],
    /// Deterministic hash of the built specimen parameters.
    pub spec_hash: u64,
}

#[derive(Clone, Copy)]
struct PalmSpec {
    trunk_h: i32,
    lean_x: i32,
    lean_y: i32,
    fronds: usize,
    dry_skirt: usize,
    frond_len: i32,
    az_offset: u8,
    flare_extra: i32,
    droop_scale_q8: i32,
    root_seed: u64,
    bark: MaterialId,
}

impl PalmSpec {
    fn of(
        seed: u64,
        variant: usize,
        habit: Habit,
        rows: PalmRows,
        overrides: PalmOverrides,
    ) -> Self {
        let s = mix64(seed ^ PALM_SALT ^ (variant as u64) ^ habit.salt());
        let pick = |k: i32, lo: i32, hi: i32| {
            pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
        };

        const HEIGHTS: [i32; 8] = [184, 198, 212, 226, 240, 254, 266, 274];
        const LEANS: [i32; 8] = [62, 42, 76, 48, 84, 38, 68, 52];
        const FROND_LENS: [i32; 8] = [44, 46, 48, 50, 52, 54, 49, 55];

        let idx = variant % 8;
        let mut trunk_h = overrides
            .height
            .map_or(HEIGHTS[idx] + pick(0, 0, 5), |h| h.clamp(48, 300) as i32);
        let mut lean_mag = overrides
            .lean_vox
            .map_or(LEANS[idx] + pick(1, 0, 7), |l| l.abs().clamp(0, 140));
        let mut frond_len = overrides
            .radius
            .map_or(FROND_LENS[idx] + pick(3, 0, 2), |r| r.clamp(16, 72) as i32);
        let mut fronds = 18 + (variant % 4);
        let mut dry_skirt = 3 + (pick(5, 0, 2) as usize); // 3..=5 dry hanging skirt fronds
        let mut flare_extra = i32::from(overrides.flare.unwrap_or(2));
        let mut droop_scale_q8 = overrides
            .droop_q8
            .map_or(256, |d| (256 + d).clamp(128, 420));
        let mut bark = rows.palm_bark;

        match habit {
            Habit::Natural => {}
            Habit::Sapling => {
                trunk_h = scale_u32_q8(trunk_h as u32, 152, 56) as i32;
                lean_mag = lean_mag * 2 / 3;
                frond_len = scale_u32_q8(frond_len as u32, 184, 22) as i32;
                dry_skirt = 3;
                flare_extra = flare_extra.saturating_sub(1);
            }
            Habit::Ancient => {
                trunk_h = scale_u32_q8(trunk_h as u32, 296, 160) as i32;
                lean_mag = (lean_mag * 136 / 100).min(128);
                dry_skirt = 5;
                flare_extra += 2;
            }
            Habit::Windswept => {
                lean_mag = (lean_mag + trunk_h / 4).min(144);
                droop_scale_q8 = (droop_scale_q8 + 48).min(420);
            }
            Habit::DeadSnag => {
                fronds = 0;
                dry_skirt = 0;
                bark = rows.bleached_bark;
                trunk_h = scale_u32_q8(trunk_h as u32, 200, 64) as i32;
            }
            Habit::StormBroken => {
                fronds = (fronds / 2).max(6);
                dry_skirt = 3;
                lean_mag = (lean_mag + trunk_h / 6).min(136);
                droop_scale_q8 = (droop_scale_q8 + 64).min(420);
            }
            Habit::Uprooted => {
                dry_skirt = 3;
            }
        }

        let lean_ang = if matches!(
            habit,
            Habit::Windswept | Habit::StormBroken | Habit::Uprooted
        ) {
            (wind_dir(s) >> 2) & 63
        } else {
            (pick(2, 0, 63) as u8) & 63
        };
        let d = dir64(lean_ang);
        let lean_x = ((i64::from(d[0]) * i64::from(lean_mag)) >> 12) as i32;
        let lean_y = ((i64::from(d[1]) * i64::from(lean_mag)) >> 12) as i32;
        Self {
            trunk_h,
            lean_x,
            lean_y,
            fronds,
            dry_skirt,
            frond_len,
            az_offset: (pick(4, 0, 63) as u8) & 63,
            flare_extra,
            droop_scale_q8,
            root_seed: s,
            bark,
        }
    }

    #[inline]
    fn trunk_offset(&self, z: i32) -> [i32; 2] {
        let h = i64::from(self.trunk_h.max(1));
        let t = i64::from(z.clamp(0, self.trunk_h));
        let num = 3 * t * h - t * t;
        let den = 2 * h * h;
        [
            ((i64::from(self.lean_x) * num + den / 2) / den) as i32,
            ((i64::from(self.lean_y) * num + den / 2) / den) as i32,
        ]
    }
}

/// Grows one leaning coconut palm with basal root bulb, ringed monocot bole, `3..=5` dry brown
/// hanging skirt fronds beneath the green crown, and L1..L3 crown-retaining [`FarCopy`] mips.
pub fn grow_coconut_palm(
    seed: u64,
    variant: usize,
    habit: Habit,
    rows: PalmRows,
    overrides: PalmOverrides,
) -> GrownPalm {
    grow_coconut_palm_inner(seed, variant, habit, rows, overrides, true)
}

/// Like [`grow_coconut_palm`] but skips L1..L3 [`FarCopy`] mip generation for live stage
/// restamping (identical near [`Prefab::id`]).
pub fn grow_coconut_palm_near(
    seed: u64,
    variant: usize,
    habit: Habit,
    rows: PalmRows,
    overrides: PalmOverrides,
) -> GrownPalm {
    grow_coconut_palm_inner(seed, variant, habit, rows, overrides, false)
}

fn grow_coconut_palm_inner(
    seed: u64,
    variant: usize,
    habit: Habit,
    rows: PalmRows,
    overrides: PalmOverrides,
    with_far: bool,
) -> GrownPalm {
    let spec = PalmSpec::of(seed, variant, habit, rows, overrides);
    let (prefab, anchor) = if habit == Habit::Uprooted {
        rasterize_uprooted_palm(&spec, rows)
    } else {
        rasterize_palm(&spec, rows)
    };
    let mut item = if habit == Habit::Uprooted {
        Item::new(Arc::new(prefab.clone()), anchor, 2)
            .resting()
            .with_footing(4)
            .with_fill_materials(vec![spec.bark])
    } else {
        Item::new(Arc::new(prefab.clone()), anchor, 3)
    };
    if with_far {
        let copies = if habit == Habit::Uprooted {
            FarCopy::build(&prefab, anchor, CANOPY_RULE)
        } else {
            build_palm_far_copies(&spec, rows)
        };
        item = item.with_far_copies(copies);
    }
    GrownPalm {
        item,
        prefab,
        anchor,
        spec_hash: spec.root_seed,
    }
}

/// Integer `(1 - t)^8` basal bulb + gentle taper + `t^9` crown neck swell squared radius.
fn bole_r2(spec: &PalmSpec, z: i32) -> i32 {
    let h = i64::from(spec.trunk_h.max(1));
    let t_q8 = (i64::from(z.clamp(0, spec.trunk_h)) * 256 / h).clamp(0, 256);
    let inv = 256 - t_q8;
    let inv2 = inv * inv / 256;
    let inv4 = inv2 * inv2 / 256;
    let inv8 = inv4 * inv4 / 256;
    let t2 = t_q8 * t_q8 / 256;
    let t4 = t2 * t2 / 256;
    let t8 = t4 * t4 / 256;
    let t9 = t8 * t_q8 / 256;
    // Radius in Q8 voxels: base taper `2.8 -> 2.0`, basal bulb `+2.4 * (1-t)^8`, neck `+0.6 * t^9`.
    let r_q8 = 716 - (t_q8 * 205 / 256)
        + (560 + i64::from(spec.flare_extra) * 64) * inv8 / 256
        + 154 * t9 / 256;
    let ring = if z >= 18 && z < spec.trunk_h - 10 && (z % 5 == 0) {
        1
    } else {
        0
    };
    ((r_q8 * r_q8) / (256 * 256)) as i32 + ring
}

fn rasterize_palm(spec: &PalmSpec, rows: PalmRows) -> (Prefab, [i32; 3]) {
    let crown_r = spec.frond_len + 15;
    let lo_x = (-8).min(spec.lean_x - crown_r);
    let hi_x = 8.max(spec.lean_x + crown_r);
    let lo_y = (-8).min(spec.lean_y - crown_r);
    let hi_y = 8.max(spec.lean_y + crown_r);

    let dim_x = (hi_x - lo_x + 3).max(5) as usize;
    let dim_y = (hi_y - lo_y + 3).max(5) as usize;
    let dim_z = (spec.trunk_h + 28).max(16) as usize;
    let ox = lo_x - 1;
    let oy = lo_y - 1;

    let mut grid: Vec<Option<MaterialId>> = vec![None; dim_x * dim_y * dim_z];
    let mut put = |x: i32, y: i32, z: i32, m: MaterialId, overwrite: bool| {
        let lx = x - ox;
        let ly = y - oy;
        if lx >= 0
            && (lx as usize) < dim_x
            && ly >= 0
            && (ly as usize) < dim_y
            && z >= 0
            && (z as usize) < dim_z
        {
            let idx = lx as usize + dim_x * (ly as usize + dim_y * z as usize);
            if overwrite || grid[idx].is_none() {
                grid[idx] = Some(m);
            }
        }
    };

    // 1. Curved monocot bole with flared sandy basal root bulb and leaf-scar rings.
    for z in 0..=spec.trunk_h {
        let [tx, ty] = spec.trunk_offset(z);
        let r2_max = bole_r2(spec, z).max(4);
        let span = if r2_max >= 24 {
            5
        } else if r2_max >= 12 {
            4
        } else if r2_max >= 6 {
            3
        } else {
            2
        };
        for dy in -span..=span {
            for dx in -span..=span {
                let flute = if z < 12 {
                    (((hash3(spec.root_seed, [dx, dy, z / 3]) & 3) as i32) - 1) * 2
                } else {
                    0
                };
                if dx * dx + dy * dy <= r2_max + flute {
                    put(tx + dx, ty + dy, z, spec.bark, true);
                }
            }
        }
    }

    let apex = spec.trunk_offset(spec.trunk_h);
    let apex_z = spec.trunk_h;

    if spec.fronds > 0 {
        rasterize_crownshaft(spec, apex, apex_z, rows, &mut put);
        rasterize_live_fronds(spec, apex, apex_z, rows, &mut put);
    }
    if spec.dry_skirt > 0 {
        rasterize_dry_skirt(spec, apex, apex_z, rows, &mut put);
    }

    let prefab = Prefab::from_fn([dim_x as u32, dim_y as u32, dim_z as u32], |l| {
        grid[l[0] as usize + dim_x * (l[1] as usize + dim_y * l[2] as usize)]
    });
    // Anchor at `local z = 2` so flared root bulb seats cleanly into dry sand (`top >= 5`) while
    // keeping every voxel strictly at `plo[2] >= 3 > SEA_LEVEL_Z`.
    (prefab, [-ox, -oy, 2])
}

/// Builds direct analytical `L1..=L5` [`FarCopy`] prefabs for a standing coconut palm
/// (Plan 0199 Phase 5, Plan 0201 Phase 1): guarantees a 6-connected unbroken curved trunk from
/// base to crown collar and a cohesive arching frond-umbrella dome + dry-skirt collar with `0`
/// floating confetti dots.
fn build_palm_far_copies(
    spec: &PalmSpec,
    rows: PalmRows,
) -> [Option<FarCopy>; svet_world::lod::CLIP_LEVELS as usize] {
    [1u8, 2, 3, 4, 5].map(|level| Some(build_palm_far_level(spec, rows, level)))
}

fn put_far_cell(
    cells: &mut BTreeMap<[i32; 3], MaterialId>,
    c: [i32; 3],
    m: MaterialId,
    overwrite: bool,
) {
    if c[2] < 0 {
        return;
    }
    if overwrite {
        cells.insert(c, m);
    } else {
        cells.entry(c).or_insert(m);
    }
}

/// Steps 6-connected (one axis at a time) from `from` to `to`, writing `m` at every cell.
fn connect6_far(
    cells: &mut BTreeMap<[i32; 3], MaterialId>,
    mut p: [i32; 3],
    to: [i32; 3],
    m: MaterialId,
    overwrite: bool,
) {
    put_far_cell(cells, p, m, overwrite);
    while p != to {
        if p[0] != to[0] {
            p[0] += (to[0] - p[0]).signum();
            put_far_cell(cells, p, m, overwrite);
        }
        if p[1] != to[1] {
            p[1] += (to[1] - p[1]).signum();
            put_far_cell(cells, p, m, overwrite);
        }
        if p[2] != to[2] {
            p[2] += (to[2] - p[2]).signum();
            put_far_cell(cells, p, m, overwrite);
        }
    }
}

fn build_palm_far_level(spec: &PalmSpec, rows: PalmRows, level: u8) -> FarCopy {
    let e = 1i32 << level;
    let mut cells: BTreeMap<[i32; 3], MaterialId> = BTreeMap::new();

    // 1. Continuous 6-connected curved monocot trunk from base (`z = 0`) to crown collar.
    let mut prev = [0, 0, 0];
    put_far_cell(&mut cells, prev, spec.bark, true);
    for z in 0..=spec.trunk_h {
        let [tx, ty] = spec.trunk_offset(z);
        let c = [tx.div_euclid(e), ty.div_euclid(e), z.div_euclid(e)];
        connect6_far(&mut cells, prev, c, spec.bark, true);
        if (level == 1 && z < 16) || (level == 2 && z < 8) {
            for d in [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]] {
                put_far_cell(
                    &mut cells,
                    [c[0] + d[0], c[1] + d[1], c[2]],
                    spec.bark,
                    true,
                );
            }
        }
        prev = c;
    }
    let apex_c = prev;

    // 2. Dry brown skirt collar tucked directly beneath the green crownshaft.
    if spec.dry_skirt > 0 && apex_c[2] >= 2 {
        add_palm_far_skirt(spec, rows, level, e, apex_c, &mut cells);
    }

    // 3. Cohesive arching frond-umbrella dome + connected radiating frond arms.
    if spec.fronds > 0 {
        add_palm_far_crown(spec, rows, level, e, apex_c, &mut cells);
    }

    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for &c in cells.keys() {
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32);
    let mut sparse = SparseBricks::new(lo, size);
    for (c, m) in cells {
        sparse.set(c, m);
    }
    let p = sparse.prefab(lo, size);
    let origin = [-lo[0] * e, -lo[1] * e, 2 - lo[2] * e];
    FarCopy::new(Arc::new(p), origin)
}

fn add_palm_far_skirt(
    spec: &PalmSpec,
    rows: PalmRows,
    level: u8,
    e: i32,
    apex_c: [i32; 3],
    cells: &mut BTreeMap<[i32; 3], MaterialId>,
) {
    let skirt_drop = match level {
        1 => (spec.frond_len * 2 / 3 / e).clamp(5, 10),
        2 => (spec.frond_len * 2 / 5 / e).clamp(2, 4),
        _ => 1,
    };
    for d in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
        let mut sp = [apex_c[0] + d[0], apex_c[1] + d[1], (apex_c[2] - 1).max(1)];
        connect6_far(cells, apex_c, sp, rows.dry_frond, false);
        for k in 1..skirt_drop {
            let next = [
                apex_c[0] + d[0] * (1 + i32::from(level == 1 && k >= 2)),
                apex_c[1] + d[1] * (1 + i32::from(level == 1 && k >= 2)),
                (apex_c[2] - 1 - k).max(1),
            ];
            connect6_far(cells, sp, next, rows.dry_frond, false);
            sp = next;
        }
    }
}

fn add_palm_far_crown(
    spec: &PalmSpec,
    rows: PalmRows,
    level: u8,
    e: i32,
    apex_c: [i32; 3],
    cells: &mut BTreeMap<[i32; 3], MaterialId>,
) {
    let hub_r = match level {
        1 => (spec.frond_len * 36 / 100 / e).clamp(5, 9),
        2 => (spec.frond_len * 52 / 100 / e).clamp(4, 6),
        3 => (spec.frond_len * 60 / 100 / e).clamp(2, 4),
        4 => (spec.frond_len * 60 / 100 / e).clamp(1, 2),
        _ => 1,
    };
    let hub_r2 = hub_r * hub_r;
    put_far_cell(
        cells,
        [apex_c[0], apex_c[1], apex_c[2] + 1],
        rows.frond_sun,
        true,
    );
    let dome_dz = |rad: i32| {
        if rad * 3 <= hub_r {
            1
        } else if rad * 4 <= hub_r * 3 {
            0
        } else {
            -1
        }
    };
    for r in 1..=hub_r {
        let arch_dz = dome_dz(r);
        let prev_dz = dome_dz(r - 1);
        for dy in -r..=r {
            for dx in -r..=r {
                let d2 = dx * dx + dy * dy;
                if d2 > hub_r2 || dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let z_top = (apex_c[2] + arch_dz).max(1);
                let cell = [apex_c[0] + dx, apex_c[1] + dy, z_top];
                let in_dx = if dx != 0 { dx - dx.signum() } else { 0 };
                let in_dy = if dy != 0 { dy - dy.signum() } else { 0 };
                let inner = [
                    apex_c[0] + in_dx,
                    apex_c[1] + in_dy,
                    (apex_c[2] + prev_dz).max(1),
                ];
                let top_mat = if arch_dz >= 0 {
                    rows.frond_sun
                } else {
                    rows.frond_shade
                };
                connect6_far(cells, inner, cell, top_mat, false);
                if level <= 2 && z_top > 1 && d2 * 2 <= hub_r2 {
                    put_far_cell(
                        cells,
                        [cell[0], cell[1], z_top - 1],
                        rows.frond_shade,
                        false,
                    );
                }
            }
        }
    }

    let arms = if spec.fronds <= 10 {
        6usize
    } else {
        match level {
            1 => 14,
            2 => 8,
            _ => 6,
        }
    };
    let arm_len = (spec.frond_len / e).max(hub_r + 1);
    let droop_div = (44 * 256 / spec.droop_scale_q8).max(18);
    for k in 0..arms {
        let ang = spec.az_offset.wrapping_add(((k * 64) / arms) as u8) & 63;
        let dir = dir64(ang);
        let perp = [-dir[1], dir[0]];
        let mut ap = [apex_c[0], apex_c[1], apex_c[2] + 1];
        let rise_q8 = if k.is_multiple_of(2) { 196 } else { 112 };
        for step in 1..=arm_len {
            let s_vox = step * e;
            let dz_vox = ((s_vox * rise_q8) >> 8) - (s_vox * s_vox) / droop_div;
            let rx = apex_c[0] + (((i64::from(dir[0]) * i64::from(step)) + 2048) >> 12) as i32;
            let ry = apex_c[1] + (((i64::from(dir[1]) * i64::from(step)) + 2048) >> 12) as i32;
            let rz = (apex_c[2] + 1 + dz_vox.div_euclid(e)).max(1);
            let mat = if step * 3 <= arm_len * 2 && k.is_multiple_of(2) {
                rows.frond_sun
            } else {
                rows.frond_shade
            };
            connect6_far(cells, ap, [rx, ry, rz], mat, false);
            if level == 1 && step >= 3 && step < arm_len {
                let spread = if step * 2 < arm_len { 2 } else { 1 };
                for side in [-1i32, 1] {
                    let mut lp = [rx, ry, rz];
                    for w in 1..=spread {
                        let lx =
                            rx + (((i64::from(perp[0] * side) * i64::from(w)) + 2048) >> 12) as i32;
                        let ly =
                            ry + (((i64::from(perp[1] * side) * i64::from(w)) + 2048) >> 12) as i32;
                        let lz = (rz - w).max(1);
                        connect6_far(cells, lp, [lx, ly, lz], rows.frond_shade, false);
                        lp = [lx, ly, lz];
                    }
                }
            } else if level == 2 && step >= 2 && step < arm_len && rz > 1 {
                put_far_cell(cells, [rx, ry, rz - 1], rows.frond_shade, false);
            }
            ap = [rx, ry, rz];
        }
    }
}

fn rasterize_crownshaft(
    spec: &PalmSpec,
    apex: [i32; 2],
    apex_z: i32,
    rows: PalmRows,
    put: &mut impl FnMut(i32, i32, i32, MaterialId, bool),
) {
    for dz in -5i32..=4 {
        let mat = if dz >= 1 { rows.frond_shade } else { spec.bark };
        let r2 = if dz.abs() <= 2 { 6 } else { 4 };
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                if dx * dx + dy * dy <= r2 {
                    put(apex[0] + dx, apex[1] + dy, (apex_z + dz).max(4), mat, true);
                }
            }
        }
    }
    for c in 0..6u8 {
        let cd = dir64(spec.az_offset.wrapping_add(c * 10 + 3));
        let cx = apex[0] + (((i64::from(cd[0]) * 3) + 2048) >> 12) as i32;
        let cy = apex[1] + (((i64::from(cd[1]) * 3) + 2048) >> 12) as i32;
        for dz in -4..=-2 {
            for dy in 0..=1 {
                for dx in 0..=1 {
                    put(cx + dx, cy + dy, (apex_z + dz).max(4), spec.bark, true);
                }
            }
        }
    }
}

fn rasterize_live_fronds(
    spec: &PalmSpec,
    apex: [i32; 2],
    apex_z: i32,
    rows: PalmRows,
    put: &mut impl FnMut(i32, i32, i32, MaterialId, bool),
) {
    for f in 0..spec.fronds {
        let whorl = f % 3;
        let ang = spec.az_offset.wrapping_add(((f * 64) / spec.fronds) as u8) & 63;
        let dir = dir64(ang);
        let perp = [-dir[1], dir[0]];
        let (len, rise_q8, base_div, z_off) = match whorl {
            0 => (spec.frond_len - 7, 255, 58, 3),
            1 => (spec.frond_len + 2, 152, 46, 1),
            _ => (spec.frond_len, 62, 36, -1),
        };
        let droop_div = (base_div * 256 / spec.droop_scale_q8).max(18);
        for s in 1..=len {
            let rx = apex[0] + (((i64::from(dir[0]) * i64::from(s)) + 2048) >> 12) as i32;
            let ry = apex[1] + (((i64::from(dir[1]) * i64::from(s)) + 2048) >> 12) as i32;
            let rz = (apex_z + z_off + ((s * rise_q8) >> 8) - (s * s) / droop_div).max(4);
            let rib_mat = if whorl == 0 || (whorl == 1 && s < (len * 3) / 4) {
                rows.frond_sun
            } else {
                rows.frond_shade
            };
            put(rx, ry, rz, rib_mat, true);
            if s <= len / 3 {
                put(rx, ry, (rz - 1).max(4), rows.frond_shade, false);
            }
            if s >= 5 && s < len && (s % 2 == 0) {
                let env = (s.min(len - s) * 2).min(len);
                let max_leaf = if whorl == 0 { 11 } else { 14 };
                let leaf_len = ((env * max_leaf) / len.max(1)).clamp(3, max_leaf);
                let leaf_mat = if whorl == 0 || (whorl == 1 && s < (len * 2) / 3) {
                    rows.frond_sun
                } else {
                    rows.frond_shade
                };
                for side in [-1i32, 1] {
                    for w in 1..=leaf_len {
                        let lx = rx
                            + (((i64::from(perp[0] * side) * i64::from(w)) + 2048) >> 12) as i32
                            + (((i64::from(dir[0]) * i64::from((w * 3) / 5)) + 2048) >> 12) as i32;
                        let ly = ry
                            + (((i64::from(perp[1] * side) * i64::from(w)) + 2048) >> 12) as i32
                            + (((i64::from(dir[1]) * i64::from((w * 3) / 5)) + 2048) >> 12) as i32;
                        let lz = (rz - (w * 3) / 5 - (w * w) / 22).max(4);
                        let m = if w > (leaf_len * 2) / 3 && whorl != 0 {
                            rows.frond_shade
                        } else {
                            leaf_mat
                        };
                        put(lx, ly, lz, m, false);
                        if w >= 3 && w <= leaf_len - 2 {
                            put(lx, ly, (lz - 1).max(4), rows.frond_shade, false);
                        }
                    }
                }
            }
        }
    }
}

/// Stamps `3..=5` dry brown hanging skirt fronds tucked directly beneath the green palm crown,
/// clamped strictly to `z >= 4` so terrestrial atoll palms never dip near `SEA_LEVEL_Z`.
fn rasterize_dry_skirt(
    spec: &PalmSpec,
    apex: [i32; 2],
    apex_z: i32,
    rows: PalmRows,
    put: &mut impl FnMut(i32, i32, i32, MaterialId, bool),
) {
    let count = spec.dry_skirt.clamp(3, 5);
    let len = (spec.frond_len * 2 / 3).clamp(16, 36);
    for k in 0..count {
        let ang = spec.az_offset.wrapping_add(((k * 64) / count + 5) as u8) & 63;
        let dir = dir64(ang);
        let perp = [-dir[1], dir[0]];
        for s in 1..=len {
            // Steeply hanging dry skirt hugging the upper trunk beneath the crownshaft.
            let reach = (s * 42) / 100 + 2;
            let drop = (s * 88) / 100 + (s * s) / 48;
            let rx = apex[0] + (((i64::from(dir[0]) * i64::from(reach)) + 2048) >> 12) as i32;
            let ry = apex[1] + (((i64::from(dir[1]) * i64::from(reach)) + 2048) >> 12) as i32;
            let rz = (apex_z - 3 - drop).max(4);
            put(rx, ry, rz, rows.dry_frond, false);
            if s >= 4 && s < len - 2 && (s % 2 == 0) {
                let lw = ((s.min(len - s) * 8) / len.max(1)).clamp(2, 5);
                for side in [-1i32, 1] {
                    for w in 1..=lw {
                        let lx =
                            rx + (((i64::from(perp[0] * side) * i64::from(w)) + 2048) >> 12) as i32;
                        let ly =
                            ry + (((i64::from(perp[1] * side) * i64::from(w)) + 2048) >> 12) as i32;
                        let lz = (rz - w).max(4);
                        put(lx, ly, lz, rows.dry_frond, false);
                    }
                }
            }
        }
    }
}

/// Toppled horizontal coconut palm windthrow with basal fibrous root-ball disc (`Habit::Uprooted`).
fn rasterize_uprooted_palm(spec: &PalmSpec, rows: PalmRows) -> (Prefab, [i32; 3]) {
    let len = (spec.trunk_h * 3 / 4).clamp(64, 180);
    let dim_x = (len + 28) as usize;
    let dim_y = 32usize;
    let dim_z = 26usize;
    let oy = 16i32;
    let ox = 10i32;
    let mut grid: Vec<Option<MaterialId>> = vec![None; dim_x * dim_y * dim_z];
    let mut put = |x: i32, y: i32, z: i32, m: MaterialId| {
        if x >= 0
            && (x as usize) < dim_x
            && y >= 0
            && (y as usize) < dim_y
            && z >= 0
            && (z as usize) < dim_z
        {
            grid[x as usize + dim_x * (y as usize + dim_y * z as usize)] = Some(m);
        }
    };
    // Basal fibrous root ball disc at `x = ox`.
    for dz in 0..=10i32 {
        for dy in -6..=6i32 {
            if dy * dy + (dz - 5) * (dz - 5) <= 32 {
                put(ox - 1, oy + dy, dz, spec.bark);
                put(ox, oy + dy, dz, spec.bark);
            }
        }
    }
    // Fallen curved bole along `+x` resting at `z >= 2`.
    for s in 0..=len {
        let zc = 3 + ((s * 6) / len.max(1));
        let r = if s < 14 { 3 } else { 2 };
        for dz in -r..=r {
            for dy in -r..=r {
                if dy * dy + dz * dz <= r * r + 1 {
                    put(ox + s, oy + dy, (zc + dz).max(2), spec.bark);
                }
            }
        }
    }
    // Fallen frond plume resting at the tip (`x = ox + len`).
    for f in 0..8usize {
        let dy_s = ((f as i32) - 4) * 2;
        for step in 1..=18i32 {
            let fx = ox + len + (step * 3 / 4);
            let fy = oy + dy_s * step / 12;
            let fz = (7 + (step / 4) - (step * step) / 60).max(2);
            let m = if f.is_multiple_of(3) {
                rows.dry_frond
            } else {
                rows.frond_shade
            };
            put(fx, fy, fz, m);
        }
    }
    let prefab = Prefab::from_fn([dim_x as u32, dim_y as u32, dim_z as u32], |l| {
        grid[l[0] as usize + dim_x * (l[1] as usize + dim_y * l[2] as usize)]
    });
    let low = lowest_z(&prefab);
    (prefab, [ox, oy, low - 1])
}

/// Grows one lush `1.5–3.4 m` multi-lobed coastal littoral shrub thicket (`z >= 0`, anchored at
/// `local z = 2`).
pub fn grow_littoral_scrub(seed: u64, variant: usize, rows: PalmRows) -> GrownPalm {
    let s = mix64(seed ^ SCRUB_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };

    const HEIGHTS: [i32; 6] = [15, 18, 21, 24, 28, 32];
    const HALF_WS: [i32; 6] = [17, 19, 21, 23, 25, 26];
    let idx = variant % 6;
    let h = HEIGHTS[idx];
    let half_w = HALF_WS[idx];
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = (h + 3) as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];

    let lobes: [[i32; 4]; 7] = [
        [0, 0, (half_w * 6) / 10, h],
        [
            pick(1, -half_w / 2, -half_w / 4),
            pick(2, -half_w / 3, half_w / 3),
            (half_w * 5) / 10,
            (h * 4) / 5,
        ],
        [
            pick(3, half_w / 4, half_w / 2),
            pick(4, -half_w / 3, half_w / 3),
            (half_w * 5) / 10,
            (h * 3) / 4,
        ],
        [
            pick(5, -half_w / 3, half_w / 3),
            pick(6, half_w / 4, half_w / 2),
            (half_w * 5) / 11,
            (h * 7) / 10,
        ],
        [
            pick(7, -half_w / 3, half_w / 3),
            pick(8, -half_w / 2, -half_w / 4),
            (half_w * 5) / 11,
            (h * 7) / 10,
        ],
        [
            pick(9, -half_w / 2, -half_w / 5),
            pick(10, -half_w / 2, -half_w / 5),
            (half_w * 4) / 10,
            (h * 3) / 5,
        ],
        [
            pick(11, half_w / 5, half_w / 2),
            pick(12, half_w / 5, half_w / 2),
            (half_w * 4) / 10,
            (h * 3) / 5,
        ],
    ];

    for &[cx, cy, r_xy, lh] in &lobes {
        let r_xy = r_xy.max(5);
        let hz = lh.max(6);
        for z in 0..=lh {
            for dy in -r_xy - 1..=r_xy + 1 {
                for dx in -r_xy - 1..=r_xy + 1 {
                    let gx = cx + dx;
                    let gy = cy + dy;
                    if gx.abs() > half_w || gy.abs() > half_w {
                        continue;
                    }
                    let jitter = ((hash3(s, [gx, gy, z]) & 95) as i32) - 34;
                    let q = (dx * dx * 256) / (r_xy * r_xy)
                        + (dy * dy * 256) / (r_xy * r_xy)
                        + (z * z * 256) / (hz * hz);
                    if q + jitter <= 252 {
                        let mat = if z <= 2 && gx.abs() + gy.abs() <= 4 {
                            rows.palm_bark
                        } else if z >= lh - 3 && ((hash3(s, [gy, gx, z + 7]) & 3) != 0) {
                            rows.frond_sun
                        } else if z <= lh / 3 && ((hash3(s, [gx, gy, z + 3]) & 1) == 0) {
                            rows.frond_shade
                        } else {
                            rows.scrub
                        };
                        let cell_idx = (half_w + gx) as usize
                            + dim_xy * ((half_w + gy) as usize + dim_xy * (z as usize));
                        cells[cell_idx] = Some(mat);
                    }
                }
            }
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    let anchor = [half_w, half_w, 2];
    let item = Item::new(Arc::new(prefab.clone()), anchor, 3).with_far(MipRule::AnySolid);
    GrownPalm {
        item,
        prefab,
        anchor,
        spec_hash: s,
    }
}
