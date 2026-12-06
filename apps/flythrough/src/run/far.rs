//! The far field's spike in the fly-through (ADR-0028, ADR-0095; Plan 0033 brief 0): the clip
//! levels generated once around the spawn before streaming starts, placed in the mirror once
//! on the first frame, drawn by `--far-draw` and then the menu's `far field` entry, and the
//! readings `--far-read` takes from the frames it names (`run::far_read`, feature `far-read`).
//!
//! The placement is static, so each level's guarantee (it holds every cell a ray reads of it)
//! holds only while the eye stays within [`REACH`] of the spawn: level `k` is placed
//! `radius_k` clip chunks of `64 2^k` voxels around the spawn's clip chunk on x and y, and a
//! ray reads it up to the next level's switch distance (the far limit for the last), so the
//! reach is the least over the levels of `radius_k 64 2^k` less that distance.

use super::Run;
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use svet_app::Gpu;
use svet_render::{FarDraw, wgpu};
use svet_world::lod::{CLIP_LEVELS, MipRule};
use svet_world::{ChunkExtent, VoxelCoord, World, WorldSource};

/// Each level's ball radius in its clip chunks (`ClipResidency::default`'s): the switch
/// distances' and the far limit's.
pub(crate) const R_CLIP: i32 = 22;

/// The voxel heights the clip levels are generated over on the outdoor hills: every surface
/// and its trees lie inside.
pub(crate) const Z_VOXELS: [i64; 2] = [0, 1024];

/// How far the eye may move from the spawn, voxels on each axis, with every level's
/// guarantee held: 100 m.
pub(crate) const REACH: i64 = 1000;

/// Each level's placement radius in its clip chunks under `levels` levels and `r_full`: the
/// least that holds the cells a ray reads of it within [`REACH`] of the spawn, and at least
/// [`R_CLIP`].
pub(crate) fn placement(r_full: i32, levels: u8) -> [i32; 3] {
    let switch = switch_t(r_full, levels);
    let mut out = [0; 3];
    for k in 1..=levels.min(CLIP_LEVELS) {
        let next = if k < levels {
            switch[usize::from(k)]
        } else {
            switch[3]
        };
        let span = 64i64 << k;
        let r = (next as i64 + REACH + span - 1) / span;
        out[usize::from(k) - 1] = (r as i32).max(R_CLIP);
    }
    out
}

/// The reach the placement holds, voxels: the least over the levels of the placed half-edge
/// less the distance a ray reads the level to.
pub(crate) fn reach(r_full: i32, levels: u8) -> i64 {
    let switch = switch_t(r_full, levels);
    let radius = placement(r_full, levels);
    (1..=levels.min(CLIP_LEVELS))
        .map(|k| {
            let next = if k < levels {
                switch[usize::from(k)]
            } else {
                switch[3]
            };
            i64::from(radius[usize::from(k) - 1]) * (64 << k) - next as i64
        })
        .min()
        .unwrap_or(0)
}

/// `--far-draw`, and `--far-read` under the feature `far-read`.
pub(crate) fn far_flags() -> Vec<Flag<Parsing>> {
    #[allow(unused_mut, reason = "pushed to under the feature far-read")]
    let mut flags = vec![Flag::value(
        &["--far-draw"],
        "off|march|raster",
        "the far field's draw, clip levels placed once around the spawn (outdoor, ruins) [off]",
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

/// Generates levels 1 to `levels` of `source` into `world` over the clip chunks within each
/// level's [`placement`] radius of `spawn`'s on x and y and over the voxel heights `z`, on
/// `threads` threads; prints the radii, the counts, the reach and the wall time.
pub(crate) fn generate_far<S: WorldSource + Sync + ?Sized>(
    world: &World,
    source: &S,
    (spawn, z): (VoxelCoord, [i64; 2]),
    (levels, r_full): (u8, i32),
    threads: usize,
) {
    let t = crate::now();
    let radius = placement(r_full, levels);
    let mut counts = Vec::new();
    for k in 1..=levels {
        let span = 64i64 << k;
        let r = radius[usize::from(k) - 1];
        let c = spawn.0.map(|v| i64::from(v).div_euclid(span) as i32);
        let z = z.map(|v| v.div_euclid(span) as i32);
        let extent = ChunkExtent::new(
            [c[0] - r, c[1] - r, z[0]],
            [c[0] + r + 1, c[1] + r + 1, z[1] + 1],
        );
        counts.push(world.generate_clip(k, extent, MipRule::Half, source, threads));
    }
    println!(
        "far field: generated clip chunks per level {counts:?} (radii {radius:?} over z {z:?}, reach {} voxels) in {:.0} ms",
        reach(r_full, levels),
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
            clip_window: placement(self.args.residency.r_full, far_levels(self.args.profile))
                .into_iter()
                .max()
                .unwrap_or(R_CLIP)
                + 1,
            clip_records: cells as u32,
            ..cfg
        }
    }

    /// The banner's far row from the eye's distance to the spawn, and its arm applied to the
    /// frame when the menu's entry changed it (`Run::far_applied`).
    pub(crate) fn far_live_step(&mut self) {
        let Some(row) = self.modes.far.as_mut() else {
            return;
        };
        let p = self.fly.camera.position;
        row.out_of_reach = [p.x, p.y, p.z]
            .iter()
            .zip(self.spawn.0)
            .any(|(&e, s)| (f64::from(e) - f64::from(s)).abs() > REACH as f64);
        let draw = row.draw;
        if !self.far_placed || draw == self.far_applied {
            return;
        }
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        let switch = switch_t(self.args.residency.r_full, far_levels(self.args.profile));
        gfx.frame.set_far_field(draw, switch);
        self.far_applied = draw;
        println!("far field: draw {}", draw.name());
    }

    /// Places the far field on the first frame with a mirror (both arms' buffers), and sets its
    /// draw; then [`Run::far_live_step`].
    pub(crate) fn far_step(&mut self, gpu: &Gpu) {
        let draw = self.args.far_draw;
        if draw == FarDraw::Off || self.far_placed {
            self.far_live_step();
            return;
        }
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        self.far_placed = true;
        self.far_applied = draw;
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
                "far field: draw {}, switch {switch:?}, radii {:?}, reach {} voxels, {up:?}, frame bytes {}",
                draw.name(),
                placement(self.args.residency.r_full, levels),
                reach(self.args.residency.r_full, levels),
                gfx.frame.frame_bytes()
            ),
            Err(e) => {
                self.failure.set(format!("far field upload failed: {e}"));
            }
        }
    }
}
