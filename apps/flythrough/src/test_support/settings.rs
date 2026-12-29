//! Headless CPU-only harness over `Run` for `tests/cpu/settings_file.rs` (Plan 0073).

use crate::cave::ROCK;
use crate::cli::Args;
use crate::edits::{Failure, Net, voxel_of};
use crate::fly::Fly;
use crate::inspect::Session;
use crate::now;
use crate::run::Run;
use crate::run::hud_feed::Hud;
use crate::run::queue::QueueRun;
use crate::{ScrollSteps, cave_materials};
use std::sync::Arc;
use svet_render::glam::Vec3;
use svet_render::settings::{Lighting, LodSettings, RenderScale, UpscalerKind};
use svet_render::{Camera, GpuWorldConfig, RenderSettings, wgpu};
use svet_world::{ChunkExtent, EditOp, FIXED_ONE, Fixed3, Mode, UniformSource, World};

/// Snapshot of [`crate::run::GfxPlan`] fields observable without a GPU device.
pub struct GfxPlanSnapshot {
    pub scale: RenderScale,
    pub kind: UpscalerKind,
    pub probe_spacing: u32,
    pub lighting: Lighting,
    pub mark_colors: [[f32; 3]; 2],
    pub lod: Option<LodSettings>,
    pub mirror: GpuWorldConfig,
}

/// CPU-only wrapper around a `Run` constructed from arbitrary `Args`.
pub struct SettingsRun {
    run: Run,
}

impl SettingsRun {
    pub fn new(args: Args) -> Self {
        let (mut writer, _residency) = World::generate(
            ChunkExtent::new([-1, -1, -1], [1, 1, 1]),
            &UniformSource(ROCK),
            &cave_materials(),
        )
        .into_writer();
        writer
            .apply(&EditOp::box_(
                Fixed3([-8 * FIXED_ONE; 3]),
                Fixed3([8 * FIXED_ONE; 3]),
                Mode::Carve,
            ))
            .unwrap();
        let world = Arc::clone(writer.world());
        let net = Net::new(writer, Box::new(crate::logic::DigLogic::default()), 1);
        let modes = args.start_modes(0.0);
        let light = args.headlamp(&world);
        let camera = Camera {
            position: Vec3::splat(0.5),
            yaw: 0.0,
            pitch: 0.0,
            vfov: 1.0,
        };
        let run = Run {
            start: now(),
            failure: Failure::default(),
            settle_end: None,
            take: None,
            pulse_ids: crate::run::pulse_ids(&world),
            world,
            net: Some(net),
            spawn: voxel_of(camera.position),
            args,
            fly: Fly::new(camera),
            light,
            modes,
            upscaler_changed: false,
            sharpen_changed: false,
            scene: None,
            castle_shot: None,
            pose: None,
            scroll: ScrollSteps::default(),
            triggers: [false; 2],
            bench_runs: 0,
            tick_step: crate::run::edit::tick_step(),
            held: Default::default(),
            frame: 0,
            gfx: None,
            samples: None,
            far_placed: false,
            far_step: Default::default(),
            far_skirt_step: Default::default(),
            stream: None,
            pilot: None,
            walk: None,
            coarse: None,
            hud: Hud::new(false),
            audio: None,
            room_probe: None,
            exposure_print: None,
            queue: QueueRun::default(),
            player: None,
            recorder: None,
            adapter: None,
            surface: None,
            help: false,
            materials: None,
            shaders: None,
            inspect: None,
            vox_ops: None,
            structure_placed: None,
            staged_structures: Vec::new(),
            staged_queue: std::collections::VecDeque::new(),
            staged_body_steps: false,
            direct_seqs: std::collections::BTreeSet::new(),
            menu: Default::default(),
            notice: None,
            quit_asked: None,
            loading: None,
            switch: false,
            opened: None,
            retree: false,
            #[cfg(feature = "flight-trace")]
            flight: None,
            prev_camera: None,
            still_frames: 0,
            state_gen: 1,
            specimen_stage: None,
            embedded: false,
            last_size: [1280, 720],
            pipeline_cache: None,
        };
        Self { run }
    }

    pub fn args(&self) -> &Args {
        &self.run.args
    }

    pub fn opened_args(&self) -> Option<&Args> {
        self.run.opened.as_ref()
    }

    pub fn live_settings(&self) -> RenderSettings {
        self.run.live_settings()
    }

    pub fn gfx_plan(&self) -> GfxPlanSnapshot {
        let p = self
            .run
            .gfx_plan_for(wgpu::TextureFormat::Bgra8UnormSrgb, [1280, 720]);
        GfxPlanSnapshot {
            scale: p.scale,
            kind: p.kind,
            probe_spacing: p.probe_spacing,
            lighting: p.lighting,
            mark_colors: p.mark_colors,
            lod: p.lod,
            mirror: p.mirror,
        }
    }

    pub fn inspect(&mut self, line: &str) -> Vec<String> {
        let mut out = Vec::new();
        Session::default().handle(line, &mut self.run, &mut out);
        out
    }

    pub fn cycle_profile(&mut self) {
        self.run.cycle_profile();
    }

    pub fn settings_save(&mut self) {
        self.run.settings_save();
    }

    pub fn settings_reset(&mut self) {
        self.run.settings_reset();
    }

    pub fn switched_args(&self) -> Option<Args> {
        crate::run::switch::switched_args(&self.run.args, self.run.frame)
    }

    pub fn retreed_args(&self) -> Option<Args> {
        crate::run::switch::retreed_args(&self.run.args, self.run.frame)
    }
}
