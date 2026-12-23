//! The translucent class: translucent voxels are air to the opaque walk and are composited by
//! the bounded second walk, read back from one-pixel targets on closure worlds.

mod support;

use support::device;
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, LightSettings,
    exposure::{AutoExposure, Exposure},
    glam::Vec3,
    settings::{Lighting, LookSettings, ToneMap, ViewMode},
    sky::{Body, SUN_ANGULAR_RADIUS, Sky},
    wgpu,
};
use svet_world::*;

/// Material 1: opaque grey, albedo 0.5. Material 2: translucent red, opacity 0.5.
const GRAY: MaterialId = 1;
const RED: MaterialId = 2;

/// Rows carry properties, so the table is built here: `GRAY` plain, `RED` translucent red at
/// opacity 0.5.
fn table() -> MaterialTable {
    let mut t = MaterialTable::new();
    assert_eq!(t.push(Material::named("gray")), GRAY);
    assert_eq!(
        t.push(Material {
            albedo: [1.0, 0.0, 0.0],
            flags: MaterialFlags::TRANSLUCENT,
            opacity: 0.5,
            ..Material::named("red")
        }),
        RED
    );
    t
}

/// One chunk: a one-voxel-thick wall of `RED` at each x in `red`, and one of `GRAY` at
/// x = 40, each spanning the chunk in y and z.
fn walls(red: &'static [i32]) -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if red.contains(&v[0]) {
                RED
            } else if v[0] == 40 {
                GRAY
            } else {
                AIR
            }
        }),
        &table(),
    )
}

/// The one pixel of a 1 × 1 target for the +x ray from `origin`, in `view` with `layers`
/// translucent layers, lit by a lamp at the eye.
fn pixel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    world: &World,
    origin: [f32; 3],
    view: ViewMode,
    layers: u32,
) -> [u8; 4] {
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    let mut frame = Frame::new(device, queue, 1, 1);
    // The identity tone map: the expected values below are `pow(clamp(c), 1 / 2.2)`.
    frame.set_lighting(Lighting {
        exposure: svet_render::exposure::Exposure::Manual(1.0),
        lamp_bounce: false,
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame.set_look(LookSettings {
        view,
        translucent_layers: layers,
        ..LookSettings::default()
    });
    let camera = Camera {
        position: Vec3::from_array(origin),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    frame.render(&gpu, &camera, &LightSettings::at_eye());
    let px = svet_render::debug::read_rgba8(device, queue, frame.target());
    [px[0], px[1], px[2], px[3]]
}

/// `rgb` in [0, 1] as the view's bytes, within `1 / 255` per channel.
fn assert_rgb(px: [u8; 4], rgb: [f32; 3], what: &str) {
    for k in 0..3 {
        let want = rgb[k] * 255.0;
        assert!(
            (px[k] as f32 - want).abs() <= 1.0,
            "{what}: channel {k} reads {} for {want:.2}",
            px[k]
        );
    }
}

const EYE: [f32; 3] = [10.5, 32.5, 32.5];

/// The red row's transmittance through one voxel (ADR-0121):
/// `pow(clamp(albedo, 0.02, 0.98), mix(0.25, 1.25, opacity))` for `[1, 0, 0]` at opacity 0.5.
fn tint_of(albedo: [f32; 3], opacity: f32) -> [f32; 3] {
    let d = 0.25 + (1.25 - 0.25) * opacity.clamp(0.0, 1.0);
    albedo.map(|c| c.clamp(0.02, 0.98).powf(d))
}

/// Schlick's reflected share of the entry face at normal view, `F0` 0.04: the +x ray meets the
/// face at `cos = 1`, so `R = F0`.
const R: f32 = 0.04;

/// The albedo view's pixel behind `len` voxels of red in front of the grey wall (albedo 0.5):
/// `R * face_light + T(len) * gray` with `T(len) = tint^len` per channel. The albedo view runs
/// the filter unlit, so `face_light` is 1 there, not the lamp's term.
fn filtered(len: i32) -> [f32; 3] {
    tint_of([1.0, 0.0, 0.0], 0.5).map(|t| R + t.powi(len) * 0.5)
}

/// Through the red wall at x = 20 to the grey wall at x = 40, the albedo view filters by the
/// one voxel of path: `0.04 + 0.8 * 0.5 = 0.44` red, `0.04 + 0.4 * 0.5 = 0.24` green and blue,
/// and the hit mask reads the opaque hit. With no layers the grey wall alone is drawn. With
/// two red walls (x = 20 and 30) the layer bound caps the path in voxels of length: one layer
/// reads the one-wall value, two read `0.04 + 0.64 * 0.5 = 0.36` and `0.04 + 0.16 * 0.5 =
/// 0.12`. The reflected share is the first entry face's alone.
#[test]
#[ignore = "soak"]
fn translucent_layers_composite_front_to_back_up_to_the_bound() {
    let Some((device, queue)) = device() else {
        return;
    };
    let one = walls(&[20]);
    assert_rgb(
        pixel(&device, &queue, &one, EYE, ViewMode::Albedo, 4),
        filtered(1),
        "one red wall",
    );
    assert_eq!(
        pixel(&device, &queue, &one, EYE, ViewMode::HitMask, 4),
        [255, 255, 255, 255],
        "the opaque wall is the hit"
    );
    assert_rgb(
        pixel(&device, &queue, &one, EYE, ViewMode::Albedo, 0),
        [0.5, 0.5, 0.5],
        "no layers",
    );
    let two = walls(&[20, 30]);
    assert_eq!(
        pixel(&device, &queue, &two, EYE, ViewMode::HitMask, 4),
        [255, 255, 255, 255],
        "the opaque wall is the hit behind two"
    );
    assert_rgb(
        pixel(&device, &queue, &two, EYE, ViewMode::Albedo, 1),
        filtered(1),
        "two red walls, one layer",
    );
    assert_rgb(
        pixel(&device, &queue, &two, EYE, ViewMode::Albedo, 2),
        filtered(2),
        "two red walls, two layers",
    );
}

/// The opaque walk's pool reads on the ray through the red wall equal its pool reads without
/// it (the steps view's blue channel: one, the grey wall's voxel). Its steps and loads differ
/// by the red wall's brick, which is not uniform air: without the wall the ray skips the 16³
/// group of bricks 2 and 3 (1 table, 2 bits, brick 4's entry, brick 5's entry, 4 mask words,
/// and the hit's one pool word, the header's palette entry of a one-material brick: 10 loads
/// in 4 steps); with it the group is occupied, so brick 2's entry and its mask line are read
/// and the two empty 4³ blocks and brick 3's uniform-air entry are stepped (16 loads in 6
/// steps). The translucent walk does not run in the steps view.
#[test]
fn a_translucent_wall_costs_the_opaque_walk_no_pool_read() {
    let Some((device, queue)) = device() else {
        return;
    };
    let with = pixel(&device, &queue, &walls(&[20]), EYE, ViewMode::Steps, 4);
    let without = pixel(&device, &queue, &walls(&[]), EYE, ViewMode::Steps, 4);
    assert_eq!(
        with[2], without[2],
        "pool reads with {with:?}, without {without:?}"
    );
    assert_eq!(without, [4, 10, 1, 255]);
    assert_eq!(with, [6, 16, 1, 255]);
}

/// A uniform translucent brick is air to the opaque walk and filters in the second: with bricks
/// 2 and 3 along the ray (x in [16, 32)) all red, the path through them is 16 voxels, capped at
/// the 4 layers' length, so `T(4) = [0.4096, 0.0256, 0.0256]` of the grey wall remains under the
/// entry face's `R`: `[0.2448, 0.0528, 0.0528]`.
#[test]
fn a_uniform_translucent_brick_is_air_to_the_opaque_walk_and_layers_to_the_second() {
    let Some((device, queue)) = device() else {
        return;
    };
    let slab = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| {
            if (16..32).contains(&v[0]) {
                RED
            } else if v[0] == 40 {
                GRAY
            } else {
                AIR
            }
        }),
        &table(),
    );
    assert_eq!(
        pixel(&device, &queue, &slab, EYE, ViewMode::HitMask, 4),
        [255, 255, 255, 255]
    );
    assert_rgb(
        pixel(&device, &queue, &slab, EYE, ViewMode::Albedo, 4),
        filtered(4),
        "a 16-voxel red slab, 4 layers",
    );
}

fn sync_world(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

fn dir_sky(sun_z: f32, sun_e: [f32; 3]) -> Sky {
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    Sky {
        altitude_zero_z: 16.0,
        ..Sky::new(
            body([0.0, 0.0, sun_z], sun_e),
            body([0.0, 0.0, -1.0], [0.0; 3]),
        )
    }
}

fn skylight_world() -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| {
            if v[2] == 16 {
                GRAY
            } else if v[2] == 36 {
                if (24..40).contains(&v[0]) && (24..40).contains(&v[1]) {
                    RED
                } else {
                    GRAY
                }
            } else {
                AIR
            }
        }),
        &table(),
    )
}

fn facade_world() -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| {
            if (32..=56).contains(&v[0]) && (16..=48).contains(&v[1]) && (16..=48).contains(&v[2]) {
                let on_wall = v[0] == 32
                    || v[0] == 56
                    || v[1] == 16
                    || v[1] == 48
                    || v[2] == 16
                    || v[2] == 48;
                if v[0] == 32 && (24..=40).contains(&v[1]) && (24..=40).contains(&v[2]) {
                    RED
                } else if on_wall {
                    GRAY
                } else {
                    AIR
                }
            } else {
                AIR
            }
        }),
        &table(),
    )
}

/// ADR-0121 / Plan 0155 Phase 2:
/// 1. Noon sunlight through a red pane tints the floor behind it (`R > 2.5 * G` and `R > 2.5 * B`).
/// 2. Midnight exterior glass without torches reads `< 3/255` instead of glowing.
/// 3. Daytime exterior glass reflects nonzero sky Fresnel sheen.
/// 4. Sun rays crossing zero `TRANSLUCENT_BIT` bricks execute `0` `tlookup` steps.
#[test]
fn daylight_glass_transmits_sun_reflects_sky_stays_dark_at_midnight_and_skips_tlookup_when_absent()
{
    let Some((device, queue)) = device() else {
        return;
    };
    let noon_sky = dir_sky(1.0, [1.0, 1.0, 1.0]);
    let midnight_sky = dir_sky(-1.0, [0.0; 3]);

    // 1) Noon sun through a red skylight pane tints the grey floor beneath it.
    let gpu_sky = sync_world(&device, &queue, &skylight_world());
    let mut frame = Frame::new(&device, &queue, 4, 4);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(2.0),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(noon_sky));
    let floor_cam = Camera {
        position: Vec3::new(32.5, 32.5, 24.5),
        yaw: 0.0,
        pitch: -1.45,
        vfov: 0.8,
    };
    frame.render_once(&gpu_sky, &floor_cam, &LightSettings::default());
    let tinted_px = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let [r, g, b] = [
        tinted_px[0] as f32,
        tinted_px[1] as f32,
        tinted_px[2] as f32,
    ];
    assert!(
        r > 40.0 && r > 2.5 * g && r > 2.5 * b,
        "floor under red pane should be tinted red (R > 2.5*G and R > 2.5*B), got [{r}, {g}, {b}]"
    );

    // 2 & 3) Exterior red glass pane facing open sky in front of a dark enclosed room.
    let gpu_fac = sync_world(&device, &queue, &facade_world());
    let ext_cam = Camera {
        position: Vec3::new(20.5, 32.5, 32.5),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 0.4,
    };
    frame.reset_history();
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Auto(AutoExposure::instant()),
        tone_map: ToneMap::Aces,
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(midnight_sky));
    for _ in 0..4 {
        frame.render_once(&gpu_fac, &ext_cam, &LightSettings::default());
    }
    let midnight_px = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert!(
        midnight_px[0] < 3 && midnight_px[1] < 3 && midnight_px[2] < 3,
        "midnight exterior glass without torches must read < 3/255, got {:?}",
        &midnight_px[..4]
    );

    frame.reset_history();
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(4.0),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(noon_sky));
    frame.set_look(LookSettings {
        translucent_layers: 4,
        ..LookSettings::default()
    });
    frame.render_once(&gpu_fac, &ext_cam, &LightSettings::default());
    let day_glass_px = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    frame.set_look(LookSettings {
        translucent_layers: 0,
        ..LookSettings::default()
    });
    frame.render_once(&gpu_fac, &ext_cam, &LightSettings::default());
    let day_noglass_px = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let glass_max = day_glass_px[0].max(day_glass_px[1]).max(day_glass_px[2]);
    let noglass_max = day_noglass_px[0]
        .max(day_noglass_px[1])
        .max(day_noglass_px[2]);
    assert!(
        glass_max >= 3 && glass_max > noglass_max,
        "daytime exterior glass must reflect nonzero sky Fresnel sheen: glass={:?}, no_glass={:?}",
        &day_glass_px[..4],
        &day_noglass_px[..4]
    );

    // 4) Sun rays crossing zero TRANSLUCENT_BIT bricks execute 0 tlookup steps.
    let plain_floor = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| if v[2] == 16 { GRAY } else { AIR }),
        &table(),
    );
    let gpu_plain = sync_world(&device, &queue, &plain_floor);
    let key_steps = |frame: &mut Frame, gpu: &GpuWorld, layers: u32| -> [f32; 4] {
        frame.set_look(LookSettings {
            view: ViewMode::Steps,
            translucent_layers: layers,
            ..LookSettings::default()
        });
        frame.render_once(gpu, &floor_cam, &LightSettings::default());
        svet_render::debug::read_rgba16f(&device, &queue, svet_render::debug::direct(frame))[0]
    };
    let plain_0 = key_steps(&mut frame, &gpu_plain, 0);
    let plain_4 = key_steps(&mut frame, &gpu_plain, 4);
    assert_eq!(
        plain_0, plain_4,
        "ray crossing zero TRANSLUCENT_BIT bricks must execute 0 tlookup steps: l0={plain_0:?} l4={plain_4:?}"
    );
    let glass_0 = key_steps(&mut frame, &gpu_sky, 0);
    let glass_4 = key_steps(&mut frame, &gpu_sky, 4);
    assert!(
        glass_4[0] > glass_0[0],
        "ray crossing a TRANSLUCENT_BIT brick must run tlookup when layers > 0: l0={glass_0:?} l4={glass_4:?}"
    );
}

/// Plan 0155 Phase 4b regression: a flat interior stone wall lit solely by diffuse skylight
/// through opposite 2-voxel stained-glass clerestory windows (with an exterior buttress behind
/// the wall) must bake smooth nonzero `store_sky` across every 8-voxel brick with zero
/// pitch-black quantization holes or zig-zag drops under interior auto-exposure.
#[test]
fn glazed_interior_wall_has_no_eight_voxel_black_blobs() {
    let Some((device, queue)) = device() else {
        return;
    };
    let hall = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| {
            let [x, y, z] = v;
            // Exterior buttress & partition behind the flat interior east wall (x = 52..55).
            if (54..=59).contains(&x)
                && (20..=44).contains(&y)
                && (8..=40).contains(&z)
                && y % 12 < 4
            {
                return GRAY;
            }
            if !(8..=53).contains(&x) || !(8..=55).contains(&y) || !(8..=55).contains(&z) {
                return AIR;
            }
            let on_shell =
                x == 8 || x == 9 || x == 52 || x == 53 || y == 8 || y == 55 || z == 8 || z == 55;
            if !on_shell {
                return AIR;
            }
            // 2-voxel stained-glass clerestory along the west wall (x = 8..=9, z = 34..=48).
            if (x == 8 || x == 9) && (14..=49).contains(&y) && (34..=48).contains(&z) {
                RED
            } else {
                GRAY
            }
        }),
        &table(),
    );
    let mut gpu = sync_world(&device, &queue, &hall);
    let mut frame = Frame::new(&device, &queue, 64, 48);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: true,
        exposure: Exposure::Auto(AutoExposure::instant()),
        tone_map: ToneMap::Aces,
        ..Lighting::default()
    });
    // Low dusk/morning sun from behind the east wall so the interior east wall is lit purely
    // by diffuse skylight through the opposite stained-glass clerestory.
    frame.set_sky(Some(dir_sky(0.25, [0.8, 0.7, 0.6])));
    let bake_settings = svet_render::BakeSettings {
        brick_samples: 256,
        ..Default::default()
    };
    frame
        .light_mut()
        .bake_until(&mut gpu, &hall, hall.extent(), &bake_settings, &mut |_| {})
        .expect("bake hall");
    let cam = Camera {
        position: Vec3::new(22.5, 32.0, 26.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 0.9,
    };
    for _ in 0..8 {
        frame.render_once(&gpu, &cam, &LightSettings::default());
    }
    // Check baked sky visibility across every 8-voxel brick on the flat east wall (x = 52 -> bx=6,
    // face 0 = -x, by in 2..=5, bz in 2..=5).
    let block = frame
        .light()
        .store()
        .block_words(ChunkCoord([0, 0, 0]))
        .expect("baked chunk block");
    let mut grid = [[0.0f32; 4]; 4];
    for (iy, by) in (2..=5usize).enumerate() {
        for (iz, bz) in (2..=5usize).enumerate() {
            let slot = 6 + 8 * (by + 8 * bz);
            let dir = block[slot];
            assert_ne!(dir, 0, "wall brick (6,{by},{bz}) missing record");
            let run = (dir >> 11) as usize;
            let rec = &block[run - svet_render::internals::BRICK_WORDS..run];
            let v = svet_render::internals::record_visibility(rec, 0)
                .expect("wall brick must have baked -x sky visibility");
            assert!(
                v > 0.001,
                "flat glazed-interior wall brick (6,{by},{bz}) dropped to pitch-black sky vis {v}"
            );
            grid[iy][iz] = v;
        }
    }
    for iy in 0..4 {
        for iz in 0..4 {
            let a = grid[iy][iz];
            for (dy, dz) in [(1usize, 0usize), (0, 1)] {
                if iy + dy < 4 && iz + dz < 4 {
                    let b = grid[iy + dy][iz + dz];
                    let ratio = a.max(b) / a.min(b);
                    assert!(
                        ratio < 3.0,
                        "adjacent flat wall bricks jumped by {ratio:.2}x ({a:.5} vs {b:.5}); grid={grid:?}"
                    );
                }
            }
        }
    }
    // Check rendered center wall ROI has zero pitch-black pixels (< 4/255 peak channel; under
    // ADR-0131 pure `[1, 0, 0]` RED glass transmits ruby `[~14, 0, 0]` whose Rec.709 luma is
    // `0.2126 * R`, so peak channel guards against `[0, 0, 0]` quantization holes while
    // confirming ruby bleed).
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let mut dark = 0usize;
    let mut total = 0usize;
    for y in 12..36 {
        for x in 16..48 {
            let o = (y * 64 + x) * 4;
            let peak = img[o].max(img[o + 1]).max(img[o + 2]);
            total += 1;
            if peak < 4 {
                dark += 1;
            }
            assert!(
                img[o] > img[o + 1] * 2,
                "pure RED clerestory wall pixel ({x},{y}) must bleed ruby: {:?}",
                &img[o..o + 3]
            );
        }
    }
    assert_eq!(
        dark, 0,
        "interior wall ROI had {dark}/{total} pitch-black pixels (< 4/255)"
    );
}

/// Plan 0155 Phase 4c regression: deterministic frosted stained-glass sun projections produce
/// bit-identical frames (zero temporal confetti shimmer), smooth uniform patches without
/// salt-and-pepper RGB noise, and soft blending across adjacent red/blue pane boundaries.
#[test]
fn stained_glass_projection_is_deterministic_and_confetti_free() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = table();
    let blue = t.push(Material {
        albedo: [0.05, 0.15, 0.98],
        flags: MaterialFlags::TRANSLUCENT,
        opacity: 0.6,
        ..Material::named("blue")
    });
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] == 16 {
                GRAY
            } else if v[2] == 48 {
                if (20..44).contains(&v[0]) && (20..44).contains(&v[1]) {
                    if v[0] < 32 { RED } else { blue }
                } else {
                    GRAY
                }
            } else {
                AIR
            }
        }),
        &t,
    );
    let gpu = sync_world(&device, &queue, &world);
    let mut frame = Frame::new(&device, &queue, 32, 32);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(2.0),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(dir_sky(1.0, [1.0, 1.0, 1.0])));
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 36.0),
        yaw: 0.0,
        pitch: -1.56,
        vfov: 0.9,
    };
    frame.render_once(&gpu, &cam, &LightSettings::default());
    let f1 = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    frame.render_once(&gpu, &cam, &LightSettings::default());
    let f2 = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        f1, f2,
        "deterministic stained-glass sun taps must produce identical frames with zero shimmer"
    );
    // With yaw = 0 and pitch = -1.56, screen x runs along world -y (parallel to the x = 32
    // red/blue seam) and screen y runs along world -x (across the seam). Along every constant-y
    // row inside the patch, projections must be smooth without salt-and-pepper RGB confetti.
    let px = |x: usize, y: usize| -> [u8; 3] {
        let o = (y * 32 + x) * 4;
        [f1[o], f1[o + 1], f1[o + 2]]
    };
    let mut max_step = 0u8;
    let mut red_seen = false;
    let mut blue_seen = false;
    let mut blended_seen = false;
    for y in 10..22 {
        for x in 10..22 {
            let c = px(x, y);
            if c[0] > 80 && c[0] > 2 * c[2] {
                red_seen = true;
            }
            if c[2] > 80 && c[2] > 2 * c[0] {
                blue_seen = true;
            }
            if c[0] > 60 && c[2] > 60 {
                blended_seen = true;
            }
            if x > 10 {
                let prev = px(x - 1, y);
                for k in 0..3 {
                    max_step = max_step.max(c[k].abs_diff(prev[k]));
                }
            }
        }
    }
    assert!(
        red_seen && blue_seen && blended_seen,
        "projection must show red, blue and softly blended seam (red={red_seen}, blue={blue_seen}, blend={blended_seen})"
    );
    assert!(
        max_step <= 4,
        "stained-glass patch had horizontal grain jump of {max_step}/255 (expected <= 4)"
    );
}

fn render_ruby_center(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    frame: &mut Frame,
    gpu: &GpuWorld,
    cam: &Camera,
    view: ViewMode,
    layers: u32,
    sky: Option<Sky>,
) -> [u8; 4] {
    frame.reset_history();
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(2.0),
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
        view,
        translucent_layers: layers,
        ..LookSettings::default()
    });
    frame.set_sky(sky);
    frame.render_once(gpu, cam, &LightSettings::default());
    let px = svet_render::debug::read_rgba8(device, queue, frame.target());
    let o = (2 * 4 + 2) * 4;
    [px[o], px[o + 1], px[o + 2], px[o + 3]]
}

fn assert_within_1(a: [u8; 4], b: [u8; 4], what: &str) {
    for k in 0..3 {
        assert!(
            a[k].abs_diff(b[k]) <= 1,
            "{what} channel {k} mismatch: 10cm={a:?} vs 5cm={b:?}"
        );
    }
}

fn ruby_pane_world(
    table: &MaterialTable,
    (gray, ruby): (MaterialId, MaterialId),
    scale: i32,
    voxel_size: f32,
    thick_dm: i32,
) -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if (16 * scale..(16 + thick_dm) * scale).contains(&v[0]) {
                ruby
            } else if v[0] == 24 * scale {
                gray
            } else {
                AIR
            }
        }),
        table,
    )
    .with_voxel_size(voxel_size)
}

fn ruby_patch_world(
    table: &MaterialTable,
    (gray, ruby): (MaterialId, MaterialId),
    scale: i32,
    voxel_size: f32,
) -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] == 8 * scale {
                gray
            } else if (20 * scale..21 * scale).contains(&v[2]) {
                if (12 * scale..20 * scale).contains(&v[0])
                    && (12 * scale..20 * scale).contains(&v[1])
                {
                    ruby
                } else {
                    gray
                }
            } else {
                AIR
            }
        }),
        table,
    )
    .with_voxel_size(voxel_size)
}

/// ADR-0131 / Plan 0176 Phase 2: a 10 cm-thick ruby `TRANSLUCENT` pane rendered in a `0.05 m`
/// world (`2` voxels thick) and in a `0.10 m` world (`1` voxel thick) agrees within `1/255` on
/// both primary transmitted colour (`ViewMode::Albedo` across `10 cm` panes and `40 cm` slabs
/// capped by `translucent_layers`) and the projected floor sun patch RGB (`ViewMode::Shaded`).
#[test]
fn five_cm_and_ten_cm_ruby_pane_agree_on_primary_and_floor_sun_patch() {
    let Some((device, queue)) = device() else {
        return;
    };
    let dq = (&device, &queue);
    let mut ruby_table = MaterialTable::new();
    let gray = ruby_table.push(Material::named("gray"));
    let ruby = ruby_table.push(Material {
        albedo: [0.95, 0.08, 0.12],
        flags: MaterialFlags::TRANSLUCENT,
        opacity: 0.7,
        ..Material::named("ruby")
    });
    let mats = (gray, ruby);
    let mut frame = Frame::new(&device, &queue, 4, 4);
    let cam_at = |s: f32| Camera {
        position: Vec3::new(8.5 * s, 16.5 * s, 16.5 * s),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 0.6,
    };

    // 1) Primary transmitted colour: 10 cm ruby pane (1 voxel at 0.10 m, 2 voxels at 0.05 m).
    let render_w = |frame: &mut Frame, world: World, cam: &Camera, view, layers, sky| {
        let mut cfg =
            svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()));
        cfg.budget_bytes = 8 << 20;
        let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        gpu.sync(&world, &mut enc).expect("sync");
        queue.submit([enc.finish()]);
        render_ruby_center(dq, frame, &gpu, cam, view, layers, sky)
    };
    let p10 = render_w(
        &mut frame,
        ruby_pane_world(&ruby_table, mats, 1, 0.10, 1),
        &cam_at(1.0),
        ViewMode::Albedo,
        4,
        None,
    );
    let p5 = render_w(
        &mut frame,
        ruby_pane_world(&ruby_table, mats, 2, 0.05, 1),
        &cam_at(2.0),
        ViewMode::Albedo,
        4,
        None,
    );
    assert_within_1(p10, p5, "10 cm ruby pane primary");
    assert!(p10[0] > 80 && p10[0] > 2 * p10[1], "got {p10:?}");

    // 40 cm thick slab under `translucent_layers = 1` (10 cm cap) and `4` (40 cm cap).
    for layers in [1u32, 4u32] {
        let s10 = render_w(
            &mut frame,
            ruby_pane_world(&ruby_table, mats, 1, 0.10, 4),
            &cam_at(1.0),
            ViewMode::Albedo,
            layers,
            None,
        );
        let s5 = render_w(
            &mut frame,
            ruby_pane_world(&ruby_table, mats, 2, 0.05, 4),
            &cam_at(2.0),
            ViewMode::Albedo,
            layers,
            None,
        );
        assert_within_1(s10, s5, "40 cm ruby slab");
        if layers == 1 {
            assert_within_1(s5, p10, "layers=1 5 cm slab vs 10 cm pane");
        }
    }

    // 2) Projected floor sun patch RGB under zenith sun through a 10 cm-thick ruby skylight.
    let sky_at = |floor_z: f32| Sky {
        altitude_zero_z: floor_z,
        ..dir_sky(1.0, [1.0, 1.0, 1.0])
    };
    let patch_cam = |s: f32| Camera {
        position: Vec3::new(16.0 * s, 16.0 * s, 14.0 * s),
        yaw: 0.0,
        pitch: -1.55,
        vfov: 0.6,
    };
    let f10 = render_w(
        &mut frame,
        ruby_patch_world(&ruby_table, mats, 1, 0.10),
        &patch_cam(1.0),
        ViewMode::Shaded,
        4,
        Some(sky_at(8.0)),
    );
    let f5 = render_w(
        &mut frame,
        ruby_patch_world(&ruby_table, mats, 2, 0.05),
        &patch_cam(2.0),
        ViewMode::Shaded,
        4,
        Some(sky_at(16.0)),
    );
    assert_within_1(f10, f5, "projected floor sun patch");
    assert!(
        f10[0] > 40 && f10[0] > 2 * f10[1] && f10[0] > 2 * f10[2],
        "got 10cm={f10:?} 5cm={f5:?}"
    );
}

/// Helper world for `sunless_north_cobalt_glass_bakes_chromatic_sky_bleed`: a stone room in chunk
/// `[0, 0, 0]` with a north-facing (`y == 51`) window filled with `window_mat`.
fn north_window_room(t: &MaterialTable, window_mat: MaterialId) -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            let [x, y, z] = v;
            if !(12..=51).contains(&x) || !(12..=51).contains(&y) || !(12..=51).contains(&z) {
                return AIR;
            }
            let shell = x == 12 || x == 51 || y == 12 || y == 51 || z == 12 || z == 51;
            if !shell {
                return AIR;
            }
            if y == 51 && (16..=47).contains(&x) && (20..=44).contains(&z) {
                window_mat
            } else {
                GRAY
            }
        }),
        t,
    )
}

fn sync_small_world(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut cfg =
        svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()));
    cfg.budget_bytes = 8 << 20;
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

/// Plan 0176 Phase 3 (ADR-0131): a north-facing room glazed with cobalt `TRANSLUCENT` glass under
/// a south sun (zero direct sun hits on the pane) bakes `B > 2.2 * R` chromatic sky bleed onto
/// the inner stone wall via `TINT_WORD`, while unglazed exterior bricks keep `SKY_TINT_BAKED == 0`
/// and bit-identical neutral sky irradiance.
#[test]
fn sunless_north_cobalt_glass_bakes_chromatic_sky_bleed() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut t = table();
    let cobalt = t.push(Material {
        albedo: [0.08, 0.22, 0.92],
        flags: MaterialFlags::TRANSLUCENT,
        opacity: 0.65,
        ..Material::named("cobalt")
    });
    let glazed_world = north_window_room(&t, cobalt);
    let open_world = north_window_room(&t, AIR);
    let mut gpu_glazed = sync_small_world(&device, &queue, &glazed_world);
    let mut gpu_open = sync_small_world(&device, &queue, &open_world);

    // South sun (`y < 0`, `z > 0`): zero direct sun hits on the north pane (`y == 51`) or the
    // inner south stone wall (`y == 12`, face +y).
    let south_dir = Vec3::new(0.0, -0.8, 0.6).normalize().to_array();
    let south_sun = Sky {
        altitude_zero_z: 12.0,
        ..Sky::new(
            Body {
                direction: south_dir,
                illuminance: [8.0, 7.6, 7.0],
                angular_radius: SUN_ANGULAR_RADIUS,
            },
            Body {
                direction: [0.0, 0.0, -1.0],
                illuminance: [0.0; 3],
                angular_radius: SUN_ANGULAR_RADIUS,
            },
        )
    };
    let bake_settings = svet_render::BakeSettings {
        brick_samples: 256,
        ..Default::default()
    };
    let mut frame = Frame::new(&device, &queue, 32, 32);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(4.0),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(south_sun));

    frame
        .light_mut()
        .bake_until(
            &mut gpu_glazed,
            &glazed_world,
            glazed_world.extent(),
            &bake_settings,
            &mut |_| {},
        )
        .expect("bake glazed room");
    let glazed_block = frame
        .light()
        .store()
        .block_words(ChunkCoord([0, 0, 0]))
        .expect("glazed chunk block")
        .to_vec();

    for bx in 3..=4usize {
        let dir = glazed_block[bx + 8 * (1 + 8 * 4)];
        assert_ne!(dir, 0, "inner south wall brick ({bx},1,4) missing");
        let run = (dir >> 11) as usize;
        let rec = &glazed_block[run - svet_render::internals::BRICK_WORDS..run];
        assert!(
            svet_render::internals::record_sky_tint_baked(rec),
            "glazed inner wall brick ({bx},1,4) must set SKY_TINT_BAKED"
        );
        let tint = svet_render::internals::record_sky_tint(rec, 3);
        assert!(
            tint[2] > 2.2 * tint[0],
            "inner wall brick ({bx},1,4) baked tint must have B > 2.2 * R: {tint:?}"
        );
    }

    let roof_slot = 4 + 8 * (3 + 8 * 6);
    let roof_run = (glazed_block[roof_slot] >> 11) as usize;
    let glazed_roof = &glazed_block[roof_run - svet_render::internals::BRICK_WORDS..roof_run];
    assert!(
        !svet_render::internals::record_sky_tint_baked(glazed_roof),
        "unglazed roof brick must keep SKY_TINT_BAKED == 0"
    );
    assert_eq!(
        svet_render::internals::record_sky_tint(glazed_roof, 5),
        [1.0, 1.0, 1.0]
    );

    let wall_cam = Camera {
        position: Vec3::new(32.0, 30.0, 32.0),
        yaw: -std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.6,
    };
    let roof_cam = Camera {
        position: Vec3::new(32.0, 28.0, 60.0),
        yaw: 0.0,
        pitch: -std::f32::consts::FRAC_PI_2 + 0.01,
        vfov: 0.5,
    };
    for _ in 0..3 {
        frame.render_once(&gpu_glazed, &wall_cam, &LightSettings::default());
    }
    let wall_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let mut s = [0.0f32; 3];
    for y in 12..20 {
        for x in 12..20 {
            let o = (y * 32 + x) * 4;
            for k in 0..3 {
                s[k] += wall_img[o + k] as f32 / 64.0;
            }
        }
    }
    assert!(
        s[2] > 15.0 && s[2] > 2.2 * s[0],
        "sunless north-glazed stone wall must render cobalt sky bleed B > 2.2 * R: {s:?}"
    );

    frame.render_once(&gpu_glazed, &roof_cam, &LightSettings::default());
    let glazed_roof_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    frame
        .light_mut()
        .bake_until(
            &mut gpu_open,
            &open_world,
            open_world.extent(),
            &bake_settings,
            &mut |_| {},
        )
        .expect("bake open room");
    let open_block = frame
        .light()
        .store()
        .block_words(ChunkCoord([0, 0, 0]))
        .expect("open chunk block")
        .to_vec();
    let open_roof_run = (open_block[roof_slot] >> 11) as usize;
    let open_roof = &open_block[open_roof_run - svet_render::internals::BRICK_WORDS..open_roof_run];
    assert_eq!(
        glazed_roof, open_roof,
        "unglazed roof brick record must be bit-identical"
    );
    frame.render_once(&gpu_open, &roof_cam, &LightSettings::default());
    let open_roof_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        glazed_roof_img, open_roof_img,
        "unglazed roof neutral sky irradiance must be bit-identical"
    );
}

fn mosaic_hall_world() -> World {
    let mut t = table();
    let blue = t.push(Material {
        albedo: [0.08, 0.22, 0.92],
        flags: MaterialFlags::TRANSLUCENT,
        opacity: 0.65,
        ..Material::named("blue")
    });
    let green = t.push(Material {
        albedo: [0.10, 0.85, 0.18],
        flags: MaterialFlags::TRANSLUCENT,
        opacity: 0.65,
        ..Material::named("green")
    });
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            let [x, y, z] = v;
            if !(8..=55).contains(&x) || !(8..=55).contains(&y) || !(8..=55).contains(&z) {
                return AIR;
            }
            let shell = x == 8 || x == 55 || y == 8 || y == 55 || z == 8 || z == 55;
            if !shell {
                return AIR;
            }
            // Two narrow multi-colored stained-glass lancets on the north wall (`y == 55`) tiled
            // in 2x2-voxel red, blue, and green panes (small solid angle from the opposite wall
            // and floor, matching cathedral lancet mosaics).
            let in_lancet =
                ((16..=23).contains(&x) || (38..=45).contains(&x)) && (22..=46).contains(&z);
            if y == 55 && in_lancet {
                match ((x / 2) + (z / 2)).rem_euclid(3) {
                    0 => RED,
                    1 => blue,
                    _ => green,
                }
            } else {
                GRAY
            }
        }),
        &t,
    )
}

fn assert_smooth_chromatic_grid(label: &str, grid: [[[f32; 3]; 4]; 4]) {
    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let chroma = |c: [f32; 3]| {
        let s = (c[0] + c[1] + c[2]).max(1e-6);
        [c[0] / s, c[1] / s, c[2] / s]
    };
    for i in 0..4 {
        for j in 0..4 {
            let a = grid[i][j];
            let (la, ca) = (luma(a), chroma(a));
            assert!(la > 0.001, "{label} ({i},{j}) dark luma {la} rgb={a:?}");
            for (di, dj) in [(1usize, 0usize), (0, 1)] {
                if i + di < 4 && j + dj < 4 {
                    let b = grid[i + di][j + dj];
                    let (lb, cb) = (luma(b), chroma(b));
                    let luma_ratio = la.max(lb) / la.min(lb);
                    assert!(
                        luma_ratio < 2.2,
                        "{label} luma jump {luma_ratio:.2}x between ({i},{j}) {a:?} and ({},{}) {b:?}",
                        i + di,
                        j + dj
                    );
                    for k in 0..3 {
                        let dc = (ca[k] - cb[k]).abs();
                        assert!(
                            dc < 0.22,
                            "{label} polka-dot chroma jump {dc:.3} on ch {k} between ({i},{j}) {ca:?} and ({},{}) {cb:?}",
                            i + di,
                            j + dj
                        );
                    }
                }
            }
        }
    }
}

/// Plan 0176 Phase 4 fix: multi-colored stained glass (red + blue + green mosaic panes) lighting
/// a wide interior stone floor and opposite wall must bake smooth brick-to-brick chromaticity and
/// luminance with zero RGB polka-dots and zero dark 8-voxel blobs.
#[test]
fn multicolor_stained_glass_bakes_smooth_chromaticity_without_polka_dots() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mosaic_hall = mosaic_hall_world();
    let mut gpu = sync_small_world(&device, &queue, &mosaic_hall);
    let south_dir = Vec3::new(0.0, -0.8, 0.6).normalize().to_array();
    let south_sun = Sky {
        altitude_zero_z: 8.0,
        ..Sky::new(
            Body {
                direction: south_dir,
                illuminance: [8.0, 7.6, 7.0],
                angular_radius: SUN_ANGULAR_RADIUS,
            },
            Body {
                direction: [0.0, 0.0, -1.0],
                illuminance: [0.0; 3],
                angular_radius: SUN_ANGULAR_RADIUS,
            },
        )
    };
    let bake_settings = svet_render::BakeSettings {
        brick_samples: 256,
        ..Default::default()
    };
    let mut frame = Frame::new(&device, &queue, 32, 32);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Auto(AutoExposure::instant()),
        tone_map: ToneMap::Aces,
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(south_sun));
    frame
        .light_mut()
        .bake_until(
            &mut gpu,
            &mosaic_hall,
            mosaic_hall.extent(),
            &bake_settings,
            &mut |_| {},
        )
        .expect("bake mosaic hall");
    let block = frame
        .light()
        .store()
        .block_words(ChunkCoord([0, 0, 0]))
        .expect("mosaic chunk block")
        .to_vec();

    // Check 4x4 interior brick grids on both the floor (bz=1, face +z=5) and the opposite south
    // wall (by=1, face +y=3).
    let read_rgb = |bx: usize, by: usize, bz: usize, face: usize, label: &str| -> [f32; 3] {
        let dir = block[bx + 8 * (by + 8 * bz)];
        assert_ne!(dir, 0, "{label} brick ({bx},{by},{bz}) missing");
        let run = (dir >> 11) as usize;
        let rec = &block[run - svet_render::internals::BRICK_WORDS..run];
        let vis = svet_render::internals::record_visibility(rec, face)
            .unwrap_or_else(|| panic!("{label} brick ({bx},{by},{bz}) missing face {face} vis"));
        let tint = svet_render::internals::record_sky_tint(rec, face);
        assert!(
            vis > 0.002,
            "{label} brick ({bx},{by},{bz}) dropped to dark blob: vis={vis} tint={tint:?}"
        );
        [vis * tint[0], vis * tint[1], vis * tint[2]]
    };
    let mut floor_grid = [[[0.0f32; 3]; 4]; 4];
    let mut wall_grid = [[[0.0f32; 3]; 4]; 4];
    for (i, bx) in (2..=5usize).enumerate() {
        for (j, b2) in (2..=5usize).enumerate() {
            floor_grid[i][j] = read_rgb(bx, b2, 1, 5, "floor");
            wall_grid[i][j] = read_rgb(bx, 1, b2, 3, "wall");
        }
    }
    assert_smooth_chromatic_grid("floor", floor_grid);
    assert_smooth_chromatic_grid("wall", wall_grid);

    // Rendered floor/wall check: zero dark holes (< 4/255) under interior auto-exposure.
    let wall_cam = Camera {
        position: Vec3::new(32.0, 34.0, 30.0),
        yaw: -std::f32::consts::FRAC_PI_2,
        pitch: -0.25,
        vfov: 0.7,
    };
    for _ in 0..4 {
        frame.render_once(&gpu, &wall_cam, &LightSettings::default());
    }
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let mut dark = 0usize;
    for y in 8..24 {
        for x in 8..24 {
            let o = (y * 32 + x) * 4;
            let peak = img[o].max(img[o + 1]).max(img[o + 2]);
            if peak < 4 {
                dark += 1;
            }
        }
    }
    assert_eq!(dark, 0, "rendered mosaic interior had {dark} dark pixels");
}
