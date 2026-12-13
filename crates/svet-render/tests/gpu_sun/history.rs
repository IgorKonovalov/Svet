// `gpu_sun`'s history rigs, included by `gpu_sun.rs` (kept apart for the file-size cap): the
// rigs `mod reading` uses.

/// A camera at `eye` looking at `at`.
fn looking(eye: [f32; 3], at: [f32; 3]) -> Camera {
    let d = Vec3::from(at) - Vec3::from(eye);
    Camera {
        position: Vec3::from(eye),
        yaw: d.y.atan2(d.x),
        pitch: (d.z / d.length()).asin(),
        vfov: 60f32.to_radians(),
    }
}

/// One frame of [`pair_run`]: the pair and the visibility sample per lighting pixel.
type PairFrame = (Vec<[f32; 4]>, Vec<[u8; 4]>);

/// [`pair_run`]'s edit: per frame index, the box it changed in the world, if any.
type PairEdit<'a> = dyn FnMut(u32, &World) -> Option<[[i32; 3]; 2]> + 'a;

/// The visibility pair's rig (ADR-0070): `world` mirrored, a frame of SIZE at full lighting
/// resolution with no jitter, filter off, exposure 1, one sky ray, the coarse walk,
/// `hooks`, under `Sky::uniform(1.0)` (no key light). `frames` frames of `cam`, `edit`
/// called before each with the frame's index, the world and the mirror (it returns an edit
/// box to invalidate); per frame, the pair and the visibility sample at every lighting pixel.
fn pair_run(
    world: &World,
    cam: &Camera,
    frames: u32,
    hooks: svet_render::settings::LightHooks,
    edit: &mut PairEdit<'_>,
) -> Option<Vec<PairFrame>> {
    let (device, queue) = device()?;
    let mut gpu = mirror(&device, &queue, world, None);
    let mut f = frame(&device, &queue, SIZE, ShadowWalk::Coarse);
    f.set_lighting(Lighting {
        sky_rays: 1,
        ..f.lighting()
    });
    f.light_mut().set_light_hooks(hooks);
    f.set_sky(Some(Sky {
        altitude_zero_z: FLOOR as f32,
        ..Sky::uniform(1.0)
    }));
    let mut out = Vec::new();
    for i in 0..frames {
        if let Some([min, max]) = edit(i, world) {
            let mut enc =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            gpu.sync(world, &mut enc).expect("the mirror fits");
            queue.submit([enc.finish()]);
            f.invalidate(min, max);
        }
        f.render_once(&gpu, cam, &LightSettings::default());
        let pair = svet_render::debug::read_rgba16f(&device, &queue, svet_render::debug::visibility_pair(&f));
        let vis = svet_render::debug::read_rgba8(&device, &queue, svet_render::debug::visibility_samples(&f));
        let vis = vis.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        out.push((pair, vis));
    }
    Some(out)
}
