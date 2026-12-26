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
//! - `overlook`: perched in `AIR` off the summit brink of the `~31 m` (`~308`-voxel) coastal
//!   karst headland (`Stack 0`), looking down across Motu 0's palm grove, the winding sandbars,
//!   the turquoise carbonate lagoon and the `1 km` cobalt open ocean.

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
            // Stand right at Motu 0's sunlit wet/dry white-sand waterline (`top in 1..=4`),
            // looking westward past Motu 0's palm-crowned `b` spit across shallow turquoise
            // carbonate water, twin offshore volcanic peaks (`ref-2.jpg`) and the barrier-reef
            // drop-off out to the `1 km` open-ocean horizon.
            let anchor_q = [
                (atoll.motus[0].a[0] * 3 + atoll.motus[0].b[0] * 4) / 7,
                (atoll.motus[0].a[1] * 3 + atoll.motus[0].b[1] * 4) / 7,
            ];
            let base_xy = atoll.unwarped_xy(anchor_q);
            let sea_dir = dir_q12(atoll.base_angle.wrapping_add(2));
            let mut eye_xy = base_xy;
            for step in (0..=400).step_by(8) {
                let cand = [
                    base_xy[0] + (((i64::from(sea_dir[0]) * i64::from(step)) >> 12) as i32),
                    base_xy[1] + (((i64::from(sea_dir[1]) * i64::from(step)) >> 12) as i32),
                ];
                let bed = atoll.column(cand[0], cand[1]).bed_z;
                let top = karst.solid_top(cand[0], cand[1], bed, &source.rows);
                if (1..=4).contains(&top) {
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
            let eye = [eye_xy[0], eye_xy[1], ground + 18];
            let spit_xy = atoll.unwarped_xy(atoll.motus[0].b);
            let out_dir = dir_q12(atoll.base_angle.wrapping_add(7));
            let target = [
                spit_xy[0] + (((i64::from(out_dir[0]) * 1_250) >> 12) as i32),
                spit_xy[1] + (((i64::from(out_dir[1]) * 1_250) >> 12) as i32),
                SEA_LEVEL_Z - 20,
            ];
            mk(eye, target)
        }
        "lagoon" => {
            // Stand on the dry crest of central `sandbars[0]`, facing the freestanding `27.5 m`
            // lagoon 3D karst sea-stack (`karst.stacks[6]`) and the towering `81 m` offshore
            // volcanic peak silhouette behind it across the shallow turquoise lagoon.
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
            let stack = &karst.stacks[6];
            mk(
                [bar_xy[0], bar_xy[1], ground + 18],
                [stack.center[0], stack.center[1], SEA_LEVEL_Z + 95],
            )
        }
        "reef" => {
            // Submerged `13` voxels (`1.3 m`) up-channel from the 3D karst reef arch center at
            // `z = -38` (`< SEA_LEVEL_Z - 15`), pitched `~52 deg` upward so rays through the
            // `36`-voxel arch opening (`41.4 deg .. 53.5 deg` elevation) look straight into
            // Snell's window while the curved arch rib silhouettes across the upper portal.
            let arch = &karst.arch;
            let back = 13i64;
            let fwd = 12i64;
            let eye = [
                arch.center[0] - (((i64::from(arch.along_q12[0]) * back) >> 12) as i32),
                arch.center[1] - (((i64::from(arch.along_q12[1]) * back) >> 12) as i32),
                -38,
            ];
            let target = [
                arch.center[0] + (((i64::from(arch.along_q12[0]) * fwd) >> 12) as i32),
                arch.center[1] + (((i64::from(arch.along_q12[1]) * fwd) >> 12) as i32),
                -6,
            ];
            mk(eye, target)
        }
        _ => {
            // Perched in clear `AIR` off the lagoon-facing summit brink of the `~31 m` Seychelles
            // coastal headland (`karst.stacks[0]`), looking down across Motu 0's `18–28 m` palm
            // grove, the turquoise lagoon, the central sandbars, the lagoon sea-stack and the
            // dramatic `61–81 m` offshore twin volcanic peak silhouettes toward the `1 km` horizon.
            let head = &karst.stacks[0];
            let lag_mid = atoll.unwarped_xy(atoll.sandbars[0].b);
            let dx = lag_mid[0] - head.center[0];
            let dy = lag_mid[1] - head.center[1];
            let step_r = (head.radius * 30) / 100;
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
            let eye_z = top.max(head.peak_z - 12) + 22;
            mk(
                [brink_xy[0], brink_xy[1], eye_z],
                [lag_mid[0], lag_mid[1], SEA_LEVEL_Z + 20],
            )
        }
    })
}
