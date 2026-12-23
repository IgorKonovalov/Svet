//! The aerial perspective over the outdoor hills (ADR-0030): the volume against the per-pixel
//! brute-force march. Lavapipe, 320 x 180, the far field off (the near walk alone).

use flythrough::test_support as support;

use support::media::Outdoor;
use support::{HEIGHT, WIDTH, fraction_differing};
use svet_render::test_support::FrameOnce;
use svet_render::{Frame, LightSettings};

/// A noon exposure that keeps the sunlit ground and the sky under the tone map's shoulder.
const EX: f32 = 5e-5;

fn rendered(rig: &Outdoor, f: &Frame) -> Vec<u8> {
    f.render(&rig.gpu, &rig.camera, &LightSettings::default());
    svet_render::debug::read_rgba8(&rig.device, &rig.queue, f.target())
}

/// `aerial_at`'s transmittance (sky.wgsl) of the volume `vol` (an atlas `w` texels wide of
/// 32 x 32 froxels a slice) at `uv` and `t_m` metres, over `slices` slices of 32 km.
fn volume_t(vol: &[[f32; 4]], w: usize, slices: usize, uv: [f32; 2], t_m: f32) -> f32 {
    let tap = |k: usize| {
        let p = uv.map(|u| u * 32.0 - 0.5);
        let f = p.map(|v| v - v.floor());
        let mut out = 0.0;
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let q = [p[0].floor() as i32 + dx, p[1].floor() as i32 + dy]
                .map(|v| v.clamp(0, 31) as usize);
            let wx = if dx == 1 { f[0] } else { 1.0 - f[0] };
            let wy = if dy == 1 { f[1] } else { 1.0 - f[1] };
            out += wx * wy * vol[q[1] * w + 32 * k + q[0]][3];
        }
        out
    };
    let s = (t_m / 32_000.0).max(0.0).sqrt() * slices as f32;
    if s >= slices as f32 {
        return tap(slices - 1);
    }
    let k = s.floor() as usize;
    let lo = if k > 0 { tap(k - 1) } else { 1.0 };
    lo + (tap(k) - lo) * (s - k as f32)
}

/// Soak (about 30 s on lavapipe alone): on the outdoor hills, whose hits reach about 15 m,
/// the haze moves no pixel by 2/255, so the gate keeps svet-render's comparison over
/// kilometres in float. On the outdoor hills at noon with the far field off, the image the volume's aerial
/// perspective gives agrees with the brute-force image (each pixel's term integrated along its
/// own ray to its hit with the volume's step) within the harness floor, at most 0.1 % of the
/// pixels off by more than 2/255 in a channel; and along the centre row the volume's
/// transmittance at each hit does not rise with the hit's distance (within the rgba16float
/// step near 1, 2^-11).
#[test]
#[ignore = "soak"]
fn the_volume_agrees_with_the_brute_force_march() {
    let Some(rig) = Outdoor::new(2) else {
        return;
    };
    let lut = rig.frame(true, EX);
    let a = rendered(&rig, &lut);
    let mut brute = rig.frame(true, EX);
    svet_render::debug::set_aerial_brute_force(&mut brute, true);
    let b = rendered(&rig, &brute);
    let off = rendered(&rig, &rig.frame(false, EX));
    let frac = fraction_differing(&a, &b, 2);
    println!(
        "the volume against the brute force: {:.4} % of pixels off by more than 2/255; the aerial \
         perspective against none: {:.4} %",
        frac * 100.0,
        fraction_differing(&a, &off, 2) * 100.0
    );
    assert!(frac <= 0.001, "{frac}");
    let vol = svet_render::debug::aerial_volume(&lut).expect("a sky is set");
    let w = vol.width() as usize;
    let texels = svet_render::debug::read_float(&rig.device, &rig.queue, vol);
    let hits = svet_render::debug::read_float(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_positions(&lut),
    );
    let y = HEIGHT as usize / 2;
    let mut row: Vec<(f32, f32)> = (0..WIDTH as usize)
        .filter_map(|x| {
            let t = hits[y * WIDTH as usize + x][3];
            (t < 1e30).then(|| {
                let uv = [
                    (x as f32 + 0.5) / WIDTH as f32,
                    (y as f32 + 0.5) / HEIGHT as f32,
                ];
                let t_m = t * rig.gpu.voxel_size();
                (t_m, volume_t(&texels, w, w / 32, uv, t_m))
            })
        })
        .collect();
    row.sort_by(|p, q| p.0.total_cmp(&q.0));
    println!(
        "centre row: {} hits from {:.1} to {:.1} m, transmittance {:.5} to {:.5}",
        row.len(),
        row.first().map_or(0.0, |r| r.0),
        row.last().map_or(0.0, |r| r.0),
        row.first().map_or(1.0, |r| r.1),
        row.last().map_or(1.0, |r| r.1)
    );
    assert!(!row.is_empty(), "the centre row hits the hills");
    for p in row.windows(2) {
        assert!(p[1].1 <= p[0].1 + 2f32.powi(-11), "{p:?}");
    }
}

mod shadowed_shafts {
    use super::*;
    use svet_render::exposure::Exposure;
    use svet_render::settings::{Lighting, LookSettings, ToneMap};
    use svet_render::sky::{Body, Sky};
    use svet_render::test_support::FrameSetters;
    use svet_render::{Camera, GpuWorld, glam::Vec3};
    use svet_world::{
        AIR, ChunkExtent, FnSource, Material, MaterialFlags, MaterialId, MaterialTable, World,
    };

    const W: usize = 64;
    const H: usize = 36;

    fn sync(
        device: &svet_render::wgpu::Device,
        queue: &svet_render::wgpu::Queue,
        world: &World,
    ) -> GpuWorld {
        let mut gpu = GpuWorld::new(device, queue, world.extent());
        let mut enc =
            device.create_command_encoder(&svet_render::wgpu::CommandEncoderDescriptor::default());
        gpu.sync(world, &mut enc).expect("sync");
        queue.submit([enc.finish()]);
        gpu
    }

    fn set_aerial(f: &mut Frame, on: bool) {
        let mut s = f.settings();
        s.aerial = on;
        f.apply_settings(&s);
    }

    fn wall_world(table: &MaterialTable, stone: MaterialId) -> World {
        World::generate(
            ChunkExtent::new([0, 0, 0], [2, 2, 2]),
            &FnSource(move |p: [i32; 3]| {
                if p[2] < 20 || ((90..98).contains(&p[1]) && (4..124).contains(&p[0]) && p[2] < 116)
                {
                    stone
                } else {
                    AIR
                }
            }),
            table,
        )
    }

    fn room_world(table: &MaterialTable, stone: MaterialId, red_glass: MaterialId) -> World {
        World::generate(
            ChunkExtent::new([0, 0, 0], [2, 2, 2]),
            &FnSource(move |p: [i32; 3]| {
                if !(24..=104).contains(&p[0])
                    || !(24..=104).contains(&p[1])
                    || !(20..=84).contains(&p[2])
                {
                    return AIR;
                }
                let shell = p[0] <= 26
                    || p[0] >= 102
                    || p[1] <= 26
                    || p[1] >= 102
                    || p[2] <= 22
                    || p[2] >= 82;
                if !shell {
                    return AIR;
                }
                if p[1] >= 102 && (48..=80).contains(&p[0]) && (40..=72).contains(&p[2]) {
                    red_glass
                } else {
                    stone
                }
            }),
            table,
        )
    }

    fn shaft_world(table: &MaterialTable, stone: MaterialId, red_glass: MaterialId) -> World {
        World::generate(
            ChunkExtent::new([0, 0, 0], [2, 2, 2]),
            &FnSource(move |p: [i32; 3]| {
                if !(16..=112).contains(&p[0])
                    || !(16..=112).contains(&p[1])
                    || !(16..=96).contains(&p[2])
                {
                    return AIR;
                }
                let shell = p[0] <= 18
                    || p[0] >= 110
                    || p[1] <= 18
                    || p[1] >= 110
                    || p[2] <= 18
                    || p[2] >= 94;
                if !shell {
                    return AIR;
                }
                if p[0] >= 110 && (60..=92).contains(&p[1]) && (48..=84).contains(&p[2]) {
                    red_glass
                } else {
                    stone
                }
            }),
            table,
        )
    }

    fn check_wall(
        device: &svet_render::wgpu::Device,
        queue: &svet_render::wgpu::Queue,
        frame: &mut Frame,
        table: &MaterialTable,
        stone: MaterialId,
    ) {
        let gpu_wall = sync(device, queue, &wall_world(table, stone));
        let el10 = 10f32.to_radians();
        let sun_y = [0.0, el10.cos(), el10.sin()];
        let sky_wall = Sky {
            altitude_zero_z: 20.0,
            haze: 50.0,
            ..Sky::new(Body::sun(sun_y), Body::moon(sun_y.map(|c| -c)))
        };
        let cam_wall = Camera {
            position: Vec3::new(64.5, 42.5, 36.5),
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: 0.0,
            vfov: 0.7,
        };
        frame.set_lighting(Lighting {
            lamp: false,
            filter: false,
            exposure: Exposure::Manual(2e-4),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        });
        frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks {
                sky_rays_off: true,
                ..Default::default()
            });
        frame.set_sky(Some(sky_wall));
        set_aerial(frame, true);
        frame.render_once(&gpu_wall, &cam_wall, &LightSettings::default());
        let wall_on = svet_render::debug::read_rgba8(device, queue, frame.target());
        set_aerial(frame, false);
        frame.render_once(&gpu_wall, &cam_wall, &LightSettings::default());
        let wall_off = svet_render::debug::read_rgba8(device, queue, frame.target());
        let mut wall_max_diff = 0u8;
        for y in 12..26 {
            for x in 20..44 {
                let i = 4 * (y * W + x);
                for k in 0..3 {
                    wall_max_diff = wall_max_diff.max(wall_on[i + k].abs_diff(wall_off[i + k]));
                }
            }
        }
        println!("shadowed wall max diff vs aerial off: {wall_max_diff}/255");
        assert!(
            wall_max_diff <= 2,
            "shadowed wall face blocking 10-deg sun must stay within 2/255 of aerial off, got {wall_max_diff}"
        );
    }

    fn check_closed_room(
        device: &svet_render::wgpu::Device,
        queue: &svet_render::wgpu::Queue,
        frame: &mut Frame,
        table: &MaterialTable,
        stone: MaterialId,
        red_glass: MaterialId,
    ) {
        let gpu_room = sync(device, queue, &room_world(table, stone, red_glass));
        let el10 = 10f32.to_radians();
        let sun_south = [0.0, -el10.cos(), el10.sin()];
        let sky_room = Sky {
            altitude_zero_z: 20.0,
            haze: 200.0,
            ..Sky::new(Body::sun(sun_south), Body::moon(sun_south.map(|c| -c)))
        };
        let cam_room = Camera {
            position: Vec3::new(64.5, 64.5, 48.5),
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: 0.0,
            vfov: 0.8,
        };
        frame.reset_history();
        frame.set_frame_index(0);
        frame.set_lighting(Lighting {
            lamp: true,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(0.25),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        });
        frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks::default());
        frame.set_sky(Some(sky_room));
        set_aerial(frame, true);
        for _ in 0..2 {
            frame.render_once(&gpu_room, &cam_room, &LightSettings::at_eye());
        }
        let room_on = svet_render::debug::read_rgba8(device, queue, frame.target());
        frame.reset_history();
        frame.set_frame_index(0);
        set_aerial(frame, false);
        for _ in 0..2 {
            frame.render_once(&gpu_room, &cam_room, &LightSettings::at_eye());
        }
        let room_off = svet_render::debug::read_rgba8(device, queue, frame.target());
        let room_max_diff = room_on
            .chunks_exact(4)
            .zip(room_off.chunks_exact(4))
            .flat_map(|(a, b)| (0..3).map(move |k| a[k].abs_diff(b[k])))
            .max()
            .unwrap_or(0);
        println!("closed-roof interior max diff vs aerial off: {room_max_diff}/255");
        assert_eq!(
            room_max_diff, 0,
            "closed-roof room interior must take zero unshadowed exterior haze glow, got {room_max_diff}/255"
        );
    }

    fn check_window_shaft(
        device: &svet_render::wgpu::Device,
        queue: &svet_render::wgpu::Queue,
        frame: &mut Frame,
        table: &MaterialTable,
        stone: MaterialId,
        red_glass: MaterialId,
    ) {
        let gpu_shaft = sync(device, queue, &shaft_world(table, stone, red_glass));
        let el30 = 30f32.to_radians();
        let sun_shaft = {
            let v = Vec3::new(el30.cos() * 0.85, el30.cos() * 0.52, el30.sin()).normalize();
            [v.x, v.y, v.z]
        };
        let sky_shaft = Sky {
            altitude_zero_z: 16.0,
            haze: 150.0,
            ..Sky::new(Body::sun(sun_shaft), Body::moon(sun_shaft.map(|c| -c)))
        };
        let cam_shaft = Camera {
            position: Vec3::new(56.5, 28.5, 48.5),
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: 0.0,
            vfov: 1.0,
        };
        frame.reset_history();
        frame.set_lighting(Lighting {
            lamp: false,
            filter: false,
            exposure: Exposure::Manual(0.02),
            tone_map: ToneMap::Identity,
            ..Lighting::default()
        });
        frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks {
                sky_rays_off: true,
                ..Default::default()
            });
        frame.set_look(LookSettings {
            translucent_layers: 4,
            ..LookSettings::default()
        });
        frame.set_sky(Some(sky_shaft));
        set_aerial(frame, true);
        frame.render_once(&gpu_shaft, &cam_shaft, &LightSettings::default());
        let shaft_on = svet_render::debug::read_rgba8(device, queue, frame.target());
        set_aerial(frame, false);
        frame.render_once(&gpu_shaft, &cam_shaft, &LightSettings::default());
        let shaft_off = svet_render::debug::read_rgba8(device, queue, frame.target());

        let roi_delta = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| -> [f32; 3] {
            let mut sum = [0.0f32; 3];
            let mut n = 0.0f32;
            for y in ys {
                for x in xs.clone() {
                    let i = 4 * (y * W + x);
                    for k in 0..3 {
                        sum[k] += (shaft_on[i + k] as f32 - shaft_off[i + k] as f32).max(0.0);
                    }
                    n += 1.0;
                }
            }
            sum.map(|s| s / n.max(1.0))
        };
        let lit = roi_delta(36..56, 12..26);
        let shadow = roi_delta(6..22, 12..26);
        let lit_luma = 0.2126 * lit[0] + 0.7152 * lit[1] + 0.0722 * lit[2];
        let shadow_luma = 0.2126 * shadow[0] + 0.7152 * shadow[1] + 0.0722 * shadow[2];
        println!(
            "window shaft delta: lit_rgb={lit:?} (luma {lit_luma:.2}/255), shadow_rgb={shadow:?} (luma {shadow_luma:.2}/255)"
        );
        assert!(
            lit_luma >= 4.0 && lit_luma > 4.0 * shadow_luma + 2.0,
            "lit beam must show measurable shaft luminance over shadowed air beside it: lit={lit:?} shadow={shadow:?}"
        );
        assert!(
            lit[0] > 2.0 * lit[1] && lit[0] > 2.0 * lit[2],
            "red stained-glass shaft must be tinted red: lit={lit:?}"
        );
    }

    /// Plan 0155 Phase 3: shadowed aerial haze blocks wall/roof leaks and forms stained-glass
    /// window shafts on lavapipe (`< 9 s`).
    #[test]
    fn shadowed_haze_blocks_wall_and_roof_leaks_and_forms_window_shafts() {
        let Some((device, queue)) = support::software_device(128 << 20) else {
            return;
        };
        let mut table = MaterialTable::new();
        let stone = table.push(Material {
            albedo: [0.4, 0.4, 0.4],
            ..Material::named("stone")
        });
        let red_glass = table.push(Material {
            albedo: [0.95, 0.08, 0.08],
            flags: MaterialFlags::TRANSLUCENT,
            opacity: 0.75,
            ..Material::named("red glass")
        });
        let mut frame = Frame::new(&device, &queue, W as u32, H as u32);
        check_wall(&device, &queue, &mut frame, &table, stone);
        check_closed_room(&device, &queue, &mut frame, &table, stone, red_glass);
        check_window_shaft(&device, &queue, &mut frame, &table, stone, red_glass);
    }

    fn oculus_doorway_hall(table: &MaterialTable, stone: MaterialId) -> World {
        World::generate(
            ChunkExtent::new([0, 0, 0], [2, 3, 2]),
            &FnSource(move |p: [i32; 3]| {
                if p[2] < 16 {
                    return stone;
                }
                if !(24..=104).contains(&p[0])
                    || !(48..=184).contains(&p[1])
                    || !(16..=112).contains(&p[2])
                {
                    return AIR;
                }
                let on_shell = p[0] <= 26
                    || p[0] >= 102
                    || p[1] <= 50
                    || p[1] >= 182
                    || p[2] <= 18
                    || p[2] >= 110;
                if !on_shell {
                    return AIR;
                }
                // Narrow circular lantern oculus (radius 16) in the roof at (64, 120).
                if p[2] >= 110 {
                    let dx = p[0] - 64;
                    let dy = p[1] - 120;
                    if dx * dx + dy * dy <= 16 * 16 {
                        return AIR;
                    }
                }
                // Open doorway in the south wall (y = 48..=50).
                if p[1] <= 50 && (54..=74).contains(&p[0]) && (19..=64).contains(&p[2]) {
                    return AIR;
                }
                stone
            }),
            table,
        )
    }

    /// Plan 0155 Phase 4c regression:
    /// 1. Standing indoors near an outer wall under heavy dawn mist, the floor directly under
    ///    a narrow lantern oculus (`r = 16` voxels) must not pop pale-white vs `aerial=off`.
    /// 2. Standing `1.8 m` outside an open doorway looking `15 m` deep into a roofed hall must
    ///    not flood the interior with `15 m` of dawn mist, and crossing the threshold must be
    ///    visually continuous.
    #[test]
    fn oculus_floor_and_doorway_mist_are_continuous() {
        let Some((device, queue)) = support::software_device(128 << 20) else {
            return;
        };
        let mut table = MaterialTable::new();
        let stone = table.push(Material {
            albedo: [0.35, 0.35, 0.35],
            ..Material::named("stone")
        });
        let gpu = sync(&device, &queue, &oculus_doorway_hall(&table, stone));
        let el = 4f32.to_radians();
        let sun = [el.cos(), 0.0, el.sin()];
        let sky = Sky {
            altitude_zero_z: 16.0,
            haze: 1.0,
            mist: svet_render::sky::Mist {
                density_per_km: 30.0,
                falloff_m: 20.0,
                base_m: 30.0,
                g: 0.6,
            },
            ..Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)))
        };
        let mut frame = Frame::new(&device, &queue, W as u32, H as u32);
        frame.set_lighting(Lighting {
            lamp: true,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(0.05),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        });
        frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks::default());
        frame.set_sky(Some(sky));

        let render_pair = |f: &mut Frame, cam: &Camera, frames: usize| -> (Vec<u8>, Vec<u8>) {
            f.reset_history();
            f.set_frame_index(0);
            set_aerial(f, true);
            for _ in 0..frames {
                f.render_once(&gpu, cam, &LightSettings::at_eye());
            }
            let on = svet_render::debug::read_rgba8(&device, &queue, f.target());
            f.reset_history();
            f.set_frame_index(0);
            set_aerial(f, false);
            for _ in 0..frames {
                f.render_once(&gpu, cam, &LightSettings::at_eye());
            }
            let off = svet_render::debug::read_rgba8(&device, &queue, f.target());
            (on, off)
        };

        // 1) Camera inside hall near west wall (open_cam ring pokes outside), looking down at the
        //    porphyry-style floor directly under the lantern oculus.
        let cam_oculus = Camera {
            position: Vec3::new(34.5, 76.5, 58.5),
            yaw: 1.0,
            pitch: -0.58,
            vfov: 0.8,
        };
        let (oc_on, oc_off) = render_pair(&mut frame, &cam_oculus, 2);
        let mut oc_max_diff = 0u8;
        for y in 10..28 {
            for x in 16..48 {
                let i = 4 * (y * W + x);
                for k in 0..3 {
                    oc_max_diff = oc_max_diff.max(oc_on[i + k].abs_diff(oc_off[i + k]));
                }
            }
        }
        println!("oculus floor max diff vs aerial off: {oc_max_diff}/255");
        assert!(
            oc_max_diff <= 2,
            "floor under narrow lantern oculus must not pop white with mist indoors, got {oc_max_diff}/255"
        );

        // 2) Camera 1.8 m outside doorway looking 15 m deep into the hall vs stepping inside,
        //    at realistic outdoor dawn exposure.
        frame.set_lighting(Lighting {
            lamp: true,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(0.002),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        });
        frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks {
                sky_rays_off: true,
                ..Default::default()
            });
        let roi_luma =
            |img: &[u8], xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| -> f32 {
                let mut sum = 0.0f32;
                let mut n = 0.0f32;
                for y in ys {
                    for x in xs.clone() {
                        let i = 4 * (y * W + x);
                        sum += 0.2126 * img[i] as f32
                            + 0.7152 * img[i + 1] as f32
                            + 0.0722 * img[i + 2] as f32;
                        n += 1.0;
                    }
                }
                sum / n
            };
        let cam_out = Camera {
            position: Vec3::new(64.5, 30.5, 36.5),
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: 0.0,
            vfov: 0.8,
        };
        let (out_on, out_off) = render_pair(&mut frame, &cam_out, 1);
        let out_delta =
            (roi_luma(&out_on, 28..36, 14..22) - roi_luma(&out_off, 28..36, 14..22)).abs();
        let wall_delta =
            (roi_luma(&out_on, 6..14, 14..22) - roi_luma(&out_off, 6..14, 14..22)).abs();

        let cam_thresh_out = Camera {
            position: Vec3::new(64.5, 45.5, 36.5),
            ..cam_out
        };
        frame.reset_history();
        set_aerial(&mut frame, true);
        frame.render_once(&gpu, &cam_thresh_out, &LightSettings::at_eye());
        let tout_on = svet_render::debug::read_rgba8(&device, &queue, frame.target());
        let cam_thresh_in = Camera {
            position: Vec3::new(64.5, 53.5, 36.5),
            ..cam_out
        };
        frame.reset_history();
        frame.render_once(&gpu, &cam_thresh_in, &LightSettings::at_eye());
        let tin_on = svet_render::debug::read_rgba8(&device, &queue, frame.target());
        let thresh_jump =
            (roi_luma(&tout_on, 28..36, 14..22) - roi_luma(&tin_on, 28..36, 14..22)).abs();
        println!(
            "doorway outside (1.8 m) interior delta={out_delta:.2}/255 (facade wall delta={wall_delta:.2}/255), threshold step jump={thresh_jump:.2}/255"
        );
        assert!(
            out_delta <= wall_delta + 4.0 && out_delta < 18.0,
            "looking through doorway from 1.8 m outside must not flood 15 m interior with mist: interior={out_delta:.2}/255 facade={wall_delta:.2}/255"
        );
        assert!(
            thresh_jump < 4.0,
            "crossing doorway threshold must have no abrupt mist pop, jump={thresh_jump:.2}/255"
        );
    }

    /// Double-wall / multi-depth roofed portal scene matching the castle processional geometry:
    /// an outer open ward (`y < 120`), a 20-voxel roofed gatehouse wall (`y = 120..140`) with an
    /// open portal and flanking towers, a 60-voxel open inner courtyard (`y = 140..200`), and a
    /// deep roofed church (`y = 200..470`) whose rear wall is stepped into a nearer left pier
    /// (`y = 390`) and a 60-voxel deeper right recess (`y = 450`).
    fn double_wall_portal_world(table: &MaterialTable, stone: MaterialId) -> World {
        World::generate(
            ChunkExtent::new([0, 0, 0], [2, 8, 2]),
            &FnSource(move |p: [i32; 3]| {
                let [x, y, z] = p;
                if z < 16 {
                    return stone;
                }
                // 20-voxel gatehouse curtain wall (`y = 120..140`) with open central portal
                // (`x = 50..78, z = 16..64`) and flanking taller bastion piers.
                if (120..140).contains(&y) && z < 110 {
                    let in_portal = (50..78).contains(&x) && z < 64;
                    if !in_portal {
                        return stone;
                    }
                }
                // Flanking bastion towers protruding into the outer/inner side of the gatehouse.
                for tx in [26i32, 102i32] {
                    let dx = x - tx;
                    let dy = y - 120;
                    if dx * dx + dy * dy <= 20 * 20 && z < 120 {
                        return stone;
                    }
                }
                // Deep roofed hall (`y = 200..470`), open west portal (`y = 200..208`).
                if (200..=470).contains(&y) && (16..=112).contains(&x) && z <= 110 {
                    let on_roof = z >= 106;
                    let on_sides = x <= 20 || x >= 108;
                    let on_front = y < 208 && !((50..78).contains(&x) && z < 64);
                    // Stepped interior apse: left half pier at `y >= 390`, right half deeper
                    // ambulatory wall at `y >= 450` (60 voxels farther).
                    let on_back = (x < 64 && y >= 390) || (x >= 64 && y >= 450);
                    if on_roof || on_sides || on_front || on_back {
                        return stone;
                    }
                }
                AIR
            }),
            table,
        )
    }

    /// Multi-wall portal mist continuity regression: looking along an outdoor approach through a
    /// 20-voxel gatehouse, a 60-voxel inner courtyard, and a second portal into a deep roofed
    /// hall with stepped back walls (`39 m` vs `45 m`) under heavy twilight dawn mist must:
    /// 1. give the nearer pier and 6 m deeper recess the same outdoor mist depth (no
    ///    depth-coupled darkening inversion), and
    /// 2. brighten/thin smoothly and monotonically as the camera moves forward (no quantization
    ///    cliffs or wall-punchthrough bounces).
    #[test]
    fn double_wall_portal_mist_is_depth_independent_and_smooth() {
        let Some((device, queue)) = support::software_device(128 << 20) else {
            return;
        };
        let mut table = MaterialTable::new();
        let stone = table.push(Material {
            albedo: [0.35, 0.35, 0.35],
            ..Material::named("stone")
        });
        let gpu = sync(&device, &queue, &double_wall_portal_world(&table, stone));
        // Twilight geometry (`-5 deg` sun, peak dawn mist `30/km`, lifted sky-lit mist).
        let el = (-5f32).to_radians();
        let sun = [el.cos(), 0.0, el.sin()];
        let sky = Sky {
            altitude_zero_z: 16.0,
            haze: 50.0,
            mist: svet_render::sky::Mist {
                density_per_km: 30.0,
                falloff_m: 8.0,
                base_m: 0.0,
                g: 0.6,
            },
            ..Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)))
        };
        let mut frame = Frame::new(&device, &queue, W as u32, H as u32);
        frame.set_lighting(Lighting {
            lamp: false,
            filter: false,
            exposure: Exposure::Manual(0.25),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        });
        frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks {
                sky_rays_off: true,
                ..Default::default()
            });
        frame.set_sky(Some(sky));
        set_aerial(&mut frame, true);

        let roi_luma =
            |img: &[u8], xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| -> f32 {
                let mut sum = 0.0f32;
                let mut n = 0.0f32;
                for y in ys {
                    for x in xs.clone() {
                        let i = 4 * (y * W + x);
                        sum += 0.2126 * img[i] as f32
                            + 0.7152 * img[i + 1] as f32
                            + 0.0722 * img[i + 2] as f32;
                        n += 1.0;
                    }
                }
                sum / n
            };

        let mut prev_left: Option<f32> = None;
        let mut prev_right: Option<f32> = None;
        let mut max_depth_gap = 0.0f32;
        let mut max_step_jump = 0.0f32;
        let mut max_bounce = 0.0f32;

        // Glide forward across the approach where coarse 8-tap `rec.t`-scaled sampling flips
        // across the 20-voxel gatehouse wall and 60-voxel courtyard boundaries.
        for step in 0..10 {
            let cam_y = 10.5 + (step as f32) * 4.0;
            let cam = Camera {
                position: Vec3::new(64.5, cam_y, 38.5),
                yaw: std::f32::consts::FRAC_PI_2,
                pitch: 0.0,
                vfov: 0.30,
            };
            frame.reset_history();
            frame.render_once(&gpu, &cam, &LightSettings::default());
            let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
            // Left half of the central portal hits the nearer pier (`y = 390`); right half hits
            // the 60-voxel deeper recess (`y = 450`).
            let left = roi_luma(&img, 24..31, 14..22);
            let right = roi_luma(&img, 33..40, 14..22);
            let gap = (left - right).abs();
            max_depth_gap = max_depth_gap.max(gap);
            if let (Some(pl), Some(pr)) = (prev_left, prev_right) {
                max_step_jump = max_step_jump.max((left - pl).abs()).max((right - pr).abs());
                // Moving closer shortens the outdoor mist path, so luma should decrease smoothly
                // rather than bouncing upward.
                max_bounce = max_bounce.max(left - pl).max(right - pr);
            }
            prev_left = Some(left);
            prev_right = Some(right);
            println!("cam_y={cam_y:4.1}: pier={left:5.2} recess={right:5.2} gap={gap:4.2}");
        }

        // Confirm mist is actually active on the interior walls (> 20/255 vs aerial=off).
        let cam_mid = Camera {
            position: Vec3::new(64.5, 26.5, 38.5),
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: 0.0,
            vfov: 0.30,
        };
        frame.reset_history();
        set_aerial(&mut frame, false);
        frame.render_once(&gpu, &cam_mid, &LightSettings::default());
        let off = svet_render::debug::read_rgba8(&device, &queue, frame.target());
        let off_luma = roi_luma(&off, 24..40, 14..22);
        let on_luma = prev_left.unwrap();
        assert!(
            on_luma - off_luma > 20.0,
            "test must exercise strong dusk mist on the interior walls: on={on_luma:.2} off={off_luma:.2}"
        );
        assert!(
            max_depth_gap <= 2.5,
            "nearer pier and 6 m deeper recess must receive the same outdoor mist depth, got max_depth_gap={max_depth_gap:.2}/255"
        );
        assert!(
            max_step_jump <= 4.0,
            "moving camera through double-wall approach must not jump abruptly, got max_step_jump={max_step_jump:.2}/255"
        );
        assert!(
            max_bounce <= 1.5,
            "outdoor mist must thin monotonically while approaching, got upward bounce={max_bounce:.2}/255"
        );
    }

    fn sunset_wall_world(table: &MaterialTable, stone: MaterialId, wall_y: i32) -> World {
        World::generate(
            ChunkExtent::new([0, 0, 0], [1, 13, 2]),
            &FnSource(move |p: [i32; 3]| {
                if p[2] < 16 || ((wall_y..wall_y + 8).contains(&p[1]) && p[2] < 120) {
                    stone
                } else {
                    AIR
                }
            }),
            table,
        )
    }

    /// Plan 0155 Phase 6 regression (`0155-p5-4c-sunset-haze-through-wall.jpg`): looking at a low
    /// sunset (`4 deg`) behind a solid curtain wall under heavy dawn/dusk ground mist (`30/km`),
    /// forward-scattering mist (`g = 0.6`, 10x forward phase peak vs `g = 0.0`) must not bloom
    /// unshadowed direct sun scatter onto the shadowed wall face either inside (`32 m < 64 m`,
    /// past the old 19.2 m walk cap) or beyond (`72 m > 64 m`) `SHAFT_MAX_M`, while open sunlit
    /// air with no blocking wall still shows strong forward mist scatter.
    #[test]
    fn sunset_mist_does_not_bloom_through_shadowed_walls() {
        let Some((device, queue)) = support::software_device(128 << 20) else {
            return;
        };
        let mut table = MaterialTable::new();
        let stone = table.push(Material {
            albedo: [0.35, 0.35, 0.35],
            ..Material::named("stone")
        });
        let gpu_wall = sync(&device, &queue, &sunset_wall_world(&table, stone, 750));
        let gpu_open = sync(&device, &queue, &sunset_wall_world(&table, stone, 2000));
        let el4 = 4f32.to_radians();
        let sun = [0.0, el4.cos(), el4.sin()];
        let sky_with_g = |g: f32| Sky {
            altitude_zero_z: 16.0,
            haze: 50.0,
            mist: svet_render::sky::Mist {
                density_per_km: 30.0,
                falloff_m: 8.0,
                base_m: 2.0,
                g,
            },
            ..Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)))
        };
        let mut frame = Frame::new(&device, &queue, W as u32, H as u32);
        frame.set_lighting(Lighting {
            lamp: false,
            filter: false,
            exposure: Exposure::Manual(0.01),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        });
        frame
            .light_mut()
            .set_light_hooks(svet_render::settings::LightHooks {
                sky_rays_off: true,
                ..Default::default()
            });
        set_aerial(&mut frame, true);

        let max_roi_diff = |a: &[u8], b: &[u8]| -> u8 {
            let mut m = 0u8;
            for y in 14..24 {
                for x in 28..36 {
                    let i = 4 * (y * W + x);
                    for k in 0..3 {
                        m = m.max(a[i + k].abs_diff(b[i + k]));
                    }
                }
            }
            m
        };

        for (label, eye_y) in [("near_32m", 430.5f32), ("far_72m", 30.5f32)] {
            let cam = Camera {
                position: Vec3::new(32.5, eye_y, 36.5),
                yaw: std::f32::consts::FRAC_PI_2,
                pitch: 0.0,
                vfov: 0.22,
            };
            frame.set_sky(Some(sky_with_g(0.6)));
            frame.render_once(&gpu_wall, &cam, &LightSettings::default());
            let fwd = svet_render::debug::read_rgba8(&device, &queue, frame.target());
            frame.set_sky(Some(sky_with_g(0.0)));
            frame.render_once(&gpu_wall, &cam, &LightSettings::default());
            let iso = svet_render::debug::read_rgba8(&device, &queue, frame.target());
            let diff = max_roi_diff(&fwd, &iso);
            println!("sunset wall {label}: max diff (g=0.6 vs g=0.0) = {diff}/255");
            assert!(
                diff <= 2,
                "shadowed wall {label} must not bloom direct forward mist scatter: diff={diff}/255"
            );
        }

        // Control: open sunlit ground looking toward the low sunset still shows strong forward
        // mist scatter (`g = 0.6` markedly brighter than `g = 0.0`).
        let cam_open = Camera {
            position: Vec3::new(32.5, 30.5, 36.5),
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: -0.05,
            vfov: 0.22,
        };
        frame.set_sky(Some(sky_with_g(0.6)));
        frame.render_once(&gpu_open, &cam_open, &LightSettings::default());
        let open_fwd = svet_render::debug::read_rgba8(&device, &queue, frame.target());
        frame.set_sky(Some(sky_with_g(0.0)));
        frame.render_once(&gpu_open, &cam_open, &LightSettings::default());
        let open_iso = svet_render::debug::read_rgba8(&device, &queue, frame.target());
        let open_diff = max_roi_diff(&open_fwd, &open_iso);
        println!("sunset open control: max diff (g=0.6 vs g=0.0) = {open_diff}/255");
        assert!(
            open_diff >= 10,
            "open sunlit mist must preserve forward sun scatter, got {open_diff}/255"
        );
    }
}
