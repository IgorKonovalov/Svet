//! Woodland and landmark fungal builders: gilled toadstools, overlapping shelf brackets,
//! recursive bowed binary coral clubs, 3/5-harmonic wavy-rimmed goblet cups and `20–40 m`
//! (`200..=400`-voxel) night-spotted giant mushrooms (ADR-0141, Plan 0200).
//!
//! Pure integer math (`0` floats, `0` `HashMap`). Giant mushrooms evaluate closed-form
//! [`svet_world::shape::vessel`] profiles into [`SparseBricks`] in a few milliseconds and place
//! coherent bioluminescent spot clusters strictly within `<= 4.5 %` of cap+gill surface voxels
//! so `svet-render`'s emitter bake drains quickly without salt-and-pepper noise.

use std::sync::Arc;

use svet_world::fixed::isqrt;
use svet_world::grow::SparseBricks;
use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::Item;
use svet_world::shape::vessel::{VesselRing, VesselSpec, paint_vessel};
use svet_world::{MaterialId, Prefab};

use crate::{TRIG_ONE, dir256, pick_range};

const GOLDEN_256: i32 = 98;
const TOADSTOOL_SALT: u64 = 0xF046_1000_0000_0001;
const SHELF_SALT: u64 = 0xF046_2000_0000_0002;
const CORAL_CLUB_SALT: u64 = 0xF046_3000_0000_0003;
const CUP_SALT: u64 = 0xF046_4000_0000_0004;
const GIANT_SALT: u64 = 0xF046_5000_0000_0005;

/// Material rows required by fungal builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FungusRows {
    /// Mushroom cap upper skin.
    pub cap: MaterialId,
    /// Distinct underside radial gill lamellae / pore surface.
    pub gill: MaterialId,
    /// Pale fibrous stalk / stipe.
    pub stalk: MaterialId,
    /// Shelf bracket woody top surface.
    pub bracket: MaterialId,
    /// Coral / antler club warm body.
    pub coral: MaterialId,
    /// Goblet / elf cup outer & inner wall.
    pub cup: MaterialId,
    /// Night-emissive bioluminescent spot row (sparse coherent clusters).
    pub glow: MaterialId,
}

/// Woodland and landmark fungal archetypes (Plan 0200).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FungusForm {
    /// Stalk + convex/dimpled cap + distinct radial underside gill material + optional spots.
    GilledCap,
    /// Overlapping semicircular shelf brackets for dead snags, logs and damp cliff faces.
    ShelfCluster,
    /// Recursive bowed binary coral/antler clubs from one basal holdfast.
    CoralClub,
    /// Short foot flaring into a 3/5-harmonic wavy-rimmed goblet/elf cup.
    GobletCup,
    /// Landmark `20–40 m` (`200..=400` voxels) gilled giant mushroom with sparse emissive spots.
    GiantMushroom,
}

/// Optional live-inspector knob overrides for fungal builds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FungusOverrides {
    /// Override total height in voxels.
    pub height: Option<u32>,
    /// Override cap / cluster radius in voxels.
    pub radius: Option<u32>,
    /// Override cluster count / bracket count / coral fork count.
    pub count: Option<u32>,
    /// Override lateral stalk lean in voxels.
    pub lean_vox: Option<i32>,
    /// Enable night-emissive bioluminescent spots (`true` on giant mushrooms and grove fungi).
    pub emissive_spots: bool,
}

/// Output of growing one fungal specimen.
#[derive(Clone, Debug)]
pub struct GrownFungus {
    /// Plantable [`Item`] with footing and L1..L3 `MipRule::Half` far copies.
    pub item: Item,
    /// Rasterised prefab resting flush at local `z = 0`.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates.
    pub anchor: [i32; 3],
    /// Deterministic recipe hash.
    pub spec_hash: u64,
}

/// Grows one fungal specimen with L1..L3 far copies.
pub fn grow_fungus(
    form: FungusForm,
    seed: u64,
    variant: usize,
    rows: FungusRows,
    ov: FungusOverrides,
) -> GrownFungus {
    grow_fungus_opts(form, seed, variant, rows, ov, true)
}

/// Like [`grow_fungus`] but skips L1..L3 far copies for live `Specimens` stage tuning.
pub fn grow_fungus_near(
    form: FungusForm,
    seed: u64,
    variant: usize,
    rows: FungusRows,
    ov: FungusOverrides,
) -> GrownFungus {
    grow_fungus_opts(form, seed, variant, rows, ov, false)
}

fn grow_fungus_opts(
    form: FungusForm,
    seed: u64,
    variant: usize,
    rows: FungusRows,
    ov: FungusOverrides,
    with_far: bool,
) -> GrownFungus {
    match form {
        FungusForm::GilledCap => build_gilled_toadstool(seed, variant, rows, ov, with_far),
        FungusForm::ShelfCluster => build_shelf_cluster(seed, variant, rows, ov, with_far),
        FungusForm::CoralClub => build_coral_club(seed, variant, rows, ov, with_far),
        FungusForm::GobletCup => build_goblet_cup(seed, variant, rows, ov, with_far),
        FungusForm::GiantMushroom => build_giant_mushroom(seed, variant, rows, ov, with_far),
    }
}

/// Woodland gilled toadstool cluster (`1` hero + `1..=2` smaller satellites) with distinct
/// stalk, underside gill and cap materials plus optional bioluminescent cap flecks.
fn build_gilled_toadstool(
    seed: u64,
    variant: usize,
    rows: FungusRows,
    ov: FungusOverrides,
    with_far: bool,
) -> GrownFungus {
    let s = mix64(seed ^ TOADSTOOL_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    let hero_h = ov
        .height
        .map_or(11 + (variant as i32 % 4) * 2 + pick(0, 0, 2), |h| {
            h.clamp(7, 32) as i32
        });
    let hero_r = ov
        .radius
        .map_or(5 + (variant as i32 % 3) * 2 + pick(1, 0, 1), |r| {
            r.clamp(3, 18) as i32
        });
    let members = ov
        .count
        .map_or(2 + (variant % 2) as i32, |c| c.clamp(1, 4) as i32);
    let lean = ov.lean_vox.unwrap_or(2).clamp(0, 10);

    let pad = hero_r * 2 + lean + 8;
    let lo = [-pad, -pad, 0];
    let box_sz = [
        (2 * pad + 1) as u32,
        (2 * pad + 1) as u32,
        (hero_h + 10) as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    let phase = pick(2, 0, 255);
    for i in 0..members {
        let (ox, oy, h, r) = if i == 0 {
            (0, 0, hero_h, hero_r)
        } else {
            let az = (phase + i * 112 + pick(10 + i, -18, 18)).rem_euclid(256);
            let [fx, fy] = dir256(az);
            let dist = (hero_r * pick(20 + i, 65, 105)) / 100;
            let sh = (hero_h * pick(30 + i, 52, 76) / 100).max(6);
            let sr = (hero_r * pick(40 + i, 56, 78) / 100).max(3);
            (
                ((i64::from(dist) * fx) / TRIG_ONE) as i32,
                ((i64::from(dist) * fy) / TRIG_ONE) as i32,
                sh,
                sr,
            )
        };
        let stalk_r_q8 = ((r * 256) / 4).clamp(256, 3 * 256) as u32;
        let cap_base = ((h * 58) / 100).max(3) as u32;
        let gill_top = (cap_base + (h as u32 / 7).max(1)).min(h as u32 - 2);
        let mid_cap = ((gill_top + h as u32) / 2).max(gill_top + 1);
        let [lx, ly] = dir256((phase + i * 83).rem_euclid(256));
        let lean_q8 = [
            ((i64::from(lean) * 256 * lx) / TRIG_ONE) as i32,
            ((i64::from(lean) * 256 * ly) / TRIG_ONE) as i32,
        ];
        let rings = [
            VesselRing {
                z: 0,
                outer_q8: stalk_r_q8 + 96,
                inner_q8: 0,
                material: rows.stalk,
            },
            VesselRing {
                z: cap_base.saturating_sub(1),
                outer_q8: stalk_r_q8,
                inner_q8: 0,
                material: rows.stalk,
            },
            VesselRing {
                z: cap_base,
                outer_q8: (r as u32) * 256,
                inner_q8: 0,
                material: rows.gill,
            },
            VesselRing {
                z: gill_top,
                outer_q8: (r as u32) * 256 + 64,
                inner_q8: 0,
                material: rows.cap,
            },
            VesselRing {
                z: mid_cap,
                outer_q8: ((r as u32) * 220),
                inner_q8: 0,
                material: rows.cap,
            },
            VesselRing {
                z: h as u32,
                outer_q8: ((r as u32) * 90).max(256),
                inner_q8: 0,
                material: rows.cap,
            },
        ];
        let spec = VesselSpec {
            seed: mix64(s ^ (i as u64 * 137)),
            rings: &rings,
            wave_harmonic: 3,
            wave_amp_q8: ((r as u16) * 18).min(180),
            wave2_harmonic: 5,
            wave2_amp_q8: ((r as u16) * 10).min(110),
            rim_wave_q8: 0,
            lean_q8,
            cap_dimple_q8: if variant % 2 == 1 { 256 } else { 0 },
            inner_material: None,
        };
        paint_vessel(&spec, [ox, oy, 0], &mut sparse);

        // Optional sparse spots on upper cap skin.
        if ov.emissive_spots {
            let cap_cx = ox + (lean_q8[0] >> 8);
            let cap_cy = oy + (lean_q8[1] >> 8);
            let spots = (r / 2).clamp(2, 5);
            for k in 0..spots {
                let az = (phase + k * GOLDEN_256 + i * 41).rem_euclid(256);
                let [sx, sy] = dir256(az);
                let sr = (r * (35 + (k % 3) * 18)) / 100;
                let px = cap_cx + ((i64::from(sr) * sx) / TRIG_ONE) as i32;
                let py = cap_cy + ((i64::from(sr) * sy) / TRIG_ONE) as i32;
                for z in (gill_top as i32 + 1..=h).rev() {
                    if sparse.get([px, py, z]) == Some(rows.cap) {
                        sparse.set([px, py, z], rows.glow);
                        break;
                    }
                }
            }
        }
    }

    finish_fungus(sparse, lo, box_sz, s, with_far, 2)
}

/// Overlapping semicircular shelf brackets for dead snags, fallen logs and damp cliff faces.
fn build_shelf_cluster(
    seed: u64,
    variant: usize,
    rows: FungusRows,
    ov: FungusOverrides,
    with_far: bool,
) -> GrownFungus {
    let s = mix64(seed ^ SHELF_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    let shelves = ov
        .count
        .map_or(4 + (variant % 3) as i32, |c| c.clamp(2, 8) as i32);
    let max_r = ov
        .radius
        .map_or(6 + (variant as i32 % 3) * 2, |r| r.clamp(4, 16) as i32);
    let total_h = ov
        .height
        .map_or((shelves * 3).max(8), |h| h.clamp(6, 28) as i32);

    let pad = max_r + 6;
    let lo = [-pad, -pad, 0];
    let box_sz = [
        (2 * pad + 1) as u32,
        (2 * pad + 1) as u32,
        (total_h + 6) as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    // Compact attachment base column along `y = 0` so the cluster is 6-connected and rests at z=0.
    for z in 0..total_h.saturating_sub(2).max(2) {
        for dx in -2..=2 {
            sparse.set([dx, 0, z], rows.bracket);
        }
    }

    for i in 0..shelves {
        let z0 = if shelves > 1 {
            (i * (total_h - 3).max(2)) / (shelves - 1)
        } else {
            1
        };
        let ox = pick(10 + i, -max_r / 2, max_r / 2);
        let r = (max_r * pick(20 + i, 65, 100) / 100).max(3);
        let phase = pick(30 + i, 0, 255);
        for dy in 0..=r + 1 {
            for dx in -(r + 1)..=(r + 1) {
                let d2 = dx * dx + dy * dy;
                let ang = ((dx * 64) / r.max(1) + phase).rem_euclid(256);
                let wave = (dir256(ang * 4)[0] * 180 / TRIG_ONE) as i32; // wavy outer fan rim
                let eff_r = (r * 256 + wave).max(256);
                if i64::from(d2) * 65536 <= i64::from(eff_r) * i64::from(eff_r) {
                    // Pale pore underside + woody bracket top.
                    let underside = if z0 > 0 { rows.gill } else { rows.bracket };
                    sparse.set([ox + dx, dy, z0], underside);
                    sparse.set([ox + dx, dy, z0 + 1], rows.bracket);
                    if d2 * 4 <= r * r {
                        sparse.set([ox + dx, dy, z0 + 2], rows.bracket);
                    }
                }
            }
        }
    }

    finish_fungus(sparse, lo, box_sz, s, with_far, 2)
}

/// Recursive bowed binary coral / antler clubs radiating from one basal holdfast.
fn build_coral_club(
    seed: u64,
    variant: usize,
    rows: FungusRows,
    ov: FungusOverrides,
    with_far: bool,
) -> GrownFungus {
    let s = mix64(seed ^ CORAL_CLUB_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    let height = ov
        .height
        .map_or(11 + (variant as i32 % 4) * 2, |h| h.clamp(7, 26) as i32);
    let spread = ov
        .radius
        .map_or(7 + (variant as i32 % 3) * 2, |r| r.clamp(4, 18) as i32);
    let primary_stems = ov
        .count
        .map_or(3 + (variant % 3) as i32, |c| c.clamp(2, 6) as i32);

    let pad = spread + 8;
    let lo = [-pad, -pad, 0];
    let box_sz = [
        (2 * pad + 1) as u32,
        (2 * pad + 1) as u32,
        (height + 8) as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    // Basal holdfast disk at `z = 0..=1`.
    for dy in -2..=2 {
        for dx in -2..=2 {
            if dx * dx + dy * dy <= 4 {
                sparse.set([dx, dy, 0], rows.coral);
                if dx * dx + dy * dy <= 2 {
                    sparse.set([dx, dy, 1], rows.coral);
                }
            }
        }
    }

    // Recursive binary antler forks (depth 3).
    struct Branch {
        origin: [i32; 3],
        az: i32,
        len_h: i32,
        len_r: i32,
        depth: u8,
        salt: u64,
    }
    let phase = pick(2, 0, 255);
    let mut stack = Vec::new();
    for i in 0..primary_stems {
        let az = (phase + (i * 256) / primary_stems + pick(10 + i, -12, 12)).rem_euclid(256);
        stack.push(Branch {
            origin: [0, 0, 1],
            az,
            len_h: (height * 46) / 100,
            len_r: (spread * 42) / 100,
            depth: 0,
            salt: mix64(s ^ (i as u64 * 199 + 1)),
        });
    }

    while let Some(br) = stack.pop() {
        let [fx, fy] = dir256(br.az);
        let steps = br.len_h.max(br.len_r).max(4);
        let mut tip = br.origin;
        for st in 1..=steps {
            let t = (st * 256) / steps;
            // Bow outward early then curve vertically upward like antler coral tips.
            let bow_r = (br.len_r * (t * (512 - t))) / (256 * 256);
            let x = br.origin[0] + ((i64::from(bow_r) * fx) / TRIG_ONE) as i32;
            let y = br.origin[1] + ((i64::from(bow_r) * fy) / TRIG_ONE) as i32;
            let z = br.origin[2] + (br.len_h * t) / 256;
            tip = [x, y, z.max(0)];
            let mat = if br.depth == 2 && st == steps && ov.emissive_spots {
                rows.glow
            } else {
                rows.coral
            };
            sparse.set(tip, mat);
            if br.depth == 0 {
                sparse.set([tip[0] + 1, tip[1], tip[2]], rows.coral);
            }
        }
        if br.depth < 2 {
            for (k, d_az) in [-36i32, 36].into_iter().enumerate() {
                let cs = mix64(br.salt ^ ((k as u64 + 1) * 4099));
                let jitter = pick_range(cs, -10, 10) as i32;
                stack.push(Branch {
                    origin: tip,
                    az: (br.az + d_az + jitter).rem_euclid(256),
                    len_h: ((br.len_h * 72) / 100).max(3),
                    len_r: ((br.len_r * 70) / 100).max(2),
                    depth: br.depth + 1,
                    salt: cs,
                });
            }
        }
    }

    finish_fungus(sparse, lo, box_sz, s, with_far, 2)
}

/// Short foot flaring into a hollow 3/5-harmonic wavy-rimmed goblet / elf cup via [`VesselSpec`].
fn build_goblet_cup(
    seed: u64,
    variant: usize,
    rows: FungusRows,
    ov: FungusOverrides,
    with_far: bool,
) -> GrownFungus {
    let s = mix64(seed ^ CUP_SALT ^ (variant as u64));
    let height = ov
        .height
        .map_or(9 + (variant as u32 % 4) * 2, |h| h.clamp(6, 22));
    let radius = ov
        .radius
        .map_or(5 + (variant as u32 % 3) * 2, |r| r.clamp(4, 14));
    let foot_h = (height / 3).max(2);
    let mid_h = ((foot_h + height) / 2).max(foot_h + 1);
    let outer_top = radius * 256;
    let wall = 320u32;

    let rings = [
        VesselRing {
            z: 0,
            outer_q8: 2 * 256,
            inner_q8: 0,
            material: rows.stalk,
        },
        VesselRing {
            z: foot_h,
            outer_q8: 2 * 256 - 64,
            inner_q8: 0,
            material: rows.stalk,
        },
        VesselRing {
            z: foot_h + 1,
            outer_q8: (outer_top * 55) / 100,
            inner_q8: ((outer_top * 55) / 100).saturating_sub(wall + 128),
            material: rows.cup,
        },
        VesselRing {
            z: mid_h,
            outer_q8: (outer_top * 86) / 100,
            inner_q8: ((outer_top * 86) / 100).saturating_sub(wall),
            material: rows.cup,
        },
        VesselRing {
            z: height,
            outer_q8: outer_top,
            inner_q8: outer_top.saturating_sub(wall),
            material: rows.cup,
        },
    ];
    let spec = VesselSpec {
        seed: s,
        rings: &rings,
        wave_harmonic: 3,
        wave_amp_q8: ((radius as u16) * 32).min(280),
        wave2_harmonic: 5,
        wave2_amp_q8: ((radius as u16) * 18).min(180),
        rim_wave_q8: 320,
        lean_q8: [0, 0],
        cap_dimple_q8: 0,
        inner_material: Some(if ov.emissive_spots {
            rows.glow
        } else {
            rows.cup
        }),
    };
    let pad = radius as i32 + 6;
    let lo = [-pad, -pad, 0];
    let box_sz = [(2 * pad + 1) as u32, (2 * pad + 1) as u32, height + 6];
    let mut sparse = SparseBricks::new(lo, box_sz);
    paint_vessel(&spec, [0, 0, 0], &mut sparse);
    finish_fungus(sparse, lo, box_sz, s, with_far, 2)
}

/// Landmark `20–40 m` (`200..=400`-voxel) gilled giant mushroom with distinct stalk, radial
/// underside gills, convex/dimpled umbrella cap and sparse (`<= 4 %` surface) coherent
/// bioluminescent spot clusters.
fn build_giant_mushroom(
    seed: u64,
    variant: usize,
    rows: FungusRows,
    ov: FungusOverrides,
    with_far: bool,
) -> GrownFungus {
    let s = mix64(seed ^ GIANT_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };
    const GIANT_H: [u32; 4] = [224, 296, 368, 384];
    const GIANT_R: [u32; 4] = [52, 64, 76, 82];
    let height = ov
        .height
        .map_or(GIANT_H[variant % 4] + pick(0, 0, 24) as u32, |h| {
            h.clamp(120, 400)
        });
    let cap_r = ov
        .radius
        .map_or(GIANT_R[variant % 4] + pick(1, 0, 8) as u32, |r| {
            r.clamp(32, 112)
        });
    let lean_mag = ov.lean_vox.map_or(pick(2, 8, 22), |l| l.clamp(0, 48));
    let lean_az = pick(3, 0, 255);
    let [lx, ly] = dir256(lean_az);
    let lean_q8 = [
        ((i64::from(lean_mag) * 256 * lx) / TRIG_ONE) as i32,
        ((i64::from(lean_mag) * 256 * ly) / TRIG_ONE) as i32,
    ];

    let stalk_base_r = ((cap_r * 22) / 100).clamp(9, 20);
    let stalk_neck_r = ((stalk_base_r * 66) / 100).clamp(6, 14);
    let cap_base_z = (height * 74) / 100;
    let cap_h = (height - cap_base_z).max(24);
    let rim_z = cap_base_z + (cap_h * 22) / 100;
    let shoulder_z = cap_base_z + (cap_h * 58) / 100;
    let crown_z = cap_base_z + (cap_h * 84) / 100;

    // 1. Hollow-bell umbrella cap + bulbous-foot stalk via closed-form `VesselSpec`.
    let shell_t = (cap_r / 7).clamp(5, 11) * 256;
    let cap_r_q8 = cap_r * 256;
    let rings = [
        // Bulbous flared foot -> tapered curved stalk -> slight collar swell under gills.
        VesselRing {
            z: 0,
            outer_q8: (stalk_base_r + 3) * 256,
            inner_q8: 0,
            material: rows.stalk,
        },
        VesselRing {
            z: (height / 10).max(16),
            outer_q8: stalk_base_r * 256,
            inner_q8: 0,
            material: rows.stalk,
        },
        VesselRing {
            z: cap_base_z.saturating_sub(12),
            outer_q8: stalk_neck_r * 256,
            inner_q8: 0,
            material: rows.stalk,
        },
        VesselRing {
            z: cap_base_z + 2,
            outer_q8: (stalk_neck_r + 3) * 256,
            inner_q8: 0,
            material: rows.stalk,
        },
    ];
    let cap_rings = [
        VesselRing {
            z: cap_base_z,
            outer_q8: (cap_r_q8 * 96) / 100,
            inner_q8: ((cap_r_q8 * 96) / 100).saturating_sub(shell_t),
            material: rows.cap,
        },
        VesselRing {
            z: rim_z,
            outer_q8: cap_r_q8,
            inner_q8: cap_r_q8.saturating_sub(shell_t + 256),
            material: rows.cap,
        },
        VesselRing {
            z: shoulder_z,
            outer_q8: (cap_r_q8 * 84) / 100,
            inner_q8: ((cap_r_q8 * 84) / 100).saturating_sub(shell_t + 512),
            material: rows.cap,
        },
        VesselRing {
            z: crown_z,
            outer_q8: (cap_r_q8 * 52) / 100,
            inner_q8: 0,
            material: rows.cap,
        },
        VesselRing {
            z: height,
            outer_q8: (cap_r_q8 * 18) / 100,
            inner_q8: 0,
            material: rows.cap,
        },
    ];

    let cap_cx = lean_q8[0] >> 8;
    let cap_cy = lean_q8[1] >> 8;
    let wave_pad = ((cap_r as i32) * 14).min(900) + ((cap_r as i32) * 8).min(520);
    let r_margin = cap_r as i32 + (wave_pad >> 8) + 4;
    let min_x = (-(stalk_base_r as i32 + 5)).min(cap_cx - r_margin);
    let max_x = (stalk_base_r as i32 + 5).max(cap_cx + r_margin);
    let min_y = (-(stalk_base_r as i32 + 5)).min(cap_cy - r_margin);
    let max_y = (stalk_base_r as i32 + 5).max(cap_cy + r_margin);
    let lo = [min_x, min_y, 0];
    let box_sz = [
        (max_x - min_x + 1) as u32,
        (max_y - min_y + 1) as u32,
        height + 1,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    let stalk_spec = VesselSpec {
        seed: s,
        rings: &rings,
        wave_harmonic: 5,
        wave_amp_q8: 160,
        wave2_harmonic: 0,
        wave2_amp_q8: 0,
        rim_wave_q8: 0,
        lean_q8,
        cap_dimple_q8: 0,
        inner_material: None,
    };
    paint_vessel(&stalk_spec, [0, 0, 0], &mut sparse);

    let cap_spec = VesselSpec {
        seed: mix64(s ^ 0xCA90_0001),
        rings: &cap_rings,
        wave_harmonic: 3,
        wave_amp_q8: ((cap_r as u16) * 14).min(900),
        wave2_harmonic: 5,
        wave2_amp_q8: ((cap_r as u16) * 8).min(520),
        rim_wave_q8: 0,
        lean_q8: [0, 0],
        cap_dimple_q8: if variant % 2 == 1 { 512 } else { 0 },
        inner_material: Some(rows.gill),
    };
    paint_vessel(&cap_spec, [cap_cx, cap_cy, 0], &mut sparse);

    let gill_geom = GiantGillGeom {
        cap_cx,
        cap_cy,
        cap_r: cap_r as i32,
        inner_r: stalk_neck_r as i32 + 1,
        outer_r: (cap_r as i32 * 90) / 100,
        cap_base_z: cap_base_z as i32,
        gill_z0: cap_base_z as i32 + 1,
        gill_z1: shoulder_z as i32,
        crown_z: crown_z as i32,
        height: height as i32,
    };
    paint_giant_gills(&mut sparse, gill_geom, variant, rows.gill);
    if ov.emissive_spots {
        paint_giant_spots(&mut sparse, gill_geom, variant, pick(5, 0, 255), rows);
    }

    finish_giant_mushroom(sparse, lo, box_sz, s, with_far, rows.stalk)
}

/// Single `sparse.prefab` pass on analytic bounds (avoids double-packing 10M+ voxels).
fn finish_giant_mushroom(
    sparse: SparseBricks,
    lo: [i32; 3],
    box_sz: [u32; 3],
    spec_hash: u64,
    with_far: bool,
    stalk: MaterialId,
) -> GrownFungus {
    let prefab = sparse.prefab(lo, box_sz);
    let anchor = [
        (-lo[0]).clamp(0, box_sz[0] as i32 - 1),
        (-lo[1]).clamp(0, box_sz[1] as i32 - 1),
        0,
    ];
    let mut item = Item::new(Arc::new(prefab.clone()), anchor, 1)
        .with_footing(8)
        .with_fill_materials(vec![stalk]);
    if with_far {
        item = item.with_far(MipRule::Half);
    }
    GrownFungus {
        item,
        prefab,
        anchor,
        spec_hash,
    }
}

#[derive(Clone, Copy)]
struct GiantGillGeom {
    cap_cx: i32,
    cap_cy: i32,
    cap_r: i32,
    inner_r: i32,
    outer_r: i32,
    cap_base_z: i32,
    gill_z0: i32,
    gill_z1: i32,
    crown_z: i32,
    height: i32,
}

/// Paints radial underside gill lamellae radiating from stalk neck to cap rim.
fn paint_giant_gills(
    sparse: &mut SparseBricks,
    g: GiantGillGeom,
    variant: usize,
    gill: MaterialId,
) {
    let gill_count = 20 + (variant as i32 % 4) * 2;
    let span = (g.outer_r - g.inner_r).max(1);
    for idx in 0..gill_count {
        let az = (idx * 256) / gill_count;
        let [fx, fy] = dir256(az);
        let [px, py] = [-fy, fx];
        for r in g.inner_r..=g.outer_r {
            let frac = ((r - g.inner_r) * 256) / span;
            let z_top = g.gill_z0 + ((g.gill_z1 - g.gill_z0) * (256 - (frac * 180) / 256)) / 256;
            let z_bot = g.gill_z0 + ((r - g.inner_r) * 2) / span;
            let gx = g.cap_cx + ((i64::from(r) * fx) / TRIG_ONE) as i32;
            let gy = g.cap_cy + ((i64::from(r) * fy) / TRIG_ONE) as i32;
            for z in z_bot..=z_top.min(g.crown_z) {
                if sparse.get([gx, gy, z]).is_none() {
                    sparse.set([gx, gy, z], gill);
                    if r % 3 == 0 && z == z_bot {
                        let nx = gx + (px / TRIG_ONE) as i32;
                        let ny = gy + (py / TRIG_ONE) as i32;
                        if sparse.get([nx, ny, z]).is_none() {
                            sparse.set([nx, ny, z], gill);
                        }
                    }
                }
            }
        }
    }
}

/// Paints sparse (`<= 3–4 %` surface) coherent bioluminescent spot clusters on top cap and gills.
fn paint_giant_spots(
    sparse: &mut SparseBricks,
    g: GiantGillGeom,
    variant: usize,
    phase: i32,
    rows: FungusRows,
) {
    let spot_count = 14 + (variant as i32 % 4) * 2;
    for k in 0..spot_count {
        let q_q8 = isqrt((((i64::from(k) + 1) * 65536) / i64::from(spot_count + 1)) as u128) as i32;
        let az = (phase + k * GOLDEN_256).rem_euclid(256);
        let [fx, fy] = dir256(az);
        let dist = ((g.cap_r * 82 * q_q8) / (100 * 256)).max(4);
        let scx = g.cap_cx + ((i64::from(dist) * fx) / TRIG_ONE) as i32;
        let scy = g.cap_cy + ((i64::from(dist) * fy) / TRIG_ONE) as i32;
        let spot_r = if k % 3 == 0 { 3 } else { 2 };
        for dy in -spot_r..=spot_r {
            for dx in -spot_r..=spot_r {
                if dx * dx + dy * dy > spot_r * spot_r {
                    continue;
                }
                let px = scx + dx;
                let py = scy + dy;
                for z in (g.cap_base_z..=g.height).rev() {
                    if sparse.get([px, py, z]) == Some(rows.cap) {
                        sparse.set([px, py, z], rows.glow);
                        break;
                    }
                }
            }
        }
    }
    let gill_spots = 10 + (variant as i32 % 3) * 2;
    for k in 0..gill_spots {
        let az = (phase + k * (256 / gill_spots)).rem_euclid(256);
        let [fx, fy] = dir256(az);
        let dist = g.inner_r + ((g.outer_r - g.inner_r) * (40 + (k % 3) * 20)) / 100;
        let scx = g.cap_cx + ((i64::from(dist) * fx) / TRIG_ONE) as i32;
        let scy = g.cap_cy + ((i64::from(dist) * fy) / TRIG_ONE) as i32;
        for dy in -2..=2 {
            for dx in -2..=2 {
                if dx * dx + dy * dy > 4 {
                    continue;
                }
                let px = scx + dx;
                let py = scy + dy;
                for z in g.gill_z0..=g.gill_z1 {
                    if sparse.get([px, py, z]) == Some(rows.gill) {
                        sparse.set([px, py, z], rows.glow);
                        break;
                    }
                }
            }
        }
    }
}

fn finish_fungus(
    sparse: SparseBricks,
    lo: [i32; 3],
    box_sz: [u32; 3],
    spec_hash: u64,
    with_far: bool,
    footing: u8,
) -> GrownFungus {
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
        return GrownFungus {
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
        item = item.with_far(MipRule::Half);
    }
    if footing > 0 {
        item = item.with_footing(footing);
    }
    GrownFungus {
        item,
        prefab,
        anchor,
        spec_hash,
    }
}
