//! Tier 3 GPU micro-rubble simulation: lazy allocation, mirror.wgsl bitmask collision,
//! material restitution, floor sleeping (`CHIP_SLEEPING`), and dirty-edit AABB wake-up
//! (`ADR-0138`, `Plan 0196` Phase 1).

mod support;

use support::device;
use svet_render::debug::{
    CHIP_ALIVE, CHIP_SLEEPING, RUBBLE_CAPACITY_FULL, RUBBLE_CAPACITY_PORTABLE, read_rubble_chips,
    rubble_bytes, rubble_capacity, rubble_step_dispatches,
};
use svet_render::test_support::FrameSetters;
use svet_render::{
    Camera, Frame, GpuRubbleSpawn, GpuWorld, LightSettings, Profile, RenderSettings, ThreadPlan,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, ToneMap, UpscalerChoice},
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
