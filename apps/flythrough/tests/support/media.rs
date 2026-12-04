//! The outdoor hills of seed 1 around the spawn outside the cave mouth, mirrored whole over a
//! fixed window, at noon: the rig of the media's tests (ADR-0030).

use flythrough::daylight::Clock;
use flythrough::outdoor::{BASE_Z, OutdoorSource, Spawn};
use svet_render::test_support::FrameSetters;
use svet_render::{
    Camera, Frame, GpuWorld, GpuWorldConfig, MirrorWindow,
    exposure::Exposure,
    settings::{AerialSettings, Lighting, LightingResolution},
    wgpu,
};
use svet_world::*;

pub struct Outdoor {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub gpu: GpuWorld,
    /// The spawn's camera, facing the mouth (+x).
    pub camera: Camera,
}

impl Outdoor {
    /// The chunks within `r` across of the spawn's chunk and from one below it to one above;
    /// `None` without the software adapter.
    pub fn new(r: i32) -> Option<Self> {
        let source = OutdoorSource::new(1);
        let (eye, facing) = source.spawn(Spawn::Outside);
        let c = eye.chunk().0;
        let extent = ChunkExtent::new(
            [c[0] - r, c[1] - r, c[2] - 1],
            [c[0] + r + 1, c[1] + r + 1, c[2] + 2],
        );
        let world = World::generate(extent, &source, &flythrough::outdoor_materials());
        let pool = flythrough::level_pool_units(&world, false) * svet_render::internals::UNIT_BYTES;
        let (device, queue) = super::software_device(pool)?;
        let cfg = GpuWorldConfig {
            budget_bytes: 256 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(extent))
        };
        let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
        gpu.set_focus(eye);
        use super::SyncNow;
        while gpu
            .sync_now(&world, &device, &queue)
            .expect("the mirror fits")
            .pending_chunks
            > 0
        {}
        let p = eye.0.map(|v| v as f32 + 0.5);
        let d = facing.map(|v| v as f32);
        let camera = flythrough::camera_looking_at(p, [p[0] + d[0], p[1] + d[1], p[2] + d[2]]);
        Some(Self {
            device,
            queue,
            gpu,
            camera,
        })
    }

    /// A frame of the support's size at noon, the lamp off, the full lighting tier, manual
    /// exposure `ex` and the media `aerial`.
    pub fn frame(&self, aerial: AerialSettings, ex: f32) -> Frame {
        let mut f = Frame::new(&self.device, &self.queue, super::WIDTH, super::HEIGHT);
        f.set_resolution(LightingResolution::Full);
        f.set_lighting(Lighting {
            lamp: false,
            exposure: Exposure::Manual(ex),
            ..flythrough::default_lighting()
        });
        let noon = Clock {
            minutes: 720.0,
            ..Clock::default()
        };
        f.set_sky(Some(noon.sky(BASE_Z as f32)));
        let mut s = f.settings();
        s.aerial = aerial;
        f.apply_settings(&s);
        f
    }
}

/// The media switched: the aerial perspective `on`, the far fit `far_fit`, the rest default.
pub fn media(on: bool, far_fit: bool) -> AerialSettings {
    AerialSettings {
        on,
        far_fit,
        ..AerialSettings::default()
    }
}
