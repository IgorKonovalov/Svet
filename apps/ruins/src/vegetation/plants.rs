//! Deterministic prefab builders for the canyon's flora (`TREES`, `RIPARIAN`, `SCRUB`):
//! stunted Colorado pinyon pines, twisted canyon junipers, lakeside reed/rush clumps, bushy
//! multi-stemmed desert-willow/tamarisk shrubs, spiky agave/yucca rosettes and desert
//! sagebrush cushions. Pure integer and fixed-point math throughout.

use std::sync::Arc;

use svet_world::fixed::{FIXED_HALF, FIXED_ONE};
use svet_world::grow::{
    Ellipsoid, Envelope, GrowSettings, Pipe, Revolved, Shell, TipBlobs, Union, colonize, rasterize,
};
use svet_world::hash::{hash3, mix64};
use svet_world::plant::Item;
use svet_world::{MaterialId, Prefab};

use super::{FAR_RULE, TREE_FOOTING};
use crate::Rows;

const PINYON_SALT: u64 = 0x5E6E_0100_0000_0001;
const JUNIPER_SALT: u64 = 0x5E6E_0200_0000_0001;
const REED_SALT: u64 = 0x5E6E_0300_0000_0001;
const WILLOW_SALT: u64 = 0x5E6E_0400_0000_0001;
const AGAVE_SALT: u64 = 0x5E6E_0500_0000_0001;
const SAGE_SALT: u64 = 0x5E6E_0600_0000_0001;

/// cos and sin of `k` sixteenths of a turn, in thousandths.
const COS16: [i32; 16] = [
    1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383, 0, 383, 707, 924,
];

fn dir16(k: u64) -> [i32; 2] {
    let k = (k % 16) as usize;
    [COS16[k], COS16[(k + 12) % 16]]
}

/// The lowest local z a voxel of `p` lies at.
pub(super) fn lowest(p: &Prefab) -> i32 {
    let s = p.size().map(|v| v as i32);
    (0..s[2])
        .find(|&z| (0..s[1]).any(|y| (0..s[0]).any(|x| p.get([x, y, z]).is_some())))
        .unwrap_or(0)
}

/// Wraps a prefab into a footing [`Item`] anchored one voxel below its lowest voxel on the
/// given `[ax, ay]` column, pre-warming footing and far-copy caches.
fn footing_item(prefab: Prefab, ax: i32, ay: i32, weight: u16, footing: u8) -> Item {
    let z = lowest(&prefab) - 1;
    let item = Item::new(Arc::new(prefab), [ax, ay, z], weight)
        .with_footing(footing)
        .with_far(FAR_RULE);
    let _ = item.fill_columns();
    let _ = item.far_fill_columns();
    item
}

/// Grows one stunted Colorado pinyon pine variant (`43-62` voxels tall): visible leaning `bark`
/// trunk and boughs under irregular scalloped `Revolved` + offset-bough needle tiers (`pine`).
pub(super) fn grow_pinyon(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ PINYON_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let target_top = 44 + (variant as i32 * 5) + pick(0, 0, 4);
    let from = pick(1, 15, 19);
    let radius = pick(2, 14, 19);
    let lean_mag = pick(3, 3, 7);
    let d = dir16(h(4));
    let (ox, oy) = (d[0] * lean_mag / 1000, d[1] * lean_mag / 1000);

    let tiers = 3 + (variant % 2) as i32;
    let mut radii = Vec::with_capacity((tiers * 3 + 2) as usize);
    for t in 0..tiers {
        let w = radius * (tiers - t + 1) / (tiers + 1);
        let wide = (w + pick(10 + t, -1, 1)).max(4);
        let pinch = (wide * 70 / 100).max(3);
        radii.push(wide as u16);
        radii.push((wide * 88 / 100).max(3) as u16);
        radii.push(pinch as u16);
    }
    radii.push(4);
    radii.push(0);

    let rev_h = (target_top - from).max(20) as u32;
    let mut parts: Vec<Box<dyn Envelope>> = vec![Box::new(Shell {
        outer: Revolved {
            base: [ox, oy, from],
            height: rev_h,
            radii,
        },
        core: 80,
    })];
    for b in 0..2 {
        let bd = dir16(h(20 + b) + (b as u64) * 7);
        let reach = radius * (5 + b) / 10;
        let bz = from + (rev_h as i32) * (1 + b) / 3 + pick(30 + b, -2, 2);
        let br = (radius * 46 / 100).clamp(6, 9) as u32;
        parts.push(Box::new(Ellipsoid {
            center: [ox + bd[0] * reach / 1000, oy + bd[1] * reach / 1000, bz],
            radii: [br, br, 5],
        }));
    }
    let env = Union(parts);
    let tropism = [
        i64::from(d[0]) * FIXED_ONE / 12_000,
        i64::from(d[1]) * FIXED_ONE / 12_000,
        i64::from(pick(5, 50, 140)) * FIXED_ONE / 1024,
    ];
    let mut skel = colonize(
        s,
        &env,
        GrowSettings {
            root: [0, 0, 0],
            points: 460,
            influence: 14,
            kill: 3,
            step: 2 * FIXED_ONE,
            rounds: 160,
            tropism,
        },
    );
    skel.radii(Pipe { tip: FIXED_HALF });
    skel.cap_root(i64::from(pick(6, 448, 560)));
    let tips = TipBlobs {
        seed: s,
        radii: [4, 4, 3],
        roughness: 52,
        material: rows.pine,
    };
    let g = rasterize(&skel, rows.bark, Some(tips));
    footing_item(g.prefab, g.root[0], g.root[1], 3, TREE_FOOTING)
}

/// Grows one twisted Utah / canyon juniper variant (`30-46` voxels tall): strongly leaning
/// gnarled `bark` trunk splitting into asymmetric multi-lobed `foliage` pads.
pub(super) fn grow_juniper(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ JUNIPER_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let target_top = 29 + (variant as i32 * 3) + pick(0, 0, 4);
    let from = pick(1, 14, 16);
    let radius = pick(2, 13, 18);
    let lean_mag = pick(3, 5, 10);
    let d = dir16(h(4));
    let (ox, oy) = (d[0] * lean_mag / 1000, d[1] * lean_mag / 1000);

    let lobe_count = 3 + (variant % 2);
    let span = (target_top - from).max(12);
    let mut lobes: Vec<Box<dyn Envelope>> = Vec::with_capacity(lobe_count + 1);
    for i in 0..lobe_count {
        let a = dir16((i as u64) * 16 / (lobe_count as u64) + (h(10 + i as i32) & 3));
        let ring = radius * pick(20 + i as i32, 35, 58) / 100;
        let rz = pick(30 + i as i32, 4, 6);
        let cz =
            (from + rz + (span - 2 * rz).max(2) * (i as i32) / (lobe_count as i32)).max(from + rz);
        let rx = (radius * pick(40 + i as i32, 48, 66) / 100).clamp(6, 11) as u32;
        let ry = (radius * pick(50 + i as i32, 46, 64) / 100).clamp(6, 11) as u32;
        lobes.push(Box::new(Ellipsoid {
            center: [ox + a[0] * ring / 1000, oy + a[1] * ring / 1000, cz],
            radii: [rx, ry, rz as u32],
        }));
    }
    lobes.push(Box::new(Ellipsoid {
        center: [ox, oy, (target_top - 4).max(from + 5)],
        radii: [
            (radius * 54 / 100).clamp(6, 10) as u32,
            (radius * 48 / 100).clamp(5, 9) as u32,
            5,
        ],
    }));

    let env = Shell {
        outer: Union(lobes),
        core: 76,
    };
    let tropism = [
        i64::from(d[0]) * FIXED_ONE / 7_500,
        i64::from(d[1]) * FIXED_ONE / 7_500,
        i64::from(pick(5, -70, 50)) * FIXED_ONE / 1024,
    ];
    let mut skel = colonize(
        s,
        &env,
        GrowSettings {
            root: [0, 0, 0],
            points: 360,
            influence: 13,
            kill: 3,
            step: 2 * FIXED_ONE,
            rounds: 150,
            tropism,
        },
    );
    skel.radii(Pipe { tip: FIXED_HALF });
    skel.cap_root(i64::from(pick(6, 384, 512)));

    let blob_radii = if variant.is_multiple_of(2) {
        [3, 4, 3]
    } else {
        [4, 3, 2]
    };
    let tips = TipBlobs {
        seed: s,
        radii: blob_radii,
        roughness: 56,
        material: rows.foliage,
    };
    let g = rasterize(&skel, rows.bark, Some(tips));
    footing_item(g.prefab, g.root[0], g.root[1], 2, TREE_FOOTING)
}

/// Builds a multi-stalk lakeside reed / cattail rush clump (`12-22` voxels tall) in pure integer
/// math: arching `reed` stalks, short `foliage` basal blades and `flower` seed plumes on tall tips.
pub(super) fn build_reed_clump(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ REED_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let max_h = (14 + (variant as i32 * 2) + pick(0, 0, 2)).clamp(12, 22);
    let stalks = pick(1, 14, 18);
    let half_w = 5i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = max_h as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];
    let mut put = |x: i32, y: i32, z: i32, m: MaterialId| {
        if (0..dim_xy as i32).contains(&x)
            && (0..dim_xy as i32).contains(&y)
            && (0..dim_z as i32).contains(&z)
        {
            let i = x as usize + dim_xy * (y as usize + dim_xy * z as usize);
            cells[i] = Some(m);
        }
    };

    // Lush basal foliage sedge blades hugging the wet sand edge.
    let blades = pick(2, 9, 13);
    for b in 0..blades {
        let a = dir16(h(10 + b));
        let r0 = pick(20 + b, 1, 2);
        let bh = pick(30 + b, 4, 7);
        let bx0 = half_w + a[0] * r0 / 1000;
        let by0 = half_w + a[1] * r0 / 1000;
        for z in 0..bh {
            let bend = z * 2 / bh.max(1);
            put(
                bx0 + a[0] * bend / 1000,
                by0 + a[1] * bend / 1000,
                z,
                rows.foliage,
            );
        }
    }

    // Tall vertical-to-arching reed stalks with cattail/seed tips on the tallest stalks.
    for i in 0..stalks {
        let a = dir16((i as u64) * 16 / (stalks as u64) + (h(40 + i) & 3));
        let base_r = if i < 4 {
            pick(50 + i, 0, 1)
        } else {
            pick(50 + i, 1, 2)
        };
        let sh = if i == 0 {
            max_h
        } else {
            pick(60 + i, (max_h - 6).max(8), max_h)
        };
        let lean = pick(70 + i, 1, 3);
        let sx0 = half_w + a[0] * base_r / 1000;
        let sy0 = half_w + a[1] * base_r / 1000;
        let has_plume = i < 6 && sh >= max_h - 3;
        for z in 0..sh {
            let shift = lean * z * z / (sh * sh).max(1);
            let x = sx0 + a[0] * shift / 1000;
            let y = sy0 + a[1] * shift / 1000;
            let m = if has_plume && z >= sh - 2 {
                rows.flower
            } else {
                rows.reed
            };
            put(x, y, z, m);
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    footing_item(prefab, half_w, half_w, 3, 2)
}

/// Grows one bushy multi-stemmed lakeside desert-willow / tamarisk shrub (`16-28` voxels tall):
/// low-branching slender `bark` stems bursting into broad feathery `foliage` sprays.
pub(super) fn grow_riparian_shrub(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ WILLOW_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let target_top = 15 + (variant as i32 * 3) + pick(0, 0, 2);
    let from = 6;
    let radius = pick(2, 10, 14);
    let lobe_count = 4 + (variant % 2);
    let mut lobes: Vec<Box<dyn Envelope>> = Vec::with_capacity(lobe_count + 1);
    for i in 0..lobe_count {
        let a = dir16((i as u64) * 16 / (lobe_count as u64) + (h(10 + i as i32) & 3));
        let ring = radius * pick(20 + i as i32, 35, 65) / 100;
        let rz = pick(50 + i as i32, 4, 6);
        let cz = pick(
            30 + i as i32,
            from + rz - 1,
            (target_top - 3).max(from + rz),
        );
        let rxy = (radius * pick(40 + i as i32, 46, 62) / 100).clamp(5, 8) as u32;
        lobes.push(Box::new(Ellipsoid {
            center: [a[0] * ring / 1000, a[1] * ring / 1000, cz],
            radii: [rxy, rxy, rz as u32],
        }));
    }
    lobes.push(Box::new(Ellipsoid {
        center: [0, 0, (from + target_top) / 2],
        radii: [
            (radius * 58 / 100).clamp(5, 8) as u32,
            (radius * 58 / 100).clamp(5, 8) as u32,
            5,
        ],
    }));
    let env = Union(lobes);
    let mut skel = colonize(
        s,
        &env,
        GrowSettings {
            root: [0, 0, 0],
            points: 240,
            influence: 8,
            kill: 2,
            step: 3 * FIXED_HALF,
            rounds: 110,
            tropism: [0, 0, i64::from(pick(5, -80, 20)) * FIXED_ONE / 1024],
        },
    );
    skel.radii(Pipe { tip: FIXED_HALF });
    skel.cap_root(FIXED_ONE);
    let tips = TipBlobs {
        seed: s,
        radii: [3, 3, 2],
        roughness: 54,
        material: rows.foliage,
    };
    let g = rasterize(&skel, rows.bark, Some(tips));
    footing_item(g.prefab, g.root[0], g.root[1], 3, 3)
}

/// Builds a spiky integer-line desert agave / yucca rosette (`7-16` voxels tall): radiating
/// sword-like `reed` / `foliage` leaves around a tight basal core, with a central `flower`
/// bloom stalk on selected variants.
pub(super) fn build_agave(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ AGAVE_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let has_stalk = variant != 1;
    let stalk_h = if has_stalk {
        13 + (variant as i32) + pick(0, 0, 1)
    } else {
        8 + pick(0, 0, 2)
    };
    let half_w = 7i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = stalk_h.clamp(7, 16) as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];
    let mut put = |x: i32, y: i32, z: i32, m: MaterialId| {
        if (0..dim_xy as i32).contains(&x)
            && (0..dim_xy as i32).contains(&y)
            && (0..dim_z as i32).contains(&z)
        {
            let i = x as usize + dim_xy * (y as usize + dim_xy * z as usize);
            cells[i] = Some(m);
        }
    };

    let blade_mat = if variant == 0 {
        rows.reed
    } else {
        rows.foliage
    };
    let tip_mat = if variant == 0 {
        rows.foliage
    } else {
        rows.reed
    };

    // Compact basal core (`z = 0..=1`, within footing depth 2 -> clean base fill).
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx * dx + dy * dy <= 1 {
                put(half_w + dx, half_w + dy, 0, blade_mat);
                put(half_w + dx, half_w + dy, 1, blade_mat);
            }
        }
    }

    // Two rings of spiky integer-line sword blades lifting clear of the footing band (`z >= 2`).
    for (ring, (count, len_lo, len_hi, lift_lo, lift_hi)) in
        [(8, 5, 7, 3, 5), (6, 4, 6, 5, 7)].into_iter().enumerate()
    {
        for i in 0..count {
            let ang = ((i as u64) * 16 / (count as u64) + (ring as u64) * 2 + (h(10 + i) & 1)) % 16;
            let a = dir16(ang);
            let len = pick(20 + ring as i32 * 16 + i, len_lo, len_hi);
            let lift = pick(40 + ring as i32 * 16 + i, lift_lo, lift_hi);
            for step in 1..=len {
                let x = half_w + (a[0] * step + 500 * a[0].signum()) / 1000;
                let y = half_w + (a[1] * step + 500 * a[1].signum()) / 1000;
                let z = (2 + (lift - 1) * step / len).min(dim_z as i32 - 1);
                let m = if step == len { tip_mat } else { blade_mat };
                put(x, y, z, m);
            }
        }
    }

    if has_stalk {
        let top = dim_z as i32;
        for z in 0..top {
            let m = if z >= top - 3 { rows.flower } else { rows.reed };
            put(half_w, half_w, z, m);
        }
        for &[dx, dy, dz] in &[[1, 0, -2], [-1, 0, -2], [0, 1, -3], [0, -1, -3]] {
            put(half_w + dx, half_w + dy, top + dz, rows.flower);
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    footing_item(prefab, half_w, half_w, 2, 2)
}

/// Grows one compact desert sagebrush cushion (`7-12` voxels tall): low bushy dusty-olive
/// `moss` / `pine` foliage starting close over gnarled basal `bark` twigs.
pub(super) fn grow_sagebrush(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ SAGE_SALT ^ variant as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, lo: i32, hi: i32| lo + (h(k) % (hi - lo + 1) as u64) as i32;

    let rx = pick(0, 5, 7) as u32;
    let ry = pick(1, 5, 7) as u32;
    let rz = pick(2, 2, 3) as u32;
    let cz = pick(3, 5, 6);
    let env = Ellipsoid {
        center: [pick(4, -1, 1), pick(5, -1, 1), cz],
        radii: [rx, ry, rz],
    };
    let mut skel = colonize(
        s,
        &env,
        GrowSettings {
            root: [0, 0, 0],
            points: 130,
            influence: 6,
            kill: 2,
            step: FIXED_ONE,
            rounds: 70,
            tropism: [0, 0, -FIXED_ONE / 12],
        },
    );
    skel.radii(Pipe { tip: FIXED_HALF });
    skel.cap_root(FIXED_ONE);
    let leaf = if variant == 1 { rows.pine } else { rows.moss };
    let tips = TipBlobs {
        seed: s,
        radii: [2, 2, 2],
        roughness: 50,
        material: leaf,
    };
    let g = rasterize(&skel, rows.bark, Some(tips));
    footing_item(g.prefab, g.root[0], g.root[1], 2, 2)
}
