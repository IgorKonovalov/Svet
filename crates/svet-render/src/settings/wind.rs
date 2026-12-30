//! World-space directional gust wind setting for near-camera cosmetic vegetation
//! (`ADR-0129`, `Plan 0127 Phase 4`).

/// World-space directional gust wind for near-camera cosmetic vegetation (`ADR-0129`).
///
/// Evaluated statelessly from `(world_xy, height, time_s)` so wind ripples travel seamlessly
/// across bricks and frames. At `strength == 0.0` (`ADR-0076` rule 1), displacement is bit-exact
/// zero everywhere (`0` shear, `0` motion).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    /// Wind travel azimuth in degrees (`0` = `+x`, `90` = `+y`), wrapped to `[0, 360)`.
    pub direction_deg: f32,
    /// Breeze strength (`0.0` = bit-still, `~3.0` = gentle meadow breeze, `~8.0` = brisk gusting).
    pub strength: f32,
    /// Spatial wavelength of traveling gust waves in metres (`4.0..=64.0`).
    pub gust_scale_m: f32,
    /// Traveling gust wave speed in metres per second (`0.0..=20.0`).
    pub gust_speed: f32,
}

impl Wind {
    /// Bit-still wind (`strength == 0.0`, `ADR-0076` rule 1).
    pub const STILL: Self = Self {
        direction_deg: 35.0,
        strength: 0.0,
        gust_scale_m: 14.0,
        gust_speed: 3.5,
    };

    /// Clamps every field to its valid finite range.
    pub fn clamped(self) -> Self {
        let def = Self::default();
        Self {
            direction_deg: if self.direction_deg.is_finite() {
                self.direction_deg.rem_euclid(360.0)
            } else {
                def.direction_deg
            },
            strength: if self.strength.is_finite() {
                self.strength.clamp(0.0, 12.0)
            } else {
                0.0
            },
            gust_scale_m: if self.gust_scale_m.is_finite() {
                self.gust_scale_m.clamp(4.0, 64.0)
            } else {
                def.gust_scale_m
            },
            gust_speed: if self.gust_speed.is_finite() {
                self.gust_speed.clamp(0.0, 20.0)
            } else {
                def.gust_speed
            },
        }
    }

    /// Unit travel direction `(cos, sin)` in horizontal world XY.
    #[inline]
    pub fn dir_xy(self) -> [f32; 2] {
        let rad = self.direction_deg.to_radians();
        [rad.cos(), rad.sin()]
    }

    /// CPU reference ray-shear displacement `(dx, dy)` in world voxels at horizontal world
    /// position `world_xy_vox`, blade height `h_vox` above its host face, `voxel_size` metres
    /// per voxel, and elapsed time `time_s`, matching `subvoxel_walk.wgsl::svw_wind_base` and
    /// `fsr2/input.wgsl::sv_wind_disp`.
    pub fn displacement_vox(
        self,
        world_xy_vox: [f32; 2],
        h_vox: f32,
        voxel_size: f32,
        time_s: f32,
    ) -> [f32; 2] {
        if self.strength <= 0.0 || h_vox <= 0.0 {
            return [0.0, 0.0];
        }
        let w = self.clamped();
        let [dx, dy] = w.dir_xy();
        let [px, py] = [-dy, dx];
        let mx = world_xy_vox[0] * voxel_size;
        let my = world_xy_vox[1] * voxel_size;
        let u = mx * dx + my * dy;
        let v = mx * px + my * py;
        let k = std::f32::consts::TAU / w.gust_scale_m.max(1.0);
        let phase1 = k * (u - w.gust_speed * time_s) + 0.55 * (0.65 * k * v).sin();
        let gust1 = 0.5 + 0.5 * phase1.sin();
        let phase2 = 2.13 * k * (u - 1.25 * w.gust_speed * time_s) + 1.37 * k * v + 1.7;
        let gust2 = 0.5 + 0.5 * phase2.sin();
        let gust = 0.28 + 0.52 * (gust1 * gust1) + 0.20 * gust2;
        let flutter = (2.4 * (mx * 1.3 + my * 0.9) - (2.2 + 0.55 * w.gust_speed) * time_s).sin();
        let h_norm = (h_vox / 5.0).clamp(0.0, 1.2);
        let flex = h_norm * h_norm;
        let amp = (w.strength * 0.18).min(2.2) * flex;
        let mut ox = dx * (amp * gust) + px * (amp * 0.16 * flutter);
        let mut oy = dy * (amp * gust) + py * (amp * 0.16 * flutter);
        let len = (ox * ox + oy * oy).sqrt();
        if len > 1.85 {
            let s = 1.85 / len;
            ox *= s;
            oy *= s;
        }
        [ox, oy]
    }

    /// CPU reference coherent tree-crown bough sway `(dx, dy)` in world voxels at 3D world
    /// position `world_xyz_vox`, `voxel_size` metres per voxel, and elapsed time `time_s`,
    /// matching `subvoxel_walk.wgsl::svw_crown_bough_disp` and
    /// `fsr2/input.wgsl::sv_crown_bough_disp`. Returns bit-exact `[0.0, 0.0]` at
    /// `strength <= 0.0` (`ADR-0076` rule 1, `Plan 0174 Phase 2`).
    pub fn crown_displacement_vox(
        self,
        world_xyz_vox: [f32; 3],
        voxel_size: f32,
        time_s: f32,
    ) -> [f32; 2] {
        if self.strength <= 0.0 {
            return [0.0, 0.0];
        }
        let w = self.clamped();
        let [dx, dy] = w.dir_xy();
        let [px, py] = [-dy, dx];
        let mx = world_xyz_vox[0] * voxel_size;
        let my = world_xyz_vox[1] * voxel_size;
        let mz = world_xyz_vox[2] * voxel_size;
        let u = mx * dx + my * dy;
        let v = mx * px + my * py;
        let k = (std::f32::consts::TAU / w.gust_scale_m.max(1.0)) * 0.55;
        let phase1 =
            k * (u - 0.68 * w.gust_speed * time_s) + 0.45 * (0.5 * k * v).sin() + 0.14 * mz;
        let gust1 = 0.5 + 0.5 * phase1.sin();
        let phase2 = 1.65 * k * (u - 0.92 * w.gust_speed * time_s) + 0.85 * k * v + 1.1;
        let gust2 = 0.5 + 0.5 * phase2.sin();
        let sway = 0.25 + 0.55 * gust1 + 0.20 * gust2;
        let cross = (0.75 * k * (u + 0.5 * v) - (0.9 + 0.32 * w.gust_speed) * time_s).sin();
        let amp = (w.strength * 0.095).min(1.05);
        let mut ox = dx * (amp * sway) + px * (amp * 0.22 * cross);
        let mut oy = dy * (amp * sway) + py * (amp * 0.22 * cross);
        let len = (ox * ox + oy * oy).sqrt();
        if len > 1.25 {
            let s = 1.25 / len;
            ox *= s;
            oy *= s;
        }
        [ox, oy]
    }

    /// CPU reference pendulum ray-shear displacement `(dx, dy)` in world voxels for a hanging
    /// vine or willow strand at `world_xyz_vox` and downward drop `drop_vox` below its ceiling
    /// anchor, matching `subvoxel_walk.wgsl::svw_vine_disp` and
    /// `fsr2/input.wgsl::sv_vine_disp`. Returns bit-exact `[0.0, 0.0]` at `strength <= 0.0`
    /// and at the ceiling anchor (`drop_vox <= 0.0`) for all wind strengths (`Plan 0174 Phase 2`).
    pub fn vine_displacement_vox(
        self,
        world_xyz_vox: [f32; 3],
        drop_vox: f32,
        voxel_size: f32,
        time_s: f32,
    ) -> [f32; 2] {
        if self.strength <= 0.0 || drop_vox <= 0.0 {
            return [0.0, 0.0];
        }
        let w = self.clamped();
        let [dx, dy] = w.dir_xy();
        let [px, py] = [-dy, dx];
        let mx = world_xyz_vox[0] * voxel_size;
        let my = world_xyz_vox[1] * voxel_size;
        let u = mx * dx + my * dy;
        let v = mx * px + my * py;
        let k = std::f32::consts::TAU / w.gust_scale_m.max(1.0);
        let phase1 = k * (u - w.gust_speed * time_s) + 0.50 * (0.65 * k * v).sin();
        let gust1 = 0.5 + 0.5 * phase1.sin();
        let phase2 = 1.85 * k * (u - 1.15 * w.gust_speed * time_s) + 1.10 * k * v + 2.3;
        let gust2 = 0.5 + 0.5 * phase2.sin();
        let gust = 0.25 + 0.55 * (gust1 * gust1) + 0.20 * gust2;
        let pend_osc = (1.65 * time_s + 0.75 * (mx * 1.1 - my * 0.85)).sin();
        let d_norm = (drop_vox / 6.0).clamp(0.0, 1.5);
        let pend = d_norm * (0.45 + 0.55 * d_norm);
        let amp = (w.strength * 0.14).min(1.65) * pend;
        let mut ox = dx * (amp * gust) + px * (amp * 0.32 * pend_osc);
        let mut oy = dy * (amp * gust) + py * (amp * 0.32 * pend_osc);
        let len = (ox * ox + oy * oy).sqrt();
        if len > 1.65 {
            let s = 1.65 / len;
            ox *= s;
            oy *= s;
        }
        [ox, oy]
    }
}

impl Default for Wind {
    fn default() -> Self {
        Self {
            direction_deg: 35.0,
            strength: 3.0,
            gust_scale_m: 14.0,
            gust_speed: 3.5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ADR-0076` rule 1: at `strength == 0.0`, ray-shear displacement is bit-exact `[0.0, 0.0]`
    /// across all coordinates, heights, times, directions and gust speeds.
    #[test]
    fn zero_strength_produces_bit_exact_zero_shear_everywhere() {
        for dir in [0.0, 45.0, 137.5, 270.0] {
            for speed in [0.0, 3.5, 18.0] {
                let w = Wind {
                    direction_deg: dir,
                    strength: 0.0,
                    gust_scale_m: 12.0,
                    gust_speed: speed,
                };
                for t in [0.0, 0.5, 12.345, 999.0] {
                    for h in [0.0, 0.5, 2.5, 5.5] {
                        for p in [[0.0, 0.0], [-71.5, 1173.5], [512.25, -300.75]] {
                            let d = w.displacement_vox(p, h, 0.1, t);
                            assert_eq!(d[0].to_bits(), 0.0f32.to_bits());
                            assert_eq!(d[1].to_bits(), 0.0f32.to_bits());
                        }
                    }
                }
            }
        }
    }

    /// Positive wind strength bends blades along the wind direction, roots stay pinned at
    /// `h = 0`, stronger wind bends farther, and traveling gusts advance in time.
    #[test]
    fn positive_wind_bends_along_direction_and_travels_in_time() {
        let gentle = Wind {
            direction_deg: 0.0,
            strength: 3.0,
            gust_scale_m: 14.0,
            gust_speed: 3.5,
        };
        let brisk = Wind {
            strength: 8.0,
            ..gentle
        };
        assert_eq!(
            gentle.displacement_vox([10.0, 20.0], 0.0, 0.1, 1.0),
            [0.0, 0.0]
        );
        let dg = gentle.displacement_vox([10.0, 20.0], 5.0, 0.1, 1.0);
        let db = brisk.displacement_vox([10.0, 20.0], 5.0, 0.1, 1.0);
        assert!(dg[0] > 0.1, "expected +x lean for dir 0 deg, got {dg:?}");
        assert!(db[0] > dg[0], "brisk wind must bend farther than gentle");
        let dg_later = gentle.displacement_vox([10.0, 20.0], 5.0, 0.1, 2.2);
        assert_ne!(dg, dg_later, "traveling gust wave must evolve over time");
        // Bounded shear keeps blades inside the macro neighborhood.
        assert!((db[0] * db[0] + db[1] * db[1]).sqrt() <= 1.85 + 1e-5);
    }

    /// `Plan 0174 Phase 2`: at `wind.strength == 0.0`, crown and hanging-vine displacements are
    /// bit-exact `[0.0, 0.0]` across all coordinates, depths, times, directions and gust speeds.
    #[test]
    fn zero_strength_produces_bit_exact_zero_crown_and_vine_offset() {
        for dir in [0.0, 45.0, 137.5, 270.0] {
            for speed in [0.0, 3.5, 18.0] {
                let w = Wind {
                    direction_deg: dir,
                    strength: 0.0,
                    gust_scale_m: 14.0,
                    gust_speed: speed,
                };
                for t in [0.0, 0.5, 12.345, 999.0] {
                    for p in [
                        [0.0, 0.0, 0.0],
                        [-71.5, 1173.5, 540.25],
                        [512.25, -300.75, 48.0],
                    ] {
                        let dc = w.crown_displacement_vox(p, 0.1, t);
                        assert_eq!(dc[0].to_bits(), 0.0f32.to_bits());
                        assert_eq!(dc[1].to_bits(), 0.0f32.to_bits());
                        for drop in [0.0, 0.5, 4.0, 10.0] {
                            let dv = w.vine_displacement_vox(p, drop, 0.1, t);
                            assert_eq!(dv[0].to_bits(), 0.0f32.to_bits());
                            assert_eq!(dv[1].to_bits(), 0.0f32.to_bits());
                        }
                    }
                }
            }
        }
    }

    /// `Plan 0174 Phase 2`: a hanging strand's ceiling anchor (`drop_vox == 0.0`) has bit-exact
    /// zero offset for every wind strength, while tips below the anchor swing farther with depth
    /// and wind strength and stay within the macro neighborhood cap.
    #[test]
    fn hanging_vine_anchor_stays_pinned_and_tips_pendulum_sway() {
        for strength in [0.0, 1.5, 3.0, 8.0, 12.0] {
            let w = Wind {
                direction_deg: 25.0,
                strength,
                gust_scale_m: 14.0,
                gust_speed: 3.5,
            };
            for t in [0.0, 0.7, 3.1, 19.4] {
                for p in [[0.0, 0.0, 64.0], [-42.5, 89.25, 520.0]] {
                    let anchor = w.vine_displacement_vox(p, 0.0, 0.1, t);
                    assert_eq!(anchor[0].to_bits(), 0.0f32.to_bits());
                    assert_eq!(anchor[1].to_bits(), 0.0f32.to_bits());
                }
            }
        }
        let gentle = Wind {
            direction_deg: 0.0,
            strength: 3.0,
            gust_scale_m: 14.0,
            gust_speed: 3.5,
        };
        let brisk = Wind {
            strength: 8.0,
            ..gentle
        };
        let p = [12.0, 24.0, 560.0];
        let v_mid = gentle.vine_displacement_vox(p, 3.0, 0.1, 1.5);
        let v_tip = gentle.vine_displacement_vox(p, 8.0, 0.1, 1.5);
        let v_brisk = brisk.vine_displacement_vox(p, 8.0, 0.1, 1.5);
        let len = |d: [f32; 2]| (d[0] * d[0] + d[1] * d[1]).sqrt();
        assert!(len(v_mid) > 0.02, "mid vine must sway in breeze: {v_mid:?}");
        assert!(len(v_tip) > len(v_mid), "tip must swing farther than mid");
        assert!(
            len(v_brisk) > len(v_tip),
            "brisk wind must swing vine farther"
        );
        assert!(len(v_brisk) <= 1.65 + 1e-5);

        let c_gentle = gentle.crown_displacement_vox(p, 0.1, 1.5);
        let c_brisk = brisk.crown_displacement_vox(p, 0.1, 1.5);
        assert!(c_gentle[0] > 0.05, "crown must sway downwind: {c_gentle:?}");
        assert!(c_brisk[0] > c_gentle[0]);
        assert!(len(c_brisk) <= 1.25 + 1e-5);
    }
}
