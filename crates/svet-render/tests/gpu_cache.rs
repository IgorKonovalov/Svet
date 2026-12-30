//! GPU integration tests for `svet_render::ShaderCache`, `Frame::prepare_startup` and pipeline
//! creation counters (Plan 0212 Phases 1-2, ADR-0150).

use std::sync::Arc;
use svet_render::glam::Vec3;
use svet_render::loading::LoadingScreen;
use svet_render::sky::{Body, Sky};
use svet_render::test_support::{any_adapter, device_on, device_on_uncached};
use svet_render::{
    CacheStatus, Camera, Clouds, ColdReason, DirectedStrike, Frame, FrameWarmup, GpuWorld,
    GpuWorldConfig, HudOverlay, Light, LightSettings, MirrorWindow, Presenter, Profile,
    RenderSettings, ShaderCache, Weather, WeatherState, debug, wgpu,
};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ClipChunk, ClipCoord};
use svet_world::{
    AIR, ChunkCoord, ChunkExtent, LiquidOptics, MacroSurface, Material, MaterialFlags, MaterialId,
    MaterialTable, UniformSource, World, WorldSource,
};

const MAGIC: &[u8; 8] = b"SVETPC01";
const HEADER_BYTES: usize = 36;

/// Cold `ShaderCache::open(..., None)` -> `Frame::new` -> `bytes()` emits a valid 36-byte-header
/// `SVETPC01` envelope (`> 36 B` when `Features::PIPELINE_CACHE` is supported); warm
/// `open(..., Some(&bytes))` returns `CacheStatus::Warm`; truncated, bit-flipped, wrong-magic
/// and wrong-key slices return `Cold(Envelope | Key)` without panicking and still emit fresh
/// valid `bytes()`; `Drop` detaches the device entry from `PIPELINE_CACHES`; and compute +
/// render pipeline creation counters increment on every pipeline created.
#[test]
fn shader_cache_round_trips_validates_corrupt_bytes_and_counts_pipelines() {
    let Some(adapter) = any_adapter() else {
        return;
    };
    let wanted = ShaderCache::wanted_features(&adapter);
    let supported = adapter.features().contains(wgpu::Features::PIPELINE_CACHE)
        && wgpu::util::pipeline_cache_key(&adapter.get_info()).is_some();

    let (device, queue) = device_on_uncached(&adapter, 16 << 20, wanted);
    let cold = ShaderCache::open(&adapter, &device, None);
    if !supported {
        assert_eq!(cold.status(), CacheStatus::Cold(ColdReason::Unsupported));
        assert_eq!(cold.bytes(), None);
        assert_eq!(ShaderCache::file_key(&adapter), None);
        return;
    }

    assert!(
        ShaderCache::file_key(&adapter).is_some(),
        "adapter with PIPELINE_CACHE must produce a file_key"
    );
    assert_eq!(cold.status(), CacheStatus::Cold(ColdReason::NoBytes));

    let compute_before = debug::compute_pipelines_created();
    let render_before = debug::render_pipelines_created();
    let _frame = Frame::new(&device, &queue, 64, 48);
    let _presenter = Presenter::new(&device, wgpu::TextureFormat::Rgba8Unorm);
    let _hud = HudOverlay::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm, 1);
    let _loading = LoadingScreen::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm, 1);
    let compute_delta = debug::compute_pipelines_created() - compute_before;
    let render_delta = debug::render_pipelines_created() - render_before;
    assert!(
        compute_delta > 0,
        "Frame::new must increment compute_pipelines_created"
    );
    assert!(
        render_delta >= 4,
        "Presenter + HudOverlay + LoadingScreen (which owns a HudOverlay) must increment render_pipelines_created (got {render_delta})"
    );

    let bytes = cold
        .bytes()
        .expect("cold cache after Frame::new emits envelope bytes");
    assert!(
        bytes.len() > HEADER_BYTES,
        "envelope must exceed 36-byte header (got {} B)",
        bytes.len()
    );
    assert_eq!(&bytes[0..8], MAGIC);

    // Dropping `ShaderCache` detaches its device entry from `PIPELINE_CACHES`.
    drop(cold);
    assert_eq!(
        debug::pipeline_cache_data(&device),
        None,
        "ShaderCache::drop must detach its device entry"
    );

    // Warm open on a fresh device accepts the envelope bytes.
    let (device_warm, queue_warm) = device_on_uncached(&adapter, 16 << 20, wanted);
    let warm = ShaderCache::open(&adapter, &device_warm, Some(&bytes));
    assert_eq!(warm.status(), CacheStatus::Warm);
    let _frame_warm = Frame::new(&device_warm, &queue_warm, 64, 48);
    let warm_bytes = warm.bytes().expect("warm cache still emits valid bytes");
    assert!(warm_bytes.len() > HEADER_BYTES);
    assert_eq!(&warm_bytes[0..8], MAGIC);
    drop(warm);
    assert_eq!(debug::pipeline_cache_data(&device_warm), None);

    // Corrupt inputs: truncated, bit-flipped payload, wrong magic, wrong key.
    let truncated = bytes[..HEADER_BYTES + 1].to_vec();
    let mut bit_flipped = bytes.clone();
    let last = bit_flipped.len() - 1;
    bit_flipped[last] ^= 0x80;
    let mut wrong_magic = bytes.clone();
    wrong_magic[0] = b'X';
    let mut wrong_key = bytes.clone();
    wrong_key[12] ^= 0x01;

    let cases: [(&str, &[u8], ColdReason); 4] = [
        ("truncated", &truncated, ColdReason::Envelope),
        ("bit-flipped", &bit_flipped, ColdReason::Envelope),
        ("wrong-magic", &wrong_magic, ColdReason::Envelope),
        ("wrong-key", &wrong_key, ColdReason::Key),
    ];
    for (name, bad_slice, expected_reason) in cases {
        let (dev, _q) = device_on_uncached(&adapter, 16 << 20, wanted);
        let cache = ShaderCache::open(&adapter, &dev, Some(bad_slice));
        assert_eq!(
            cache.status(),
            CacheStatus::Cold(expected_reason),
            "{name} must fall back cleanly to Cold({expected_reason:?})"
        );
        let _p = Presenter::new(&dev, wgpu::TextureFormat::Rgba8Unorm);
        let fresh = cache
            .bytes()
            .unwrap_or_else(|| panic!("{name}: recovered cache must still emit fresh bytes"));
        assert!(fresh.len() > HEADER_BYTES);
        assert_eq!(&fresh[0..8], MAGIC);
        drop(cache);
        assert_eq!(debug::pipeline_cache_data(&dev), None);
    }
}

struct SkirtSource {
    rock: MaterialId,
    water: MaterialId,
}

impl WorldSource for SkirtSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        if coord.0[2] < 0 {
            for slot in 0..CHUNK_BRICKS {
                out.set_brick(slot, Brick::Uniform(self.rock));
            }
        } else if coord.0 == [0, 0, 0] {
            for slot in 0..CHUNK_BRICKS {
                if brick_of_slot(slot)[2] == 0 {
                    out.set_brick(slot, Brick::Uniform(self.water));
                }
            }
        }
    }

    fn macro_surface(&self, _xy: [i32; 2], _cell_voxels: i32) -> Option<MacroSurface> {
        Some(MacroSurface {
            solid_z: 0,
            material: self.rock,
            liquid: Some((8, self.water)),
        })
    }
}

fn sync_world(device: &wgpu::Device, queue: &wgpu::Queue, gpu: &mut GpuWorld, world: &World) {
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("mirror sync");
    queue.submit([enc.finish()]);
}

fn render_two_frames(frame: &mut Frame, gpu: &GpuWorld, cam: &Camera, light: &LightSettings) {
    for _ in 0..2 {
        frame.render_once(gpu, cam, light);
    }
}

fn sun_sky() -> Sky {
    let sun = Vec3::new(0.4, 0.3, 0.86).normalize().to_array();
    let moon = sun.map(|c| -c);
    Sky::new(Body::sun(sun), Body::moon(moon))
}

/// On a dry, sky-less `cave`-equivalent rig (`far_field = false, sky = false, clouds = false,
/// has_liquid = false, weather = false`), `Frame::prepare_startup` compiles `0` sky, cloud,
/// liquid, water-wave, weather or far-field pipelines, and Frame 0 + Frame 1 compile `(0, 0)`
/// additional pipelines.
#[test]
fn prepare_startup_cave_compiles_zero_unused_and_zero_frame0_pipelines() {
    let Some(adapter) = any_adapter() else {
        return;
    };
    let (device, queue) = device_on(&adapter, 16 << 20, wgpu::Features::empty());
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(rock),
        &table,
    );
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: 16 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    sync_world(&device, &queue, &mut gpu, &world);

    let mut frame = Frame::with_sizes(&device, &queue, [64, 48], [64, 48]);
    let settings = RenderSettings::profile(Profile::Floor);
    frame.apply_settings(&settings);
    let warmup = FrameWarmup {
        entities: true,
        ..FrameWarmup::default()
    };
    frame.prepare_startup(warmup, 2);

    let labels: Vec<&'static str> = debug::pipeline_build_times(&frame)
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    for forbidden in [
        "sky ",
        "cloud ",
        "liquid",
        "water ",
        "fall map",
        "precip",
        "lightning",
        "far sun",
        "far raster",
        "far skirt",
    ] {
        assert!(
            !labels.iter().any(|l| l.starts_with(forbidden)),
            "dry sky-less cave must not compile {forbidden:?}, built: {labels:?}"
        );
    }

    let c0 = debug::compute_pipelines_created();
    let r0 = debug::render_pipelines_created();
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 32.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    render_two_frames(&mut frame, &gpu, &cam, &LightSettings::default());
    assert_eq!(
        (
            debug::compute_pipelines_created() - c0,
            debug::render_pipelines_created() - r0
        ),
        (0, 0),
        "cave Frame 0 + Frame 1 must compile (0, 0) lazy pipelines"
    );
}

/// Shared helper for `ruins`-equivalent (`Profile::Floor` / `Profile::Rich`, wet, sky, clouds,
/// far, skirt and `count_store`): verifies `(compute_pipelines_created(),
/// render_pipelines_created())` increases by `(0, 0)` across `drain_sun_terms` (`place_far`)
/// and Frame 0 + Frame 1 `Frame::render_once`.
fn assert_ruins_zero_frame0_compiles(profile: Profile) {
    let Some(adapter) = any_adapter() else {
        return;
    };
    let (device, queue) = device_on(&adapter, 16 << 20, wgpu::Features::empty());
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        albedo: [0.4, 0.38, 0.35],
        ..Material::named("rock")
    });
    let water = table.push(Material {
        albedo: [0.05, 0.14, 0.22],
        flags: MaterialFlags::TRANSLUCENT | MaterialFlags::LIQUID,
        liquid: Some(LiquidOptics::default()),
        ..Material::named("water")
    });
    let src = Arc::new(SkirtSource { rock, water });
    let world = World::generate(
        ChunkExtent::new([0, 0, -1], [1, 1, 1]),
        src.as_ref(),
        &table,
    )
    .with_macro_surface_source(src);
    let mut clip_chunk = Chunk::uniform(AIR);
    clip_chunk.set_brick(0, Brick::Uniform(rock));
    world.insert_clip(
        ClipCoord::new(1, [2, 0, 0]),
        Arc::new(ClipChunk::Cells(Box::new(clip_chunk))),
    );
    let mut boundary_chunk = Chunk::uniform(AIR);
    boundary_chunk.set_brick(0, Brick::Uniform(rock));
    world.insert_clip(
        ClipCoord::new(1, [1, 0, 0]),
        Arc::new(ClipChunk::Cells(Box::new(boundary_chunk))),
    );

    let switch_t = [128.0, 256.0, 512.0, 1024.0, 2048.0, 4096.0];
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: 16 << 20,
            clip_window: 4,
            clip_records: 256,
            clip_quads: 4096,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    gpu.set_far(3, switch_t);
    sync_world(&device, &queue, &mut gpu, &world);
    gpu.sync_far_skirt(&world, [32, 32]);

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 24.0),
        yaw: 0.0,
        pitch: -0.2,
        vfov: 1.0,
    };

    let mut frame = Frame::with_sizes(&device, &queue, [64, 48], [64, 48]);
    let settings = RenderSettings::profile(profile);
    frame.apply_settings(&settings);
    frame.set_sky(Some(sun_sky()));
    frame.set_clouds(Some(Clouds::default()));
    frame.set_far_field(true, switch_t);
    frame.light_mut().set_count_store(true);

    let warmup = FrameWarmup {
        entities: true,
        has_liquid: true,
        sky: true,
        clouds: true,
        far_field: true,
        far_skirt: true,
        froxels: true,
        weather: false,
        probes: false,
        count_store: true,
        steps_view: false,
    };
    frame.prepare_startup(warmup, 4);

    let c0 = debug::compute_pipelines_created();
    let r0 = debug::render_pipelines_created();
    let _ = frame.drain_sun_terms(&gpu, cam.position.to_array());
    render_two_frames(&mut frame, &gpu, &cam, &LightSettings::default());
    assert_eq!(
        (
            debug::compute_pipelines_created() - c0,
            debug::render_pipelines_created() - r0
        ),
        (0, 0),
        "ruins-equivalent {profile:?} must compile (0, 0) lazy pipelines across place_far and Frame 0..=1"
    );
}

#[test]
fn prepare_startup_ruins_floor_zero_frame0_compiles() {
    assert_ruins_zero_frame0_compiles(Profile::Floor);
}

#[test]
fn prepare_startup_ruins_rich_zero_frame0_compiles() {
    assert_ruins_zero_frame0_compiles(Profile::Rich);
}

/// Active-storm (rain + active lightning strike + clouds + sky) + bouncing-lamp rig compiles
/// `(0, 0)` pipelines across Frame 0 + Frame 1 after `prepare_startup`.
#[test]
fn prepare_startup_active_storm_and_bouncing_lamp_zero_frame0_compiles() {
    let Some(adapter) = any_adapter() else {
        return;
    };
    let (device, queue) = device_on(&adapter, 16 << 20, wgpu::Features::empty());
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let world = World::generate(
        ChunkExtent::new([0, 0, -1], [1, 1, 1]),
        &UniformSource(rock),
        &table,
    );
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: 16 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    sync_world(&device, &queue, &mut gpu, &world);

    let mut frame = Frame::with_sizes(&device, &queue, [64, 48], [64, 48]);
    let mut settings = RenderSettings::profile(Profile::Floor);
    settings.lighting.lamp = true;
    frame.apply_settings(&settings);
    frame.set_sky(Some(sun_sky()));
    frame.set_clouds(Some(Clouds::default()));
    let mut weather = Weather::new(7);
    weather.set_state_immediate(WeatherState {
        rain: 0.8,
        snow: 0.0,
        haze: 0.3,
        ..WeatherState::default()
    });
    weather.set_tick(60);
    weather.add_directed_strike(DirectedStrike {
        tick: 60,
        from_m: [3.2, 12.0, 20.0],
        to_m: [3.2, 12.0, 1.0],
        seed: 7,
        strength: 1.0,
        forks: 3,
    });
    frame.set_weather(&weather);
    frame.set_lights(&[Light::point([32.0, 32.0, 10.0], 20.0)]);

    let warmup = FrameWarmup {
        entities: true,
        sky: true,
        clouds: true,
        froxels: true,
        weather: true,
        probes: true,
        ..FrameWarmup::default()
    };
    frame.prepare_startup(warmup, 4);

    let c0 = debug::compute_pipelines_created();
    let r0 = debug::render_pipelines_created();
    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 10.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    render_two_frames(&mut frame, &gpu, &cam, &LightSettings::default());
    assert_eq!(
        (
            debug::compute_pipelines_created() - c0,
            debug::render_pipelines_created() - r0
        ),
        (0, 0),
        "active-storm + bouncing-lamp rig must compile (0, 0) lazy pipelines across Frame 0..=1"
    );
}

/// Starting on `Profile::Floor` warms `P_LIGHT_RICH`, `P_LIGHT_RICH_BARE` and the probe passes
/// (`gather`, `probe_trace`, `probe_blend`) during `Frame::prepare_startup`, so live
/// `Floor -> High -> Rich` profile switching (including toggling the bouncing lamp on) triggers
/// `(0, 0)` lazy main-thread pipeline compiles (Plan 0110).
#[test]
fn prepare_startup_floor_warms_rich_profile_switch_with_zero_lazy_compiles() {
    let Some(adapter) = any_adapter() else {
        return;
    };
    let (device, queue) = device_on(&adapter, 16 << 20, wgpu::Features::empty());
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(rock),
        &table,
    );
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: 16 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        },
    );
    sync_world(&device, &queue, &mut gpu, &world);

    let mut frame = Frame::with_sizes(&device, &queue, [64, 48], [64, 48]);
    let floor = RenderSettings::profile(Profile::Floor);
    frame.apply_settings(&floor);
    let warmup = FrameWarmup {
        entities: true,
        ..FrameWarmup::default()
    };
    frame.prepare_startup(warmup, 4);

    let labels: Vec<&'static str> = debug::pipeline_build_times(&frame)
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    for expected in [
        "light",
        "light (no entities)",
        "light (rich)",
        "light (rich, no entities)",
        "probe_trace",
        "probe_blend",
        "gather",
    ] {
        assert!(
            labels.contains(&expected),
            "Floor prepare_startup must pre-warm {expected:?}, built: {labels:?}"
        );
    }

    let cam = Camera {
        position: Vec3::new(32.0, 32.0, 32.0),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    let c0 = debug::compute_pipelines_created();
    let r0 = debug::render_pipelines_created();
    frame.render_once(&gpu, &cam, &LightSettings::default());

    let high = RenderSettings::profile(Profile::High);
    frame.apply_settings(&high);
    frame.render_once(&gpu, &cam, &LightSettings::default());

    let mut rich = RenderSettings::profile(Profile::Rich);
    rich.lighting.lamp = true;
    frame.apply_settings(&rich);
    frame.render_once(&gpu, &cam, &LightSettings::default());

    assert_eq!(
        (
            debug::compute_pipelines_created() - c0,
            debug::render_pipelines_created() - r0
        ),
        (0, 0),
        "live Floor -> High -> Rich switch (with lamp on) must compile (0, 0) lazy pipelines"
    );
}
