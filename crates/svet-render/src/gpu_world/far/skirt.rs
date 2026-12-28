//! Toroidal 2.5D heightfield far skirt (`ADR-0142`, `Plan 0202`): four camera-centered
//! `320 x 320` `Rg32Uint` rings (`~16`, `32`, `64` and `128 m` cells spanning `2..20.48 km`
//! in `3.125 MiB` VRAM, `0 B` when `WorldSource::macro_surface` returns `None`), updated
//! incrementally along entering toroidal strips whenever the camera crosses a ring cell.
//!
//! Texel packing (`Rg32Uint`, 64 bits per texel):
//! - `texel.x = bitcast<u32>(surface_z_voxels: i32)` — visible top surface (`liq_z` when liquid
//!   sits above `solid_z`, else `solid_z`), keeping flat water planes exact at any depth and
//!   avoiding height trenches across shorelines.
//! - `texel.y = (solid_mat & 0xFFFu) | ((liq_mat & 0xFFFu) << 12u) | (liq_depth_code << 24u)` —
//!   12-bit solid material, 12-bit liquid material (`0` = dry), and 8-bit optical water depth
//!   (exact `1..=192` voxels, quadratic tail `192 + (code - 192)^2` up to `4,161` voxels).

use std::ops::Range;

use svet_world::{AIR, MacroSurface};

/// Number of nested toroidal heightfield rings (`~16`, `32`, `64`, `128 m` cell steps).
pub(crate) const SKIRT_RINGS: usize = 4;

/// Texels per edge of each toroidal ring (`320 x 320` covers `+-160` cells from the camera).
pub(crate) const SKIRT_RES: u32 = 320;

/// Bytes per `Rg32Uint` texel.
pub(crate) const SKIRT_TEXEL_BYTES: u64 = 8;

/// Total GPU texture footprint of all four `320 x 320` `Rg32Uint` rings (`3,276,800 B` =
/// `3.125 MiB < 4.0 MiB`).
pub(crate) const SKIRT_TEXTURE_BYTES: u64 =
    (SKIRT_RINGS as u64) * (SKIRT_RES as u64) * (SKIRT_RES as u64) * SKIRT_TEXEL_BYTES;

/// Innermost ring (`r = 0`) cell edge in voxels for `voxel_size` metres/voxel: `160` at `10 cm`
/// (`16 m` step -> `2.56..20.48 km`), `320` at `5 cm` (`16 m` step -> `2.56..20.48 km`).
pub(crate) fn base_cell_voxels(voxel_size: f32) -> i32 {
    let vs = if voxel_size.is_finite() && voxel_size > 1.0e-4 {
        voxel_size
    } else {
        svet_world::World::DEFAULT_VOXEL_SIZE
    };
    ((16.0 / vs).round() as i32).max(16)
}

/// Encodes liquid depth (`liq_z - solid_z`, voxels) into `0..=255`: `0` dry, exact `1..=192`
/// voxels for lakes and riverbeds, and a quadratic tail `192 + (code - 192)^2` up to `4,161`
/// voxels for deep ocean basins.
#[inline]
pub(crate) fn encode_liquid_depth(depth_voxels: i32) -> u8 {
    if depth_voxels <= 0 {
        return 0;
    }
    if depth_voxels <= 192 {
        return depth_voxels as u8;
    }
    let extra = (depth_voxels - 192) as u32;
    let step = extra.isqrt().clamp(1, 63);
    (192 + step) as u8
}

/// Decodes an 8-bit liquid depth code back to voxels (exact for `0..=192`).
#[inline]
#[cfg_attr(not(test), allow(dead_code, reason = "mirrored in far_skirt.wgsl"))]
pub(crate) fn decode_liquid_depth(code: u32) -> i32 {
    if code <= 192 {
        code as i32
    } else {
        let d = (code - 192) as i32;
        192 + d * d
    }
}

/// Packs one [`MacroSurface`] column into its `Rg32Uint` texel `[surface_z_bits, packed_mat]`.
#[inline]
pub(crate) fn pack_skirt_texel(s: MacroSurface) -> [u32; 2] {
    let (surface_z, liq_mat, depth_code) = match s.liquid {
        Some((liq_z, liq_m)) if liq_z > s.solid_z && liq_m != AIR => (
            liq_z,
            u32::from(liq_m) & 0xFFF,
            u32::from(encode_liquid_depth(liq_z - s.solid_z)),
        ),
        _ => (s.solid_z, 0, 0),
    };
    let solid_mat = u32::from(s.material) & 0xFFF;
    [
        surface_z as u32,
        solid_mat | (liq_mat << 12) | (depth_code << 24),
    ]
}

/// Splits a half-open toroidal coordinate range `range` (length `< res`) wrapped modulo `res`
/// into up to two contiguous `[start, len)` spans inside `0..res`.
fn wrapped_spans(range: Range<i32>, res: i32) -> [(u32, u32); 2] {
    let len = (range.end - range.start).max(0) as u32;
    if len == 0 {
        return [(0, 0), (0, 0)];
    }
    let res_u = res as u32;
    let start = range.start.rem_euclid(res) as u32;
    if start + len <= res_u {
        [(start, len), (0, 0)]
    } else {
        let first = res_u - start;
        [(start, first), (0, len - first)]
    }
}

/// One toroidal `320 x 320` ring's CPU shadow state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkirtRing {
    pub(crate) cell_voxels: i32,
    pub(crate) origin: [i32; 2],
    pub(crate) initialized: bool,
    pub(crate) texels: Vec<[u32; 2]>,
}

impl SkirtRing {
    fn new(cell_voxels: i32) -> Self {
        Self {
            cell_voxels,
            origin: [0, 0],
            initialized: false,
            texels: vec![[0, 0]; (SKIRT_RES * SKIRT_RES) as usize],
        }
    }

    #[inline]
    fn sample_cell(
        &mut self,
        gx: i32,
        gy: i32,
        sample: &mut impl FnMut([i32; 2], i32) -> Option<MacroSurface>,
    ) {
        let cell = i64::from(self.cell_voxels);
        let half = cell / 2;
        let wx =
            (i64::from(gx) * cell + half).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let wy =
            (i64::from(gy) * cell + half).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let packed = sample([wx, wy], self.cell_voxels)
            .map(pack_skirt_texel)
            .unwrap_or([0, 0]);
        let res = SKIRT_RES as i32;
        let tx = gx.rem_euclid(res) as usize;
        let ty = gy.rem_euclid(res) as usize;
        self.texels[ty * (SKIRT_RES as usize) + tx] = packed;
    }

    /// Updates this ring for `focus_xy`, invoking `upload(tx, ty, w, h, data)` for every dirty
    /// toroidal rectangle and returning the number of `sample` column queries performed.
    fn update(
        &mut self,
        focus_xy: [i32; 2],
        scratch: &mut Vec<[u32; 2]>,
        sample: &mut impl FnMut([i32; 2], i32) -> Option<MacroSurface>,
        upload: &mut impl FnMut(u32, u32, u32, u32, &[[u32; 2]]),
    ) -> u64 {
        let res = SKIRT_RES as i32;
        let half = res / 2;
        let fc = [
            focus_xy[0].div_euclid(self.cell_voxels),
            focus_xy[1].div_euclid(self.cell_voxels),
        ];
        let new_origin = [fc[0] - half, fc[1] - half];
        let dx = new_origin[0].saturating_sub(self.origin[0]);
        let dy = new_origin[1].saturating_sub(self.origin[1]);

        if self.initialized && dx == 0 && dy == 0 {
            return 0;
        }

        if !self.initialized || dx.abs() >= res || dy.abs() >= res {
            for gy in new_origin[1]..new_origin[1] + res {
                for gx in new_origin[0]..new_origin[0] + res {
                    self.sample_cell(gx, gy, sample);
                }
            }
            self.origin = new_origin;
            self.initialized = true;
            upload(0, 0, SKIRT_RES, SKIRT_RES, &self.texels);
            return u64::from(SKIRT_RES) * u64::from(SKIRT_RES);
        }

        let old_origin = self.origin;
        let x_range = if dx > 0 {
            (old_origin[0] + res)..(new_origin[0] + res)
        } else if dx < 0 {
            new_origin[0]..old_origin[0]
        } else {
            0..0
        };
        let y_range = if dy > 0 {
            (old_origin[1] + res)..(new_origin[1] + res)
        } else if dy < 0 {
            new_origin[1]..old_origin[1]
        } else {
            0..0
        };

        let mut queries = 0u64;
        if !x_range.is_empty() {
            for gy in new_origin[1]..new_origin[1] + res {
                for gx in x_range.clone() {
                    self.sample_cell(gx, gy, sample);
                    queries += 1;
                }
            }
        }
        if !y_range.is_empty() {
            for gy in y_range.clone() {
                for gx in new_origin[0]..new_origin[0] + res {
                    if x_range.contains(&gx) {
                        continue;
                    }
                    self.sample_cell(gx, gy, sample);
                    queries += 1;
                }
            }
        }
        self.origin = new_origin;

        if !x_range.is_empty() {
            for (tx0, tw) in wrapped_spans(x_range, res) {
                if tw == 0 {
                    continue;
                }
                scratch.clear();
                scratch.reserve((tw * SKIRT_RES) as usize);
                for ty in 0..SKIRT_RES {
                    let row = (ty * SKIRT_RES) as usize;
                    scratch.extend_from_slice(
                        &self.texels[row + tx0 as usize..row + (tx0 + tw) as usize],
                    );
                }
                upload(tx0, 0, tw, SKIRT_RES, scratch);
            }
        }
        if !y_range.is_empty() {
            for (ty0, th) in wrapped_spans(y_range, res) {
                if th == 0 {
                    continue;
                }
                let start = (ty0 * SKIRT_RES) as usize;
                let end = ((ty0 + th) * SKIRT_RES) as usize;
                upload(0, ty0, SKIRT_RES, th, &self.texels[start..end]);
            }
        }
        queries
    }
}

/// Four nested camera-centered toroidal heightfield rings (`320^2` each).
#[derive(Clone, Debug)]
pub(crate) struct SkirtRings {
    pub(crate) base_cell: i32,
    pub(crate) rings: [SkirtRing; SKIRT_RINGS],
    scratch: Vec<[u32; 2]>,
}

impl PartialEq for SkirtRings {
    fn eq(&self, other: &Self) -> bool {
        self.base_cell == other.base_cell && self.rings == other.rings
    }
}

impl Eq for SkirtRings {}

impl SkirtRings {
    pub(crate) fn new(base_cell: i32) -> Self {
        let base_cell = base_cell.max(16);
        let rings = std::array::from_fn(|r| SkirtRing::new(base_cell << r));
        Self {
            base_cell,
            rings,
            scratch: Vec::with_capacity(SKIRT_RES as usize),
        }
    }

    pub(crate) fn update(
        &mut self,
        focus_xy: [i32; 2],
        sample: &mut impl FnMut([i32; 2], i32) -> Option<MacroSurface>,
        mut upload: impl FnMut(u32, u32, u32, u32, u32, &[[u32; 2]]),
    ) -> u64 {
        let mut total = 0u64;
        let scratch = &mut self.scratch;
        for (r, ring) in self.rings.iter_mut().enumerate() {
            total += ring.update(focus_xy, scratch, sample, &mut |tx, ty, w, h, data| {
                upload(r as u32, tx, ty, w, h, data);
            });
        }
        total
    }

    /// Ring metadata `[origin_x, origin_y, cell_voxels, res]` per ring for `FarSkirtUniform`.
    pub(crate) fn meta(&self) -> [[i32; 4]; SKIRT_RINGS] {
        std::array::from_fn(|r| {
            let ring = &self.rings[r];
            [
                ring.origin[0],
                ring.origin[1],
                ring.cell_voxels,
                SKIRT_RES as i32,
            ]
        })
    }
    /// Maximum valid interior radius of the outermost ring, in voxels (`157.5 * ring3_cell`).
    pub(crate) fn max_radius_voxels(&self) -> f32 {
        let outer_cell = self.rings[SKIRT_RINGS - 1].cell_voxels as f32;
        (SKIRT_RES as f32 * 0.5 - 2.5) * outer_cell
    }
}

/// GPU-backed four-ring toroidal heightfield far skirt (`4 x 320 x 320` `Rg32Uint` = `3.125 MiB`).
pub(crate) struct FarSkirt {
    texture: wgpu::Texture,
    rings: SkirtRings,
    min_z: i32,
    max_z: i32,
}

impl FarSkirt {
    pub(crate) fn new(device: &wgpu::Device, voxel_size: f32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("far skirt rings"),
            size: wgpu::Extent3d {
                width: SKIRT_RES,
                height: SKIRT_RES,
                depth_or_array_layers: SKIRT_RINGS as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Self {
            texture,
            rings: SkirtRings::new(base_cell_voxels(voxel_size)),
            min_z: i32::MAX,
            max_z: i32::MIN,
        }
    }

    pub(crate) fn base_cell(&self) -> i32 {
        self.rings.base_cell
    }

    pub(crate) fn bytes(&self) -> u64 {
        SKIRT_TEXTURE_BYTES
    }

    pub(crate) fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    pub(crate) fn meta(&self) -> [[i32; 4]; SKIRT_RINGS] {
        self.rings.meta()
    }

    pub(crate) fn bounds_z(&self) -> [i32; 2] {
        if self.min_z > self.max_z {
            [0, 0]
        } else {
            [self.min_z, self.max_z]
        }
    }

    pub(crate) fn max_radius_voxels(&self) -> f32 {
        self.rings.max_radius_voxels()
    }

    pub(crate) fn update(
        &mut self,
        queue: &wgpu::Queue,
        focus_xy: [i32; 2],
        mut sample: impl FnMut([i32; 2], i32) -> Option<MacroSurface>,
    ) -> u64 {
        let texture = &self.texture;
        let min_z = &mut self.min_z;
        let max_z = &mut self.max_z;
        self.rings
            .update(focus_xy, &mut sample, |layer, tx, ty, w, h, data| {
                for &[z_bits, _] in data {
                    let z = z_bits as i32;
                    *min_z = (*min_z).min(z);
                    *max_z = (*max_z).max(z);
                }
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: tx,
                            y: ty,
                            z: layer,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(data),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w * SKIRT_TEXEL_BYTES as u32),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_surface(xy: [i32; 2], _cell: i32) -> Option<MacroSurface> {
        let z = 300 + (xy[0] / 37) - (xy[1] / 53);
        let wet = xy[0] < 0 && z < 340;
        Some(MacroSurface {
            solid_z: z,
            material: if z > 400 { 6 } else { 2 },
            liquid: wet.then_some((340, 9)),
        })
    }

    #[test]
    fn liquid_depth_roundtrips_exact_and_monotonic() {
        assert_eq!(encode_liquid_depth(0), 0);
        assert_eq!(decode_liquid_depth(0), 0);
        for d in 1..=192 {
            let c = encode_liquid_depth(d);
            assert_eq!(decode_liquid_depth(u32::from(c)), d, "depth {d}");
        }
        let mut prev = 192;
        for d in [193, 250, 500, 1200, 4000, 20000] {
            let dec = decode_liquid_depth(u32::from(encode_liquid_depth(d)));
            assert!(dec >= prev, "monotonic at {d}: {dec} < {prev}");
            prev = dec;
        }
        assert!(decode_liquid_depth(255) >= 4000);
    }

    #[test]
    fn toroidal_scroll_updates_entering_strip_and_matches_fresh_build() {
        assert_eq!(SKIRT_TEXTURE_BYTES, 3_276_800);
        assert_eq!(base_cell_voxels(0.10), 160);
        assert_eq!(base_cell_voxels(0.05), 320);

        let mut rings = SkirtRings::new(160);
        let init_q = rings.update([0, 0], &mut synthetic_surface, |_, _, _, _, _, _| {});
        assert_eq!(init_q, 4 * 320 * 320);

        // Moving inside the same ring-0 cell performs zero queries.
        let same_q = rings.update([80, 90], &mut synthetic_surface, |_, _, _, _, _, _| {});
        assert_eq!(same_q, 0);

        // Step +1 cell in ring 0 (+160 in X, does not cross ring 1's 320 boundary):
        // exactly 1 x 320 = 320 column queries.
        let mut rect_texels = 0u64;
        let step_x = rings.update([160, 0], &mut synthetic_surface, |_, _, _, w, h, _| {
            rect_texels += u64::from(w) * u64::from(h);
        });
        assert_eq!(step_x, 320);
        assert_eq!(rect_texels, 320);

        // Diagonal +1 cell in X and Y across a ring-0 cell (not crossing ring 1):
        // 320 + 319 = 639 <= 640 column queries, bit-identical to a fresh full-ring build.
        let step_diag = rings.update([0, 160], &mut synthetic_surface, |_, _, _, _, _, _| {});
        assert!(step_diag <= 640, "expected <= 640 queries, got {step_diag}");

        // Multi-step arbitrary path (negative, positive, wrap-around across 0 and 320).
        let path = [
            [-160, 160],
            [-320, -160],
            [1280, -640],
            [51_200, -25_600],
            [51_360, -25_440],
        ];
        for pos in path {
            rings.update(pos, &mut synthetic_surface, |_, _, _, _, _, _| {});
            let mut fresh = SkirtRings::new(160);
            fresh.update(pos, &mut synthetic_surface, |_, _, _, _, _, _| {});
            assert_eq!(
                rings, fresh,
                "scrolled rings diverged from fresh at {pos:?}"
            );
        }
    }
}
