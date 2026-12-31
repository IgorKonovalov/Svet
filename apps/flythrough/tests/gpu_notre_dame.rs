//! Headless GPU verification of `--source notre-dame` (`0.05 m` voxels, `Plan 0177 Phase 3`,
//! `Plan 0178 Phases 2, 3 and 6`, `Plan 0179 Phases 1 and 2`): verifies default `r_full = 32`
//! (`r_lod = 34`), renders `parvis`, `nave`, `--shot forest`, settled upper West Tower
//! `BakeQueue` headroom (`pool_full == 0`, `in_view waiting == 0`, zero pitch-black sunlit tower
//! stone), `96 m` *fleche* silhouette views (`parvis` near + `quai` `~260 m` clip level 3),
//! `south-rose` RGB projection + `north-rose` cobalt sky bleed, and `--time 22:00` candlelit
//! `choir`, split across standalone `#[test]` functions so each completes inside `< 10 s` on
//! lavapipe.

use flythrough::test_support as support;
use support::{software_device, sync_now};
use svet_render::bake::{QueueView, Slice};
use svet_render::exposure::{AutoExposure, Exposure};
use svet_render::test_support::{FrameSetters, LightSetters};
use svet_render::{
    BakeSettings, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu,
};
use svet_world::{ChunkExtent, VoxelCoord, World, lod::MipRule};

#[path = "gpu_notre_dame/optics.rs"]
mod optics;

/// Compact `160 x 90` render target so lavapipe renders all cathedral viewpoints `< 9 s`.
const OUT_W: u32 = 160;
const OUT_H: u32 = 90;

/// Compact `0.05 m` chunk slice (`[-1, -5, -1] .. [10, 5, 11]`, `1,320` chunks) enclosing the
/// Parvis threshold, West Front portals, Gallery of Kings, `12.9 m` West Rose, first two
/// vaulted Nave double-bays, double aisles, tribunes, open Clerestory bar tracery and `33 m`
/// (`z = 660`) sexpartite limestone rib vaults.
const EXTENT: ([i32; 3], [i32; 3]) = ([-1, -4, -1], [10, 4, 11]);

/// Compact `192`-chunk Nave attic slice (`[4, -3, 10] .. [12, 3, 14]`, `x in [256, 768)`,
/// `y in [-192, 192)`, `z in [640, 896)`) enclosing `--shot forest`, *"La Foret"* oak trusses,
/// walkable catwalk, `55 deg` metallic lead roof, ridge cresting and South/North dormer lucarnes.
const ATTIC_EXTENT: ([i32; 3], [i32; 3]) = ([5, -3, 10], [11, 3, 14]);

/// Compact `102`-chunk near *fleche* slice (`[21, -1, 14] .. [24, 1, 31]`, `x in [1344, 1536)`,
/// `y in [-64, 64)`, `z in [896, 1984)`) enclosing Viollet-le-Duc's `96 m` crossing spire.
const FLECHE_NEAR_EXTENT: ([i32; 3], [i32; 3]) = ([21, -1, 14], [24, 1, 31]);

/// Compact `8`-chunk upper North West Tower facade slice (`[0, 2, 20] .. [1, 6, 22]`,
/// `x in [0, 64)`, `y in [128, 384)`, `z in [1280, 1408)`) enclosing the upper `69 m` West
/// bell-chamber masonry, cornice and crown balustrade verified for `BakeQueue` headroom and
/// zero pitch-black stone squares (`Plan 0178 Phase 6`).
const TOWERS_EXTENT: ([i32; 3], [i32; 3]) = ([0, 2, 20], [1, 6, 22]);

/// Compact South Transept + Crossing floor slice (`[20, -9, -1] .. [24, 1, 10]`, `440` mostly
/// uniform-air chunks) enclosing the `12.9 m` South Rose (`y = -518, z = 361..619`) and the
/// Crossing/South Transept stone floor (`z = 0`) receiving noon south-sun RGB patches (`Plan 0179 Phase 1`).
const SOUTH_ROSE_EXTENT: ([i32; 3], [i32; 3]) = ([20, -9, -1], [24, 1, 10]);

/// Compact North Transept + North Rose slice (`[20, 5, 5] .. [24, 9, 11]`, `96` chunks)
/// enclosing the `12.9 m` sunless cobalt North Rose (`y = +518`), its north-transept stone
/// reveals and the sealing `33 m` transept vault (`Plan 0179 Phase 1`).
const NORTH_ROSE_EXTENT: ([i32; 3], [i32; 3]) = ([20, 5, 5], [24, 9, 11]);

/// Compact eastern Choir & High Altar slice (`[31, -2, -1] .. [35, 3, 4]`, `100` chunks)
/// enclosing carved oak choir stalls, suspended Choir chandelier, sanctuary votive candle racks
/// and High Altar *Pieta* verified at `--time 22:00` night (`Plan 0179 Phase 2`).
const CHOIR_NIGHT_EXTENT: ([i32; 3], [i32; 3]) = ([31, -2, -1], [35, 3, 4]);

fn read_spire_hits(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &Frame,
    want_level: u16,
) -> (usize, usize) {
    let pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    let info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));
    let mut spire_hits = 0usize;
    let mut upper_needle_hits = 0usize;
    for (p, r) in pos.iter().zip(&info) {
        let found = (r[3] & 1) != 0;
        let level = (r[3] >> 7) & 7;
        let on_crossing_spire =
            (p[0] - 1416.0).abs() < 120.0 && p[1].abs() < 120.0 && p[2] > 920.0 && p[2] <= 1940.0;
        if found && level == want_level && on_crossing_spire {
            spire_hits += 1;
            if p[2] > 1400.0 {
                upper_needle_hits += 1;
            }
        }
    }
    (spire_hits, upper_needle_hits)
}

fn verify_fleche_silhouette_from_quai_l3_and_parvis_near(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    s: &svet_render::RenderSettings,
    source: &notre_dame::NotreDameSource,
) {
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let table = notre_dame::materials();

    // 1. `parvis` (`near`, level 0): South Parvis vantage (`~97 m` < `r_full = 32`) framing
    // the full `96 m` crossing *fleche* in exact `5 cm` near voxels.
    let near_world = World::generate(
        ChunkExtent::new(FLECHE_NEAR_EXTENT.0, FLECHE_NEAR_EXTENT.1),
        source,
        &table,
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);
    let near_pool = flythrough::level_pool_units(&near_world) * svet_render::internals::UNIT_BYTES;
    let near_cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(near_pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(near_world.extent()))
    };
    let mut near_gpu = GpuWorld::with_config(device, queue, near_cfg);
    near_gpu.set_focus(VoxelCoord([1416, 0, 1200]));
    sync_world(&mut near_gpu, &near_world, "fleche-near");

    // Spire silhouette checks read only Pass 0 `hit_positions` + `hit_records` (near march and
    // far raster); skip sky and FSR2 post-passes on these hit-buffer frames.
    frame.set_sky(None);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Off);
    frame.set_far_field(false, [f32::MAX; 6]);
    frame.reset_history();
    let parvis_spire_cam =
        flythrough::camera_looking_at(center([-400, -680, 124]), center([1416, 0, 1380]));
    frame.render_once(&near_gpu, &parvis_spire_cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let (parvis_hits, parvis_upper) = read_spire_hits(device, queue, frame, 0);
    assert!(
        parvis_hits >= 8 && parvis_upper >= 3,
        "parvis near view missed 96 m fleche silhouette (hits={parvis_hits}, upper_needle={parvis_upper})"
    );
    drop(near_gpu);
    drop(near_world);

    // 2. `quai` (`~260 m`, clip level 3): distant Quai de Montebello sightline along the open
    // Petit Bras corridor (`[-3400, -1820, 120]`, `5,148` voxels = `257.4 m` from the crossing)
    // hitting the analytical level-3 coarse *fleche* silhouette (`[2, -1, 1]..[4, 1, 5]`, `16` L3
    // chunks around the crossing roof & spire inside a tight `clip_window = 2` ring).
    let far_world = World::new(&table).with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);
    far_world.generate_clip(
        3,
        ChunkExtent::new([2, -1, 1], [3, 1, 4]),
        MipRule::AnySolid,
        source,
        4,
    );
    let far_cfg = GpuWorldConfig {
        budget_bytes: 16 * 1024 * 1024,
        clip_window: 2,
        clip_records: 256,
        clip_quads: 256 << 10,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(ChunkExtent::new([0, 0, 0], [1, 1, 1])))
    };
    let switch = [100.0, 200.0, 400.0, f32::MAX, f32::MAX, 1.0e9];
    let mut far_gpu = GpuWorld::with_config(device, queue, far_cfg);
    far_gpu.set_focus(VoxelCoord([1416, 0, 1400]));
    far_gpu.set_far(3, switch);
    let mut far_synced = false;
    for _ in 0..64 {
        let near_done = sync_now(&mut far_gpu, &far_world)
            .expect("fleche far mirror fits")
            .pending_chunks
            == 0;
        let clip_done = svet_render::debug::far_stats(&far_gpu).is_none_or(|st| st.pending == 0);
        if near_done && clip_done {
            far_synced = true;
            break;
        }
    }
    assert!(far_synced, "fleche L3 far-field sync did not converge");

    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(frame, 0.0, 0.0);
    frame.reset_history();
    // Telephoto 14 deg vfov at 80 x 45 internal (0.31 deg/px, still ~2.4x coarser than 1080p)
    // so the 1.6 m upper needle at ~257 m spans > 1 internal raster pixel instead of slipping
    // between adjacent pixel column centers.
    let mut quai_far_cam =
        flythrough::camera_looking_at(center([-3400, -1820, 120]), center([1416, 0, 1450]));
    quai_far_cam.vfov = 14f32.to_radians();
    frame.render_once(&far_gpu, &quai_far_cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let (quai_hits, quai_upper) = read_spire_hits(device, queue, frame, 3);
    assert!(
        quai_hits >= 5 && quai_upper >= 2,
        "quai ~260 m L3 view missed 96 m fleche silhouette (hits={quai_hits}, upper_needle={quai_upper}, drawn={:?})",
        frame.far_raster_reading()
    );
}

fn mean_luma(rgba: &[u8]) -> f32 {
    let px = (rgba.len() / 4).max(1) as f32;
    let sum: f32 = rgba
        .chunks_exact(4)
        .map(|p| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]))
        .sum();
    sum / px
}

fn sync_world(gpu: &mut GpuWorld, world: &World, label: &str) {
    let mut synced = false;
    for _ in 0..128 {
        if sync_now(gpu, world)
            .expect("notre-dame mirror fits")
            .pending_chunks
            == 0
        {
            synced = true;
            break;
        }
    }
    assert!(
        synced,
        "{label}: GpuWorld mirror sync did not converge within 128 steps"
    );
}

fn verify_forest_dormer_shafts(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    s: &svet_render::RenderSettings,
    source: &notre_dame::NotreDameSource,
) {
    let world = World::generate(
        ChunkExtent::new(ATTIC_EXTENT.0, ATTIC_EXTENT.1),
        source,
        &notre_dame::materials(),
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    let forest = source.shot("forest").expect("forest shot exists");
    gpu.set_focus(VoxelCoord(forest.eye));
    sync_world(&mut gpu, &world, "attic");

    frame.reset_history();
    frame.reset_exposure();

    // Slant afternoon South-West sun (`15:00`, ~30 deg elevation) beaming through the South
    // attic dormer lucarnes (`x = 477, 647`) diagonally across dark oak rafters and catwalk.
    let clock = flythrough::daylight::Clock {
        minutes: 15.0 * 60.0,
        ..flythrough::daylight::Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (notre_dame::SEINE_WATER_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    let afternoon_sky = media.on(clock.sky(notre_dame::PARVIS_Z as f32));
    frame.set_sky(Some(afternoon_sky));
    frame.set_dt(1.0 / 60.0);

    support::bake_around(&mut gpu, frame, &world, forest.eye, 0, 8);

    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let cam = flythrough::camera_looking_at(center(forest.eye), center(forest.target));
    for _ in 0..2 {
        frame.render_once(&gpu, &cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
    let info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));
    let [ow, oh] = frame.output_size();
    let [iw, ih] = frame.internal_size();

    let mut lumas: Vec<f32> = rgba
        .chunks_exact(4)
        .map(|p| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]))
        .collect();
    lumas.sort_by(f32::total_cmp);
    let n = lumas.len();
    let p50 = lumas[n / 2];
    let p98 = lumas[(n * 98) / 100];
    let dark_oak_px = rgba
        .chunks_exact(4)
        .filter(|p| {
            let l = 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]);
            l < 85.0 && p[0] >= p[2]
        })
        .count();
    let sunlit_shaft_px = rgba
        .chunks_exact(4)
        .filter(|p| {
            let l = 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]);
            l > (p50 * 2.0 + 25.0).max(70.0)
        })
        .count();
    let sky_haze_px = rgba
        .chunks_exact(4)
        .enumerate()
        .filter(|&(idx, p)| {
            let ox = idx % ow as usize;
            let oy = idx / ow as usize;
            let ix = (ox * iw as usize) / ow as usize;
            let iy = (oy * ih as usize) / oh as usize;
            let hi = iy * iw as usize + ix;
            let hit = (info[hi][3] & 1) != 0;
            hit && p[2] > p[0].saturating_add(25) && p[2] > 140
        })
        .count();

    assert!(
        dark_oak_px > 4000,
        "forest shot missing shadowed dark oak rafters under enclosed roof (dark_oak_px={dark_oak_px}, p50={p50:.1}, p98={p98:.1})"
    );
    assert!(
        sunlit_shaft_px > 40 && p98 > p50 * 2.0 + 20.0,
        "forest shot missing dormer lucarne sunlit shafts across dark oak trusses (shaft_px={sunlit_shaft_px}, p50={p50:.1}, p98={p98:.1})"
    );
    assert!(
        sky_haze_px < n / 12,
        "enclosed lead roof leaked unshadowed sky haze indoors (sky_haze_px={sky_haze_px}/{n}, p50={p50:.1}, p98={p98:.1})"
    );
}

/// Phase 6 Done-when: settles the upper North West Tower (`TOWERS_EXTENT`) through the live
/// `BakeQueue` at `notre-dame`'s default `r_full = 32` (`r_lod = 34`), asserting `pool_full == 0`,
/// `drain_waiting == 0`, `unbaked == 0` (`q.empty()`), and `0` pitch-black unlit stone pixels on
/// the sunlit West Tower facade under afternoon daylight.
fn verify_west_towers_settled_bake_headroom(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    s: &svet_render::RenderSettings,
    source: &notre_dame::NotreDameSource,
) {
    let world = World::generate(
        ChunkExtent::new(TOWERS_EXTENT.0, TOWERS_EXTENT.1),
        source,
        &notre_dame::materials(),
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let cam = flythrough::camera_looking_at(center([-240, 260, 1340]), center([16, 260, 1340]));
    gpu.set_focus(VoxelCoord([16, 260, 1340]));
    sync_world(&mut gpu, &world, "west-towers");

    frame.reset_history();
    frame.reset_exposure();
    let clock = flythrough::daylight::Clock {
        minutes: 15.5 * 60.0,
        ..flythrough::daylight::Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (notre_dame::SEINE_WATER_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    let afternoon_sky = media.on(clock.sky(notre_dame::PARVIS_Z as f32));
    frame.set_sky(Some(afternoon_sky));
    frame.set_dt(1.0 / 60.0);

    let bake_cfg = BakeSettings {
        round: 64,
        brick_samples: 4,
        ..BakeSettings::default()
    };
    frame
        .light_mut()
        .start_bake_queue(&gpu, bake_cfg, Slice::flat(500.0));
    frame.light_mut().set_bake_coarse(0, 0);

    let [w, h] = frame.output_size();
    let half_angle = svet_render::internals::view_half_angle(cam.vfov, w as f32 / h as f32);
    let view = QueueView {
        eye: cam.position.to_array(),
        forward: cam.basis().0.to_array(),
        resident: None,
        samples: None,
        hold: None,
        half_angle,
        frustum: None,
        full_radius: Some(s.build.residency.r_full),
        lod_radius: Some(s.build.residency.r_lod),
        focal_px: None,
    };

    let mut last_stats = svet_render::bake::QueueStats::default();
    let mut settled = false;
    for _ in 0..128 {
        last_stats = frame
            .light_mut()
            .bake_queue_step(&mut gpu, &world, &view)
            .expect("west-towers bake queue runs")
            .expect("west-towers bake queue step");
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        if frame
            .light()
            .bake_queue()
            .expect("bake queue started")
            .empty()
        {
            settled = true;
            break;
        }
    }
    assert!(
        settled,
        "west-towers BakeQueue did not settle within 128 steps (stats={last_stats:?})"
    );
    assert!(
        last_stats.baked > 0,
        "west-towers BakeQueue baked 0 chunks (stats={last_stats:?})"
    );
    assert_eq!(
        last_stats.pool_full, 0,
        "west-towers BakeQueue exhausted store pool (pool_full={})",
        last_stats.pool_full
    );
    assert_eq!(
        last_stats.drain_waiting, 0,
        "west-towers BakeQueue left in-view chunks waiting (drain_waiting={})",
        last_stats.drain_waiting
    );
    assert_eq!(
        last_stats.depth, 0,
        "west-towers BakeQueue left unbaked chunks in depth (depth={})",
        last_stats.depth
    );
    assert_eq!(
        last_stats.jobs, 0,
        "west-towers BakeQueue left open jobs (jobs={})",
        last_stats.jobs
    );

    frame.render_once(&gpu, &cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
    let pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    let info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));

    let [iw, ih] = s.scale.internal([OUT_W, OUT_H]);
    let sx = (OUT_W / iw.max(1)).max(1) as usize;
    let sy = (OUT_H / ih.max(1)).max(1) as usize;
    let mut outer_stone_hits = 0usize;
    let mut black_stone_hits = 0usize;
    let mut stone_luma_sum = 0.0f32;
    for iy in 0..ih as usize {
        for ix in 0..iw as usize {
            let hi = iy * iw as usize + ix;
            let found = (info[hi][3] & 1) != 0;
            let p = pos[hi];
            // Sunlit outer West limestone face of the upper North Tower (`x < 10`, excluding
            // recessed dark slate belfry louvers inside `x >= 10` and edge grazing hits).
            if found
                && p[0] < 10.0
                && (144.0..380.0).contains(&p[1])
                && (1288.0..1372.0).contains(&p[2])
            {
                let ox = (ix * sx).min(OUT_W as usize - 1);
                let oy = (iy * sy).min(OUT_H as usize - 1);
                let pi = (oy * OUT_W as usize + ox) * 4;
                let luma = 0.2126 * f32::from(rgba[pi])
                    + 0.7152 * f32::from(rgba[pi + 1])
                    + 0.0722 * f32::from(rgba[pi + 2]);
                outer_stone_hits += 1;
                stone_luma_sum += luma;
                if luma < 20.0 {
                    black_stone_hits += 1;
                }
            }
        }
    }
    let mean_stone_luma = stone_luma_sum / outer_stone_hits.max(1) as f32;
    assert!(
        outer_stone_hits >= 150 && mean_stone_luma > 65.0,
        "west-towers view missed sunlit outer North Tower limestone (hits={outer_stone_hits}, mean_luma={mean_stone_luma:.1})"
    );
    assert_eq!(
        black_stone_hits, 0,
        "settled west-towers view had {black_stone_hits}/{outer_stone_hits} pitch-black unlit stone tower pixels (mean_luma={mean_stone_luma:.1})"
    );
    drop(gpu);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
}

/// Phase 1 (`Plan 0179`, `ADR-0131`): verifies noon south sun through `south-rose` projects
/// multi-hue RGB patches (`R > 2.0 * B` on ruby petals, `B > 2.0 * R` on sapphire medallions)
/// onto the Crossing/South Transept stone floor, while sunless `north-rose` under the same
/// noon south sun bakes `B > 1.8 * R` cobalt sky bleed onto north-transept stone reveals.
#[test]
fn south_rose_rgb_projection_and_north_rose_cobalt_bleed() {
    let s = notre_dame_render_settings();
    let source = notre_dame::NotreDameSource::standalone(1);
    let table = notre_dame::materials();
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);

    // Exact 12:00 noon equinox sun: 45 deg due south (`direction = [0, -0.707, +0.707]`),
    // beaming straight through the `12.9 m` South Rose onto the Crossing floor while leaving
    // the North Rose 100% sunless (diffuse northern sky only).
    let noon = flythrough::daylight::Clock {
        minutes: 12.0 * 60.0,
        ..flythrough::daylight::Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (notre_dame::SEINE_WATER_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    let noon_sky = media.on(noon.sky(notre_dame::PARVIS_Z as f32));

    // 1. `south-rose` direct noon RGB projection onto the limestone Crossing/South Transept floor.
    let south_world = World::generate(
        ChunkExtent::new(SOUTH_ROSE_EXTENT.0, SOUTH_ROSE_EXTENT.1),
        &source,
        &table,
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);
    let south_pool =
        flythrough::level_pool_units(&south_world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(south_pool) else {
        return;
    };
    let output = [OUT_W, OUT_H];
    let mut frame = Frame::with_sizes(&device, &queue, s.scale.internal(output), output);

    let south_cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(south_pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(south_world.extent()))
    };
    let mut south_gpu = GpuWorld::with_config(&device, &queue, south_cfg);
    south_gpu.set_focus(VoxelCoord([1416, -240, 180]));
    sync_world(&mut south_gpu, &south_world, "south-rose");

    frame.apply_settings(&s);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(s.fsr2));
    frame.set_far_field(false, [f32::MAX; 6]);
    frame.set_sky(Some(noon_sky));
    frame.set_dt(1.0 / 60.0);
    frame.reset_history();
    frame.reset_exposure();

    // Look down onto the Crossing / South Transept limestone floor (`y in [-160, +100], z = 0`)
    // where the 45 deg noon south sun projects the `12.9 m` South Rose ruby petals & sapphire
    // medallions. Disable live open-boundary sky rays on this bounded slice (missing Nave/Choir
    // chunks would otherwise leak fake outdoor sky) and hold daylight exposure so 80% shadowed
    // floor does not drive AutoExposure into white-shoulder highlight desaturation.
    let south_shot = source.shot("south-rose").expect("south-rose shot exists");
    assert_eq!(source.material(south_shot.eye), svet_world::AIR);
    frame.set_lighting(svet_render::settings::Lighting {
        exposure: Exposure::Manual(0.25),
        ..s.lighting
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let floor_cam =
        flythrough::camera_looking_at(center([1416, -150, 200]), center([1416, -28, 0]));
    frame.render_once(&south_gpu, &floor_cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let floor_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let floor_pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let floor_info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));

    let [iw, ih] = frame.internal_size();
    let sx = (OUT_W / iw.max(1)).max(1) as usize;
    let sy = (OUT_H / ih.max(1)).max(1) as usize;
    let lin = |u: u8| (f32::from(u) / 255.0).powf(2.2);
    let mut ruby_floor_px = 0usize;
    let mut sapphire_floor_px = 0usize;
    let mut total_floor_px = 0usize;
    let mut best_rb = (0.0f32, [0u8; 3], [0.0f32; 3]);
    let mut best_br = (0.0f32, [0u8; 3], [0.0f32; 3]);
    for iy in 0..ih as usize {
        for ix in 0..iw as usize {
            let hi = iy * iw as usize + ix;
            let found = (floor_info[hi][3] & 1) != 0;
            let p = floor_pos[hi];
            // Include both the `z = 0` South Transept marble floor and the `z = 6..18` stepped
            // Crossing Sanctuary marble platform (`Plan 0223 Phase 2`), below the `z = 36..40` altar mensa.
            if found
                && (-2.5..=19.5).contains(&p[2])
                && (1284.0..1548.0).contains(&p[0])
                && (-180.0..120.0).contains(&p[1])
            {
                let ox = (ix * sx).min(OUT_W as usize - 1);
                let oy = (iy * sy).min(OUT_H as usize - 1);
                let pi = (oy * OUT_W as usize + ox) * 4;
                let (r, g, b) = (floor_rgba[pi], floor_rgba[pi + 1], floor_rgba[pi + 2]);
                let (rl, bl) = (lin(r), lin(b));
                total_floor_px += 1;
                if r >= 40 {
                    let rb = rl / bl.max(1e-4);
                    if rb > best_rb.0 {
                        best_rb = (rb, [r, g, b], [p[0], p[1], p[2]]);
                    }
                    if rl > 2.0 * bl {
                        ruby_floor_px += 1;
                    }
                }
                if b >= 40 {
                    let br = bl / rl.max(1e-4);
                    if br > best_br.0 {
                        best_br = (br, [r, g, b], [p[0], p[1], p[2]]);
                    }
                    if bl > 2.0 * rl {
                        sapphire_floor_px += 1;
                    }
                }
            }
        }
    }
    assert!(
        total_floor_px >= 200 && ruby_floor_px >= 12 && sapphire_floor_px >= 12,
        "noon south sun through south-rose missed multi-hue RGB floor patches (total={total_floor_px}, ruby[R_lin>2B_lin]={ruby_floor_px}, sapphire[B_lin>2R_lin]={sapphire_floor_px}, best_rb={best_rb:?}, best_br={best_br:?})"
    );
    drop(south_gpu);
    drop(south_world);

    verify_north_rose_cobalt_bleed(&device, &queue, &mut frame, &s, &source, &table, noon_sky);
}

fn verify_north_rose_cobalt_bleed(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    s: &svet_render::RenderSettings,
    source: &notre_dame::NotreDameSource,
    table: &svet_world::MaterialTable,
    noon_sky: svet_render::sky::Sky,
) {
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let [iw, ih] = frame.internal_size();
    let sx = (OUT_W / iw.max(1)).max(1) as usize;
    let sy = (OUT_H / ih.max(1)).max(1) as usize;

    // 2. Sunless `north-rose` cobalt sky bleed baked onto north-transept stone reveals (`ADR-0131`).
    frame.set_lighting(s.lighting);
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks::default());
    let north_world = World::generate(
        ChunkExtent::new(NORTH_ROSE_EXTENT.0, NORTH_ROSE_EXTENT.1),
        source,
        table,
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);
    let north_pool =
        flythrough::level_pool_units(&north_world) * svet_render::internals::UNIT_BYTES;
    let north_cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(north_pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(north_world.extent()))
    };
    let mut north_gpu = GpuWorld::with_config(device, queue, north_cfg);
    let north_shot = source.shot("north-rose").expect("north-rose shot exists");
    north_gpu.set_focus(VoxelCoord(north_shot.eye));
    sync_world(&mut north_gpu, &north_world, "north-rose");

    frame.reset_history();
    frame.reset_exposure();
    frame.set_sky(Some(noon_sky));

    // Bake the North Rose & north-transept stone reveal chunks under noon south sun (zero direct
    // sun on North Rose) so `TINT_WORD` records directional cobalt sky bleed onto reveals.
    let reveal_ext = ChunkExtent::new([21, 7, 6], [24, 9, 9]);
    frame
        .light_mut()
        .bake_until(
            &mut north_gpu,
            &north_world,
            reveal_ext,
            &BakeSettings {
                brick_samples: 16,
                ..BakeSettings::default()
            },
            &mut |_| {},
        )
        .expect("north-rose reveal bake runs");
    let _ = device.poll(wgpu::PollType::wait_indefinitely());

    let mut cobalt_baked_bricks = 0usize;
    let mut max_baked_br = 0.0f32;
    for cz in 6..9 {
        for cy in 7..9 {
            for cx in 21..24 {
                let Some(block) = frame
                    .light()
                    .store()
                    .block_words(svet_world::ChunkCoord([cx, cy, cz]))
                else {
                    continue;
                };
                for &dir in &block[..512] {
                    if dir == 0 {
                        continue;
                    }
                    let run = (dir >> 11) as usize;
                    if run < svet_render::internals::BRICK_WORDS || run > block.len() {
                        continue;
                    }
                    let rec = &block[run - svet_render::internals::BRICK_WORDS..run];
                    if !svet_render::internals::record_sky_tint_baked(rec) {
                        continue;
                    }
                    for face in 0..6 {
                        let tint = svet_render::internals::record_sky_tint(rec, face);
                        if tint[2] > 0.5 && tint[2] > 1.8 * tint[0] {
                            cobalt_baked_bricks += 1;
                            max_baked_br = max_baked_br.max(tint[2] / tint[0].max(1e-4));
                            break;
                        }
                    }
                }
            }
        }
    }
    assert!(
        cobalt_baked_bricks >= 12,
        "sunless north-rose failed to bake B > 1.8 * R cobalt sky bleed onto north-transept stone reveals (bricks={cobalt_baked_bricks}, max_B/R={max_baked_br:.2})"
    );

    // Also verify `--shot north-rose` renders cobalt-tinted north-transept stone reveals.
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let north_cam =
        flythrough::camera_looking_at(center([1416, 360, 440]), center(north_shot.target));
    frame.render_once(&north_gpu, &north_cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let north_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
    let north_pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    let north_info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));

    let mut cobalt_reveal_px = 0usize;
    for iy in 0..ih as usize {
        for ix in 0..iw as usize {
            let hi = iy * iw as usize + ix;
            let found = (north_info[hi][3] & 1) != 0;
            let translucent = (north_info[hi][3] & 4) != 0;
            let p = north_pos[hi];
            // Opaque limestone reveal/mullion/surround masonry around the North Rose (`y in 496..522`).
            if found && !translucent && (496.0..522.0).contains(&p[1]) {
                let ox = (ix * sx).min(OUT_W as usize - 1);
                let oy = (iy * sy).min(OUT_H as usize - 1);
                let pi = (oy * OUT_W as usize + ox) * 4;
                let (r, b) = (north_rgba[pi], north_rgba[pi + 2]);
                if b >= 24 && f32::from(b) > 1.8 * f32::from(r) {
                    cobalt_reveal_px += 1;
                }
            }
        }
    }
    assert!(
        cobalt_reveal_px >= 10,
        "north-rose rendered frame missed B > 1.8 * R cobalt sky bleed on north-transept stone reveals (px={cobalt_reveal_px})"
    );
}

/// Phase 2 (`Plan 0179`): verifies emissive `nd-candle-flame` wax-flame rows on chandeliers,
/// votive racks and High Altar candlesticks illuminate `choir` with warm golden light at
/// `--time 22:00` night (zero sunlight).
#[test]
fn choir_candlelit_night_22_00() {
    let s = notre_dame_render_settings();
    let source = notre_dame::NotreDameSource::standalone(1);
    let table = notre_dame::materials();
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let choir_world = World::generate(
        ChunkExtent::new(CHOIR_NIGHT_EXTENT.0, CHOIR_NIGHT_EXTENT.1),
        &source,
        &table,
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);
    let pool = flythrough::level_pool_units(&choir_world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool) else {
        return;
    };
    let output = [OUT_W, OUT_H];
    let mut frame = Frame::with_sizes(&device, &queue, s.scale.internal(output), output);

    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(choir_world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([2100, 34, 48]));
    sync_world(&mut gpu, &choir_world, "choir-night");

    frame.apply_settings(&s);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(s.fsr2));
    frame.set_far_field(false, [f32::MAX; 6]);
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let night = flythrough::daylight::Clock {
        minutes: 22.0 * 60.0,
        ..flythrough::daylight::Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (notre_dame::SEINE_WATER_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    frame.set_sky(Some(media.on(night.sky(notre_dame::PARVIS_Z as f32))));
    frame.set_dt(1.0 / 60.0);
    frame.reset_history();
    frame.reset_exposure();

    // Bake the Choir sanctuary chunks so chandelier, votive and High Altar wax flames light
    // the surrounding oak stalls, limestone floor and marble Pieta via `bake::Store`.
    frame
        .light_mut()
        .bake_until(
            &mut gpu,
            &choir_world,
            ChunkExtent::new([32, -1, 0], [35, 2, 2]),
            &BakeSettings {
                brick_samples: 8,
                ..BakeSettings::default()
            },
            &mut |_| {},
        )
        .expect("choir night bake runs");
    let _ = device.poll(wgpu::PollType::wait_indefinitely());

    let choir_cam = flythrough::camera_looking_at(center([2000, 30, 52]), center([2160, 34, 48]));
    for _ in 0..2 {
        frame.render_once(&gpu, &choir_cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let luma = mean_luma(&rgba);
    let warm_candle_px = rgba
        .chunks_exact(4)
        .filter(|p| p[0] >= 40 && p[0] > p[2].saturating_add(12))
        .count();
    assert!(
        luma > 10.0 && warm_candle_px >= 120,
        "choir at --time 22:00 missing warm candlelit illumination (luma={luma:.1}, warm_px={warm_candle_px})"
    );
}

fn notre_dame_render_settings() -> svet_render::RenderSettings {
    let argv = [
        "--source",
        "notre-dame",
        "--shot",
        "parvis",
        "--profile",
        "floor",
    ]
    .map(String::from);
    let mut s = flythrough::cli::parse_args_from(argv)
        .expect("notre-dame flags parse")
        .render_settings();
    assert_eq!(
        s.build.residency.r_full, 32,
        "notre-dame default r_full must be 32"
    );
    assert_eq!(
        s.build.residency.r_lod, 34,
        "notre-dame default r_lod must be 34"
    );
    assert_eq!(
        s.probe_spacing, 32,
        "notre-dame default probe_spacing must be 32 (1.60 m at 5 cm)"
    );
    assert_eq!(
        s.lighting.lamp_reach, 480.0,
        "notre-dame default lamp_reach must be 480.0 (24.0 m at 5 cm)"
    );
    let Exposure::Auto(auto) = s.lighting.exposure else {
        panic!("notre-dame starts under auto exposure");
    };
    s.lighting.exposure = Exposure::Auto(AutoExposure {
        min: auto.min,
        max: auto.max,
        ..AutoExposure::instant()
    });
    s
}

/// Phase 6 (`Plan 0178`): verifies settled upper North West Tower `BakeQueue` headroom
/// (`pool_full == 0`, `drain_waiting == 0`, `unbaked == 0`, zero pitch-black sunlit tower stone)
/// and `96 m` crossing *fleche* silhouette hits from `parvis` (`near`, L0) and `quai` (`~260 m`,
/// clip level 3).
#[test]
fn west_towers_bake_headroom_and_fleche_silhouette() {
    let s = notre_dame_render_settings();
    let source = notre_dame::NotreDameSource::standalone(1);
    let Some((device, queue)) = software_device(s.build.mirror_budget_bytes) else {
        return;
    };
    let output = [OUT_W, OUT_H];
    let mut frame = Frame::with_sizes(&device, &queue, s.scale.internal(output), output);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(s.fsr2));
    frame.apply_settings(&s);

    verify_west_towers_settled_bake_headroom(&device, &queue, &mut frame, &s, &source);
    verify_fleche_silhouette_from_quai_l3_and_parvis_near(&device, &queue, &mut frame, &s, &source);
}

#[test]
fn parvis_nave_and_forest_render_daylight_shafts_and_enclosed_attic() {
    let s = notre_dame_render_settings();

    let source = notre_dame::NotreDameSource::standalone(1);
    let world = World::generate(
        ChunkExtent::new(EXTENT.0, EXTENT.1),
        &source,
        &notre_dame::materials(),
    )
    .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0); // 20 / 400 = 0.05 m exact

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool) else {
        return;
    };

    let cfg = GpuWorldConfig {
        budget_bytes: s.build.mirror_budget_bytes.max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    let parvis = source.shot("parvis").expect("parvis shot exists");
    let nave = source.shot("nave").expect("nave shot exists");
    gpu.set_focus(VoxelCoord(nave.eye));
    sync_world(&mut gpu, &world, "parvis/nave");

    let output = [OUT_W, OUT_H];
    let mut frame = Frame::with_sizes(&device, &queue, s.scale.internal(output), output);
    frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(s.fsr2));
    frame.apply_settings(&s);

    // Afternoon West-Southwest sun shining onto the West Front AND directly through the open
    // `12.9 m` West Rose Window and South Clerestory bar tracery into the enclosed `33 m` Nave.
    let clock = flythrough::daylight::Clock {
        minutes: 15.5 * 60.0,
        ..flythrough::daylight::Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (notre_dame::SEINE_WATER_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    let afternoon_sky = media.on(clock.sky(notre_dame::PARVIS_Z as f32));
    frame.set_sky(Some(afternoon_sky));
    frame.set_dt(1.0 / 60.0);

    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);

    // 1. Render `parvis`: sunlit West Front portals, Gallery of Kings and 12.9 m West Rose.
    let parvis_cam = flythrough::camera_looking_at(center(parvis.eye), center(parvis.target));
    frame.render_once(&gpu, &parvis_cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let parvis_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let parvis_luma = mean_luma(&parvis_rgba);
    let parvis_warm_stone = parvis_rgba
        .chunks_exact(4)
        .filter(|p| p[0] > 70 && p[0] >= p[2] && p[1] > 60)
        .count();
    assert!(
        parvis_luma > 35.0 && parvis_warm_stone > 600,
        "parvis shot failed to render sunlit West Front masonry (luma={parvis_luma:.1}, stone_px={parvis_warm_stone})"
    );

    optics::verify_west_glass_optics_and_gallery_debanding(
        &device, &queue, &mut frame, &mut gpu, &world, &s,
    );

    // 2. Render `nave` interior: verify bright daylight entering open bar-tracery apertures
    // AND illuminated interior limestone masonry under the sealed `33 m` vault roof.
    frame.set_lights(&flythrough::notre_dame::interior_lights(
        afternoon_sky.sun.direction[2],
    ));
    frame.reset_history();
    frame.reset_exposure();
    support::bake_around(&mut gpu, &mut frame, &world, nave.eye, 0, 8);

    let nave_clerestory_cam =
        flythrough::camera_looking_at(center(nave.eye), center([580, 120, 480]));
    for _ in 0..2 {
        frame.render_once(&gpu, &nave_clerestory_cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let clerestory_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    let nave_rose_cam = flythrough::camera_looking_at(center(nave.eye), center([20, 0, 490]));
    frame.render_once(&gpu, &nave_rose_cam, &LightSettings::default());
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let rose_rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    let bright_aperture_px = |img: &[u8]| {
        img.chunks_exact(4)
            .filter(|p| u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2]) > 420)
            .count()
    };
    let lit_masonry_px = |img: &[u8]| {
        img.chunks_exact(4)
            .filter(|p| {
                let sum = u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2]);
                (45..=400).contains(&sum)
            })
            .count()
    };

    let clerestory_bright = bright_aperture_px(&clerestory_rgba);
    let clerestory_stone = lit_masonry_px(&clerestory_rgba);
    let rose_bright = bright_aperture_px(&rose_rgba);
    let rose_stone = lit_masonry_px(&rose_rgba);

    assert!(
        clerestory_bright > 80 && clerestory_stone > 1500,
        "nave clerestory view missing daylight through lancet tracery or lit vault stone (bright={clerestory_bright}, stone={clerestory_stone})"
    );
    assert!(
        rose_bright > 120 && rose_stone > 1500,
        "nave rose view missing daylight through 12.9 m West Rose tracery or lit nave stone (bright={rose_bright}, stone={rose_stone})"
    );

    // 3. Render `--shot forest` inside the lead-roofed attic under slant afternoon sun.
    frame.set_lights(&[]);
    drop(gpu);
    drop(world);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    verify_forest_dormer_shafts(&device, &queue, &mut frame, &s, &source);
}

/// Plan 0224 Phase 2 Done-when: at `--time 14:00` (`--shot nave`, headlamp off), settled `33 m`
/// sexpartite vault web pixels (`z > 560`) render warm creamy-blonde limestone
/// (`mean_luma >= 0.28 * lower_pier_mean_luma` and `mean_luma > 28.0 / 255.0`), `0`
/// `interior_lights` sit inside solid voxels, and `--source notre-dame` defaults report
/// `probe_spacing == 32` and `lamp_reach == 480.0` without affecting `10 cm` scenes.
#[test]
fn daytime_14_00_nave_illuminates_pale_blonde_33m_sexpartite_vaults() {
    let s = notre_dame_render_settings();
    optics::verify_daytime_14_00_nave_vault_bounce(&s);
}

/// Plan 0224 Phase 3 Done-when (a) & (b) interior: `2050 K` golden-amber linear chromaticity on
/// `CHANDELIER_COLOR`, `nd-candle-flame` and `nd-uplight-amber`, and at `--time 20:30` and
/// `22:00` (`--lamp off`) settled `--shot nave` illuminates engaged colonnette shafts
/// (`z in 240..480`) and `33 m` sexpartite vaults (`z > 560`) with golden-amber light.
#[test]
fn evening_20_30_and_22_00_nave_uplights_warm_colonnettes_and_33m_vaults() {
    let s = notre_dame_render_settings();
    optics::verify_evening_nave_2050k_uplights(&s);
}

/// Plan 0224 Phase 3 Done-when (b) exterior & (c): at `--time 12:00` noon
/// `Frame::emission_scale(rows.facade_flood) == 0.0`, while at `--time 20:30` and `22:00`
/// (`--lamp off`) settled `--shot parvis` illuminates West Facade masonry with `2200 K`
/// Parisian floodlights.
#[test]
fn evening_20_30_and_22_00_parvis_floodlights_and_noon_scale_zero() {
    let s = notre_dame_render_settings();
    optics::verify_evening_parvis_floodlights_and_noon_zero(&s);
}
