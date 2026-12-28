//! Named camera shots on [`super::MountainSource`].

use super::{LAKE_LEVEL, MountainSource};

/// Named camera shots on [`MountainSource`]: `lake` (glacial lake shore looking down the U-valley
/// toward the distant sunlit cirque massif), `ridge` (high-altitude overlook spanning kilometre
/// peak-to-valley relief), and `valley` (mid-wall flight near the conifer timberline).
pub const MOUNTAIN_SHOT_NAMES: [&str; 3] = ["lake", "ridge", "valley"];

/// A named camera pose: eye voxel and look-at target voxel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountainShot {
    /// Shot name from [`MOUNTAIN_SHOT_NAMES`].
    pub name: &'static str,
    /// Camera eye voxel coordinate.
    pub eye: [i32; 3],
    /// Camera look-at target voxel coordinate.
    pub target: [i32; 3],
}

impl MountainSource {
    /// Named camera shots on this seed's alpine valley and peaks.
    pub fn shot(&self, name: &str) -> Option<MountainShot> {
        let name = MOUNTAIN_SHOT_NAMES.into_iter().find(|&n| n == name)?;
        Some(match name {
            "lake" => {
                // Standing at human eye height on the cobble-strewn southern lakeshore looking
                // north down the calm glacial lake between conifer-clothed U-shaped valley walls
                // toward open alpine sky.
                let y = -60;
                let x = self.valley_x(y);
                let g = self.height(x, y).max(LAKE_LEVEL);
                let tx = self.valley_x(6_000);
                MountainShot {
                    name,
                    eye: [x, y, g + 18],
                    target: [tx, 6_000, g + 720],
                }
            }
            "ridge" => {
                // High-altitude alpine ridge overlook perched in open air on the west flank of
                // the glacial valley, framing the highest sunlit granite spire massif across the
                // valley at ~550-750 m (squarely inside the 1.024 km level-3 clip horizon) with
                // the forested valley floor and glacial lake below.
                let mut spire = (self.valley_x(3_800) + 4_200, 3_800, 0);
                for cy in (2_600..=5_400).step_by(200) {
                    let vx = self.valley_x(cy);
                    for dx in (3_000..=5_600).step_by(200) {
                        let cx = vx + dx;
                        let h = self.height(cx, cy);
                        if h > spire.2 {
                            spire = (cx, cy, h);
                        }
                    }
                }
                let (sx, sy, sh) = spire;
                let eye_y = sy - 3_200;
                let eye_x = sx - 4_600;
                let ground = self.height(eye_x, eye_y).max(LAKE_LEVEL);
                let eye_z = (ground + 600).max((sh * 58) / 100);
                MountainShot {
                    name,
                    eye: [eye_x, eye_y, eye_z],
                    target: [sx, sy, (sh * 76) / 100],
                }
            }
            _ => {
                // Mid-elevation valley flight near the subalpine conifer timberline looking along
                // the carved couloirs, snow pockets and open alpine sky gap.
                let y = 1_400;
                let x = self.valley_x(y) - 1_950;
                let g = self.height(x, y);
                let tx = self.valley_x(6_200) + 400;
                MountainShot {
                    name,
                    eye: [x, y, g + 160],
                    target: [tx, 6_200, g + 950],
                }
            }
        })
    }
}
