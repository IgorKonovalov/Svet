//! Named camera shots (`shore`, `lagoon`, `reef`, `overlook`) for the tropical atoll
//! (`Plan 0183 Phase 2`).
//!
//! - `shore`: on Motu 0's pass-side white-sand beach spit in `AIR`, framed by leaning coconut
//!   palms on the beach flank and looking across shallow turquoise lagoon water and the barrier
//!   reef drop-off out to the unbroken `1 km` pelagic cobalt ocean horizon.
//! - `lagoon`: on the dry crest of the central tidal sandbar in `AIR`, ready for `--walk`
//!   wading across `1–5 m` turquoise shallows toward the lagoon 3D karst sea-stack and Motu 0.
//! - `reef`: submerged at `z < SEA_LEVEL_Z - 15` inside the sunlit barrier-reef pass canyon,
//!   `~18` voxels in front of the coral-encrusted 3D karst reef arch, pitched upward through
//!   the `>= 30`-voxel arch portal directly into the 48.6-deg Snell's window.
//! - `overlook`: perched in `AIR` off the summit brink of the `>= 170`-voxel coastal karst
//!   headland (`Stack 0`), looking down across Motu 0's palm grove, the winding sandbars, the
//!   turquoise carbonate lagoon and the `1 km` cobalt open ocean.

use crate::bathymetry::{SEA_LEVEL_Z, dir_q12};
use crate::{AtollSource, SHOT_NAMES, Shot};

/// Resolves named shot `name` (`SHOT_NAMES`) on `source` in pure integer math.
pub fn resolve(source: &AtollSource, name: &str) -> Option<Shot> {
    let name = SHOT_NAMES.into_iter().find(|&n| n == name)?;
    let mk = |eye, target| Shot { name, eye, target };
    let atoll = &source.atoll;
    let karst = &source.karst;

    Some(match name {
        "shore" => {
            // Stand on Motu 0's dry beach near its `b` spit, looking across shallow turquoise
            // back-reef water and the reef drop-off out to the unbroken 1 km pelagic horizon
            // while keeping Motu 0's palm-lined beach sweep inside the side frustum.
            let spit_q = [
                (atoll.motus[0].a[0] + atoll.motus[0].b[0] * 5) / 6,
                (atoll.motus[0].a[1] + atoll.motus[0].b[1] * 5) / 6,
            ];
            let base_xy = atoll.unwarped_xy(spit_q);
            let out_dir = dir_q12(atoll.base_angle.wrapping_add(7));
            // Pick a dry sandy beach column (`bed_z` around `+6..+18`) clear of any karst cliff.
            let mut eye_xy = base_xy;
            for step in (0..=140).step_by(10) {
                let cand = [
                    base_xy[0] + (((i64::from(out_dir[0]) * i64::from(step)) >> 12) as i32),
                    base_xy[1] + (((i64::from(out_dir[1]) * i64::from(step)) >> 12) as i32),
                ];
                let bed = atoll.column(cand[0], cand[1]).bed_z;
                let top = karst.solid_top(cand[0], cand[1], bed, &source.rows);
                if (4..=16).contains(&top) {
                    eye_xy = cand;
                    break;
                }
            }
            let ground = karst
                .solid_top(
                    eye_xy[0],
                    eye_xy[1],
                    atoll.column(eye_xy[0], eye_xy[1]).bed_z,
                    &source.rows,
                )
                .max(SEA_LEVEL_Z + 1);
            let eye = [eye_xy[0], eye_xy[1], ground + 22];
            let target = [
                eye_xy[0] + (((i64::from(out_dir[0]) * 1_800) >> 12) as i32),
                eye_xy[1] + (((i64::from(out_dir[1]) * 1_800) >> 12) as i32),
                SEA_LEVEL_Z - 35,
            ];
            mk(eye, target)
        }
        "lagoon" => {
            // Stand on the dry crest of central `sandbars[0]`, facing the freestanding lagoon
            // 3D karst sea-stack (`karst.stacks[1]`) across the shallow turquoise lagoon.
            let mid_q = [
                (atoll.sandbars[0].a[0] + atoll.sandbars[0].b[0]) / 2,
                (atoll.sandbars[0].a[1] + atoll.sandbars[0].b[1]) / 2,
            ];
            let bar_xy = atoll.unwarped_xy(mid_q);
            let ground = karst
                .solid_top(
                    bar_xy[0],
                    bar_xy[1],
                    atoll.column(bar_xy[0], bar_xy[1]).bed_z,
                    &source.rows,
                )
                .max(SEA_LEVEL_Z);
            let stack = &karst.stacks[1];
            mk(
                [bar_xy[0], bar_xy[1], ground + 18],
                [stack.center[0], stack.center[1], SEA_LEVEL_Z + 42],
            )
        }
        "reef" => {
            // Submerged `19` voxels (`1.9 m`) up-channel from the 3D karst reef arch center at
            // `z = -35` (`< SEA_LEVEL_Z - 15`), aiming upward through the `36`-voxel-tall water
            // opening under `soffit_z = -11` directly into Snell's window (`> 41.4 deg`).
            let arch = &karst.arch;
            let back = 19i64;
            let fwd = 14i64;
            let eye = [
                arch.center[0] - (((i64::from(arch.along_q12[0]) * back) >> 12) as i32),
                arch.center[1] - (((i64::from(arch.along_q12[1]) * back) >> 12) as i32),
                -35,
            ];
            let target = [
                arch.center[0] + (((i64::from(arch.along_q12[0]) * fwd) >> 12) as i32),
                arch.center[1] + (((i64::from(arch.along_q12[1]) * fwd) >> 12) as i32),
                -11,
            ];
            mk(eye, target)
        }
        _ => {
            // Perched in clear `AIR` just off the lagoon-facing summit brink of `karst.stacks[0]`
            // (`peak_z >= 172`), looking down across Motu 0's palm beach, the lagoon sandbars,
            // the barrier reef and the 1 km cobalt open ocean.
            let head = &karst.stacks[0];
            let lag_mid = atoll.unwarped_xy(atoll.sandbars[0].b);
            let dx = lag_mid[0] - head.center[0];
            let dy = lag_mid[1] - head.center[1];
            let step_r = (head.radius * 28) / 100;
            let norm = (dx.abs().max(dy.abs())).max(1);
            let brink_xy = [
                head.center[0] + (dx * step_r) / norm,
                head.center[1] + (dy * step_r) / norm,
            ];
            let top = karst.solid_top(
                brink_xy[0],
                brink_xy[1],
                atoll.column(brink_xy[0], brink_xy[1]).bed_z,
                &source.rows,
            );
            let eye_z = top.max(head.peak_z - 6) + 18;
            mk(
                [brink_xy[0], brink_xy[1], eye_z],
                [lag_mid[0], lag_mid[1], SEA_LEVEL_Z - 15],
            )
        }
    })
}
