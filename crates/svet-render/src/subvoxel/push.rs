//! Camera-centered decaying `64 KiB` (`128 x 128` `Rg16Float`) entity push-bending texture
//! (`ADR-0129`, `Plan 0127 Phase 4`).
//!
//! Moving entities (walking spiders, creatures, physics props) part and flatten grass blades
//! radially outward along their trail; cells decay exponentially back to exact `[0.0, 0.0]`
//! so blades spring back upright once the entity passes and zero GPU work runs when idle.

use std::sync::OnceLock;

/// Edge of the camera-centered 2D push grid (`128 x 128` cells = `64 m x 64 m` at `0.5 m`/cell).
pub(crate) const PUSH_GRID_EDGE: u32 = 128;
/// Cell size in metres (`0.5 m` -> `5.0` world voxels at `0.10 m/voxel`).
pub(crate) const PUSH_CELL_M: f32 = 0.5;
/// Exponential spring-back time constant in seconds (`e^-1` recovery in `2.2 s`).
pub(crate) const PUSH_RECOVERY_S: f32 = 2.2;
/// Maximum radial push magnitude stored in a cell, in world voxels (`1.75` voxels = `17.5 cm`).
const PUSH_MAX_VOX: f32 = 1.75;
/// Threshold below which decayed push snaps cleanly to exact `0.0`.
const PUSH_EPS: f32 = 1.0e-3;
/// Total GPU bytes of the `128 x 128` `Rg16Float` push texture (`64 KiB`).
pub(crate) const PUSH_TEX_BYTES: u64 = (PUSH_GRID_EDGE * PUSH_GRID_EDGE * 4) as u64;

/// Pure CPU simulation state for the camera-centered `128 x 128` entity push grid.
#[derive(Debug)]
pub(crate) struct EntityPushField {
    origin_cell: [i32; 2],
    initialized: bool,
    /// Horizontal push vectors `(px, py)` in world voxels, row-major `[x + 128 * y]`.
    cells: Vec<[f32; 2]>,
    /// Reusable scratch buffer for world-locked grid shifts on camera movement.
    scratch: Vec<[f32; 2]>,
    /// Reusable packed IEEE-754 `f16` upload buffer (`128 * 128 * 2` `u16`s = `64 KiB`).
    packed: Vec<u16>,
    /// Whether any cell currently holds a non-zero push vector.
    active: bool,
    /// Whether the GPU texture needs an upload this frame.
    dirty: bool,
}

impl Default for EntityPushField {
    fn default() -> Self {
        let len = (PUSH_GRID_EDGE * PUSH_GRID_EDGE) as usize;
        Self {
            origin_cell: [0, 0],
            initialized: false,
            cells: vec![[0.0; 2]; len],
            scratch: vec![[0.0; 2]; len],
            packed: vec![0u16; len * 2],
            active: false,
            dirty: false,
        }
    }
}

impl EntityPushField {
    /// Steps the push field for one frame: shifts the camera-centered window without losing
    /// world-locked trails, decays existing push exponentially toward `0`, and stamps every
    /// nearby entity AABB `[lo, hi]` (world voxels) radially outward.
    pub(crate) fn step(
        &mut self,
        eye_vox: [f32; 3],
        voxel_size: f32,
        dt_s: f32,
        entity_boxes: impl IntoIterator<Item = [[f32; 3]; 2]>,
    ) {
        let cell_vox = (PUSH_CELL_M / voxel_size.max(1e-4)).max(1.0);
        let half = (PUSH_GRID_EDGE / 2) as i32;
        let next_origin = [
            (eye_vox[0] / cell_vox).floor() as i32 - half,
            (eye_vox[1] / cell_vox).floor() as i32 - half,
        ];

        let mut changed = false;
        if !self.initialized {
            self.origin_cell = next_origin;
            self.initialized = true;
        } else if next_origin != self.origin_cell {
            let dx = next_origin[0] - self.origin_cell[0];
            let dy = next_origin[1] - self.origin_cell[1];
            self.origin_cell = next_origin;
            if self.active {
                let n = PUSH_GRID_EDGE as i32;
                self.scratch.fill([0.0; 2]);
                for y in 0..n {
                    let sy = y + dy;
                    if !(0..n).contains(&sy) {
                        continue;
                    }
                    for x in 0..n {
                        let sx = x + dx;
                        if (0..n).contains(&sx) {
                            self.scratch[(x + n * y) as usize] = self.cells[(sx + n * sy) as usize];
                        }
                    }
                }
                std::mem::swap(&mut self.cells, &mut self.scratch);
                changed = true;
            }
        }

        // Exponential spring-back recovery.
        let mut any_nonzero = false;
        if self.active {
            let dt = dt_s.clamp(0.0, 0.25);
            let decay = if dt > 0.0 {
                (-dt / PUSH_RECOVERY_S).exp()
            } else {
                1.0
            };
            for c in &mut self.cells {
                if c[0] != 0.0 || c[1] != 0.0 {
                    c[0] *= decay;
                    c[1] *= decay;
                    if c[0] * c[0] + c[1] * c[1] < PUSH_EPS * PUSH_EPS {
                        *c = [0.0, 0.0];
                    } else {
                        any_nonzero = true;
                    }
                    changed = true;
                }
            }
        }

        // Stamp nearby entity footprints radially outward so grass parts cleanly along trails.
        let n = PUSH_GRID_EDGE as i32;
        let ox = self.origin_cell[0] as f32 * cell_vox;
        let oy = self.origin_cell[1] as f32 * cell_vox;
        for [lo, hi] in entity_boxes {
            if !lo.iter().chain(hi.iter()).all(|x| x.is_finite()) {
                continue;
            }
            // Skip high-altitude entities well above the camera's vegetation slice.
            if (lo[2] - eye_vox[2]).abs() > 140.0 && (hi[2] - eye_vox[2]).abs() > 140.0 {
                continue;
            }
            let cx = 0.5 * (lo[0] + hi[0]);
            let cy = 0.5 * (lo[1] + hi[1]);
            let body_r = 0.5 * (hi[0] - lo[0]).max(hi[1] - lo[1]).max(4.0);
            let r_outer = (body_r + 3.5).min(24.0);
            let x0 = (((cx - r_outer - ox) / cell_vox).floor() as i32).max(0);
            let x1 = (((cx + r_outer - ox) / cell_vox).ceil() as i32).min(n - 1);
            let y0 = (((cy - r_outer - oy) / cell_vox).floor() as i32).max(0);
            let y1 = (((cy + r_outer - oy) / cell_vox).ceil() as i32).min(n - 1);
            if x0 > x1 || y0 > y1 {
                continue;
            }
            for gy in y0..=y1 {
                let wy = oy + (gy as f32 + 0.5) * cell_vox;
                let dy = wy - cy;
                for gx in x0..=x1 {
                    let wx = ox + (gx as f32 + 0.5) * cell_vox;
                    let dx = wx - cx;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist >= r_outer {
                        continue;
                    }
                    let fall = (1.0 - dist / r_outer).clamp(0.0, 1.0);
                    let mag = PUSH_MAX_VOX * (fall * (2.0 - fall));
                    let (ux, uy) = if dist > 0.25 {
                        (dx / dist, dy / dist)
                    } else {
                        // Deterministic outward parting right at footprint center.
                        let ang = ((gx.wrapping_mul(37) ^ gy.wrapping_mul(91)) & 15) as f32
                            * (std::f32::consts::TAU / 16.0);
                        (ang.cos(), ang.sin())
                    };
                    let tx = ux * mag;
                    let ty = uy * mag;
                    let slot = &mut self.cells[(gx + n * gy) as usize];
                    let cur_sq = slot[0] * slot[0] + slot[1] * slot[1];
                    if mag * mag >= cur_sq * 0.65 {
                        slot[0] = slot[0] * 0.20 + tx * 0.80;
                        slot[1] = slot[1] * 0.20 + ty * 0.80;
                        any_nonzero = true;
                        changed = true;
                    }
                }
            }
        }

        self.active = any_nonzero;
        self.dirty |= changed;
    }

    /// World-voxel `(origin_x, origin_y, inv_cell_vox, active_flag)` uniform values.
    pub(crate) fn uniform_origin(&self, voxel_size: f32) -> [f32; 4] {
        let cell_vox = (PUSH_CELL_M / voxel_size.max(1e-4)).max(1.0);
        [
            self.origin_cell[0] as f32 * cell_vox,
            self.origin_cell[1] as f32 * cell_vox,
            1.0 / cell_vox,
            if self.active { 1.0 } else { 0.0 },
        ]
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active
    }

    /// Packs cells into IEEE-754 `Rg16Float` bytes if dirty, returning `Some(bytes)` when an
    /// upload is needed.
    pub(crate) fn take_upload_bytes(&mut self) -> Option<&[u8]> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        for (i, &[px, py]) in self.cells.iter().enumerate() {
            self.packed[2 * i] = f32_to_f16(px);
            self.packed[2 * i + 1] = f32_to_f16(py);
        }
        Some(bytemuck::cast_slice(&self.packed))
    }

    /// Reads the push vector `(px, py)` at world horizontal coordinate `world_xy_vox` (for tests).
    #[cfg(test)]
    pub(crate) fn sample_vox(&self, world_xy_vox: [f32; 2], voxel_size: f32) -> [f32; 2] {
        let cell_vox = (PUSH_CELL_M / voxel_size.max(1e-4)).max(1.0);
        let gx = (world_xy_vox[0] / cell_vox).floor() as i32 - self.origin_cell[0];
        let gy = (world_xy_vox[1] / cell_vox).floor() as i32 - self.origin_cell[1];
        let n = PUSH_GRID_EDGE as i32;
        if (0..n).contains(&gx) && (0..n).contains(&gy) {
            self.cells[(gx + n * gy) as usize]
        } else {
            [0.0, 0.0]
        }
    }
}

/// GPU resources for the decaying `64 KiB` entity push texture (lazily created with the pool).
pub(crate) struct EntityPushGpu {
    texture: OnceLock<wgpu::Texture>,
    placeholder: wgpu::Texture,
}

impl EntityPushGpu {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let placeholder = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("subvoxel push placeholder"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Self {
            texture: OnceLock::new(),
            placeholder,
        }
    }

    pub(crate) fn ensure_texture(&self, device: &wgpu::Device) -> &wgpu::Texture {
        self.texture.get_or_init(|| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("subvoxel entity push"),
                size: wgpu::Extent3d {
                    width: PUSH_GRID_EDGE,
                    height: PUSH_GRID_EDGE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        })
    }

    pub(crate) fn active_texture(&self) -> &wgpu::Texture {
        self.texture.get().unwrap_or(&self.placeholder)
    }

    pub(crate) fn reserved_bytes(&self) -> u64 {
        if self.texture.get().is_some() {
            PUSH_TEX_BYTES
        } else {
            0
        }
    }

    pub(crate) fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        let tex = self.ensure_texture(device);
        queue.write_texture(
            tex.as_image_copy(),
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(PUSH_GRID_EDGE * 4),
                rows_per_image: Some(PUSH_GRID_EDGE),
            },
            wgpu::Extent3d {
                width: PUSH_GRID_EDGE,
                height: PUSH_GRID_EDGE,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// Converts finite `f32` to IEEE-754 binary16 (`u16`) without external dependencies.
/// Non-finite inputs return `0`, and magnitudes above `65504.0` clamp to `0x7BFF`.
#[inline]
fn f32_to_f16(v: f32) -> u16 {
    if !v.is_finite() {
        return 0;
    }
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    let mant = bits & 0x007F_FFFF;
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let m = (mant | 0x0080_0000) >> (1 - exp);
        sign | ((m + 0x1000) >> 13) as u16
    } else if exp >= 31 {
        sign | 0x7BFF
    } else {
        let mag = ((exp as u16) << 10) + ((mant + 0x1000) >> 13) as u16;
        sign | mag.min(0x7BFF)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An entity crossing a meadow cell pushes grass radially outward on both sides of its path,
    /// leaves a world-locked trail across camera moves, and decays smoothly back to exact zero.
    #[test]
    fn entity_pushes_grass_outward_and_decays_back_to_zero() {
        let mut field = EntityPushField::default();
        let eye = [0.0, 0.0, 50.0];
        let spider = [[18.5, 18.5, 48.0], [26.5, 26.5, 54.0]]; // center (22.5, 22.5), radius 4 vox

        // Frame 0: spider stands at cell center (22.5, 22.5).
        field.step(eye, 0.1, 1.0 / 60.0, [spider]);
        assert!(field.is_active());
        let right = field.sample_vox([27.5, 22.5], 0.1);
        let left = field.sample_vox([17.5, 22.5], 0.1);
        let north = field.sample_vox([22.5, 27.5], 0.1);
        assert!(right[0] > 0.4, "east of spider must bend +x, got {right:?}");
        assert!(left[0] < -0.4, "west of spider must bend -x, got {left:?}");
        assert!(
            north[1] > 0.4,
            "north of spider must bend +y, got {north:?}"
        );

        // Camera shifts by 1 m (+10 vox): trail stays world-locked at (27.5, 22.5)!
        field.step([10.0, 5.0, 50.0], 0.1, 0.1, []);
        let right_after_move = field.sample_vox([27.5, 22.5], 0.1);
        assert!(
            right_after_move[0] > 0.3 && right_after_move[0] < right[0],
            "trail must stay world-locked and start decaying: before={right:?}, after={right_after_move:?}"
        );

        // Advance time with no entities -> monotonic exponential recovery back to exact zero.
        let mut prev_mag = right_after_move[0];
        for _ in 0..120 {
            field.step([10.0, 5.0, 50.0], 0.1, 0.2, []);
            let cur = field.sample_vox([27.5, 22.5], 0.1)[0];
            assert!(cur <= prev_mag + 1e-6);
            prev_mag = cur;
        }
        assert_eq!(prev_mag, 0.0);
        assert!(!field.is_active());
    }

    #[test]
    fn f32_to_f16_handles_rounding_carry_clamping_and_non_finite() {
        assert_eq!(f32_to_f16(0.0), 0x0000);
        assert_eq!(f32_to_f16(-0.0), 0x8000);
        // Mantissa rounding carry increments odd exponents cleanly instead of bitwise-ORing.
        assert_eq!(f32_to_f16(0.4999), 0x3800);
        assert_eq!(f32_to_f16(0.12498), 0x3000);
        assert_eq!(f32_to_f16(1.9999), 0x4000);
        assert_eq!(f32_to_f16(-1.75), 0xBF00);
        // Subnormal carry into exp = 1 (smallest normal 2^-14 = 0x0400).
        assert_eq!(f32_to_f16(6.103_5e-5), 0x0400);
        // Overflow clamps to max finite half 65504.0 (0x7BFF), never Inf.
        assert_eq!(f32_to_f16(70_000.0), 0x7BFF);
        assert_eq!(f32_to_f16(-70_000.0), 0xFBFF);
        assert_eq!(f32_to_f16(65_520.0), 0x7BFF);
        // Non-finite inputs never emit NaN/Inf into the push texture.
        assert_eq!(f32_to_f16(f32::NAN), 0);
        assert_eq!(f32_to_f16(f32::INFINITY), 0);
        assert_eq!(f32_to_f16(f32::NEG_INFINITY), 0);
    }

    #[test]
    fn entity_push_field_skips_non_finite_boxes() {
        let mut field = EntityPushField::default();
        let eye = [0.0, 0.0, 50.0];
        let nan_box = [[f32::NAN, 18.5, 48.0], [26.5, 26.5, 54.0]];
        let inf_box = [[18.5, 18.5, 48.0], [f32::INFINITY, 26.5, 54.0]];
        field.step(eye, 0.1, 1.0 / 60.0, [nan_box, inf_box]);
        assert!(!field.is_active());
        assert_eq!(field.sample_vox([22.5, 22.5], 0.1), [0.0, 0.0]);
    }
}
