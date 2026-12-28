//! Lazy `0.2 m` camera-centered dirty-tile `FallMap` (`ADR-0031`, `Plan 0036` Phase 2).
//!
//! Clear weather allocates `+0 B` beyond an `8 B` `1 x 1` sentinel texture bound in
//! `world_layout` slot `23`. On active weather (`WeatherQuality::{Low, Medium, High}`),
//! [`FallMapState::prepare`] lazily allocates two `1024 x 1024` `Rg32Float` maps (`16.00 MiB`
//! total: `.r` first-solid `z_top` in metres, `.g` `17 x 17` morphological closing `close_z`),
//! a `512 KiB` dirty-tile closing scratch buffer, and a `576 B` tile-list uniform.
//!
//! Each frame at most `tiles_per_frame` (`64` Medium/High, `16` Low) dirty `32 x 32`-texel
//! (`6.4 m`) tiles trace and close in priority order:
//! 1. Projected edit boxes (`Frame::invalidate`).
//! 2. Scrolled-in columns on toroidal camera window moves.
//! 3. `GpuWorld::sync`-uploaded chunk columns (`GpuWorld::chunk_xy_uploads_since`).
//! 4. Initial fill (nearest-to-camera first so `8 x 8` tiles around the eye fill in 1 frame)
//!    and background quantized-slant rebuilds into the inactive map (swapped atomically once
//!    all `1,024` tiles complete).

use std::sync::{Arc, Mutex};

use crate::gpu_util::{BindCache, Res};
use crate::gpu_world::GpuWorld;
use crate::weather::{WeatherQuality, WeatherZone, zones::zones_fingerprint};

/// Resolution along each edge of the `FallMap` (`1024 x 1024` texels).
pub const FALL_MAP_RES: u32 = 1024;
/// Texels along each edge of one dirty tile (`32 x 32` texels = `6.4 m`).
pub const FALL_TILE_SIZE: u32 = 32;
/// Number of tiles along each edge (`32 x 32 = 1,024` tiles total).
pub const FALL_TILES_EDGE: u32 = FALL_MAP_RES / FALL_TILE_SIZE;
/// Total tiles covering the `204.8 m x 204.8 m` `FallMap` (`1,024`).
pub(crate) const FALL_TILES_TOTAL: usize = (FALL_TILES_EDGE * FALL_TILES_EDGE) as usize;
/// Physical width of one `FallMap` texel in metres (`0.2 m`).
pub const FALL_CELL_M: f32 = 0.20;
/// Physical width of one `32 x 32` tile in metres (`6.4 m`).
pub const FALL_TILE_SPAN_M: f32 = FALL_TILE_SIZE as f32 * FALL_CELL_M;
/// Total physical span of the `1024 x 1024` `FallMap` in metres (`204.8 m`).
pub const FALL_SPAN_M: f32 = FALL_MAP_RES as f32 * FALL_CELL_M;
/// Maximum dirty tiles dispatched in a single frame (`64` Medium/High; `16` Low).
pub(crate) const FALL_MAX_TILES_PER_FRAME: usize = 64;
/// Bytes of the two `1024 x 1024` `Rg32Float` `FallMap` textures (`16.00 MiB`).
pub const FALL_MAP_BYTES: u64 = 2 * (FALL_MAP_RES as u64) * (FALL_MAP_RES as u64) * 8;
/// Bytes of the `64`-tile closing scratch storage buffer (`512 KiB`).
pub const FALL_SCRATCH_BYTES: u64 =
    (FALL_MAX_TILES_PER_FRAME as u64) * (FALL_TILE_SIZE as u64) * (FALL_TILE_SIZE as u64) * 8;
/// Reference fall speed in `m/s` mapping horizontal wind to quantized slant `s = wind / 12.0`
/// (midpoint of Atlas `9..15 m/s` raindrop terminal velocity).
pub(crate) const FALL_SLANT_WIND_REF_M_S: f32 = 12.0;
/// Quantization step for `FallMap` wind slant (`1/8`), clamped to `|s| <= 5/8 = 0.625`.
pub(crate) const FALL_SLANT_STEP: f32 = 0.125;
const FALL_SLANT_MAX_STEPS: i32 = 5;

/// Quantizes horizontal Z-up wind `(wx, wy)` in `m/s` to discrete `1/8`-step slant
/// `s in [-0.625, 0.625]^2` (`ADR-0031`).
pub fn quantize_fall_slant(wind_m_s: [f32; 2]) -> [f32; 2] {
    let q = |w: f32| -> f32 {
        if !w.is_finite() {
            return 0.0;
        }
        let steps = (w / (FALL_SLANT_WIND_REF_M_S * FALL_SLANT_STEP))
            .round()
            .clamp(-FALL_SLANT_MAX_STEPS as f32, FALL_SLANT_MAX_STEPS as f32)
            as i32;
        steps as f32 * FALL_SLANT_STEP
    };
    [q(wind_m_s[0]), q(wind_m_s[1])]
}

/// GPU uniform uploaded to `fall_map.wgsl` (`@group(2) @binding(1)`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FallTilesUniform {
    /// `[origin_tile_x, origin_tile_y, tile_count, _pad]`
    pub(crate) header: [i32; 4],
    /// `[slant_x, slant_y, ceiling_z_m, cell_m]`
    pub(crate) params: [f32; 4],
    /// World tile coordinates `(tx, ty)` for each dispatched slot (2 packed per `vec4<i32>`).
    pub(crate) tiles: [[i32; 4]; FALL_MAX_TILES_PER_FRAME / 2],
}

impl Default for FallTilesUniform {
    fn default() -> Self {
        Self {
            header: [0; 4],
            params: [0.0, 0.0, 64.0, FALL_CELL_M],
            tiles: [[0; 4]; FALL_MAX_TILES_PER_FRAME / 2],
        }
    }
}

/// Reading snapshot of the `FallMap` state after the last encode (`crate::debug::fall_map_stats`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FallMapStats {
    /// Whether the `16 MiB` `FallMap` pair is currently allocated and active.
    pub active: bool,
    /// Active map index (`0` or `1`).
    pub active_idx: usize,
    /// Active quantized wind slant `(s_x, s_y)`.
    pub active_slant: [f32; 2],
    /// Active camera-centered origin tile `(ox, oy)` (in `6.4 m` tiles).
    pub origin_tile: [i32; 2],
    /// Number of tiles dispatched on the last encode (`0..=64`).
    pub last_dispatched_tiles: u32,
    /// Remaining dirty tiles queued on the active map.
    pub pending_active_tiles: u32,
    /// Remaining tiles in an in-flight background slant rebuild (`0` when idle).
    pub pending_rebuild_tiles: u32,
    /// Whether the last encode swapped in a completed background slant rebuild.
    pub swapped_last_frame: bool,
}

/// Bitset covering the `32 x 32 = 1,024` tiles of a `FallMap`, indexed by toroidal slot
/// `(tx.rem_euclid(32)) + 32 * (ty.rem_euclid(32))`.
#[derive(Clone, Copy, Default)]
struct TileMask {
    bits: [u64; FALL_TILES_TOTAL / 64],
}

impl TileMask {
    fn all() -> Self {
        Self {
            bits: [u64::MAX; FALL_TILES_TOTAL / 64],
        }
    }

    fn is_empty(&self) -> bool {
        self.bits.iter().all(|&w| w == 0)
    }

    fn count(&self) -> u32 {
        self.bits.iter().map(|w| w.count_ones()).sum()
    }

    fn clear(&mut self) {
        self.bits = [0; FALL_TILES_TOTAL / 64];
    }

    #[inline]
    fn slot(tx: i32, ty: i32) -> usize {
        let wx = tx.rem_euclid(FALL_TILES_EDGE as i32) as usize;
        let wy = ty.rem_euclid(FALL_TILES_EDGE as i32) as usize;
        wx + (FALL_TILES_EDGE as usize) * wy
    }

    #[inline]
    fn set(&mut self, tx: i32, ty: i32) {
        let s = Self::slot(tx, ty);
        self.bits[s >> 6] |= 1u64 << (s & 63);
    }

    #[inline]
    fn remove(&mut self, tx: i32, ty: i32) {
        let s = Self::slot(tx, ty);
        self.bits[s >> 6] &= !(1u64 << (s & 63));
    }

    #[inline]
    fn contains_slot(&self, s: usize) -> bool {
        (self.bits[s >> 6] & (1u64 << (s & 63))) != 0
    }

    /// Marks every tile within `[origin, origin + 32)` overlapping the inclusive tile range
    /// `[t_min, t_max]`.
    fn mark_range(&mut self, origin: [i32; 2], t_min: [i32; 2], t_max: [i32; 2]) {
        let x0 = t_min[0].max(origin[0]);
        let y0 = t_min[1].max(origin[1]);
        let x1 = t_max[0].min(origin[0] + FALL_TILES_EDGE as i32 - 1);
        let y1 = t_max[1].min(origin[1] + FALL_TILES_EDGE as i32 - 1);
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                self.set(tx, ty);
            }
        }
    }

    /// Collects all currently set tiles inside `[origin, origin + 32)` sorted nearest to
    /// `focus_tile`, returning up to `max_count` tiles and clearing them from `self`.
    fn take_nearest(
        &mut self,
        origin: [i32; 2],
        focus_tile: [i32; 2],
        max_count: usize,
        candidates: &mut Vec<(i64, [i32; 2])>,
        out: &mut Vec<[i32; 2]>,
    ) {
        if max_count == 0 || self.is_empty() {
            return;
        }
        let edge = FALL_TILES_EDGE as i32;
        candidates.clear();
        for dy in 0..edge {
            let ty = origin[1] + dy;
            for dx in 0..edge {
                let tx = origin[0] + dx;
                if self.contains_slot(Self::slot(tx, ty)) {
                    let rx = i64::from(tx - focus_tile[0]);
                    let ry = i64::from(ty - focus_tile[1]);
                    candidates.push((rx * rx + ry * ry, [tx, ty]));
                }
            }
        }
        candidates.sort_unstable_by_key(|&(d2, [tx, ty])| (d2, ty, tx));
        for &(_, tile) in candidates.iter().take(max_count) {
            self.remove(tile[0], tile[1]);
            out.push(tile);
        }
    }
}

/// Lazily allocated GPU textures and scratch buffer for active weather (`16.00 MiB` + `512 KiB`).
pub(crate) struct FallMapGpu {
    pub(crate) maps: [wgpu::Texture; 2],
    pub(crate) tile_scratch: wgpu::Buffer,
    pub(crate) tiles_uniform: wgpu::Buffer,
}

impl FallMapGpu {
    fn new(device: &wgpu::Device) -> Self {
        let make_map = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: FALL_MAP_RES,
                    height: FALL_MAP_RES,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg32Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let tile_scratch = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fall map close scratch"),
            size: FALL_SCRATCH_BYTES,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let tiles_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fall map tiles uniform"),
            size: size_of::<FallTilesUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            maps: [make_map("fall map 0"), make_map("fall map 1")],
            tile_scratch,
            tiles_uniform,
        }
    }

    pub(crate) fn bytes(&self) -> u64 {
        let _ = (&self.maps, &self.tile_scratch, &self.tiles_uniform);
        FALL_MAP_BYTES + FALL_SCRATCH_BYTES
    }
}

/// Background rebuild state when quantized wind slant changes while `FallMap` is live.
struct SlantRebuild {
    slant: [f32; 2],
    origin: [i32; 2],
    remaining: TileMask,
}

#[derive(Default)]
struct FallMapInner {
    gpu: Option<Arc<FallMapGpu>>,
    initialized: bool,
    active_idx: usize,
    active_slant: [f32; 2],
    active_origin: [i32; 2],
    active_ceiling_m: f32,
    world_id: u64,
    chunk_xy_seq: u64,
    voxel_size_bits: u32,
    zones_hash: u64,
    dirty_edits: TileMask,
    dirty_scroll: TileMask,
    dirty_chunks: TileMask,
    dirty_full: TileMask,
    rebuilding: Option<SlantRebuild>,
    chosen_scratch: Vec<[i32; 2]>,
    cand_scratch: Vec<(i64, [i32; 2])>,
    last_stats: FallMapStats,
}

/// Prepared `FallMap` dispatch bind groups and active uniform parameters for one frame.
pub(crate) struct FallMapPlan {
    pub(crate) gpu: Arc<FallMapGpu>,
    pub(crate) active_idx: usize,
    pub(crate) active_origin_m: [f32; 2],
    pub(crate) active_slant: [f32; 2],
    pub(crate) ceiling_z_m: f32,
    pub(crate) tile_count: u32,
    pub(crate) trace_bind: Option<wgpu::BindGroup>,
    pub(crate) close_bind: Option<wgpu::BindGroup>,
    pub(crate) scatter_bind: Option<wgpu::BindGroup>,
}

/// Camera-centered dirty-tile `FallMap` owner held inside `WeatherStateGpu`.
pub(crate) struct FallMapState {
    sentinel: wgpu::Texture,
    inner: Mutex<FallMapInner>,
}

impl FallMapState {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let sentinel = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fall map sentinel"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let init: [f32; 2] = [-1.0e9, -1.0e9];
        queue.write_texture(
            sentinel.as_image_copy(),
            bytemuck::bytes_of(&init),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            sentinel.size(),
        );
        Self {
            sentinel,
            inner: Mutex::new(FallMapInner::default()),
        }
    }

    /// `1 x 1` sentinel placeholder bound at `world_layout` slot `23` while clear or during
    /// `fall_map` producer passes.
    pub(crate) fn sentinel(&self) -> &wgpu::Texture {
        &self.sentinel
    }

    /// Bytes occupied by allocated `FallMap` textures and scratch (`0 B` while clear).
    pub(crate) fn bytes(&self) -> u64 {
        let g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.gpu.as_ref().map_or(0, |gpu| gpu.bytes())
    }

    /// Resets tracking state (keeps allocated textures if any, marks everything dirty on next
    /// active encode).
    pub(crate) fn reset(&self) {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.initialized = false;
        g.dirty_edits.clear();
        g.dirty_scroll.clear();
        g.dirty_chunks.clear();
        g.dirty_full.clear();
        g.rebuilding = None;
        g.last_stats = FallMapStats::default();
    }

    /// Releases the lazy `16 MiB` `FallMap` allocation (called when switching to
    /// `WeatherQuality::Off`).
    pub(crate) fn release(&self) {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.gpu = None;
        g.initialized = false;
        g.dirty_edits.clear();
        g.dirty_scroll.clear();
        g.dirty_chunks.clear();
        g.dirty_full.clear();
        g.rebuilding = None;
        g.last_stats = FallMapStats::default();
    }

    /// Active `FallMap` texture clone for debug readbacks (`None` while clear/unallocated).
    pub(crate) fn active_texture(&self) -> Option<wgpu::Texture> {
        let g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let gpu = g.gpu.as_ref()?;
        Some(gpu.maps[g.active_idx].clone())
    }

    /// Snapshot of `FallMap` counters after the last encode.
    pub(crate) fn stats(&self) -> FallMapStats {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .last_stats
    }

    /// Computes camera-centered `origin_tile` for projected XY `u = cam_m.xy + slant * cam_m.z`.
    fn origin_for(cam_m: [f32; 3], slant: [f32; 2]) -> [i32; 2] {
        let ux = cam_m[0] + slant[0] * cam_m[2];
        let uy = cam_m[1] + slant[1] * cam_m[2];
        let half = (FALL_TILES_EDGE / 2) as i32;
        [
            (ux / FALL_TILE_SPAN_M).floor() as i32 - half,
            (uy / FALL_TILE_SPAN_M).floor() as i32 - half,
        ]
    }

    /// Computes a world-space ceiling altitude in metres above the mirror window and far field.
    fn ceiling_for(world: &GpuWorld) -> f32 {
        let vox_m = world.voxel_size();
        let ext = world.window();
        let mut top_vox = ext.max.0[2] * 64;
        if let Some(far) = world.far() {
            let edge = world.clip_window_edge();
            for k in 0..usize::from(far.levels).min(usize::from(svet_world::lod::CLIP_LEVELS)) {
                let shift = 6 + (k as u32 + 1);
                let top_k = (far.min[k][2] + edge) << shift;
                top_vox = top_vox.max(top_k);
            }
        }
        (top_vox as f32) * vox_m + 2.0
    }

    /// Projects an inclusive voxel box `[min, max]` under `slant` onto inclusive tile bounds.
    fn project_box_tiles(
        bmin: [i32; 3],
        bmax: [i32; 3],
        vox_m: f32,
        slant: [f32; 2],
    ) -> ([i32; 2], [i32; 2]) {
        let min_m = [
            bmin[0] as f32 * vox_m,
            bmin[1] as f32 * vox_m,
            bmin[2] as f32 * vox_m,
        ];
        let max_m = [
            (bmax[0] + 1) as f32 * vox_m,
            (bmax[1] + 1) as f32 * vox_m,
            (bmax[2] + 1) as f32 * vox_m,
        ];
        let z0_x = slant[0] * min_m[2];
        let z1_x = slant[0] * max_m[2];
        let z0_y = slant[1] * min_m[2];
        let z1_y = slant[1] * max_m[2];
        let ux0 = min_m[0] + z0_x.min(z1_x);
        let ux1 = max_m[0] + z0_x.max(z1_x);
        let uy0 = min_m[1] + z0_y.min(z1_y);
        let uy1 = max_m[1] + z0_y.max(z1_y);
        (
            [
                (ux0 / FALL_TILE_SPAN_M).floor() as i32,
                (uy0 / FALL_TILE_SPAN_M).floor() as i32,
            ],
            [
                (ux1 / FALL_TILE_SPAN_M).floor() as i32,
                (uy1 / FALL_TILE_SPAN_M).floor() as i32,
            ],
        )
    }

    /// Marks scrolled-in columns when `origin` shifts from `old` to `new`.
    fn mark_scroll(mask: &mut TileMask, old: [i32; 2], new: [i32; 2]) {
        if old == new {
            return;
        }
        let edge = FALL_TILES_EDGE as i32;
        if (new[0] - old[0]).abs() >= edge || (new[1] - old[1]).abs() >= edge {
            *mask = TileMask::all();
            return;
        }
        for dy in 0..edge {
            let ty = new[1] + dy;
            let in_old_y = ty >= old[1] && ty < old[1] + edge;
            for dx in 0..edge {
                let tx = new[0] + dx;
                let in_old_x = tx >= old[0] && tx < old[0] + edge;
                if !(in_old_x && in_old_y) {
                    mask.set(tx, ty);
                }
            }
        }
    }
}

/// Parameters passed into [`FallMapState::prepare`] for one encoded frame.
pub(crate) struct FallMapPrepare<'a> {
    pub(crate) device: &'a wgpu::Device,
    pub(crate) queue: &'a wgpu::Queue,
    pub(crate) binds: &'a BindCache,
    pub(crate) layouts: [&'a wgpu::BindGroupLayout; 3],
    pub(crate) world: &'a GpuWorld,
    pub(crate) cam_origin_vox: [f32; 3],
    pub(crate) boxes: &'a [[[i32; 3]; 2]],
    pub(crate) wind_m_s: [f32; 2],
    pub(crate) zones: &'a [WeatherZone],
    pub(crate) quality: WeatherQuality,
    pub(crate) active: bool,
}

impl FallMapInner {
    fn ingest_updates(
        &mut self,
        world: &GpuWorld,
        cam_m: [f32; 3],
        boxes: &[[[i32; 3]; 2]],
        target_slant: [f32; 2],
        ceiling_z_m: f32,
        zones: &[WeatherZone],
    ) {
        let vox_m = world.voxel_size();
        let (now_seq, uploaded_cols) = world.chunk_xy_uploads_since(self.chunk_xy_seq);
        let z_hash = zones_fingerprint(zones);
        let world_changed = self.world_id != world.id()
            || self.voxel_size_bits != vox_m.to_bits()
            || self.zones_hash != z_hash;

        if !self.initialized || world_changed {
            self.initialized = true;
            self.world_id = world.id();
            self.voxel_size_bits = vox_m.to_bits();
            self.zones_hash = z_hash;
            self.chunk_xy_seq = now_seq;
            self.active_slant = target_slant;
            self.active_origin = FallMapState::origin_for(cam_m, target_slant);
            self.active_ceiling_m = ceiling_z_m;
            self.dirty_edits.clear();
            self.dirty_scroll.clear();
            self.dirty_chunks.clear();
            self.dirty_full = TileMask::all();
            self.rebuilding = None;
            return;
        }
        self.chunk_xy_seq = now_seq;
        self.active_ceiling_m = ceiling_z_m;

        // 1. Scroll active origin to follow camera.
        let new_origin = FallMapState::origin_for(cam_m, self.active_slant);
        if new_origin != self.active_origin {
            let old = self.active_origin;
            self.active_origin = new_origin;
            FallMapState::mark_scroll(&mut self.dirty_scroll, old, new_origin);
        }

        // 2. Project edit boxes onto active map tiles (highest priority).
        let active_origin = self.active_origin;
        let active_slant = self.active_slant;
        for &[bmin, bmax] in boxes {
            let (t0, t1) = FallMapState::project_box_tiles(bmin, bmax, vox_m, active_slant);
            self.dirty_edits.mark_range(active_origin, t0, t1);
        }

        // 3. Project `GpuWorld::sync`-uploaded chunk columns onto active map tiles.
        let ext = world.window();
        let z_range = [ext.min.0[2] * 64, ext.max.0[2] * 64 - 1];
        Self::mark_uploaded_chunks(
            &mut self.dirty_chunks,
            active_origin,
            active_slant,
            vox_m,
            z_range,
            uploaded_cols.as_deref(),
        );

        // 4. Manage background slant rebuild when quantized wind slant changes.
        if target_slant != self.active_slant {
            let need_new = self
                .rebuilding
                .as_ref()
                .is_none_or(|rb| rb.slant != target_slant);
            if need_new {
                self.rebuilding = Some(SlantRebuild {
                    slant: target_slant,
                    origin: FallMapState::origin_for(cam_m, target_slant),
                    remaining: TileMask::all(),
                });
            } else if let Some(rb) = self.rebuilding.as_mut() {
                let rb_origin = FallMapState::origin_for(cam_m, rb.slant);
                if rb_origin != rb.origin {
                    let old = rb.origin;
                    rb.origin = rb_origin;
                    FallMapState::mark_scroll(&mut rb.remaining, old, rb_origin);
                }
                for &[bmin, bmax] in boxes {
                    let (t0, t1) = FallMapState::project_box_tiles(bmin, bmax, vox_m, rb.slant);
                    rb.remaining.mark_range(rb.origin, t0, t1);
                }
                Self::mark_uploaded_chunks(
                    &mut rb.remaining,
                    rb.origin,
                    rb.slant,
                    vox_m,
                    z_range,
                    uploaded_cols.as_deref(),
                );
            }
        } else {
            self.rebuilding = None;
        }
    }

    fn mark_uploaded_chunks(
        mask: &mut TileMask,
        origin: [i32; 2],
        slant: [f32; 2],
        vox_m: f32,
        z_range: [i32; 2],
        uploaded_cols: Option<&[[i32; 2]]>,
    ) {
        match uploaded_cols {
            Some(cols) => {
                for &[cx, cy] in cols {
                    let bmin = [cx * 64, cy * 64, z_range[0]];
                    let bmax = [cx * 64 + 63, cy * 64 + 63, z_range[1]];
                    let (t0, t1) = FallMapState::project_box_tiles(bmin, bmax, vox_m, slant);
                    mask.mark_range(origin, t0, t1);
                }
            }
            None => *mask = TileMask::all(),
        }
    }

    /// Selects up to `budget` tiles in priority order into `self.chosen_scratch`, returning
    /// `(target_idx, target_origin, target_slant, swapped)`.
    fn choose_batch(&mut self, budget: usize) -> (usize, [i32; 2], [f32; 2], bool) {
        let half = (FALL_TILES_EDGE / 2) as i32;
        let active_origin = self.active_origin;
        let focus_active = [active_origin[0] + half, active_origin[1] + half];
        self.chosen_scratch.clear();
        let take_from_active = |mask: &mut TileMask,
                                candidates: &mut Vec<(i64, [i32; 2])>,
                                chosen: &mut Vec<[i32; 2]>| {
            let rem = budget.saturating_sub(chosen.len());
            if rem > 0 {
                mask.take_nearest(active_origin, focus_active, rem, candidates, chosen);
            }
        };
        take_from_active(
            &mut self.dirty_edits,
            &mut self.cand_scratch,
            &mut self.chosen_scratch,
        );
        for &[tx, ty] in &self.chosen_scratch {
            self.dirty_scroll.remove(tx, ty);
            self.dirty_chunks.remove(tx, ty);
            self.dirty_full.remove(tx, ty);
        }
        let n_after_edits = self.chosen_scratch.len();
        take_from_active(
            &mut self.dirty_scroll,
            &mut self.cand_scratch,
            &mut self.chosen_scratch,
        );
        for &[tx, ty] in &self.chosen_scratch[n_after_edits..] {
            self.dirty_chunks.remove(tx, ty);
            self.dirty_full.remove(tx, ty);
        }
        let n_after_scroll = self.chosen_scratch.len();
        take_from_active(
            &mut self.dirty_chunks,
            &mut self.cand_scratch,
            &mut self.chosen_scratch,
        );
        for &[tx, ty] in &self.chosen_scratch[n_after_scroll..] {
            self.dirty_full.remove(tx, ty);
        }
        take_from_active(
            &mut self.dirty_full,
            &mut self.cand_scratch,
            &mut self.chosen_scratch,
        );

        let mut target_idx = self.active_idx;
        let mut target_origin = self.active_origin;
        let mut target_slant = self.active_slant;
        let mut swapped = false;

        let active_idx_now = self.active_idx;
        if self.chosen_scratch.is_empty()
            && let Some(rb) = self.rebuilding.as_mut()
        {
            let rb_focus = [rb.origin[0] + half, rb.origin[1] + half];
            rb.remaining.take_nearest(
                rb.origin,
                rb_focus,
                budget,
                &mut self.cand_scratch,
                &mut self.chosen_scratch,
            );
            target_idx = 1 - active_idx_now;
            target_origin = rb.origin;
            target_slant = rb.slant;
            if rb.remaining.is_empty() {
                self.active_idx = target_idx;
                self.active_origin = target_origin;
                self.active_slant = target_slant;
                self.rebuilding = None;
                swapped = true;
            }
        }
        (target_idx, target_origin, target_slant, swapped)
    }
}

impl FallMapState {
    /// Prepares the `FallMap` for this frame: lazily allocates on active weather, ingests edit
    /// boxes, camera scroll and `GpuWorld::sync` chunk columns, picks up to `tiles_per_frame`
    /// tiles in priority order, uploads `FallTilesUniform` and creates pass bind groups.
    pub(crate) fn prepare(&self, args: FallMapPrepare<'_>) -> Option<FallMapPlan> {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !args.active {
            g.last_stats.active = false;
            g.last_stats.last_dispatched_tiles = 0;
            g.last_stats.swapped_last_frame = false;
            return None;
        }
        let gpu = Arc::clone(
            g.gpu
                .get_or_insert_with(|| Arc::new(FallMapGpu::new(args.device))),
        );
        let vox_m = args.world.voxel_size();
        let cam_m = args.cam_origin_vox.map(|c| c * vox_m);
        let target_slant = quantize_fall_slant(args.wind_m_s);
        let ceiling_z_m = Self::ceiling_for(args.world);
        g.ingest_updates(
            args.world,
            cam_m,
            args.boxes,
            target_slant,
            ceiling_z_m,
            args.zones,
        );

        let budget = (args.quality.tiles_per_frame() as usize).min(FALL_MAX_TILES_PER_FRAME);
        let (target_idx, target_origin, batch_slant, swapped) = g.choose_batch(budget);

        let tile_count = g.chosen_scratch.len() as u32;
        let (trace_bind, close_bind, scatter_bind) = if tile_count > 0 {
            let mut u = FallTilesUniform {
                header: [target_origin[0], target_origin[1], tile_count as i32, 0],
                params: [batch_slant[0], batch_slant[1], ceiling_z_m, FALL_CELL_M],
                tiles: [[0; 4]; FALL_MAX_TILES_PER_FRAME / 2],
            };
            for (i, &[tx, ty]) in g.chosen_scratch.iter().enumerate() {
                let pair = i / 2;
                if i % 2 == 0 {
                    u.tiles[pair][0] = tx;
                    u.tiles[pair][1] = ty;
                } else {
                    u.tiles[pair][2] = tx;
                    u.tiles[pair][3] = ty;
                }
            }
            args.queue
                .write_buffer(&gpu.tiles_uniform, 0, bytemuck::bytes_of(&u));
            let target_tex = &gpu.maps[target_idx];
            let trace = args.binds.io_at(
                args.device,
                args.layouts[0],
                &[0, 1],
                &[Res::Tex(target_tex), Res::Buf(&gpu.tiles_uniform)],
            );
            let close = args.binds.io_at(
                args.device,
                args.layouts[1],
                &[1, 2, 3],
                &[
                    Res::Buf(&gpu.tiles_uniform),
                    Res::Tex(target_tex),
                    Res::Buf(&gpu.tile_scratch),
                ],
            );
            let scatter = args.binds.io_at(
                args.device,
                args.layouts[2],
                &[0, 1, 4],
                &[
                    Res::Tex(target_tex),
                    Res::Buf(&gpu.tiles_uniform),
                    Res::Buf(&gpu.tile_scratch),
                ],
            );
            (Some(trace), Some(close), Some(scatter))
        } else {
            (None, None, None)
        };

        let pending_active = g.dirty_edits.count()
            + g.dirty_scroll.count()
            + g.dirty_chunks.count()
            + g.dirty_full.count();
        let pending_rebuild = g.rebuilding.as_ref().map_or(0, |rb| rb.remaining.count());
        g.last_stats = FallMapStats {
            active: true,
            active_idx: g.active_idx,
            active_slant: g.active_slant,
            origin_tile: g.active_origin,
            last_dispatched_tiles: tile_count,
            pending_active_tiles: pending_active,
            pending_rebuild_tiles: pending_rebuild,
            swapped_last_frame: swapped,
        };

        Some(FallMapPlan {
            gpu,
            active_idx: g.active_idx,
            active_origin_m: [
                g.active_origin[0] as f32 * FALL_TILE_SPAN_M,
                g.active_origin[1] as f32 * FALL_TILE_SPAN_M,
            ],
            active_slant: g.active_slant,
            ceiling_z_m,
            tile_count,
            trace_bind,
            close_bind,
            scatter_bind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slant_quantizes_to_eighth_steps_and_clamps() {
        assert_eq!(quantize_fall_slant([0.0, 0.0]), [0.0, 0.0]);
        assert_eq!(quantize_fall_slant([6.0, 0.0]), [0.5, 0.0]);
        assert_eq!(quantize_fall_slant([-6.0, 3.0]), [-0.5, 0.25]);
        assert_eq!(quantize_fall_slant([30.0, -30.0]), [0.625, -0.625]);
        assert_eq!(quantize_fall_slant([f32::NAN, f32::INFINITY]), [0.0, 0.0]);
    }

    #[test]
    fn projected_edit_box_shifts_downwind_under_slant() {
        // Roof box at x in [0, 10) m, z = 10 m, slant s = (0.5, 0):
        // u_x = x + 0.5 * z => [5.0, 15.05] m => tiles [0, 2].
        let (t0, t1) = FallMapState::project_box_tiles([0, 0, 100], [99, 99, 100], 0.1, [0.5, 0.0]);
        assert_eq!(t0, [0, 0]);
        assert_eq!(t1, [2, 1]);
    }

    #[test]
    fn tile_mask_takes_nearest_tiles_first() {
        let mut mask = TileMask::all();
        let origin = [-16, -16];
        let mut batch = Vec::new();
        let mut candidates = Vec::new();
        mask.take_nearest(origin, [0, 0], 64, &mut candidates, &mut batch);
        assert_eq!(batch.len(), 64);
        assert_eq!(batch[0], [0, 0]);
        assert_eq!(mask.count(), (FALL_TILES_TOTAL - 64) as u32);
        // Every tile in the first 64-tile batch lies within radius 5 tiles of (0, 0).
        assert!(batch.iter().all(|&[x, y]| x * x + y * y <= 25));
    }
}
