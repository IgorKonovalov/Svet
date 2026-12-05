//! The far field's spike in the fly-through (ADR-0028, ADR-0095; Plan 0033 brief 0): the clip
//! levels generated once around the spawn before streaming starts, placed in the mirror once
//! on the first frame, drawn by `--far-draw`, and the readings `--far-read` takes from the
//! frames it names (`run::far_read`, feature `far-read`).

use super::Run;
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use svet_app::Gpu;
use svet_render::{FarDraw, wgpu};
use svet_world::lod::{CLIP_LEVELS, MipRule};
use svet_world::{ChunkExtent, VoxelCoord, World, WorldSource};

/// Each level's ball radius in its clip chunks (`ClipResidency::default`'s).
pub(crate) const R_CLIP: i32 = 22;

/// The voxel heights the clip levels are generated over: every outdoor surface and its trees
/// lie inside.
const Z_VOXELS: [i64; 2] = [0, 1024];

/// `--far-draw`, and `--far-read` under the feature `far-read`.
pub(crate) fn far_flags() -> Vec<Flag<Parsing>> {
    #[allow(unused_mut, reason = "pushed to under the feature far-read")]
    let mut flags = vec![Flag::value(
        &["--far-draw"],
        "off|march|raster",
        "the far field's draw, clip levels placed once around the spawn (outdoor) [off]",
        |p: &mut Parsing, v| {
            p.args.far_draw =
                svet_render::FarDraw::parse(v.text).ok_or_else(|| v.takes("off|march|raster"))?;
            Ok(())
        },
    )];
    #[cfg(feature = "far-read")]
    flags.push(super::far_read::far_read_flag());
    flags
}

/// The clip levels drawn under `profile`: two at Portable, as `docs/nfr.md` reads that adapter.
pub(crate) fn far_levels(profile: svet_render::Profile) -> u8 {
    if profile == svet_render::Profile::Portable {
        2
    } else {
        CLIP_LEVELS
    }
}

/// Where levels 1 to 3 start along a ray and the far limit, voxels: `s_k - w_k / 2` with
/// `s_1 = (r_full - 2) 64`, `s_k = (r_clip - 2) 64 2^(k - 1)` and `w_k = 64 2^(k - 1)`; the
/// limit `(r_clip - 2) 64 2^levels`, past which level `levels` is not guaranteed.
pub(crate) fn switch_t(r_full: i32, levels: u8) -> [f32; 4] {
    let s = |k: u32, r: i32| ((r - 2) * 64 * (1 << (k - 1))) as f32 - (32 << (k - 1)) as f32;
    let mut out = [f32::MAX; 4];
    out[0] = s(1, r_full);
    for k in 2..=u32::from(levels) {
        out[k as usize - 1] = s(k, R_CLIP);
    }
    out[3] = ((R_CLIP - 2) * 64 * (1 << levels)) as f32;
    out
}

/// Generates levels 1 to `levels` of `source` into `world` over the clip chunks within
/// [`R_CLIP`] of `spawn`'s on x and y and over [`Z_VOXELS`], on `threads` threads; prints the
/// counts and the wall time.
pub(crate) fn generate_far<S: WorldSource + Sync + ?Sized>(
    world: &World,
    source: &S,
    spawn: VoxelCoord,
    levels: u8,
    threads: usize,
) {
    let t = crate::now();
    let mut counts = Vec::new();
    for k in 1..=levels {
        let span = 64i64 << k;
        let c = spawn.0.map(|v| i64::from(v).div_euclid(span) as i32);
        let z = Z_VOXELS.map(|v| v.div_euclid(span) as i32);
        let extent = ChunkExtent::new(
            [c[0] - R_CLIP, c[1] - R_CLIP, z[0]],
            [c[0] + R_CLIP + 1, c[1] + R_CLIP + 1, z[1] + 1],
        );
        counts.push(world.generate_clip(k, extent, MipRule::Half, source, threads));
    }
    println!(
        "far field: generated clip chunks per level {counts:?} in {:.0} ms",
        crate::app::ms_since(t)
    );
}

/// Mirror bytes the far field adds to the reservation (the census reads 0.135 to 0.184 GB for
/// three levels).
const FAR_BUDGET: u64 = 256 << 20;

impl Run {
    /// `cfg` with the far field's level windows and records under `--far-draw`.
    pub(crate) fn far_config(
        &self,
        cfg: svet_render::GpuWorldConfig,
    ) -> svet_render::GpuWorldConfig {
        if self.args.far_draw == FarDraw::Off {
            return cfg;
        }
        let cells = self
            .world
            .clip_coords()
            .into_iter()
            .filter(|&at| {
                self.world
                    .clip(at)
                    .is_some_and(|c| matches!(*c, svet_world::lod::ClipChunk::Cells(_)))
            })
            .count();
        svet_render::GpuWorldConfig {
            budget_bytes: cfg.budget_bytes + FAR_BUDGET,
            clip_window: R_CLIP + 1,
            clip_records: cells as u32,
            ..cfg
        }
    }

    /// Places the far field on the first frame with a mirror, and sets its draw.
    pub(crate) fn far_step(&mut self, gpu: &Gpu) {
        let draw = self.args.far_draw;
        if draw == FarDraw::Off || self.far_placed {
            return;
        }
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        self.far_placed = true;
        let levels = far_levels(self.args.profile);
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let up = gfx.mirror.upload_far(
            &self.world,
            self.spawn,
            levels,
            (true, true),
            self.args
                .workers
                .unwrap_or_else(crate::setup::default_workers),
            &mut enc,
        );
        gpu.queue.submit([enc.finish()]);
        let switch = switch_t(self.args.residency.r_full, levels);
        gfx.frame.set_far_field(draw, switch);
        match up {
            Ok(up) => println!(
                "far field: draw {}, switch {switch:?}, {up:?}, frame bytes {}",
                draw.name(),
                gfx.frame.frame_bytes()
            ),
            Err(e) => {
                self.failure.set(format!("far field upload failed: {e}"));
            }
        }
    }
}
