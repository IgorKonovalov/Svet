//! Bleached shoreline driftwood log and root-butt builders (ADR-0141, Plan 0200).
//!
//! Pure integer math (`0` floats, `0` `HashMap`). Every driftwood item rests flush at `z = 0`
//! and is marked `.resting()` so planted shoreline logs have `0` floating voxels across beach
//! berms, glacial lake shores and canyon wash banks.

use std::sync::Arc;

use svet_world::grow::SparseBricks;
use svet_world::hash::{hash3, mix64};
use svet_world::lod::MipRule;
use svet_world::plant::Item;
use svet_world::{MaterialId, Prefab};

use crate::{TRIG_ONE, dir256, pick_range};

const LOG_SALT: u64 = 0xD41F_7000_0000_0001;
const ROOT_BUTT_SALT: u64 = 0xD41F_8000_0000_0002;

/// Material rows required by shoreline driftwood builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriftwoodRows {
    /// Sun-bleached weathered outer driftwood bark/wood.
    pub outer: MaterialId,
    /// Pale exposed inner heartwood at snapped ends.
    pub inner: MaterialId,
}

/// Shoreline driftwood archetype kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriftwoodKind {
    /// Sun-bleached curved shoreline log with 1..=2 broken stub branches and snapped ends.
    BleachedLog,
    /// Shorter thicker bleached root-butt snag with crooked basal root prongs.
    RootButt,
}

/// Optional live-inspector knob overrides for driftwood builds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriftwoodOverrides {
    /// Override log length in voxels (`14..=72`).
    pub length: Option<u32>,
    /// Override trunk radius in voxels (`2..=6`).
    pub radius: Option<u32>,
    /// Override horizontal bow/bend amplitude in voxels (`0..=16`).
    pub bend: Option<i32>,
    /// Override stub branch / root prong count (`0..=6`).
    pub stubs: Option<u8>,
}

/// Output of building one shoreline driftwood specimen.
#[derive(Clone, Debug)]
pub struct GrownDriftwood {
    /// Plantable [`Item`] marked `.resting()` with `MipRule::Half` far copies.
    pub item: Item,
    /// Rasterised prefab resting flush at local `z = 0`.
    pub prefab: Prefab,
    /// Anchor voxel in prefab coordinates (`[cx, cy, 0]`).
    pub anchor: [i32; 3],
    /// Deterministic recipe hash.
    pub spec_hash: u64,
}

/// Builds one shoreline driftwood specimen with L1..L3 `MipRule::Half` far copies.
pub fn grow_driftwood(
    kind: DriftwoodKind,
    seed: u64,
    variant: usize,
    rows: DriftwoodRows,
    ov: DriftwoodOverrides,
) -> GrownDriftwood {
    grow_driftwood_opts(kind, seed, variant, rows, ov, true)
}

/// Like [`grow_driftwood`] but skips L1..L3 far copies for live `Specimens` stage restamping.
pub fn grow_driftwood_near(
    kind: DriftwoodKind,
    seed: u64,
    variant: usize,
    rows: DriftwoodRows,
    ov: DriftwoodOverrides,
) -> GrownDriftwood {
    grow_driftwood_opts(kind, seed, variant, rows, ov, false)
}

fn grow_driftwood_opts(
    kind: DriftwoodKind,
    seed: u64,
    variant: usize,
    rows: DriftwoodRows,
    ov: DriftwoodOverrides,
    with_far: bool,
) -> GrownDriftwood {
    let salt = match kind {
        DriftwoodKind::BleachedLog => LOG_SALT,
        DriftwoodKind::RootButt => ROOT_BUTT_SALT,
    };
    let s = mix64(seed ^ salt ^ (variant as u64));
    let pick = |k: i32, lo: i32, hi: i32| {
        pick_range(hash3(s, [k, 0, 0]), i64::from(lo), i64::from(hi)) as i32
    };

    let (default_len, default_r, default_stubs) = match kind {
        DriftwoodKind::BleachedLog => (26 + (variant as i32 % 4) * 7, 2 + (variant as i32 % 2), 2),
        DriftwoodKind::RootButt => (18 + (variant as i32 % 3) * 5, 3 + (variant as i32 % 2), 4),
    };
    let length = ov.length.map_or(default_len, |l| l.clamp(12, 72) as i32);
    let base_r = ov.radius.map_or(default_r, |r| r.clamp(2, 6) as i32);
    let bend = ov
        .bend
        .map_or(pick(1, 2, (length / 5).max(3)), |b| b.clamp(0, 16));
    let stubs = ov.stubs.map_or(default_stubs, |c| i32::from(c.clamp(0, 6)));

    let half_x = length / 2 + base_r + 12;
    let half_y = bend + base_r + 14;
    let max_z = base_r * 2 + 12;
    let lo = [-half_x, -half_y, 0];
    let box_sz = [
        (2 * half_x + 1) as u32,
        (2 * half_y + 1) as u32,
        max_z as u32,
    ];
    let mut sparse = SparseBricks::new(lo, box_sz);

    let sign = if (s & 1) == 0 { 1 } else { -1 };
    let steps = length.max(12);
    for st in 0..=steps {
        let t = (st * 256) / steps;
        let x = -length / 2 + (length * st) / steps;
        let bow = (sign * bend * 4 * t * (256 - t)) / (256 * 256);
        // Gentle taper from butt (`t = 0`) to tip (`t = 256`).
        let r_q8 = (base_r * 256 * (256 - (t * 88) / 256)) / 256;
        let r_vox = (r_q8 >> 8).max(1);
        // Rest cylinder belly strictly flush at `z = 0`.
        let cz = r_vox;
        let is_end = st == 0 || st == steps;
        paint_disk(&mut sparse, [x, bow, cz], r_q8, is_end, rows);
    }

    // Broken stub branches along the trunk (`BleachedLog`) or crooked root prongs at the butt
    // (`RootButt`). Every voxel is clamped to `z >= 0` so `.resting()` leaves `0` floating voxels.
    match kind {
        DriftwoodKind::BleachedLog => {
            for i in 0..stubs {
                let frac = pick(10 + i, 56, 208);
                let sx = -length / 2 + (length * frac) / 256;
                let sy = (sign * bend * 4 * frac * (256 - frac)) / (256 * 256);
                let sz = base_r;
                let side = if i % 2 == 0 { 1 } else { -1 };
                let blen = pick(20 + i, 4, 9);
                let rise = pick(30 + i, 2, 5);
                let fwd = pick(40 + i, -2, 4);
                paint_tapered_limb(
                    &mut sparse,
                    [sx, sy, sz],
                    [sx + fwd, sy + side * blen, (sz + rise).max(1)],
                    (base_r - 1).max(1),
                    rows,
                );
            }
        }
        DriftwoodKind::RootButt => {
            let butt = [-length / 2, 0, base_r];
            let phase = pick(12, 0, 255);
            for i in 0..stubs.max(3) {
                let az = (phase + (i * 256) / stubs.max(3) + pick(20 + i, -14, 14)).rem_euclid(256);
                let [ca, sa] = dir256(az);
                let plen = pick(30 + i, 5, 10);
                // Splay backward & radially from the butt face.
                let ex = butt[0] - pick(40 + i, 2, 6);
                let ey = butt[1] + ((i64::from(plen) * ca) / TRIG_ONE) as i32;
                let ez =
                    (butt[2] + ((i64::from(plen) * sa) / TRIG_ONE) as i32).clamp(0, base_r * 2 + 5);
                paint_tapered_limb(&mut sparse, butt, [ex, ey, ez], (base_r - 1).max(1), rows);
            }
        }
    }

    // Tight-crop with `min_z = 0`.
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
        let prefab = Prefab::from_fn([1, 1, 1], |_| Some(rows.outer));
        let item = Item::new(Arc::new(prefab.clone()), [0, 0, 0], 1).resting();
        return GrownDriftwood {
            item,
            prefab,
            anchor: [0, 0, 0],
            spec_hash: s,
        };
    }
    let tight_from = [lo[0] + b_lo[0], lo[1] + b_lo[1], lo[2] + b_lo[2]];
    let tight_sz = [0, 1, 2].map(|k| (b_hi[k] - b_lo[k] + 1) as u32);
    let prefab = sparse.prefab(tight_from, tight_sz);
    let anchor = [(tight_sz[0] / 2) as i32, (tight_sz[1] / 2) as i32, 0];
    let mut item = Item::new(Arc::new(prefab.clone()), anchor, 1)
        .resting()
        .with_footing(3)
        .with_fill_materials(vec![rows.outer, rows.inner]);
    if with_far {
        item = item.with_far(MipRule::Half);
    }
    GrownDriftwood {
        item,
        prefab,
        anchor,
        spec_hash: s,
    }
}

fn paint_disk(
    sparse: &mut SparseBricks,
    c: [i32; 3],
    r_q8: i32,
    open_end: bool,
    rows: DriftwoodRows,
) {
    let rad = (r_q8 >> 8) + 1;
    let r2 = i64::from(r_q8) * i64::from(r_q8);
    let inner_r2 = (r2 * 45) / 100;
    for dz in -rad..=rad {
        let z = c[2] + dz;
        if z < 0 {
            continue;
        }
        for dy in -rad..=rad {
            let d2 = (i64::from(dy) * 256).pow(2) + (i64::from(dz) * 256).pow(2);
            if d2 <= r2 {
                let mat = if open_end && d2 <= inner_r2 {
                    rows.inner
                } else {
                    rows.outer
                };
                sparse.set([c[0], c[1] + dy, z], mat);
            }
        }
    }
}

fn paint_tapered_limb(
    sparse: &mut SparseBricks,
    a: [i32; 3],
    b: [i32; 3],
    r0: i32,
    rows: DriftwoodRows,
) {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let steps = d[0].abs().max(d[1].abs()).max(d[2].abs()).max(1);
    for st in 0..=steps {
        let p = [
            a[0] + (d[0] * st) / steps,
            a[1] + (d[1] * st) / steps,
            (a[2] + (d[2] * st) / steps).max(0),
        ];
        let r = if st * 2 < steps { r0 } else { 1 };
        let open_tip = st == steps;
        for dz in -r..=r {
            if p[2] + dz < 0 {
                continue;
            }
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx * dx + dy * dy + dz * dz <= r * r {
                        let mat = if open_tip && dx == 0 && dy == 0 && dz == 0 {
                            rows.inner
                        } else {
                            rows.outer
                        };
                        sparse.set([p[0] + dx, p[1] + dy, p[2] + dz], mat);
                    }
                }
            }
        }
    }
}
