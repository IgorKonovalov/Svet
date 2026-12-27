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
        inner_material: Some(rows.cup),
    };
    let pad = radius as i32 + 6;
    let lo = [-pad, -pad, 0];
    let box_sz = [(2 * pad + 1) as u32, (2 * pad + 1) as u32, height + 6];
    let mut sparse = SparseBricks::new(lo, box_sz);
    paint_vessel(&spec, [0, 0, 0], &mut sparse);
    // Keep cup bioluminescence restrained to 3..=4 tiny rim/inner-lip flecks rather than a
    // solid glowing bowl so fungal-grove floors stay dark and natural at night.
    if ov.emissive_spots {
        let spots = 3 + (variant as i32 % 2);
        let phase = (s & 255) as i32;
        for k in 0..spots {
            let az = (phase + k * (256 / spots)).rem_euclid(256);
            let [fx, fy] = dir256(az);
            let r_in = ((radius as i32) * 72 / 100).max(2);
            let px = ((i64::from(r_in) * fx) / TRIG_ONE) as i32;
            let py = ((i64::from(r_in) * fy) / TRIG_ONE) as i32;
            for z in (mid_h as i32..=height as i32).rev() {
                if sparse.get([px, py, z]) == Some(rows.cup) {
                    sparse.set([px, py, z], rows.glow);
                    break;
                }
            }
        }
    }
    finish_fungus(sparse, lo, box_sz, s, with_far, 2)
}

/// Evaluates the crooked S-curved centerline `(cx, cy)` of a giant mushroom stalk at height `z`.
#[inline]
fn giant_stalk_center(
    z: i32,
    cap_base_z: i32,
    lean_mag: i32,
    sway_amp: i32,
    [lx, ly]: [i64; 2],
) -> [i32; 2] {
    let t = ((z.clamp(0, cap_base_z) * 256) / cap_base_z.max(1)).clamp(0, 256);
    // Smooth cubic ease along primary lean direction: 0 at base, 256 at cap collar.
    let s_main = (i64::from(t) * i64::from(t) * i64::from(768 - 2 * t)) / (256 * 256 * 2);
    // Full-period sinusoidal S-bend perpendicular to lean (0 at base & collar, peaks mid-stalk).
    let sway = dir256(t)[1];
    let main_d = (i64::from(lean_mag) * s_main) / 256;
    let perp_d = (i64::from(sway_amp) * sway) / TRIG_ONE;
    let cx = ((main_d * lx - perp_d * ly) / TRIG_ONE) as i32;
    let cy = ((main_d * ly + perp_d * lx) / TRIG_ONE) as i32;
    [cx, cy]
}

/// Landmark `25–40 m` (`200..=400`-voxel) Vvardenfell-inspired gilled giant mushroom with a
/// crooked S-curved fluted stalk, gnarled flared basal root buttresses, asymmetric satellite
/// shelf-caps on the stalk, radial underside gills and restrained bioluminescent spots.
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
    const GIANT_H: [u32; 4] = [252, 304, 360, 392];
    const GIANT_R: [u32; 4] = [56, 68, 78, 86];
    let height = ov.height.map_or(
        (GIANT_H[variant % 4] + pick(0, 0, 16) as u32).min(400),
        |h| h.clamp(120, 400),
    );
    let cap_r = ov
        .radius
        .map_or(GIANT_R[variant % 4] + pick(1, 0, 6) as u32, |r| {
            r.clamp(32, 112)
        });
    let lean_mag = ov.lean_vox.map_or(pick(2, 16, 30), |l| l.clamp(0, 48));
    let sway_amp = ((lean_mag * 55) / 100).clamp(8, 20);
    let lean_az = pick(3, 0, 255);
    let lean_dir = dir256(lean_az);

    let stalk_base_r = ((cap_r * 21) / 100).clamp(9, 20) as i32;
    let stalk_neck_r = ((stalk_base_r * 64) / 100).clamp(6, 13);
    let cap_base_z = (height * 74) / 100;
    let cap_h = (height - cap_base_z).max(24);
    let rim_z = cap_base_z + (cap_h * 22) / 100;
    let shoulder_z = cap_base_z + (cap_h * 58) / 100;
    let crown_z = cap_base_z + (cap_h * 84) / 100;

    let [cap_cx, cap_cy] = giant_stalk_center(
        cap_base_z as i32,
        cap_base_z as i32,
        lean_mag,
        sway_amp,
        lean_dir,
    );

    // Tight analytic bounding box enclosing the crooked stalk, flared root buttresses, satellite
    // shelf-caps and wavy main umbrella cap (avoids symmetric empty padding during `with_far`).
    let buttress_reach = ((stalk_base_r * 24) / 10).clamp(22, 46);
    let wave_pad = ((cap_r as i32) * 14).min(900) + ((cap_r as i32) * 8).min(520);
    let r_margin = cap_r as i32 + (wave_pad >> 8) + 6;
    let [mut min_x, mut max_x] = [-(buttress_reach + 6), buttress_reach + 6];
    let [mut min_y, mut max_y] = [-(buttress_reach + 6), buttress_reach + 6];
    min_x = min_x.min(cap_cx - r_margin);
    max_x = max_x.max(cap_cx + r_margin);
    min_y = min_y.min(cap_cy - r_margin);
    max_y = max_y.max(cap_cy + r_margin);
    let sat_max_r = ((cap_r as i32) * 35 / 100).clamp(11, 28);
    let sat_reach = stalk_base_r + sat_max_r * 2 + 6;
    for frac in [25, 40, 54, 69, 85] {
        let [sx, sy] = giant_stalk_center(
            (cap_base_z as i32 * frac) / 100,
            cap_base_z as i32,
            lean_mag,
            sway_amp,
            lean_dir,
        );
        min_x = min_x.min(sx - sat_reach);
        max_x = max_x.max(sx + sat_reach);
        min_y = min_y.min(sy - sat_reach);
        max_y = max_y.max(sy + sat_reach);
    }
    let lo = [min_x, min_y, 0];
    let box_sz = [
        (max_x - min_x + 1) as u32,
        (max_y - min_y + 1) as u32,
        height + 1,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    // 1. Crooked S-curved fluted stalk.
    paint_crooked_stalk(
        &mut sparse,
        cap_base_z as i32,
        stalk_base_r,
        stalk_neck_r,
        lean_mag,
        sway_amp,
        lean_dir,
        pick(4, 0, 255),
        rows.stalk,
    );

    // 2. Gnarled flared basal root buttresses gripping `z = 0`.
    paint_giant_buttresses(
        &mut sparse,
        s,
        height as i32,
        stalk_base_r,
        buttress_reach,
        rows.stalk,
    );

    // 3. Asymmetric satellite shelf-caps sprouting along the crooked stalk.
    paint_satellite_caps(
        &mut sparse,
        s,
        cap_base_z as i32,
        cap_r as i32,
        stalk_base_r,
        stalk_neck_r,
        lean_mag,
        sway_amp,
        lean_dir,
        rows,
    );

    // 4. Hollow-bell wavy umbrella cap via closed-form `VesselSpec`.
    paint_giant_cap(
        &mut sparse,
        s,
        [cap_cx, cap_cy],
        [cap_base_z, rim_z, shoulder_z, crown_z, height],
        cap_r,
        variant,
        rows,
    );

    let gill_geom = GiantGillGeom {
        cap_cx,
        cap_cy,
        cap_r: cap_r as i32,
        inner_r: stalk_neck_r + 1,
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

/// Paints the hollow-bell wavy main umbrella cap of a giant mushroom via closed-form `VesselSpec`.
fn paint_giant_cap(
    sparse: &mut SparseBricks,
    seed: u64,
    cap_xy: [i32; 2],
    [cap_base_z, rim_z, shoulder_z, crown_z, height]: [u32; 5],
    cap_r: u32,
    variant: usize,
    rows: FungusRows,
) {
    let shell_t = (cap_r / 7).clamp(5, 11) * 256;
    let cap_r_q8 = cap_r * 256;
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
    let cap_spec = VesselSpec {
        seed: mix64(seed ^ 0xCA90_0001),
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
    paint_vessel(&cap_spec, [cap_xy[0], cap_xy[1], 0], sparse);
}

/// Paints the crooked S-curved fluted stalk of a giant mushroom.
#[allow(
    clippy::too_many_arguments,
    reason = "crooked stalk painter binds sparse grid, height, radii, S-curve terms and stalk row"
)]
fn paint_crooked_stalk(
    sparse: &mut SparseBricks,
    cap_base_z: i32,
    stalk_base_r: i32,
    stalk_neck_r: i32,
    lean_mag: i32,
    sway_amp: i32,
    lean_dir: [i64; 2],
    flute_phase: i32,
    stalk: MaterialId,
) {
    let z_end = cap_base_z + 3;
    let foot_h = (cap_base_z / 7).max(16);
    for z in 0..=z_end {
        let [cx, cy] = giant_stalk_center(z, cap_base_z, lean_mag, sway_amp, lean_dir);
        let r_base_q8 = if z < foot_h {
            let u = ((foot_h - z) * 256) / foot_h;
            stalk_base_r * 256 + (4 * 256 * u * u) / (256 * 256)
        } else if z <= cap_base_z - 12 {
            let span = (cap_base_z - 12 - foot_h).max(1);
            let t = ((z - foot_h) * 256) / span;
            stalk_base_r * 256 - ((stalk_base_r - stalk_neck_r) * 256 * t) / 256
        } else {
            let t = ((z - (cap_base_z - 12)) * 256) / 15;
            stalk_neck_r * 256 + (3 * 256 * t.min(256)) / 256
        };
        let r_max = (r_base_q8 >> 8) + 2;
        let twist = flute_phase + z / 14;
        for dy in -r_max..=r_max {
            for dx in -r_max..=r_max {
                let d2 = dx * dx + dy * dy;
                if d2 > r_max * r_max {
                    continue;
                }
                // Subtle 5-rib fibrous fluting along the crooked stalk.
                let az = approx_az256(dx, dy);
                let flute = (dir256((az * 5 + twist) & 255)[0] * 176 / TRIG_ONE) as i32;
                let eff_r = (r_base_q8 + flute).max(256);
                if i64::from(d2) * 65536 <= i64::from(eff_r) * i64::from(eff_r) {
                    sparse.set([cx + dx, cy + dy, z], stalk);
                }
            }
        }
    }
}

/// Fast integer octant azimuth approximation in `0..256` (zero floats).
#[inline]
fn approx_az256(dx: i32, dy: i32) -> i32 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    let (mn, mx) = if ax < ay { (ax, ay) } else { (ay, ax) };
    let oct = (mn * 32) / mx.max(1);
    match (dx >= 0, dy >= 0, ax >= ay) {
        (true, true, true) => oct,
        (true, true, false) => 64 - oct,
        (false, true, false) => 64 + oct,
        (false, true, true) => 128 - oct,
        (false, false, true) => 128 + oct,
        (false, false, false) => 192 - oct,
        (true, false, false) => 192 + oct,
        (true, false, true) => (256 - oct) & 255,
    }
}

/// Paints `5..=7` gnarled flared basal root buttresses gripping `z = 0`.
fn paint_giant_buttresses(
    sparse: &mut SparseBricks,
    seed: u64,
    height: i32,
    stalk_base_r: i32,
    reach: i32,
    stalk: MaterialId,
) {
    let s = mix64(seed ^ 0xB077_0001);
    let count = 5 + (s as usize % 3);
    let buttress_h = ((height * 22) / 100).clamp(32, 78);
    let phase = ((s >> 8) & 255) as i32;
    for i in 0..count {
        let h_i = hash3(s, [i as i32, 0, 0]);
        let az0 =
            (phase + (i as i32 * 256) / count as i32 + ((h_i % 25) as i32 - 12)).rem_euclid(256);
        let twist = if (h_i & 1) == 0 { 16 } else { -16 };
        let bh = (buttress_h * (78 + ((h_i >> 8) % 30) as i32)) / 100;
        let br = (reach * (84 + ((h_i >> 16) % 24) as i32)) / 100;
        let steps = bh.max(br).max(16);
        for st in (0..=steps).step_by(2) {
            // `u = 0` at upper stalk merge, `u = 256` at ground root toe.
            let u = (st * 256) / steps;
            let z = ((bh * (256 - u)) / 256).max(0);
            let r_out = stalk_base_r - 2 + ((br - stalk_base_r + 2) * u * u) / (256 * 256);
            let az = (az0 + (twist * u) / 256).rem_euclid(256);
            let [fx, fy] = dir256(az);
            let px = ((i64::from(r_out) * fx) / TRIG_ONE) as i32;
            let py = ((i64::from(r_out) * fy) / TRIG_ONE) as i32;
            // Thick vertical fin connecting buttress crest down to `z = 0` so roots grip cleanly.
            let rib_r = (2 + ((256 - u) * 3) / 256).clamp(2, 5);
            let z_lo = (z - rib_r).max(0);
            for vz in z_lo..=(z + rib_r / 2) {
                for dy in -rib_r..=rib_r {
                    for dx in -rib_r..=rib_r {
                        if dx * dx + dy * dy <= rib_r * rib_r {
                            sparse.set([px + dx, py + dy, vz], stalk);
                        }
                    }
                }
            }
            // Ground-hugging flared root skirt from mid-arch to outer toe (`u >= 120`).
            if u >= 120 {
                for vz in 0..=z.min(rib_r + 2) {
                    for dy in -rib_r..=rib_r {
                        for dx in -rib_r..=rib_r {
                            if dx * dx + dy * dy <= rib_r * rib_r {
                                sparse.set([px + dx, py + dy, vz], stalk);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Paints `2..=3` asymmetric satellite shelf-caps branching off the crooked stalk.
#[allow(
    clippy::too_many_arguments,
    reason = "satellite shelf-cap painter needs sparse grid, stalk geometry, S-curve terms and rows"
)]
fn paint_satellite_caps(
    sparse: &mut SparseBricks,
    seed: u64,
    cap_base_z: i32,
    cap_r: i32,
    stalk_base_r: i32,
    stalk_neck_r: i32,
    lean_mag: i32,
    sway_amp: i32,
    lean_dir: [i64; 2],
    rows: FungusRows,
) {
    let s = mix64(seed ^ 0x5A7E_0002);
    let count = if cap_base_z >= 210 { 3 } else { 2 };
    let z_fracs = [36, 54, 69];
    let phase = ((s >> 4) & 255) as i32;
    for (k, &z_frac) in z_fracs.iter().enumerate().take(count) {
        let hk = hash3(s, [k as i32, 1, 0]);
        let z0 = (cap_base_z * z_frac) / 100;
        let [sx, sy] = giant_stalk_center(z0, cap_base_z, lean_mag, sway_amp, lean_dir);
        let az = (phase + k as i32 * 96 + ((hk % 29) as i32 - 14)).rem_euclid(256);
        let [fx, fy] = dir256(az);
        let sat_r = ((cap_r * (22 + ((hk >> 8) % 13) as i32)) / 100).clamp(11, 28);
        let sat_h = ((sat_r * 44) / 100).clamp(5, 13);
        let stalk_r_here = stalk_base_r - ((stalk_base_r - stalk_neck_r) * z_frac) / 100;
        let out_dist = stalk_r_here + (sat_r * 62) / 100;
        let rise = (sat_r * 42) / 100;
        let cap_cx = sx + ((i64::from(out_dist) * fx) / TRIG_ONE) as i32;
        let cap_cy = sy + ((i64::from(out_dist) * fy) / TRIG_ONE) as i32;
        let cap_z0 = z0 + rise;

        // Curved side-stem connecting stalk to satellite cap underside.
        let steps = out_dist.max(rise).max(8);
        for st in (0..=steps).step_by(2) {
            let t = (st * 256) / steps;
            let px = sx + (((i64::from(out_dist) * i64::from(t)) / 256) * fx / TRIG_ONE) as i32;
            let py = sy + (((i64::from(out_dist) * i64::from(t)) / 256) * fy / TRIG_ONE) as i32;
            let pz = z0 + (rise * t * t) / (256 * 256);
            let sr = ((sat_r / 5).clamp(2, 4) * (256 - t / 3)) / 256;
            let sr = sr.max(2);
            for dz in -sr..=sr {
                for dy in -sr..=sr {
                    for dx in -sr..=sr {
                        if dx * dx + dy * dy + dz * dz <= sr * sr {
                            sparse.set([px + dx, py + dy, (pz + dz).max(1)], rows.stalk);
                        }
                    }
                }
            }
        }

        // Asymmetric wavy satellite umbrella cap (`gill` underside + `cap` convex top dome).
        let cap_phase = ((hk >> 16) & 255) as i32;
        for dz in 0..=sat_h {
            let t = (dz * 256) / sat_h.max(1);
            // Wide rim at dz = 0..2, smoothly domed to crown at dz = sat_h.
            let profile_q8 =
                isqrt((65536 - (i64::from(t) * i64::from(t)).min(64000)) as u128) as i32;
            let r_layer = ((sat_r * profile_q8) / 256).max(2);
            let r_pad = r_layer + 2;
            let is_gill = dz <= 1;
            for dy in -r_pad..=r_pad {
                for dx in -r_pad..=r_pad {
                    let d2 = dx * dx + dy * dy;
                    if d2 > r_pad * r_pad {
                        continue;
                    }
                    let a = approx_az256(dx, dy);
                    let w = (dir256((a * 3 + cap_phase) & 255)[0] * i64::from(sat_r * 16)
                        / TRIG_ONE) as i32;
                    let eff = (r_layer * 256 + w).max(256);
                    if i64::from(d2) * 65536 <= i64::from(eff) * i64::from(eff) {
                        let mat = if is_gill && d2 * 100 <= r_layer * r_layer * 86 {
                            rows.gill
                        } else {
                            rows.cap
                        };
                        sparse.set([cap_cx + dx, cap_cy + dy, cap_z0 + dz], mat);
                    }
                }
            }
        }
    }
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
        .with_footing(4)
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

/// Paints restrained, sparse (`<= 2 %` surface) bioluminescent spot clusters focused mostly
/// along the underside gills with subtle flecks on the upper cap.
fn paint_giant_spots(
    sparse: &mut SparseBricks,
    g: GiantGillGeom,
    variant: usize,
    phase: i32,
    rows: FungusRows,
) {
    let spot_count = 8 + (variant as i32 % 3);
    for k in 0..spot_count {
        let q_q8 = isqrt((((i64::from(k) + 1) * 65536) / i64::from(spot_count + 1)) as u128) as i32;
        let az = (phase + k * GOLDEN_256).rem_euclid(256);
        let [fx, fy] = dir256(az);
        let dist = ((g.cap_r * 78 * q_q8) / (100 * 256)).max(4);
        let scx = g.cap_cx + ((i64::from(dist) * fx) / TRIG_ONE) as i32;
        let scy = g.cap_cy + ((i64::from(dist) * fy) / TRIG_ONE) as i32;
        let spot_r = if k % 3 == 0 { 2 } else { 1 };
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
        let dist = g.inner_r + ((g.outer_r - g.inner_r) * (35 + (k % 3) * 20)) / 100;
        let scx = g.cap_cx + ((i64::from(dist) * fx) / TRIG_ONE) as i32;
        let scy = g.cap_cy + ((i64::from(dist) * fy) / TRIG_ONE) as i32;
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx * dx + dy * dy > 2 {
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
