//! Pure-integer arched spine and pinnate blade builder (Plan 0200, ADR-0141).
//!
//! Rasterises an arched curved rachis with optional tapered lateral pinnae and upward V-bank
//! dihedral lift. Strictly plant- and biome-agnostic; zero floats.

use crate::grow::SparseBricks;
use crate::material::MaterialId;
use crate::prefab::Prefab;
use crate::shape::vessel::{TRIG_ONE, dir256};

/// Pure-integer arched spine / pinnate blade specification (Plan 0200).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrondSpec {
    /// Deterministic seed (reserved for subtle micro-jitter).
    pub seed: u64,
    /// Horizontal reach of the arched spine in voxels (`>= 2`).
    pub length: u32,
    /// Peak vertical rise above origin in voxels.
    pub arch_height: u32,
    /// Vertical drop at outer tip below peak in voxels.
    pub tip_droop: i32,
    /// Azimuth in `1/256`ths of a full turn.
    pub azimuth_256: i32,
    /// Maximum lateral pinna half-width in voxels (`0` = simple ribbon blade).
    pub pinna_width: u8,
    /// Step spacing between lateral pinnae along the spine (`<= 1` = continuous, `2..=4` = pinnate).
    pub pinna_step: u8,
    /// Upward V-bank lift of pinna tips in `1/256`ths (`0` = flat, `64..=128` = V-trough).
    pub v_bank_q8: u8,
    /// Spine/rachis material.
    pub spine_material: MaterialId,
    /// Lateral blade/pinna material.
    pub blade_material: MaterialId,
}

/// Builds a standalone arched frond [`Prefab`] resting flush at local `z = 0`.
///
/// # Panics
///
/// When `spec.length < 2`.
pub fn frond(spec: &FrondSpec) -> Prefab {
    assert!(spec.length >= 2, "frond length must be at least 2");
    let pad = spec.length as i32 + i32::from(spec.pinna_width) + 4;
    let h_max = (spec.arch_height as i32 + i32::from(spec.pinna_width) + 4).max(4);
    let lo = [-pad, -pad, 0];
    let size = [(2 * pad + 1) as u32, (2 * pad + 1) as u32, h_max as u32];
    let mut sparse = SparseBricks::new(lo, size);
    let bounds = paint_frond_tracked(spec, [0, 0, 0], &mut sparse);
    let Some((b_lo, b_hi)) = bounds else {
        return Prefab::from_fn([1, 1, 1], |_| Some(spec.spine_material));
    };
    let tight = [0, 1, 2].map(|k| (b_hi[k] - b_lo[k] + 1) as u32);
    sparse.prefab(b_lo, tight)
}

/// Paints `spec` directly into `out` rooted at `origin` (clamped to `z >= origin[2]`).
///
/// # Panics
///
/// When `spec.length < 2`.
pub fn paint_frond(spec: &FrondSpec, origin: [i32; 3], out: &mut SparseBricks) {
    let _ = paint_frond_tracked(spec, origin, out);
}

fn paint_frond_tracked(
    spec: &FrondSpec,
    origin: [i32; 3],
    out: &mut SparseBricks,
) -> Option<([i32; 3], [i32; 3])> {
    assert!(spec.length >= 2, "frond length must be at least 2");
    let [fx, fy] = dir256(spec.azimuth_256);
    let [px, py] = [-fy, fx];
    let len = i64::from(spec.length);
    let peak = i64::from(spec.arch_height);
    let end_z = peak - i64::from(spec.tip_droop);
    let quad_amp = (peak - end_z / 2).max(0);
    let steps = (spec.length * 2).max(4);
    let step_mod = u32::from(spec.pinna_step).max(1);

    let mut b_lo = [i32::MAX; 3];
    let mut b_hi = [i32::MIN; 3];
    let mut wrote = false;
    let mut mark = |v: [i32; 3], m: MaterialId, out: &mut SparseBricks| {
        if v[2] < origin[2] {
            return;
        }
        out.set(v, m);
        for k in 0..3 {
            b_lo[k] = b_lo[k].min(v[k]);
            b_hi[k] = b_hi[k].max(v[k]);
        }
        wrote = true;
    };

    for s in 0..=steps {
        let t = i64::from(s) * 256 / i64::from(steps);
        let d_q8 = t * len;
        let rx = (d_q8 * fx) / (256 * TRIG_ONE);
        let ry = (d_q8 * fy) / (256 * TRIG_ONE);
        let rz = ((end_z * t + (4 * quad_amp * t * (256 - t)) / 256) / 256).max(0);
        let spine = [
            origin[0] + rx as i32,
            origin[1] + ry as i32,
            origin[2] + rz as i32,
        ];
        // Spine transitions to blade material at the very tip.
        let spine_mat = if t > 224 {
            spec.blade_material
        } else {
            spec.spine_material
        };
        mark(spine, spine_mat, out);

        if spec.pinna_width > 0 && (24..=244).contains(&t) && s % step_mod == 0 {
            let env_q8 = (4 * t * (256 - t)) / 256; // 0 at ends, 256 at mid-spine
            let w = ((i64::from(spec.pinna_width) * env_q8 + 128) / 256) as i32;
            for side in [-1i64, 1] {
                for k in 1..=w {
                    let kk = i64::from(k);
                    let sweep = kk / 3;
                    let lx = (side * kk * px + sweep * fx) / TRIG_ONE;
                    let ly = (side * kk * py + sweep * fy) / TRIG_ONE;
                    let lz = (kk * i64::from(spec.v_bank_q8) + 128) / 256;
                    let v = [
                        spine[0] + lx as i32,
                        spine[1] + ly as i32,
                        (spine[2] + lz as i32).max(origin[2]),
                    ];
                    mark(v, spec.blade_material, out);
                }
            }
        }
    }
    wrote.then_some((b_lo, b_hi))
}
