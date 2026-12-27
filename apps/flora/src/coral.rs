//! Submerged coral reef [`Prefab`] builders: multi-plate scalloped table acropora with
//! golden-angle surface branchlets, branching staghorn thickets, meandroid brain corals,
//! barrel sponges and coral-encrusted reef boulders (ADR-0141, Plan 0183, Plan 0199).
//!
//! Pure integer math (`0` floats). Strict height bounds [`MAX_LOW_CORAL_H`] (`12`) and
//! [`MAX_TALL_CORAL_H`] (`20`) preserve `atoll`'s `z < SEA_LEVEL_Z - 4` submergence invariant.

use std::sync::Arc;

use svet_world::fixed::isqrt;
use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::Item;
use svet_world::{MaterialId, Prefab};

use crate::{TRIG_ONE, dir64, dir256, pick_range};

/// Tall coral max height in voxels (`<= 20`, keeping `z < SEA_LEVEL_Z - 4` on `bed_z <= -26`).
pub const MAX_TALL_CORAL_H: i32 = 20;
/// Low coral max height in voxels (`<= 12`, keeping `z < SEA_LEVEL_Z - 4` on `bed_z <= -18`).
pub const MAX_LOW_CORAL_H: i32 = 12;

/// Golden angle in `1/256`ths of a turn (`137.508 deg` -> `98 / 256`).
const GOLDEN_ANGLE_256: i32 = 98;

const STAGHORN_SALT: u64 = 0xC04A_1000_0000_0001;
const TABLE_SALT: u64 = 0xC04A_2000_0000_0002;
const BRAIN_SALT: u64 = 0xC04A_3000_0000_0003;
const BOULDER_SALT: u64 = 0xC04A_4000_0000_0004;

/// Material rows required by coral reef builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoralRows {
    /// Reef limestone base / stalk.
    pub limestone: MaterialId,
    /// Five reef rows: `[ochre, rose, lavender, olive, sponge_amber]`.
    pub coral: [MaterialId; 5],
}

/// Coral archetype kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoralKind {
    /// Multi-plate (`2..=3` offset tiers) scalloped table acropora with golden-angle branchlets.
    Table,
    /// Golden-angle dichotomously branching staghorn colony.
    Staghorn,
    /// Labyrinthine meandroid brain coral dome.
    Brain,
    /// Fluted hollow-crater barrel sponge.
    BarrelSponge,
    /// Coral-encrusted limestone bommie boulder.
    ReefBoulder,
}

/// Result of growing one coral specimen.
#[derive(Clone, Debug)]
pub struct GrownCoral {
    /// Plantable [`Item`] with `AnySolid` far copies and carbonate remaps.
    pub item: Item,
    /// Rasterised prefab.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates.
    pub anchor: [i32; 3],
    /// Deterministic build hash.
    pub spec_hash: u64,
}

/// Grows one coral specimen of `kind`, optionally overriding horizontal `radius_override`.
pub fn grow_coral(
    kind: CoralKind,
    seed: u64,
    variant: usize,
    rows: CoralRows,
    radius_override: Option<u32>,
) -> GrownCoral {
    match kind {
        CoralKind::Table => build_table_coral(seed, variant, rows, radius_override),
        CoralKind::Staghorn => build_staghorn(seed, variant, rows, radius_override),
        CoralKind::Brain => build_brain_coral(seed, variant, rows),
        CoralKind::BarrelSponge => build_barrel_sponge(seed, variant, rows),
        CoralKind::ReefBoulder => build_reef_boulder(seed, variant, rows),
    }
}

/// Multi-harmonic (`3, 7, 17`) scalloped rim modulation in `[-2, 2]` voxels.
fn scallop_offset(dx: i32, dy: i32, phase: i32) -> i32 {
    if dx == 0 && dy == 0 {
        return 0;
    }
    // Coarse integer angle in `0..256` by 32-way dot search.
    let mut best_a = 0i32;
    let mut best_d = i64::MIN;
    for k in 0..32i32 {
        let a = k * 8;
        let [c, s] = dir256(a);
        let d = i64::from(dx) * c + i64::from(dy) * s;
        if d > best_d {
            best_d = d;
            best_a = a;
        }
    }
    let h3 = dir256(best_a * 3 + phase)[0];
    let h7 = dir256(best_a * 7 + phase * 2)[0];
    let h17 = dir256(best_a * 17 - phase)[0];
    let sum = (h3 * 4 + h7 * 3 + h17 * 2) / (9 * TRIG_ONE / 2);
    sum.clamp(-2, 2) as i32
}

/// Multi-plate table acropora stacking `2..=3` offset scalloped plates with golden-angle
/// surface branchlets (`z < MAX_LOW_CORAL_H = 12`).
pub fn build_table_coral(
    seed: u64,
    variant: usize,
    rows: CoralRows,
    radius_override: Option<u32>,
) -> GrownCoral {
    let s = mix64(seed ^ TABLE_SALT ^ (variant as u64));
    let half_w = 14i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = MAX_LOW_CORAL_H as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];
    let mut put = |x: i32, y: i32, z: i32, m: MaterialId| {
        if (0..dim_xy as i32).contains(&x)
            && (0..dim_xy as i32).contains(&y)
            && (0..dim_z as i32).contains(&z)
        {
            cells[x as usize + dim_xy * (y as usize + dim_xy * z as usize)] = Some(m);
        }
    };

    let plate_mat = rows.coral[1]; // coral-rose
    let rim_mat = rows.coral[0]; // coral-ochre
    let branch_mat = rows.coral[2]; // coral-lavender
    let base_r = radius_override.map_or(9 + (variant as i32 % 3), |r| r.clamp(6, 12) as i32);
    let tier_count = if variant.is_multiple_of(2) {
        3usize
    } else {
        2usize
    };

    // Pedestal stalk (`z = 0..=4`).
    for z in 0..=4i32 {
        let sr = if z < 2 { 2 } else { 1 };
        for dy in -sr..=sr {
            for dx in -sr..=sr {
                if dx * dx + dy * dy <= sr * sr + 1 {
                    put(half_w + dx, half_w + dy, z, rows.limestone);
                }
            }
        }
    }

    // `2..=3` offset overlapping scalloped plates within `z = 4..=10` (leaving `z = 11` for
    // golden-angle surface branchlets so total height stays strictly `< MAX_LOW_CORAL_H = 12`).
    let tiers: [(i32, i32, i32, i32); 3] = [
        (4, base_r, 1, 0),
        (7, (base_r * 72 / 100).max(5), -2, 2),
        (9, (base_r * 48 / 100).max(4), 2, -2),
    ];
    for (ti, &(pz, pr, ox, oy)) in tiers.iter().take(tier_count).enumerate() {
        let phase = ((hash3(s, [ti as i32, 0, 1]) & 0xFF) as i32) & 255;
        for dy in -pr - 2..=pr + 2 {
            for dx in -pr - 2..=pr + 2 {
                let rx = dx - ox;
                let ry = dy - oy;
                let d2 = rx * rx + ry * ry;
                let sc = scallop_offset(rx, ry, phase);
                let lim = (pr + sc).max(2);
                if d2 <= lim * lim {
                    let on_rim = d2 >= (lim - 1) * (lim - 1);
                    let m = if on_rim { rim_mat } else { plate_mat };
                    put(half_w + dx, half_w + dy, pz, m);
                    if !on_rim && d2 <= (pr * pr) / 3 && pz > 1 {
                        put(half_w + dx, half_w + dy, pz - 1, branch_mat);
                    }
                }
            }
        }
        // Short golden-angle surface branchlets leaning outward near the rim.
        let branchlets = (pr as usize) + 4;
        for i in 0..branchlets {
            let q_q8 = isqrt(((i * 2 + 1) as u128 * 65_536) / (branchlets as u128 * 2)) as i64;
            let rad = (i64::from(pr - 1) * q_q8 / 256).max(1) as i32;
            let ang = ((i as i32) * GOLDEN_ANGLE_256 + phase).rem_euclid(256);
            let [ca, sa] = dir256(ang);
            let bx = half_w + ox + (ca * i64::from(rad) / TRIG_ONE) as i32;
            let by = half_w + oy + (sa * i64::from(rad) / TRIG_ONE) as i32;
            if pz + 1 < MAX_LOW_CORAL_H {
                put(
                    bx,
                    by,
                    pz + 1,
                    if q_q8 > 192 { rim_mat } else { branch_mat },
                );
            }
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    let anchor = [half_w, half_w, -1];
    let remaps = vec![vec![(plate_mat, rows.coral[2]), (rim_mat, rows.coral[1])]];
    let item = Item::new(Arc::new(prefab.clone()), anchor, 3)
        .with_remaps(remaps)
        .with_far(MipRule::AnySolid);
    GrownCoral {
        item,
        prefab,
        anchor,
        spec_hash: s,
    }
}

/// Golden-angle dichotomously branching staghorn coral (`14–19` voxels tall, `< MAX_TALL_CORAL_H`).
pub fn build_staghorn(
    seed: u64,
    variant: usize,
    rows: CoralRows,
    radius_override: Option<u32>,
) -> GrownCoral {
    let s = mix64(seed ^ STAGHORN_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };

    let half_w = 13i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = MAX_TALL_CORAL_H as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];
    let mut put = |x: i32, y: i32, z: i32, m: MaterialId| {
        if (0..dim_xy as i32).contains(&x)
            && (0..dim_xy as i32).contains(&y)
            && (0..dim_z as i32).contains(&z)
        {
            cells[x as usize + dim_xy * (y as usize + dim_xy * z as usize)] = Some(m);
        }
    };

    let body = rows.coral[0];
    let tip = rows.coral[2];
    for z in 0..=2 {
        for dy in -2..=2 {
            for dx in -2..=2 {
                if dx * dx + dy * dy <= 4 - z {
                    put(half_w + dx, half_w + dy, z, body);
                }
            }
        }
    }

    let branches = 7 + (variant % 3);
    let max_spread = radius_override.map_or(9, |r| r.clamp(5, 11) as i32);
    for b in 0..branches {
        let ang = (((b as i32) * GOLDEN_ANGLE_256 + pick(10 + b as i32, -8, 8)) >> 2) as u8 & 63;
        let dir = dir64(ang);
        let len = 12 + (variant as i32 % 2) * 2 + pick(20 + b as i32, 0, 3);
        let spread = (max_spread - 2 + pick(30 + b as i32, 0, 3)).clamp(4, 11);
        let fork_step = (len * 5) / 9;

        for step in 1..=len {
            let r = (spread * step) / len.max(1);
            let bx = half_w + (((i64::from(dir[0]) * i64::from(r)) + 2048) >> 12) as i32;
            let by = half_w + (((i64::from(dir[1]) * i64::from(r)) + 2048) >> 12) as i32;
            let bz = (1 + (step * 15) / len.max(1)).min(MAX_TALL_CORAL_H - 1);
            let m = if step >= len - 1 { tip } else { body };
            put(bx, by, bz, m);
            if step < fork_step {
                put(bx + (step & 1), by, bz, body);
            }
            if step == fork_step {
                let fork_ang = ang.wrapping_add(if b.is_multiple_of(2) { 8 } else { 56 });
                let fdir = dir64(fork_ang);
                for fstep in 1..=5 {
                    let fx = bx + (((i64::from(fdir[0]) * i64::from(fstep)) + 2048) >> 12) as i32;
                    let fy = by + (((i64::from(fdir[1]) * i64::from(fstep)) + 2048) >> 12) as i32;
                    let fz = (bz + fstep).min(MAX_TALL_CORAL_H - 1);
                    put(fx, fy, fz, if fstep >= 4 { tip } else { body });
                }
            }
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    let anchor = [half_w, half_w, -1];
    let remaps = vec![
        vec![(body, rows.coral[1]), (tip, rows.coral[0])],
        vec![(body, rows.coral[2]), (tip, rows.coral[1])],
    ];
    let item = Item::new(Arc::new(prefab.clone()), anchor, 3)
        .with_remaps(remaps)
        .with_far(MipRule::AnySolid);
    GrownCoral {
        item,
        prefab,
        anchor,
        spec_hash: s,
    }
}

/// Grooved meandroid brain coral dome (`<= MAX_LOW_CORAL_H`).
pub fn build_brain_coral(seed: u64, variant: usize, rows: CoralRows) -> GrownCoral {
    let s = mix64(seed ^ BRAIN_SALT ^ (variant as u64));
    let half_w = 8i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = MAX_LOW_CORAL_H as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];

    let r = 6 + (variant as i32 % 2);
    let ridge = if variant.is_multiple_of(2) {
        rows.coral[3]
    } else {
        rows.coral[0]
    };
    let valley = rows.limestone;
    for z in 0..=r + 1 {
        for dy in -r..=r {
            for dx in -r..=r {
                let d2 = dx * dx + dy * dy + z * z;
                if d2 <= r * r + 2 {
                    let groove = ((dx * 3
                        + dy * 2
                        + (z * 2)
                        + ((hash3(s, [dx / 2, dy / 2, 0]) & 3) as i32))
                        .rem_euclid(3))
                        == 0;
                    if d2 >= (r - 1) * (r - 1) && groove {
                        continue;
                    }
                    let m = if d2 >= (r - 2) * (r - 2) {
                        ridge
                    } else {
                        valley
                    };
                    let idx = (half_w + dx) as usize
                        + dim_xy * ((half_w + dy) as usize + dim_xy * (z as usize));
                    cells[idx] = Some(m);
                }
            }
        }
    }
    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    let anchor = [half_w, half_w, -1];
    let item = Item::new(Arc::new(prefab.clone()), anchor, 3).with_far(MipRule::AnySolid);
    GrownCoral {
        item,
        prefab,
        anchor,
        spec_hash: s,
    }
}

/// Fluted hollow-crater barrel sponge (`<= MAX_LOW_CORAL_H`).
pub fn build_barrel_sponge(seed: u64, variant: usize, rows: CoralRows) -> GrownCoral {
    let s = mix64(seed ^ BRAIN_SALT ^ 0x5000 ^ (variant as u64));
    let half_w = 8i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = MAX_LOW_CORAL_H as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];
    let h = 10i32;
    let outer_r = 5i32;
    for z in 0..=h {
        let swell = i32::from((2..=8).contains(&z));
        let r_out = outer_r + swell;
        let r_in = if z >= 4 { 2 } else { 0 };
        for dy in -r_out..=r_out {
            for dx in -r_out..=r_out {
                let d2 = dx * dx + dy * dy;
                let flute = ((dx * 3 + dy * 5 + z) & 1) * 2;
                if d2 <= r_out * r_out - flute && d2 >= r_in * r_in {
                    let m = if z == h { rows.coral[0] } else { rows.coral[4] };
                    let idx = (half_w + dx) as usize
                        + dim_xy * ((half_w + dy) as usize + dim_xy * (z as usize));
                    cells[idx] = Some(m);
                }
            }
        }
    }
    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    let anchor = [half_w, half_w, -1];
    let item = Item::new(Arc::new(prefab.clone()), anchor, 3).with_far(MipRule::AnySolid);
    GrownCoral {
        item,
        prefab,
        anchor,
        spec_hash: s,
    }
}

/// Coral-encrusted limestone reef bommie boulder (`<= MAX_TALL_CORAL_H`).
pub fn build_reef_boulder(seed: u64, variant: usize, rows: CoralRows) -> GrownCoral {
    let s = mix64(seed ^ BOULDER_SALT ^ (variant as u64));
    let half_w = 9i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = MAX_TALL_CORAL_H as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];

    let rx = 7 + (variant as i32 % 2);
    let ry = 8 - (variant as i32 % 2);
    let hz = 13 + (variant as i32 % 2) * 3;
    for z in 0..=hz {
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                let rough = ((hash3(s, [dx / 2, dy / 2, z / 2]) & 63) as i32) - 26;
                let q = (dx * dx * 256) / (rx * rx)
                    + (dy * dy * 256) / (ry * ry)
                    + (z * z * 256) / (hz * hz);
                if q + rough <= 256 {
                    let h_crust = hash3(s ^ 0x55, [dx, dy, z]);
                    let m = if z >= (hz * 3) / 5 && (h_crust & 3 != 0) {
                        rows.coral[(h_crust as usize >> 3) % rows.coral.len()]
                    } else {
                        rows.limestone
                    };
                    let idx = (half_w + dx) as usize
                        + dim_xy * ((half_w + dy) as usize + dim_xy * (z as usize));
                    cells[idx] = Some(m);
                }
            }
        }
    }
    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    let anchor = [half_w, half_w, -1];
    let item = Item::new(Arc::new(prefab.clone()), anchor, 2).with_far(MipRule::AnySolid);
    GrownCoral {
        item,
        prefab,
        anchor,
        spec_hash: s,
    }
}
