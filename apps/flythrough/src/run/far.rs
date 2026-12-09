//! The far field in the fly-through (ADR-0028, ADR-0095): the clip levels generated once
//! around the spawn before streaming starts, meshed and placed in the mirror once by loading's
//! far stage (`run::loading`),
//! rasterised under `--far-draw on` and then the menu's `far field` entry, and the readings
//! `--far-read` takes from the frames it names (`run::far_read`, feature `far-read`).
//!
//! The placement is static, so each level's guarantee (it holds every cell a ray reads of it)
//! holds only while the eye stays within [`REACH`] of the spawn: level `k` is placed
//! `radius_k` clip chunks of `64 2^k` voxels around the spawn's clip chunk on x and y, and a
//! ray reads it up to the next level's switch distance (the far limit for the last), so the
//! reach is the least over the levels of `radius_k 64 2^k` less that distance.

use super::Run;
use crate::cli::flags::Parsing;
use crate::cli::table::Flag;
use crate::setup::Gfx;
use svet_app::Gpu;
use svet_render::{FarMeshing, wgpu};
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
        "on|off",
        "the far field, clip levels placed once around the spawn and rasterised (outdoor, ruins) [off]",
        |p: &mut Parsing, v| {
            p.args.far_draw = match v.text {
                "on" => true,
                "off" => false,
                _ => return Err(v.takes("on|off")),
            };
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

/// The footprint switch (`LookSettings::far_footprint`) over `switch` ([`switch_t`]) for a frame
/// of focal length `focal_px` in internal pixels: level `k` starts at
/// `min(switch[k - 1], floor(2^(k - 1) f / P))` voxels, so every level but the last ends where
/// its cell (`2^k` voxels) still spans `P` pixels or more; the far limit (`switch[3]`) stays.
/// With it, the last level's first voxel distance under `P` pixels, `floor(2^levels f / P)`.
/// Off: `switch` as it is and `None`.
pub(crate) fn footprint_switch(
    switch: [f32; 4],
    levels: u8,
    focal_px: f32,
    footprint: svet_render::settings::FarFootprint,
) -> ([f32; 4], Option<f32>) {
    let Some(p) = footprint.px() else {
        return (switch, None);
    };
    let span = |k: u8| (f64::from(1u32 << k) * f64::from(focal_px) / f64::from(p)).floor() as f32;
    let mut out = switch;
    for k in 1..=levels.min(CLIP_LEVELS) {
        let i = usize::from(k) - 1;
        out[i] = out[i].min(span(k - 1));
    }
    (out, Some(span(levels)))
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
        if !self.args.far_draw {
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

    /// The switch the frame takes now: [`switch_t`] under the footprint switch of the menu's
    /// `far footprint` entry, at the camera's field of view over an internal frame `height`
    /// pixels tall.
    pub(crate) fn live_switch(&self, height: u32) -> [f32; 4] {
        let levels = far_levels(self.args.profile);
        let focal = svet_render::bake::Bands::focal_px(height, self.fly.camera.vfov);
        let switch = switch_t(self.args.residency.r_full, levels);
        footprint_switch(switch, levels, focal, self.modes.look.far_footprint).0
    }

    /// The banner's far row from the eye's distance to the spawn, and the switch applied to the
    /// frame when the menu's `far field` entry changed it (`Run::far_applied`) or the footprint
    /// switch moved the levels' starts (`Run::far_switch`: its entry, or the internal frame's
    /// height): the draw list, the dissolve and the near march's limit follow.
    pub(crate) fn far_live_step(&mut self) {
        let Some(row) = self.modes.far.as_mut() else {
            return;
        };
        let p = self.fly.camera.position;
        row.out_of_reach = [p.x, p.y, p.z]
            .iter()
            .zip(self.spawn.0)
            .any(|(&e, s)| (f64::from(e) - f64::from(s)).abs() > REACH as f64);
        let on = row.on;
        if !self.far_placed {
            return;
        }
        let Some(height) = self.gfx.as_ref().map(|g| g.frame.internal_size()[1]) else {
            return;
        };
        let switch = self.live_switch(height);
        if on == self.far_applied && switch == self.far_switch {
            return;
        }
        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        gfx.frame.set_far_field(on, switch);
        if on != self.far_applied {
            println!("far field: {}", if on { "on" } else { "off" });
        }
        if switch != self.far_switch {
            println!("far field: switch {switch:?}");
        }
        self.far_applied = on;
        self.far_switch = switch;
    }

    /// Places the far field around the spawn from `meshing` (meshed to its end), turns it on
    /// and runs the sun term's refresh to empty; prints its rows, or sets the session's
    /// failure.
    pub(crate) fn place_far(&mut self, gpu: &Gpu, gfx: &mut Gfx, meshing: FarMeshing) {
        self.far_placed = true;
        self.far_applied = true;
        let levels = far_levels(self.args.profile);
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let up = gfx
            .mirror
            .upload_far(&self.world, self.spawn, levels, Some(meshing), &mut enc);
        gpu.queue.submit([enc.finish()]);
        let switch = self.live_switch(gfx.frame.internal_size()[1]);
        self.far_switch = switch;
        gfx.frame.set_far_field(true, switch);
        // The sun term (ADR-0112) run to empty under the clock's sun, so the first frame reads
        // every tile: the frame takes its sky here, before the loop's first frame sets it.
        super::tables::set_sky_and_styles(
            &self.modes,
            self.args.mode.is_outdoor(),
            &mut gfx.frame,
            &mut gfx.tables,
        );
        let p = self.fly.camera.position;
        let sun = gfx.frame.drain_sun_terms(&gfx.mirror, [p.x, p.y, p.z]);
        println!(
            "far sun term: drained {} tiles, {} walks",
            sun.tiles, sun.walks
        );
        #[cfg(feature = "far-read")]
        if self.args.far_read.is_some() {
            let causes = svet_render::debug::sun_term_causes(&gfx.mirror);
            let none = svet_render::debug::SunTermCauses::default();
            println!(
                "far read sun drain: {}",
                super::far_read::cause_delta(&none, &causes)
            );
        }
        match up {
            Ok(up) => println!(
                "far field: on, switch {switch:?}, radii {:?}, reach {} voxels, {up:?}, frame bytes {}",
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::HudRow;
    use crate::hud::menu::{Activated, EntryKind, entries};
    use crate::test_support::{argv, bare_run, carved_rock};
    use svet_render::bake::Bands;
    use svet_render::settings::{FarFootprint, FarSunStep};

    /// Plan 0033 brief 7b, bar 1: at `r_full` 16 over three levels, the levels' starts and the
    /// far limit in voxels under each footprint switch, `f` the focal length of 1080 and 720
    /// internal lines at a vertical field of 1 radian (the bar's figures; the fly-through's
    /// camera is 70 degrees, and the run passes its own). Off is `switch_t` bit for bit at any
    /// frame. Every level but the last ends where its cell (`2^k` voxels) spans `P` pixels or
    /// more, and the last level's first voxel under `P` pixels comes back.
    #[test]
    fn the_footprint_switch_holds_a_cell_over_its_pixels() {
        let base = switch_t(16, 3);
        assert_eq!(base, [864.0, 2496.0, 4992.0, 10240.0]);
        let [f1080, f720] = [1080, 720].map(|h| Bands::focal_px(h, 1.0));
        for f in [f1080, f720, 1.0, 1e6] {
            let (s, under) = footprint_switch(base, 3, f, FarFootprint::Off);
            assert_eq!(s.map(f32::to_bits), base.map(f32::to_bits));
            assert_eq!(under, None);
        }
        for (p, f, starts, under) in [
            (FarFootprint::Px1, f1080, [864.0, 1976.0, 3953.0], 7907.0),
            (FarFootprint::Px1, f720, [658.0, 1317.0, 2635.0], 5271.0),
            (FarFootprint::Px2, f1080, [494.0, 988.0, 1976.0], 3953.0),
            (FarFootprint::Px2, f720, [329.0, 658.0, 1317.0], 2635.0),
        ] {
            let (s, last) = footprint_switch(base, 3, f, p);
            assert_eq!(s, [starts[0], starts[1], starts[2], 10240.0], "{p:?} {f}");
            assert_eq!(last, Some(under), "{p:?} {f}");
            let px = p.px().unwrap() as f32;
            for (k, end) in s.iter().enumerate().take(3).skip(1) {
                let cell = (1u32 << k) as f32;
                assert!(
                    cell * f / end >= px,
                    "{p:?} {f}: level {k} ends under {px} px"
                );
            }
            assert!(
                8.0 * f / under >= px && 8.0 * f / (under + 1.0) < px,
                "{p:?} {f}"
            );
        }
    }

    /// The menu's `far footprint` and `far sun step` entries (Look page) step their values
    /// with no restart, and the look row names the one in force: the footprint while the far
    /// field is placed (`far footprint off`, `1 px`, `2 px`), the sun step then too and off its
    /// default always. Without a far field the footprint entry is refused. The run's switch
    /// follows the footprint: its starts move, the far limit stays.
    #[test]
    fn the_far_arms_step_and_show_their_modes() {
        fn enter(run: &mut Run, label: &str) {
            let e = entries()
                .find(|e| e.label == label)
                .unwrap_or_else(|| panic!("{label} is an entry"));
            let EntryKind::Toggle(t) = e.kind else {
                panic!("{label} is a toggle")
            };
            if let Some(n) = t.needs {
                assert!(n.check(&run.modes, &run.run_view()).is_ok(), "{label}");
            }
            run.menu_act(Activated::Toggle(t));
        }
        let look = |run: &Run| run.modes.row(HudRow::Look);

        let mut run = bare_run(carved_rock());
        assert!(!look(&run).contains("far footprint"), "{}", look(&run));
        assert!(!look(&run).contains("far sun step"), "{}", look(&run));
        let footprint = entries().find(|e| e.label == "far footprint").unwrap();
        let EntryKind::Toggle(t) = footprint.kind else {
            panic!("a toggle")
        };
        assert_eq!(
            t.needs.unwrap().check(&run.modes, &run.run_view()),
            Err("needs --far-draw")
        );
        enter(&mut run, "far sun step");
        assert_eq!(run.modes.look.far_sun_step, FarSunStep::Disc);
        assert!(look(&run).contains(", far sun step disc"), "{}", look(&run));
        enter(&mut run, "far sun step");
        assert!(!look(&run).contains("far sun step"), "{}", look(&run));

        let a = crate::cli::parse_args_from(argv(&["--far-draw", "on"])).expect("parses");
        run.modes.far = a.start_modes(0.0).far;
        let base = switch_t(run.args.residency.r_full, far_levels(run.args.profile));
        assert!(look(&run).contains("far field on, far footprint off, far sun step key"));
        assert_eq!(run.live_switch(720), base);
        for (want, words) in [
            (FarFootprint::Px1, "far footprint 1 px"),
            (FarFootprint::Px2, "far footprint 2 px"),
            (FarFootprint::Off, "far footprint off"),
        ] {
            enter(&mut run, "far footprint");
            assert_eq!(run.modes.look.far_footprint, want);
            assert!(look(&run).contains(words), "{}", look(&run));
            assert_eq!((t.get)(&run.modes), words);
            let s = run.live_switch(720);
            assert_eq!(s[3], base[3], "the far limit stays");
            assert_eq!(s == base, want == FarFootprint::Off, "{s:?}");
        }
        for want in ["disc", "key"] {
            enter(&mut run, "far sun step");
            assert!(look(&run).contains(&format!("far sun step {want}")));
        }
    }
}
