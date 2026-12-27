//! Submerged coral reef [`Prefab`] builders (`z < SEA_LEVEL_Z - 4` only): branching staghorn
//! coral thickets, cantilevered table acropora plates, grooved meandroid brain coral domes,
//! hollow-rimmed barrel sponges and coral-encrusted reef boulders (`Plan 0183 Phase 2`).
//!
//! Pure integer math throughout (`0` floats), shared as `(Arc<Prefab>, Rot)` items with
//! non-empty level `1..3` [`svet_world::plant::FarCopy`] mips and muted-natural carbonate row
//! remaps.

use std::sync::Arc;

use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::Item;
use svet_world::{MaterialId, Prefab};

use crate::bathymetry::{Rows, dir_q12};

/// Tall coral layer max height in voxels (`<= 20`, requiring `bed_z <= -26` so every voxel sits
/// strictly at `z < SEA_LEVEL_Z - 4`).
pub const MAX_TALL_CORAL_H: i32 = 20;
/// Low coral layer max height in voxels (`<= 12`, requiring `bed_z <= -18` so every voxel sits
/// strictly at `z < SEA_LEVEL_Z - 4`).
pub const MAX_LOW_CORAL_H: i32 = 12;

const STAGHORN_SALT: u64 = 0xC04A_1000_0000_0001;
const TABLE_SALT: u64 = 0xC04A_2000_0000_0002;
const BRAIN_SALT: u64 = 0xC04A_3000_0000_0003;
const BOULDER_SALT: u64 = 0xC04A_4000_0000_0004;

/// Builds tall submerged coral items (`bed_z <= -26`): 3 branching staghorn thickets and 2
/// coral-encrusted reef bommie boulders, each with level `1..3` `FarCopy` mips.
pub fn build_tall_corals(seed: u64, rows: &Rows) -> Vec<Item> {
    let mut items = Vec::with_capacity(5);
    for v in 0..3 {
        items.push(build_staghorn(seed, v, rows));
    }
    for v in 0..2 {
        items.push(build_reef_boulder(seed, v, rows));
    }
    items
}

/// Builds low submerged coral items (`bed_z <= -18`): 3 cantilevered table corals and 3 brain
/// coral / barrel sponge heads, each with level `1..3` `FarCopy` mips.
pub fn build_low_corals(seed: u64, rows: &Rows) -> Vec<Item> {
    let mut items = Vec::with_capacity(6);
    for v in 0..3 {
        items.push(build_table_coral(seed, v, rows));
    }
    for v in 0..3 {
        items.push(build_brain_or_sponge(seed, v, rows));
    }
    items
}

/// Dichotomously branching staghorn coral (`14–19` voxels tall) with muted carbonate remaps.
pub fn build_staghorn(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ STAGHORN_SALT ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| -> i32 {
        lo + (hash3(s, [k, 0, 0]) % ((hi - lo + 1) as u64)) as i32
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

    let body = rows.coral[0]; // coral-ochre
    let tip = rows.coral[2]; // coral-lavender

    // Basal carbonate holdfast (`z = 0..=2`).
    for z in 0..=2 {
        for dy in -2..=2 {
            for dx in -2..=2 {
                if dx * dx + dy * dy <= 4 - z {
                    put(half_w + dx, half_w + dy, z, body);
                }
            }
        }
    }

    let branches = 6 + (variant % 3);
    for b in 0..branches {
        let ang = (((b * 64) / branches) as u8).wrapping_add((pick(10 + b as i32, 0, 7)) as u8);
        let dir = dir_q12(ang);
        let len = 12 + (variant as i32 % 2) * 2 + pick(20 + b as i32, 0, 3);
        let spread = 6 + pick(30 + b as i32, 0, 4);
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

            // Secondary dichotomous fork tine above `fork_step`.
            if step == fork_step {
                let fork_ang = ang.wrapping_add(if b % 2 == 0 { 8 } else { 56 });
                let fdir = dir_q12(fork_ang);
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
    let remaps = vec![
        vec![(body, rows.coral[1]), (tip, rows.coral[0])],
        vec![(body, rows.coral[2]), (tip, rows.coral[1])],
    ];
    Item::new(Arc::new(prefab), [half_w, half_w, -1], 3)
        .with_remaps(remaps)
        .with_far(MipRule::AnySolid)
}

/// Cantilevered tiered table acropora (`8–11` voxels tall, `20–26` voxels across).
pub fn build_table_coral(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ TABLE_SALT ^ (variant as u64));
    let half_w = 13i32;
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
    let plate_z = 5 + (variant as i32);
    let plate_r = 9 + (variant as i32);

    // Pedestal stalk (`z = 0..=plate_z`).
    for z in 0..=plate_z {
        let sr = if z < 2 { 2 } else { 1 };
        for dy in -sr..=sr {
            for dx in -sr..=sr {
                if dx * dx + dy * dy <= sr * sr + 1 {
                    put(half_w + dx, half_w + dy, z, rows.limestone);
                }
            }
        }
    }

    // Main cantilevered scalloped plate + smaller upper tier on larger variants.
    for (pz, pr, ox) in [
        (plate_z, plate_r, 1i32),
        (plate_z + 3, (plate_r * 5) / 9, -2),
    ] {
        if pz >= MAX_LOW_CORAL_H - 1 || pr < 4 {
            continue;
        }
        for dy in -pr - 1..=pr + 1 {
            for dx in -pr - 1..=pr + 1 {
                let d2 = (dx - ox) * (dx - ox) + dy * dy;
                let scallop = ((hash3(s, [dx, dy, pz]) & 7) as i32) - 3;
                if d2 <= pr * pr + scallop * 2 {
                    let on_rim = d2 >= (pr - 1) * (pr - 1);
                    let m = if on_rim { rim_mat } else { plate_mat };
                    put(half_w + dx, half_w + dy, pz, m);
                    if !on_rim && d2 <= (pr * pr) / 3 {
                        put(half_w + dx, half_w + dy, pz - 1, rows.coral[2]);
                    }
                }
            }
        }
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    let remaps = vec![vec![(plate_mat, rows.coral[2]), (rim_mat, rows.coral[1])]];
    Item::new(Arc::new(prefab), [half_w, half_w, -1], 3)
        .with_remaps(remaps)
        .with_far(MipRule::AnySolid)
}

/// Grooved meandroid brain coral dome (`variant = 0, 1`) or fluted hollow-topped barrel sponge
/// (`variant = 2`), `8–11` voxels tall.
pub fn build_brain_or_sponge(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ BRAIN_SALT ^ (variant as u64));
    let half_w = 8i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = MAX_LOW_CORAL_H as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];

    if variant == 2 {
        // Fluted burnt-amber barrel sponge (`sponge-amber`) with a hollow osculum crater.
        let h = 10i32;
        let outer_r = 5i32;
        for z in 0..=h {
            let swell = if (2..=8).contains(&z) { 1 } else { 0 };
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
    } else {
        // Hemispherical brain coral dome with labyrinthine meandroid ridge bands.
        let r = 6 + (variant as i32);
        let ridge = if variant == 0 {
            rows.coral[3] // coral-olive
        } else {
            rows.coral[0] // coral-ochre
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
                            // Recessed meandroid surface groove.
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
    }

    let prefab = Prefab::from_fn([dim_xy as u32, dim_xy as u32, dim_z as u32], |l| {
        cells[l[0] as usize + dim_xy * (l[1] as usize + dim_xy * l[2] as usize)]
    });
    Item::new(Arc::new(prefab), [half_w, half_w, -1], 3).with_far(MipRule::AnySolid)
}

/// Coral-encrusted reef limestone bommie boulder (`13–17` voxels tall).
pub fn build_reef_boulder(seed: u64, variant: usize, rows: &Rows) -> Item {
    let s = mix64(seed ^ BOULDER_SALT ^ (variant as u64));
    let half_w = 9i32;
    let dim_xy = (2 * half_w + 1) as usize;
    let dim_z = MAX_TALL_CORAL_H as usize;
    let mut cells: Vec<Option<MaterialId>> = vec![None; dim_xy * dim_xy * dim_z];

    let rx = 7 + (variant as i32);
    let ry = 8 - (variant as i32);
    let hz = 13 + (variant as i32) * 3;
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
    Item::new(Arc::new(prefab), [half_w, half_w, -1], 2).with_far(MipRule::AnySolid)
}
