//! Plan 0200 Phase 3 lavapipe GPU test (`< 9 s` on `SVET_REQUIRE_SOFTWARE_ADAPTER=1`):
//! verifies that a settled `FungalGrove` shot at `--time 00:00` bakes emissive mushroom light
//! into `svet-render`'s store with mean non-sky pixel luminance `> 2.0x` a zero-emission control
//! grove on identical geometry, and that `coarse_chunk` ground + `FarCopy` caps match near-to-far
//! biome colour without bare-grass seams.

use flythrough::daylight::Clock;
use flythrough::outdoor::{
    FOREST, FUNGUS_BRACKET, FUNGUS_CAP_RED, FUNGUS_CAP_VIOLET, FUNGUS_CORAL, FUNGUS_GILL,
    FUNGUS_GLOW, FUNGUS_STALK, GRASS, MOSS, MYCELIUM, OutdoorSource,
};
use flythrough::test_support as support;
use flythrough::trees::biomes::{BAND, Kind, core_column, kind_at, regions};
use flythrough::trees::{FAR_RULE, ForestSource, TreeDensity, Woods};
use support::bake::{cells_of, frame_blocks, luma, new_frame, test_counts};
use support::{software_device, sync_now};
use svet_render::debug;
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::Lighting;
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::layout::Chunk;
use svet_world::lod::{ClipCoord, ClipFill};
use svet_world::plant::Planting;
use svet_world::{
    BRICK_EDGE, CHUNK_EDGE, ChunkCoord, ChunkExtent, FIXED_ONE, Fixed3, MaterialId, MaterialTable,
    World, WorldSource,
};

fn build_fungal_grove_world(
    source: &ForestSource,
    extent: ChunkExtent,
    table: &MaterialTable,
) -> World {
    World::generate(extent, source, table)
}

fn bake_and_render_night(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    world: &World,
    camera: &Camera,
) -> (Vec<u8>, usize) {
    let extent = world.extent();
    let cfg = GpuWorldConfig {
        budget_bytes: 64 << 20,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(extent))
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    for _ in 0..2 {
        sync_now(&mut gpu, world).expect("the mirror fits");
    }
    frame.restart_as_new();
    // Compact lockstep bake counts keep full-grove lavapipe bake well inside `< 9 s`.
    let counts = test_counts(32);
    frame
        .light_mut()
        .bake_until(&mut gpu, world, extent, &counts, &mut |_| {})
        .expect("FungalGrove extent fits the bake pool");
    let emissive_cells = cells_of(&frame_blocks(frame, extent))
        .values()
        .filter(|w| w[0] > 0)
        .count();
    frame.render(&gpu, camera, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let rgba = debug::read_rgba8(device, queue, frame.target());
    (rgba, emissive_cells)
}

/// Computes camera ray direction for pixel `(px, py)` matching `svet-render`'s pinhole camera.
fn pixel_ray(camera: &Camera, dims: [u32; 2], px: u32, py: u32) -> Vec3 {
    let forward = Vec3::new(
        camera.yaw.cos() * camera.pitch.cos(),
        camera.yaw.sin() * camera.pitch.cos(),
        camera.pitch.sin(),
    )
    .normalize();
    let right = forward.cross(Vec3::Z).normalize();
    let up = right.cross(forward).normalize();
    let half_h = (camera.vfov * 0.5).tan();
    let aspect = dims[0] as f32 / dims[1] as f32;
    let u = ((px as f32 + 0.5) / dims[0] as f32 * 2.0 - 1.0) * aspect * half_h;
    let v = (1.0 - (py as f32 + 0.5) / dims[1] as f32 * 2.0) * half_h;
    (forward + right * u + up * v).normalize()
}

/// Identifies non-sky pixels directly on `world` geometry using `svet-world` raycast.
fn compute_non_sky_mask(world: &World, camera: &Camera, dims: [u32; 2]) -> (Vec<bool>, usize) {
    let mut mask = vec![false; (dims[0] * dims[1]) as usize];
    let mut count = 0usize;
    let origin = Fixed3([
        (camera.position.x * FIXED_ONE as f32) as i64,
        (camera.position.y * FIXED_ONE as f32) as i64,
        (camera.position.z * FIXED_ONE as f32) as i64,
    ]);
    for py in 0..dims[1] {
        for px in 0..dims[0] {
            let d = pixel_ray(camera, dims, px, py);
            let dir = [
                (d.x * FIXED_ONE as f32).round() as i64,
                (d.y * FIXED_ONE as f32).round() as i64,
                (d.z * FIXED_ONE as f32).round() as i64,
            ];
            if world
                .raycast(origin, dir, 320 * FIXED_ONE)
                .ok()
                .flatten()
                .is_some()
            {
                mask[(py * dims[0] + px) as usize] = true;
                count += 1;
            }
        }
    }
    (mask, count)
}

/// Checks near-to-far biome colour parity (`coarse_chunk` ground + `FarCopy` caps, zero `GRASS`).
fn assert_near_far_color_parity(source: &ForestSource, g_at: [i32; 3], table: &MaterialTable) {
    let near_chunk_coord = ChunkCoord([
        g_at[0].div_euclid(CHUNK_EDGE),
        g_at[1].div_euclid(CHUNK_EDGE),
        g_at[2].div_euclid(CHUNK_EDGE),
    ]);
    let mut near_chunk = Chunk::default();
    source.chunk(near_chunk_coord, &mut near_chunk);

    let span = 2 * CHUNK_EDGE;
    let far_at = ClipCoord::new(
        1,
        [
            g_at[0].div_euclid(span),
            g_at[1].div_euclid(span),
            g_at[2].div_euclid(span),
        ],
    );
    let mut far_chunk = Chunk::default();
    assert_eq!(
        source.coarse_chunk(far_at, FAR_RULE, &mut far_chunk),
        ClipFill::Cells
    );

    let avg_ground_albedo = |ch: &Chunk| -> ([f64; 3], usize, usize, usize) {
        let (mut sum, mut g_n, mut grass_n, mut cap_n) = ([0.0; 3], 0usize, 0usize, 0usize);
        for b in ch.bricks() {
            for i in 0..(BRICK_EDGE * BRICK_EDGE * BRICK_EDGE) as usize {
                let m: MaterialId = b.get(i);
                if m == GRASS {
                    grass_n += 1;
                } else if m == MYCELIUM || m == MOSS {
                    let a = table.get(m).expect("row").albedo;
                    for k in 0..3 {
                        sum[k] += f64::from(a[k]);
                    }
                    g_n += 1;
                } else if m == FUNGUS_CAP_VIOLET
                    || m == FUNGUS_CAP_RED
                    || m == FUNGUS_BRACKET
                    || m == FUNGUS_CORAL
                    || m == FUNGUS_GILL
                    || m == FUNGUS_STALK
                {
                    cap_n += 1;
                }
            }
        }
        let mean = if g_n > 0 {
            sum.map(|s| s / g_n as f64)
        } else {
            [0.0; 3]
        };
        (mean, g_n, grass_n, cap_n)
    };
    let (near_rgb, near_g, near_grass, near_cap) = avg_ground_albedo(&near_chunk);
    let (far_rgb, far_g, far_grass, far_cap) = avg_ground_albedo(&far_chunk);
    let color_delta = (0..3)
        .map(|k| (near_rgb[k] - far_rgb[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    println!(
        "FungalGrove near vs far parity: near_g={near_g} far_g={far_g} near_cap={near_cap} far_cap={far_cap} delta={color_delta:.4}"
    );
    assert_eq!(near_grass, 0, "bare GRASS seam in near FungalGrove chunk");
    assert_eq!(
        far_grass, 0,
        "bare GRASS seam in far FungalGrove coarse_chunk"
    );
    assert!(
        near_g > 50 && far_g > 50 && far_cap > 10,
        "expected mycelium ground & FarCopy mushroom caps in coarse_chunk"
    );
    assert!(
        color_delta <= 0.04,
        "near-to-far FungalGrove ground colour mismatch: {color_delta:.4} (near={near_rgb:?}, far={far_rgb:?})"
    );
}

/// Plan 0200 Phase 3: settled `FungalGrove` at `--time 00:00` bakes emissive mushroom light
/// into `svet-render`'s store with mean non-sky pixel luminance `> 2.0x` a zero-emission control
/// grove on the exact same geometry, plus near-to-far `coarse_chunk` + `FarCopy` colour parity.
#[test]
fn fungal_grove_night_bake_exceeds_2x_control_and_matches_far_color() {
    let built = support::grown_set::classes(1, true);
    let source = ForestSource::woods_built(
        OutdoorSource::new(1),
        TreeDensity::Forest,
        Woods::Biomes,
        built,
        Vec::new(),
    );
    let map = regions(1);
    let core = core_column(&map, Kind::FungalGrove, FOREST).expect("FungalGrove core on seed 1");

    // Locate an interior planted 200+ voxel giant mushroom nearest `core` in `FungalGrove`.
    let planted = source.planted();
    let items = planted.planting().items();
    let giant = planted
        .plants(
            [core[0] - 1280, core[1] - 1280],
            [core[0] + 1280, core[1] + 1280],
        )
        .into_iter()
        .filter(|p| {
            let xy = [p.at.0[0], p.at.0[1]];
            if kind_at(&map, xy) != Kind::FungalGrove || map.sample(xy).edge < BAND as i32 {
                return false;
            }
            let it = &items[p.item as usize];
            it.prefab.size()[2] >= 200
                && (0..it.prefab.size()[2] as i32).any(|z| {
                    it.prefab
                        .get([it.anchor[0], it.anchor[1], z])
                        .is_some_and(|m| m == FUNGUS_STALK || m == FUNGUS_CAP_VIOLET)
                })
        })
        .min_by_key(|p| {
            i64::from(p.at.0[0] - core[0]).pow(2) + i64::from(p.at.0[1] - core[1]).pow(2)
        })
        .expect("interior giant mushroom in FungalGrove");
    let g_at = giant.at.0;

    // 2 x 2 x 4 chunk column (`128 x 128 x 256` voxels) enclosing the giant mushroom's spore
    // floor, glowing understory fungi, stalk, radial underside gills and emissive cap spots.
    let base_c = [
        (g_at[0] - 64).div_euclid(CHUNK_EDGE),
        (g_at[1] - 64).div_euclid(CHUNK_EDGE),
        (g_at[2] - 12).div_euclid(CHUNK_EDGE),
    ];
    let extent = ChunkExtent::new(base_c, [base_c[0] + 2, base_c[1] + 2, base_c[2] + 4]);

    let lit_table = flythrough::outdoor_materials();
    let mut ctrl_table = MaterialTable::new();
    for (idx, row) in lit_table.rows().iter().enumerate().skip(1) {
        let mut r = row.clone();
        if idx as MaterialId == FUNGUS_GLOW {
            r.emission = [0.0; 3];
        }
        ctrl_table.push(r);
    }

    let lit_world = build_fungal_grove_world(&source, extent, &lit_table);
    let ctrl_world = build_fungal_grove_world(&source, extent, &ctrl_table);

    // Position the eye inside the resident extent in open air looking across the stalk, glowing
    // floor clusters and glowing radial underside gills of the giant mushroom.
    let min_v = [base_c[0] * CHUNK_EDGE, base_c[1] * CHUNK_EDGE];
    let max_v = [
        (base_c[0] + 2) * CHUNK_EDGE - 1,
        (base_c[1] + 2) * CHUNK_EDGE - 1,
    ];
    let eye_xy = [
        (g_at[0] - 32).clamp(min_v[0] + 8, max_v[0] - 8),
        (g_at[1] - 28).clamp(min_v[1] + 8, max_v[1] - 8),
    ];
    let eye_ground = source.base().height(eye_xy[0], eye_xy[1]);
    let eye_z = (eye_ground + 26).max(base_c[2] * CHUNK_EDGE + 8);
    let eye = [
        eye_xy[0] as f32 + 0.5,
        eye_xy[1] as f32 + 0.5,
        eye_z as f32 + 0.5,
    ];
    let target = [
        g_at[0] as f32 + 0.5,
        g_at[1] as f32 + 0.5,
        (g_at[2] + 54) as f32 + 0.5,
    ];
    let camera = flythrough::camera_looking_at(eye, target);
    let dims = [160, 90];

    // Identify non-sky pixels directly on `lit_world` geometry.
    let (non_sky_mask, non_sky_count) = compute_non_sky_mask(&lit_world, &camera, dims);
    assert!(
        non_sky_count >= (dims[0] * dims[1] / 4) as usize,
        "camera must frame FungalGrove geometry (non-sky={non_sky_count})"
    );

    let Some((device, queue)) = software_device(64 << 20) else {
        return;
    };
    let mut frame = new_frame(&device, &queue, dims);
    let clock = Clock {
        minutes: 0.0,
        ..Clock::default()
    };
    frame.set_sky(Some(clock.sky(0.0)));
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(6.0),
        ..Lighting::default()
    });
    let (lit_img, lit_emissive) =
        bake_and_render_night(&device, &queue, &mut frame, &lit_world, &camera);
    let (ctrl_img, ctrl_emissive) =
        bake_and_render_night(&device, &queue, &mut frame, &ctrl_world, &camera);

    assert!(
        lit_emissive > 0 && ctrl_emissive == 0,
        "expected baked emissive records on lit grove ({lit_emissive}) and 0 on control ({ctrl_emissive})"
    );

    let mean_non_sky_luma = |rgba: &[u8]| -> f64 {
        let ys = luma(rgba);
        let sum: f64 = ys
            .iter()
            .enumerate()
            .filter(|&(idx, _)| non_sky_mask[idx])
            .map(|(_, &y)| f64::from(y))
            .sum();
        sum / non_sky_count as f64
    };
    let lit_luma = mean_non_sky_luma(&lit_img);
    let ctrl_luma = mean_non_sky_luma(&ctrl_img);
    let ratio = lit_luma / ctrl_luma.max(1e-6);
    println!(
        "gpu_outdoor_fungal (00:00): core={core:?} giant={g_at:?} eye={eye:?} target={target:?} lit_luma={lit_luma:.4} ctrl_luma={ctrl_luma:.4} ratio={ratio:.2}x emissive_cells={lit_emissive} ctrl_emissive={ctrl_emissive}"
    );
    assert!(
        (2.05..=3.0).contains(&ratio) && lit_luma > 5.0,
        "FungalGrove 00:00 non-sky luminance ratio ({ratio:.2}x; lit={lit_luma:.4} vs ctrl={ctrl_luma:.4}) must stay restrained in 2.05..=3.0x"
    );

    assert_near_far_color_parity(&source, g_at, &lit_table);
}
