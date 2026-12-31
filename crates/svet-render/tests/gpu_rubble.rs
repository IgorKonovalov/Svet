//! Tier 3 GPU micro-rubble simulation: lazy allocation, mirror.wgsl bitmask collision,
//! material restitution, floor sleeping (`CHIP_SLEEPING`), and dirty-edit AABB wake-up
//! (`ADR-0138`, `Plan 0196` Phase 1).

mod support;

use support::device;
use svet_render::debug::{
    CHIP_ALIVE, CHIP_SLEEPING, RUBBLE_CAPACITY_FULL, RUBBLE_CAPACITY_PORTABLE, exposure_tiles,
    read_buffer, read_rubble_chips, rubble_bytes, rubble_capacity, rubble_step_dispatches,
};
use svet_render::sky::{Body as SkyBody, SUN_ANGULAR_RADIUS, Sky};
use svet_render::test_support::FrameSetters;
use svet_render::{
    BakeSettings, Camera, FRAME_PASSES, Frame, GpuRubbleSpawn, GpuWorld, LightSettings, PassTimer,
    Profile, RenderSettings, ThreadPlan,
    exposure::{AutoExposure, Exposure},
    glam::Vec3,
    settings::{Lighting, RenderScale, ToneMap, UpscalerChoice},
    wgpu,
};
use svet_world::*;

fn sync_world(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

fn resync_world(device: &wgpu::Device, queue: &wgpu::Queue, gpu: &mut GpuWorld, world: &World) {
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("resync");
    queue.submit([enc.finish()]);
}

/// Builds a 1-chunk stone floor (`z in 0..=15`, top surface `z = 16.0`) with three materials:
/// stone (`id 1`, low restitution `25`, friction `140`), bouncy rubber (`id 2`, restitution `205`,
/// friction `100`), and smooth ice (`id 3`, restitution `20`, low friction `20`).
fn floor_world() -> (World, MaterialId, MaterialId, MaterialId) {
    let mut mats = MaterialTable::new();
    let stone = mats.push(Material {
        albedo: [0.55, 0.53, 0.50],
        restitution: 25,
        friction: 140,
        ..Material::named("stone")
    });
    let bouncy = mats.push(Material {
        albedo: [0.85, 0.20, 0.15],
        restitution: 205,
        friction: 100,
        ..Material::named("bouncy")
    });
    let ice = mats.push(Material {
        albedo: [0.65, 0.85, 0.95],
        restitution: 20,
        friction: 20,
        ..Material::named("ice")
    });
    let src = FnSource(move |v: [i32; 3]| if v[2] <= 15 { stone } else { AIR });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &mats);
    (world, stone, bouncy, ice)
}

fn step_frame(device: &wgpu::Device, queue: &wgpu::Queue) -> Frame {
    let mut frame = Frame::with_threads(device, queue, [32, 32], [32, 32], ThreadPlan::here(None));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    frame.set_dt(1.0 / 60.0);
    frame
}

fn test_camera() -> Camera {
    Camera {
        position: Vec3::new(32.0, 8.0, 24.0),
        yaw: 0.0,
        pitch: -0.25,
        vfov: 1.0,
    }
}

struct Rig {
    device: wgpu::Device,
    queue: wgpu::Queue,
    frame: Frame,
    gpu: GpuWorld,
    writer: WorldWriter,
    world: std::sync::Arc<World>,
    cam: Camera,
    light: LightSettings,
}

fn check_lazy_and_profile_sizing(rig: &mut Rig, stone: MaterialId) {
    let frame = &mut rig.frame;
    let gpu = &rig.gpu;
    let cam = &rig.cam;
    let light = &rig.light;
    let base_bytes = frame.frame_bytes();
    assert_eq!(
        rubble_bytes(frame),
        0,
        "idle frame allocates 0 rubble bytes"
    );
    assert_eq!(rubble_capacity(frame), RUBBLE_CAPACITY_FULL);
    frame.push_rubble(&[]);
    frame.render_once(gpu, cam, light);
    assert_eq!(rubble_bytes(frame), 0);
    assert_eq!(frame.frame_bytes(), base_bytes);
    assert_eq!(rubble_step_dispatches(frame), 0);

    // Portable ring: 16,384 slots (~1.00 MiB).
    let portable_settings = RenderSettings {
        upscaler: UpscalerChoice::Off,
        ..RenderSettings::profile(Profile::Portable)
    };
    frame.apply_settings(&portable_settings);
    assert_eq!(rubble_capacity(frame), RUBBLE_CAPACITY_PORTABLE);
    assert_eq!(rubble_bytes(frame), 0);
    frame.push_rubble(&[GpuRubbleSpawn {
        pos_voxels: [20.0, 20.0, 20.0],
        half_voxels: 0.25,
        vel_voxels_s: [0.0, 0.0, 0.0],
        material_id: u32::from(stone),
    }]);
    frame.render_once(gpu, cam, light);
    assert_eq!(rubble_step_dispatches(frame), 1);
    let portable_bytes = rubble_bytes(frame);
    assert!(
        ((1 << 20)..(1 << 20) + 4096).contains(&portable_bytes),
        "Portable ring should allocate ~1.00 MiB, got {portable_bytes}"
    );

    // Switch back to Floor (65,536 slots, ~4.00 MiB) and reset test lighting.
    let floor_settings = RenderSettings {
        upscaler: UpscalerChoice::Off,
        ..RenderSettings::profile(Profile::Floor)
    };
    frame.apply_settings(&floor_settings);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    assert_eq!(rubble_capacity(frame), RUBBLE_CAPACITY_FULL);
    assert_eq!(rubble_bytes(frame), 0);
}

fn check_material_restitution(rig: &mut Rig, stone: MaterialId, bouncy: MaterialId) {
    let frame = &mut rig.frame;
    let gpu = &rig.gpu;
    let cam = &rig.cam;
    let light = &rig.light;
    frame.push_rubble(&[
        GpuRubbleSpawn {
            pos_voxels: [24.5, 24.5, 24.0],
            half_voxels: 0.5,
            vel_voxels_s: [0.0, 0.0, -25.0],
            material_id: u32::from(stone) | (1 << 16),
        },
        GpuRubbleSpawn {
            pos_voxels: [28.5, 24.5, 24.0],
            half_voxels: 0.5,
            vel_voxels_s: [0.0, 0.0, -25.0],
            material_id: u32::from(bouncy) | (1 << 16),
        },
    ]);
    let mut stone_peak_after_hit = 0.0f32;
    let mut bouncy_peak_after_hit = 0.0f32;
    let mut stone_hit = false;
    let mut bouncy_hit = false;
    for step in 0..45 {
        frame.render_once(gpu, cam, light);
        if step == 0 {
            let floor_bytes = rubble_bytes(frame);
            assert!(
                ((4 << 20)..(4 << 20) + 4096).contains(&floor_bytes),
                "Floor ring should allocate ~4.00 MiB, got {floor_bytes}"
            );
        }
        if step % 3 != 0 && step != 44 {
            continue;
        }
        let chips = read_rubble_chips(frame);
        assert_eq!(chips.len(), 2);
        assert!(
            chips[0].pos[2] >= 16.5 - 1e-4,
            "stone chip penetrated floor: z={}",
            chips[0].pos[2]
        );
        assert!(
            chips[1].pos[2] >= 16.5 - 1e-4,
            "bouncy chip penetrated floor: z={}",
            chips[1].pos[2]
        );
        if chips[0].vel[2] > 0.0 {
            stone_hit = true;
        }
        if chips[1].vel[2] > 0.0 {
            bouncy_hit = true;
        }
        if stone_hit {
            stone_peak_after_hit = stone_peak_after_hit.max(chips[0].pos[2]);
        }
        if bouncy_hit {
            bouncy_peak_after_hit = bouncy_peak_after_hit.max(chips[1].pos[2]);
        }
    }
    assert!(bouncy_hit, "bouncy chip must rebound upward after impact");
    assert!(
        bouncy_peak_after_hit - 16.5 > (stone_peak_after_hit - 16.5) * 4.0 + 1.5,
        "bouncy chip peak ({bouncy_peak_after_hit:.2}) must rebound much higher than stone ({stone_peak_after_hit:.2})"
    );
}

fn check_pile_sleep_and_crater_wake(rig: &mut Rig, stone: MaterialId) {
    let Rig {
        device,
        queue,
        frame,
        gpu,
        writer,
        world,
        cam,
        light,
    } = rig;
    frame.restart_as_new();
    let mut spawns = Vec::with_capacity(256);
    for i in 0..256u32 {
        let half = if i % 2 == 0 { 0.25 } else { 0.50 };
        let h1 = (i.wrapping_mul(2654435761) >> 16) as f32 / 65536.0;
        let h2 = (i.wrapping_mul(2246822519) >> 16) as f32 / 65536.0;
        let h3 = (i.wrapping_mul(3266489917) >> 16) as f32 / 65536.0;
        let (pos, vel) = if i < 200 {
            (
                [21.5 + h1 * 3.0, 21.5 + h2 * 3.0, 17.5 + h3 * 5.0],
                [(h1 - 0.5) * 6.0, (h2 - 0.5) * 6.0, (h3 - 0.3) * 4.0],
            )
        } else {
            (
                [45.0 + h1 * 3.0, 45.0 + h2 * 3.0, 17.5 + h3 * 4.0],
                [(h1 - 0.5) * 4.0, (h2 - 0.5) * 4.0, (h3 - 0.3) * 3.0],
            )
        };
        spawns.push(GpuRubbleSpawn {
            pos_voxels: pos,
            half_voxels: half,
            vel_voxels_s: vel,
            material_id: u32::from(stone) | ((i + 1) << 16),
        });
    }
    frame.push_rubble(&spawns);

    for _ in 0..120 {
        frame.render_once(gpu, cam, light);
    }

    let settled = read_rubble_chips(frame);
    assert_eq!(settled.len(), 256);
    let mut sleeping = 0usize;
    let mut penetrated = 0usize;
    for (i, c) in settled.iter().enumerate() {
        assert_ne!(c.flags & CHIP_ALIVE, 0, "chip {i} must stay alive");
        if (c.flags & CHIP_SLEEPING) != 0 {
            sleeping += 1;
        }
        if c.pos[2] < 16.0 + c.half - 1e-4 {
            penetrated += 1;
        }
    }
    assert_eq!(
        penetrated, 0,
        "0 chips may penetrate the stone floor (z >= 16.0 + half)"
    );
    assert!(
        sleeping * 100 >= 98 * 256,
        "expected >= 98% sleeping after 120 frames, got {sleeping}/256"
    );

    let distant_before: Vec<_> = settled[200..256].to_vec();
    assert!(
        distant_before
            .iter()
            .all(|c| (c.flags & CHIP_SLEEPING) != 0),
        "all distant control chips must be sleeping before carve"
    );

    // Carve a deep pit directly under the main pile: x in [18..29), y in [18..29), z in [4..16).
    let pit_min = Fixed3([18, 18, 4].map(|v| i64::from(v) * FIXED_ONE));
    let pit_max = Fixed3([29, 29, 16].map(|v| i64::from(v) * FIXED_ONE));
    let res = writer
        .apply(&EditOp::box_(pit_min, pit_max, Mode::Carve))
        .expect("carve pit");
    assert!(res.changed_from.iter().map(|&(_, n)| n).sum::<u32>() > 0);
    let (aabb_min, aabb_max) = res.aabb.expect("carve AABB");
    resync_world(device, queue, gpu, world);
    frame.invalidate(aabb_min.0, aabb_max.0);

    for _ in 0..60 {
        frame.render_once(gpu, cam, light);
    }

    let after = read_rubble_chips(frame);
    assert_eq!(after.len(), 256);

    for i in 200..256 {
        assert_eq!(
            bytemuck::bytes_of(&after[i]),
            bytemuck::bytes_of(&distant_before[i - 200]),
            "distant sleeping chip {i} must remain bit-identical across crater carve"
        );
    }

    let mut in_pit_before = 0usize;
    let mut fell_into_pit = 0usize;
    for i in 0..200 {
        let p = settled[i].pos;
        if p[0] >= 19.0 && p[0] <= 27.0 && p[1] >= 19.0 && p[1] <= 27.0 {
            in_pit_before += 1;
            if after[i].pos[2] < 12.0 {
                fell_into_pit += 1;
            }
            assert!(
                after[i].pos[2] >= 4.0 + after[i].half - 1e-4,
                "chip {i} penetrated pit floor: z={}",
                after[i].pos[2]
            );
        }
    }
    assert!(
        in_pit_before >= 150,
        "expected >= 150 chips above pit before carve, got {in_pit_before}"
    );
    assert_eq!(
        fell_into_pit, in_pit_before,
        "every chip undermined by the carved pit must wake and fall into the pit ({fell_into_pit}/{in_pit_before})"
    );
}

/// Phase 1 end-to-end simulation check sharing one `Frame` so lavapipe completes well under 8 s:
/// 1. Unedited frames allocate `+0 B` and run `0` `"rubble step"` dispatches; `Floor`/`Portable`
///    size the lazy ring at `65,536` (`4.00 MiB`) / `16,384` (`1.00 MiB`).
/// 2. High-restitution chips rebound significantly higher than low-restitution stone chips.
/// 3. `256` chips settle within `120` frames with `>= 98 %` `CHIP_SLEEPING` and `0` floor
///    penetrations, and carving a pit wakes only undermined chips while distant chips stay
///    bit-identical.
#[test]
fn lazy_ring_restitution_sleep_and_crater_wake() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, stone, bouncy, _) = floor_world();
    let (writer, _residency) = world.into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let mut rig = Rig {
        gpu: sync_world(&device, &queue, &world),
        frame: step_frame(&device, &queue),
        device,
        queue,
        writer,
        world,
        cam: test_camera(),
        light: LightSettings::default(),
    };
    check_lazy_and_profile_sizing(&mut rig, stone);
    check_material_restitution(&mut rig, stone, bouncy);
    check_pile_sleep_and_crater_wake(&mut rig, stone);
}

/// Builds a 1-chunk test courtyard (`z <= 15` stone floor) with:
/// - a solid stone pillar at `x in 14..=18, y in 26..=30, z in 16..=30`,
/// - an opaque roof over the right half (`x >= 36, y in 16..=44, z in 28..=30`).
///
/// Includes distinct red, blue, and white materials for rendering checks.
fn render_test_world() -> (World, MaterialId, MaterialId, MaterialId, MaterialId) {
    let mut mats = MaterialTable::new();
    let stone = mats.push(Material {
        albedo: [0.35, 0.35, 0.35],
        ..Material::named("stone")
    });
    let red = mats.push(Material {
        albedo: [0.95, 0.05, 0.05],
        emission: [0.6, 0.0, 0.0],
        ..Material::named("red")
    });
    let blue = mats.push(Material {
        albedo: [0.05, 0.05, 0.95],
        emission: [0.0, 0.0, 0.6],
        ..Material::named("blue")
    });
    let chalk = mats.push(Material {
        albedo: [0.85, 0.85, 0.85],
        ..Material::named("chalk")
    });
    let src = FnSource(move |v: [i32; 3]| {
        let floor = v[2] <= 15;
        let pillar =
            (14..=18).contains(&v[0]) && (26..=30).contains(&v[1]) && (16..=30).contains(&v[2]);
        let roof = v[0] >= 36 && (16..=48).contains(&v[1]) && (28..=30).contains(&v[2]);
        if floor || pillar || roof { stone } else { AIR }
    });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &mats);
    (world, stone, red, blue, chalk)
}

fn rgb_at(img: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2]]
}

fn linear_luma(rgb: [u8; 3]) -> f32 {
    let c = rgb.map(|b| (f32::from(b) / 255.0).powf(2.2));
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn check_depth_order_independence(
    frame: &mut Frame,
    gpu: &GpuWorld,
    red: MaterialId,
    blue: MaterialId,
    w: u32,
    h: u32,
) {
    let cam = Camera {
        position: Vec3::new(26.0, 12.0, 20.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.9,
    };
    let light = LightSettings::default();
    let near_red = GpuRubbleSpawn {
        pos_voxels: [26.0, 18.0, 20.0],
        half_voxels: 0.5,
        vel_voxels_s: [0.0; 3],
        material_id: u32::from(red),
    };
    let far_blue = GpuRubbleSpawn {
        pos_voxels: [26.0, 21.0, 20.0],
        half_voxels: 0.5,
        vel_voxels_s: [0.0; 3],
        material_id: u32::from(blue),
    };

    for (label, order) in [
        ("near-first", [near_red, far_blue]),
        ("far-first", [far_blue, near_red]),
    ] {
        frame.restart_as_new();
        frame.push_rubble(&order);
        frame.render_once(gpu, &cam, &light);
        let img = frame.read_rgba8();
        let center = rgb_at(&img, w, w / 2, h / 2);
        assert!(
            center[0] > 120 && center[0] > center[2].saturating_add(80),
            "{label}: foreground red chip must occlude further blue chip via Depth16Unorm, center={center:?}"
        );
    }
}

fn check_pillar_occlusion(frame: &mut Frame, gpu: &GpuWorld, red: MaterialId) {
    let cam = Camera {
        position: Vec3::new(16.0, 18.0, 21.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.9,
    };
    let light = LightSettings::default();

    frame.restart_as_new();
    frame.render_once(gpu, &cam, &light);
    let baseline = frame.read_rgba8();

    // Place a bright emissive red chip squarely behind the stone pillar (y in 26..=30).
    frame.restart_as_new();
    frame.push_rubble(&[GpuRubbleSpawn {
        pos_voxels: [16.0, 34.0, 21.0],
        half_voxels: 0.5,
        vel_voxels_s: [0.0; 3],
        material_id: u32::from(red),
    }]);
    frame.render_once(gpu, &cam, &light);
    let with_occluded = frame.read_rgba8();

    let diff_px = baseline
        .chunks_exact(4)
        .zip(with_occluded.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        diff_px, 0,
        "chip behind solid stone pillar must draw 0 pixels (hit_pos.w occlusion), drew {diff_px}"
    );
}

fn check_sun_vs_roof_shadow_and_zero_exposure_pump(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
    chalk: MaterialId,
    w: u32,
    h: u32,
) {
    let sun = SkyBody {
        direction: Vec3::new(0.15, -0.35, 0.924).normalize().to_array(),
        illuminance: [100.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = SkyBody {
        direction: [0.0, 0.0, -1.0],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let sky = Sky::new(sun, moon);
    frame.set_sky(Some(sky));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.025),
        ..Lighting::default()
    });
    let light = LightSettings::default();

    let sun_cam = Camera {
        position: Vec3::new(26.0, 24.0, 19.5),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.75,
        vfov: 0.9,
    };
    let shadow_cam = Camera {
        position: Vec3::new(46.0, 24.0, 19.5),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.75,
        vfov: 0.9,
    };

    // Baseline exposure meter tiles with 0 chips.
    frame.restart_as_new();
    frame.render_once(gpu, &sun_cam, &light);
    let tiles_sz = exposure_tiles(frame).size();
    let tiles_before = read_buffer(device, queue, exposure_tiles(frame), 0, tiles_sz);

    // Identical chalk chips: one in direct sun (x = 26), one under roof shadow (x = 46).
    let spawns = [
        GpuRubbleSpawn {
            pos_voxels: [26.0, 27.5, 16.5],
            half_voxels: 0.5,
            vel_voxels_s: [0.0; 3],
            material_id: u32::from(chalk),
        },
        GpuRubbleSpawn {
            pos_voxels: [46.0, 27.5, 16.5],
            half_voxels: 0.5,
            vel_voxels_s: [0.0; 3],
            material_id: u32::from(chalk),
        },
    ];

    frame.restart_as_new();
    frame.push_rubble(&spawns);
    frame.render_once(gpu, &sun_cam, &light);
    let tiles_after = read_buffer(device, queue, exposure_tiles(frame), 0, tiles_sz);
    assert_eq!(
        tiles_before, tiles_after,
        "rubble draw must not alter AutoExposure meter tiles (0 exposure pumping)"
    );
    let sun_img = frame.read_rgba8();

    frame.render_once(gpu, &shadow_cam, &light);
    let shadow_img = frame.read_rgba8();

    // Sample the center 3x3 patch on each chip.
    let patch_luma = |img: &[u8]| -> f32 {
        let mut sum = 0.0f32;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let px = (w as i32 / 2 + dx) as u32;
                let py = (h as i32 / 2 + dy) as u32;
                sum += linear_luma(rgb_at(img, w, px, py));
            }
        }
        sum / 9.0
    };
    let l_sun = patch_luma(&sun_img);
    let l_shadow = patch_luma(&shadow_img);
    assert!(
        l_sun > 0.20,
        "sunlit chip must be clearly bright, got l_sun={l_sun:.4}"
    );
    assert!(
        l_sun >= l_shadow.max(1e-4) * 3.0,
        "sunlit chip ({l_sun:.4}) must be >= 3x brighter than roof-shadowed chip ({l_shadow:.4})"
    );
    frame.set_sky(None);
}

fn check_five_cm_vs_ten_cm_footprint(
    frame: &mut Frame,
    gpu: &GpuWorld,
    red: MaterialId,
    w: u32,
    h: u32,
) {
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    let cam = Camera {
        position: Vec3::new(26.0, 10.0, 22.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.9,
    };
    let light = LightSettings::default();

    let measure_span = |frame: &mut Frame, half: f32| -> (u32, u32, usize) {
        frame.restart_as_new();
        frame.push_rubble(&[GpuRubbleSpawn {
            pos_voxels: [26.0, 16.0, 22.0],
            half_voxels: half,
            vel_voxels_s: [0.0; 3],
            material_id: u32::from(red),
        }]);
        frame.render_once(gpu, &cam, &light);
        let img = frame.read_rgba8();
        let (mut x0, mut x1, mut y0, mut y1, mut count) = (w, 0, h, 0, 0usize);
        for y in 0..h {
            for x in 0..w {
                let rgb = rgb_at(&img, w, x, y);
                if rgb[0] > 100 && rgb[0] > rgb[2].saturating_add(60) {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                    count += 1;
                }
            }
        }
        assert!(count > 0, "chip half={half} drew 0 pixels");
        (x1 - x0 + 1, y1 - y0 + 1, count)
    };

    let (w10, h10, c10) = measure_span(frame, 0.50);
    let (w5, h5, c5) = measure_span(frame, 0.25);
    let linear_ratio = (c5 as f32 / c10 as f32).sqrt();
    assert!(
        w10 >= 12 && h10 >= 12,
        "10 cm chip should cover >= 12x12 px, got {w10}x{h10} ({c10} px)"
    );
    assert!(
        (0.42..=0.58).contains(&linear_ratio),
        "5 cm chip linear footprint ({w5}x{h5}, {c5} px) must be ~0.5x of 10 cm chip ({w10}x{h10}, {c10} px), ratio={linear_ratio:.3}"
    );
}

fn check_near_plane_straddling_chip_no_rogue_triangles(
    frame: &mut Frame,
    gpu: &GpuWorld,
    red: MaterialId,
    w: u32,
    h: u32,
) {
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    let cam = Camera {
        position: Vec3::new(26.0, 12.0, 20.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.9,
    };
    let light = LightSettings::default();

    frame.restart_as_new();
    frame.render_once(gpu, &cam, &light);
    let baseline = frame.read_rgba8();

    // Place bright red chips straddling the near plane (`z_c = 0.25` and `z_c = 0.55`,
    // `half = 0.50`, `rad = 0.866`): every vertex must collapse uniformly so no face
    // stretches a giant depth-winning triangle to the upper-right NDC corner `(2, 2)`.
    for (label, z_c, seed) in [
        ("straddle-z0.25", 0.25f32, 0u32),
        ("straddle-z0.55-rot", 0.55f32, 7u32),
    ] {
        frame.restart_as_new();
        frame.push_rubble(&[GpuRubbleSpawn {
            pos_voxels: [26.0, 12.0 + z_c, 20.0],
            half_voxels: 0.50,
            vel_voxels_s: [0.0; 3],
            material_id: u32::from(red) | (seed << 16),
        }]);
        frame.render_once(gpu, &cam, &light);
        let img = frame.read_rgba8();

        let diff_px = baseline
            .chunks_exact(4)
            .zip(img.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        let mut upper_right_red = 0usize;
        for y in 0..(h / 2) {
            for x in (w / 2)..w {
                let rgb = rgb_at(&img, w, x, y);
                if rgb[0] > 100 && rgb[0] > rgb[2].saturating_add(60) {
                    upper_right_red += 1;
                }
            }
        }
        assert_eq!(
            upper_right_red, 0,
            "{label}: near-plane straddling chip drew {upper_right_red} upper-right rogue pixels"
        );
        assert_eq!(
            diff_px, 0,
            "{label}: chip crossing near_z must cull uniformly with 0 rogue pixels, drew {diff_px}"
        );
    }
}

/// Phase 2 post-FSR 2 `"rubble draw"` checks sharing one `Frame` (`< 9 s` on lavapipe):
/// 1. Foreground red chip occludes further blue chip via `Depth16Unorm` regardless of ring order.
/// 2. Chip behind solid stone pillar draws `0` pixels (`hit_pos[cur].w` occlusion).
/// 3. Sunlit vs roof-shadowed chips have `>= 3x` luminance ratio and `0` `AutoExposure` meter change.
/// 4. `5 cm` carve chips render at half the linear screen footprint of `10 cm` fracture bricks.
/// 5. Chips straddling `near_z = 0.25` cull uniformly with `0` rogue artifact triangles.
#[test]
fn rubble_draw_depth_occlusion_lighting_and_footprint() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (w, h) = (160, 120);
    let (world, _stone, red, blue, chalk) = render_test_world();
    let gpu = sync_world(&device, &queue, &world);
    let mut frame = Frame::with_threads(&device, &queue, [w, h], [w, h], ThreadPlan::here(None));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    frame.set_dt(0.0);

    check_depth_order_independence(&mut frame, &gpu, red, blue, w, h);
    check_pillar_occlusion(&mut frame, &gpu, red);
    check_sun_vs_roof_shadow_and_zero_exposure_pump(&device, &queue, &mut frame, &gpu, chalk, w, h);
    check_five_cm_vs_ten_cm_footprint(&mut frame, &gpu, red, w, h);
    check_near_plane_straddling_chip_no_rogue_triangles(&mut frame, &gpu, red, w, h);
}

fn timed_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    svet_render::test_support::any_device(16 << 20, wgpu::Features::TIMESTAMP_QUERY)
}

/// Untimed `"rubble draw"` must run before `"exposure"` so it shades chips with this frame's
/// `exposure_state.current` and matches timed `"rubble draw"` bit-for-bit under `Exposure::Auto`
/// on frame 0 (`EX_RESET`) and across a brightness step.
#[test]
fn untimed_rubble_draw_matches_timed_under_auto_exposure() {
    let Some((device, queue)) = timed_device() else {
        return;
    };
    let Some(timer) = PassTimer::with_passes(&device, &queue, FRAME_PASSES.len() as u32) else {
        return;
    };
    let (w, h) = (64, 64);
    let (world, _stone, _red, _blue, chalk) = render_test_world();
    let gpu = sync_world(&device, &queue, &world);
    let mut frame = Frame::with_threads(&device, &queue, [w, h], [w, h], ThreadPlan::here(None));
    let auto = AutoExposure {
        strength: 1.0,
        ..AutoExposure::instant()
    };
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Aces,
        exposure: Exposure::Auto(auto),
        ..Lighting::default()
    });
    frame.set_dt(1.0 / 60.0);

    let make_sky = |illum: f32| {
        let sun = SkyBody {
            direction: Vec3::new(0.15, -0.35, 0.924).normalize().to_array(),
            illuminance: [illum; 3],
            angular_radius: SUN_ANGULAR_RADIUS,
        };
        let moon = SkyBody {
            direction: [0.0, 0.0, -1.0],
            illuminance: [0.0; 3],
            angular_radius: SUN_ANGULAR_RADIUS,
        };
        Sky::new(sun, moon)
    };
    let bright_sky = make_sky(10.0);
    let dim_sky = make_sky(0.5);
    let cam = Camera {
        position: Vec3::new(26.0, 24.0, 19.5),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.75,
        vfov: 0.9,
    };
    let light = LightSettings::default();
    let chip = GpuRubbleSpawn {
        pos_voxels: [26.0, 27.5, 16.5],
        half_voxels: 0.5,
        vel_voxels_s: [0.0; 3],
        material_id: u32::from(chalk),
    };

    let encode_step = |frame: &mut Frame, t: Option<&PassTimer>| -> Vec<u8> {
        let input = frame.params(&gpu, &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &input, t);
        if let Some(tm) = t {
            tm.resolve(&mut enc);
        }
        queue.submit([enc.finish()]);
        frame.advance();
        frame.read_rgba8()
    };

    // Baseline frame 0 with no chip so we confirm the chip itself covers the center pixel.
    frame.restart_as_new();
    frame.set_sky(Some(bright_sky));
    let baseline0 = encode_step(&mut frame, None);

    let run_sequence = |frame: &mut Frame, t: Option<&PassTimer>| -> Vec<Vec<u8>> {
        frame.restart_as_new();
        frame.set_sky(Some(bright_sky));
        frame.push_rubble(&[chip]);
        let f0 = encode_step(frame, t); // EX_RESET: shades with initial 1.0, adapts down
        let f1 = encode_step(frame, t); // shades with adapted low exposure
        frame.set_sky(Some(dim_sky));
        let f2 = encode_step(frame, t); // brightness step: still low exposure, adapts up
        let f3 = encode_step(frame, t); // shades with adapted higher exposure
        vec![f0, f1, f2, f3]
    };

    let untimed = run_sequence(&mut frame, None);
    let timed = run_sequence(&mut frame, Some(&timer));

    let c_base = rgb_at(&baseline0, w, w / 2, h / 2);
    let c0 = rgb_at(&untimed[0], w, w / 2, h / 2);
    let c1 = rgb_at(&untimed[1], w, w / 2, h / 2);
    let c2 = rgb_at(&untimed[2], w, w / 2, h / 2);
    let c3 = rgb_at(&untimed[3], w, w / 2, h / 2);
    assert_ne!(
        c0, c_base,
        "center pixel must be covered by the chalk rubble chip (got {c0:?} vs base {c_base:?})"
    );
    assert!(
        linear_luma(c0) > linear_luma(c1) + 0.05,
        "EX_RESET on frame 0 must lower exposure for frame 1: c0={c0:?}, c1={c1:?}"
    );
    assert!(
        linear_luma(c3) > linear_luma(c2) + 0.05,
        "brightness step on frame 2 must raise exposure for frame 3: c2={c2:?}, c3={c3:?}"
    );
    for (idx, (u_img, t_img)) in untimed.iter().zip(timed.iter()).enumerate() {
        assert_eq!(
            u_img, t_img,
            "frame {idx}: untimed rubble draw must match timed rubble draw bit-for-bit under Exposure::Auto"
        );
    }
}

/// Post-FSR 2 `"rubble draw"` pillar occlusion at `UpscalerChoice::Fsr2` + `RenderScale::Two`:
/// occluded chips behind the stone pillar center and silhouette edge draw `0` pixels while a
/// foreground chip in front of the pillar renders cleanly at full output resolution.
#[test]
fn rubble_draw_fsr2_render_scale_two_pillar_occlusion() {
    let Some((device, queue)) = device() else {
        return;
    };
    let out_size = [128, 96];
    let int_size = RenderScale::Two.internal(out_size);
    let (world, _stone, red, _blue, _chalk) = render_test_world();
    let gpu = sync_world(&device, &queue, &world);
    let mut frame =
        Frame::with_threads(&device, &queue, int_size, out_size, ThreadPlan::here(None));
    let mut settings = RenderSettings::profile(Profile::Floor);
    settings.upscaler = UpscalerChoice::Fsr2;
    settings.scale = RenderScale::Two;
    settings.lighting.lamp = false;
    settings.lighting.filter = false;
    settings.lighting.tone_map = ToneMap::Identity;
    settings.lighting.exposure = Exposure::Manual(1.0);
    frame.apply_settings(&settings);
    frame.set_dt(0.0);

    let cam = Camera {
        position: Vec3::new(16.0, 18.0, 21.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.9,
    };
    let light = LightSettings::default();

    frame.restart_as_new();
    frame.render_once(&gpu, &cam, &light);
    let baseline = frame.read_rgba8();

    // Two bright emissive red chips behind the pillar (y in 26..=30, x in 14..=18):
    // one centered behind the pillar, one tight behind its right silhouette edge.
    frame.restart_as_new();
    frame.push_rubble(&[
        GpuRubbleSpawn {
            pos_voxels: [16.0, 34.0, 21.0],
            half_voxels: 0.5,
            vel_voxels_s: [0.0; 3],
            material_id: u32::from(red),
        },
        GpuRubbleSpawn {
            pos_voxels: [20.5, 32.0, 21.0],
            half_voxels: 0.5,
            vel_voxels_s: [0.0; 3],
            material_id: u32::from(red),
        },
    ]);
    frame.render_once(&gpu, &cam, &light);
    let with_occluded = frame.read_rgba8();
    let diff_px = baseline
        .chunks_exact(4)
        .zip(with_occluded.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        diff_px, 0,
        "Fsr2 + RenderScale::Two: chips behind pillar must draw 0 pixels, drew {diff_px}"
    );

    // Foreground control chip in front of the pillar must visibly draw red pixels.
    frame.restart_as_new();
    frame.push_rubble(&[GpuRubbleSpawn {
        pos_voxels: [16.0, 22.0, 21.0],
        half_voxels: 0.5,
        vel_voxels_s: [0.0; 3],
        material_id: u32::from(red),
    }]);
    frame.render_once(&gpu, &cam, &light);
    let with_front = frame.read_rgba8();
    let red_px = with_front
        .chunks_exact(4)
        .filter(|px| px[0] > 100 && px[0] > px[2].saturating_add(60))
        .count();
    assert!(
        red_px >= 16,
        "Fsr2 + RenderScale::Two: foreground chip must draw >= 16 red pixels, drew {red_px}"
    );
}

/// Phase 5 dark-pit regression: chips resting at the bottom of a deep narrow open-top shadow pit
/// must match the dark pit floor (`< 1.6x` floor luminance, never glowing white) both before
/// `bake::Store` finishes (via `column_map` horizon-ring sky-cone occlusion and pit-wall sun DDA)
/// and after `bake::Store` bakes the pit floor (via solid-floor support probing).
#[test]
fn dark_narrow_pit_chips_match_floor_unbaked_and_baked() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut mats = MaterialTable::new();
    let stone = mats.push(Material {
        albedo: [0.65, 0.63, 0.58],
        ..Material::named("stone")
    });
    // High solid plateau (`z <= 36`) with a deep narrow open-top pit (`8x8` wide, `27` deep).
    let src = FnSource(move |v: [i32; 3]| {
        let in_pit =
            (28..=35).contains(&v[0]) && (28..=35).contains(&v[1]) && (10..=36).contains(&v[2]);
        if v[2] <= 36 && !in_pit { stone } else { AIR }
    });
    let world = World::generate(ChunkExtent::new([0, 0, 0], [1, 1, 1]), &src, &mats);
    let mut gpu = sync_world(&device, &queue, &world);
    let (w, h) = (64, 64);
    let mut frame = Frame::with_threads(&device, &queue, [w, h], [w, h], ThreadPlan::here(None));
    let sun = SkyBody {
        direction: Vec3::new(0.55, -0.30, 0.78).normalize().to_array(),
        illuminance: [80.0, 76.0, 68.0],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = SkyBody {
        direction: [0.0, 0.0, -1.0],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    frame.set_sky(Some(Sky::new(sun, moon)));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.06),
        ..Lighting::default()
    });
    frame.set_dt(0.0);
    let light = LightSettings::default();

    // Camera looking straight down into the bottom of the pit, plus a sunlit rim camera.
    let pit_cam = Camera {
        position: Vec3::new(32.0, 32.0, 26.0),
        yaw: 0.0,
        pitch: -std::f32::consts::FRAC_PI_2 + 0.01,
        vfov: 0.85,
    };
    let rim_cam = Camera {
        position: Vec3::new(16.0, 12.0, 41.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.75,
        vfov: 0.85,
    };
    let mut pit_spawns = Vec::new();
    for dy in 0..4 {
        for dx in 0..4 {
            pit_spawns.push(GpuRubbleSpawn {
                pos_voxels: [30.5 + dx as f32, 30.5 + dy as f32, 10.5],
                half_voxels: 0.5,
                vel_voxels_s: [0.0; 3],
                material_id: u32::from(stone),
            });
        }
    }
    let rim_chip = GpuRubbleSpawn {
        pos_voxels: [16.0, 16.0, 37.5],
        half_voxels: 0.5,
        vel_voxels_s: [0.0; 3],
        material_id: u32::from(stone),
    };

    let patch_luma = |img: &[u8]| -> f32 {
        let mut sum = 0.0f32;
        for py in (h / 2 - 4)..=(h / 2 + 4) {
            for px in (w / 2 - 4)..=(w / 2 + 4) {
                sum += linear_luma(rgb_at(img, w, px, py));
            }
        }
        sum / 81.0
    };

    for (stage, do_bake) in [("unbaked", false), ("baked", true)] {
        if do_bake {
            let bake_cfg = BakeSettings {
                brick_samples: 2,
                ..BakeSettings::default()
            };
            frame
                .light_mut()
                .bake_until(&mut gpu, &world, world.extent(), &bake_cfg, &mut |_| {})
                .expect("bake pit chunk");
        }
        frame.restart_as_new();
        frame.render_once(&gpu, &pit_cam, &light);
        let floor_img = frame.read_rgba8();
        let l_floor = patch_luma(&floor_img);

        let mut all_spawns = pit_spawns.clone();
        all_spawns.push(rim_chip);
        frame.restart_as_new();
        frame.push_rubble(&all_spawns);
        frame.render_once(&gpu, &pit_cam, &light);
        let pit_chip_img = frame.read_rgba8();
        let l_pit = patch_luma(&pit_chip_img);

        frame.render_once(&gpu, &rim_cam, &light);
        let rim_img = frame.read_rgba8();
        let l_rim = patch_luma(&rim_img);

        assert!(
            l_rim > 0.20,
            "{stage}: sunlit rim chip must be bright, got l_rim={l_rim:.4}"
        );
        assert!(
            l_pit < l_floor.max(1e-3) * 1.6,
            "{stage}: dark-pit chips ({l_pit:.4}) must match dark pit floor ({l_floor:.4}) within 1.6x, never glowing white"
        );
        assert!(
            l_rim > l_pit.max(1e-4) * 4.0,
            "{stage}: sunlit rim chip ({l_rim:.4}) must be > 4x brighter than dark-pit chips ({l_pit:.4})"
        );
    }
}

/// Plan 0226 Phase 1: swapping a `Frame` from `world_a` to `world_b` automatically clears
/// `world_a`'s live chips (`0` leftover chips and `0` idle dispatches, while retaining any new
/// spawns queued for `world_b` ahead of that encode) with `0` buffer reallocations;
/// `Frame::set_sizes` and `Frame::reset_history` preserve active rubble on the same `GpuWorld`;
/// and `Frame::clear_rubble` clears live and pending chips in `O(1)` without freeing the ring.
#[test]
fn world_swap_resets_rubble_without_reallocating_and_clear_rubble_is_o1() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world_a_cpu, stone, bouncy, ice) = floor_world();
    let (world_b_cpu, _, _, _) = floor_world();
    let gpu_a = sync_world(&device, &queue, &world_a_cpu);
    let gpu_b = sync_world(&device, &queue, &world_b_cpu);

    let mut frame = step_frame(&device, &queue);
    let cam = test_camera();
    let light = LightSettings::default();

    let spawns_a: Vec<GpuRubbleSpawn> = (0..32u32)
        .map(|i| GpuRubbleSpawn {
            pos_voxels: [18.0 + (i % 8) as f32, 18.0 + (i / 8) as f32, 20.0],
            half_voxels: 0.25,
            vel_voxels_s: [0.0; 3],
            material_id: u32::from(stone) | ((i + 1) << 16),
        })
        .collect();
    frame.push_rubble(&spawns_a);
    frame.render_once(&gpu_a, &cam, &light);
    assert_eq!(read_rubble_chips(&frame).len(), 32);
    assert_eq!(rubble_step_dispatches(&frame), 1);
    let allocated_bytes = rubble_bytes(&frame);
    assert!(
        allocated_bytes >= 4 << 20,
        "Floor rubble ring must allocate >= 4 MiB, got {allocated_bytes}"
    );

    // 1. Idle encode on `gpu_b` clears all 32 `gpu_a` chips with 0 reallocations.
    frame.render_once(&gpu_b, &cam, &light);
    assert_eq!(
        read_rubble_chips(&frame).len(),
        0,
        "encoding world_b must clear leftover world_a rubble chips"
    );
    assert_eq!(
        rubble_step_dispatches(&frame),
        0,
        "idle world_b encode must record 0 rubble step dispatches"
    );
    assert_eq!(
        rubble_bytes(&frame),
        allocated_bytes,
        "world swap must reuse the allocated 4 MiB ring buffer"
    );

    // 2. Re-populate 32 chips on `gpu_b`, then queue 5 spawns for `gpu_a` before swapping back:
    //    old `gpu_b` chips clear while the 5 pre-queued `gpu_a` spawns survive.
    frame.push_rubble(&spawns_a);
    frame.render_once(&gpu_b, &cam, &light);
    assert_eq!(read_rubble_chips(&frame).len(), 32);
    let spawns_for_a: Vec<GpuRubbleSpawn> = (0..5u32)
        .map(|i| GpuRubbleSpawn {
            pos_voxels: [42.0 + i as f32, 42.0, 22.0],
            half_voxels: 0.50,
            vel_voxels_s: [0.0; 3],
            material_id: u32::from(bouncy) | ((i + 1) << 16),
        })
        .collect();
    frame.push_rubble(&spawns_for_a);
    frame.render_once(&gpu_a, &cam, &light);
    let swapped_chips = read_rubble_chips(&frame);
    assert_eq!(
        swapped_chips.len(),
        5,
        "world swap must drop 32 old chips while retaining 5 pre-queued spawns"
    );
    assert!(
        swapped_chips
            .iter()
            .all(|c| (c.mat_and_age & 0xFFFF) == u32::from(bouncy) && c.pos[0] >= 41.0),
        "retained chips must belong solely to the newly queued spawns: {swapped_chips:?}"
    );
    assert_eq!(rubble_step_dispatches(&frame), 1);
    assert_eq!(rubble_bytes(&frame), allocated_bytes);

    // 3. `reset_history` and `set_sizes` on the same `GpuWorld` are non-destructive to rubble.
    frame.reset_history();
    assert_eq!(read_rubble_chips(&frame).len(), 5);
    frame.set_sizes([48, 48], [48, 48]);
    assert_eq!(read_rubble_chips(&frame).len(), 5);
    frame.render_once(&gpu_a, &cam, &light);
    assert_eq!(
        read_rubble_chips(&frame).len(),
        5,
        "set_sizes and reset_history must not destroy active rubble"
    );
    frame.set_sizes([32, 32], [32, 32]);
    frame.render_once(&gpu_a, &cam, &light);
    assert_eq!(read_rubble_chips(&frame).len(), 5);
    assert_eq!(rubble_bytes(&frame), allocated_bytes);

    // 4. `clear_rubble()` drops both live and pending chips in O(1) while retaining the ring.
    frame.push_rubble(&[GpuRubbleSpawn {
        pos_voxels: [30.0, 30.0, 20.0],
        half_voxels: 0.25,
        vel_voxels_s: [0.0; 3],
        material_id: u32::from(ice),
    }]);
    frame.clear_rubble();
    assert!(
        read_rubble_chips(&frame).is_empty(),
        "clear_rubble must drop live chips immediately"
    );
    assert_eq!(rubble_step_dispatches(&frame), 0);
    assert_eq!(
        rubble_bytes(&frame),
        allocated_bytes,
        "clear_rubble must keep the 4 MiB ring buffer allocated"
    );
    frame.render_once(&gpu_a, &cam, &light);
    assert!(
        read_rubble_chips(&frame).is_empty(),
        "clear_rubble must also discard pending spawns"
    );
    assert_eq!(rubble_step_dispatches(&frame), 0);
    assert_eq!(rubble_bytes(&frame), allocated_bytes);
}
