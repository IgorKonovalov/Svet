//! What the headless stills and clips share (`hero`, `clip`): the world, the device, the
//! mirror synced until its light samples settle, the frame at the fly-through's upscaler and
//! look, and the PNG writer.

use std::path::Path;
use svet_render::test_support::FrameSetters;

use flythrough::cave::{CaveSource, LEVEL_CHUNKS};
use flythrough::outdoor::{OutdoorSource, Spawn};
use flythrough::showcase::ShowcaseSource;
use svet_render::sky::Sky;
use svet_render::{
    Camera, Frame, GpuWorld, GpuWorldConfig,
    settings::{Lighting, RenderScale},
    wgpu,
};
use svet_world::*;

/// The world a still or clip frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Level,
    Showcase,
    /// The outdoor hills, bounded to [`outdoor_extent`] around the mouth.
    #[allow(
        dead_code,
        reason = "the clip frames the showcase, level and ruins only"
    )]
    Outdoor,
    /// The ruins canyon's first lake and sandy shore, bounded to [`ruins_extent`].
    #[allow(dead_code, reason = "hero frames showcase, level and outdoor only")]
    Ruins,
    /// The outdoor crusader fortress's cypress processional way and gate, bounded to
    /// [`castle_extent`].
    #[allow(dead_code, reason = "hero frames showcase, level and outdoor only")]
    Castle,
}

/// Bounded chunk box around the seed-1 ruins first lake (`[1448, 1406, -630]`, radius `287`):
/// holds the turquoise `LIQUID` lake, smooth sandy shore, reeds/willows, pinyon benches and
/// red-rock canyon walls behind.
pub fn ruins_extent() -> ChunkExtent {
    ChunkExtent::new([18, 17, -11], [31, 28, -5])
}

/// Bounded chunk box holding the outdoor crusader fortress's paved cypress processional way,
/// outer gate, outer north/south curtain walls, banners, courtyard, church facade and flanking
/// hills (`x = -576..256, y = 512..1472, z = 448..832`).
pub fn castle_extent() -> ChunkExtent {
    ChunkExtent::new([-9, 8, 7], [4, 23, 13])
}

/// The chunks a still of the outdoor hills generates: from 7 chunks (448 voxels) toward -x of
/// the mouth to 12 past it (the chamber lies 600 voxels along +x), 4 to either side in y, and
/// z 256 to 831, which holds the hills' surface (about 200 voxels either side of 512) and the
/// chamber 150 under it.
pub fn outdoor_extent() -> ChunkExtent {
    ChunkExtent::new([-7, -4, 4], [12, 4, 13])
}

/// The light radius of the showcase: its farthest pair of chunks lies 18.06 chunks apart.
pub const SHOWCASE_LIGHT_RADIUS: i32 = 19;

/// The world `source` generates from `seed`, its spawn, and the source's light radius. `rows`
/// maps the source's table before generation (the clip appends the walker's rows).
pub fn build_world(
    source: Source,
    seed: u64,
    rows: impl Fn(MaterialTable) -> MaterialTable,
) -> (World, VoxelCoord, i32) {
    match source {
        Source::Showcase => {
            let source = ShowcaseSource::new(seed);
            let world = World::generate(
                source.extent(),
                &source,
                &rows(flythrough::showcase_materials()),
            );
            (world, source.spawn(), SHOWCASE_LIGHT_RADIUS)
        }
        Source::Outdoor => {
            let source = OutdoorSource::new(seed);
            let world = World::generate(
                outdoor_extent(),
                &source,
                &rows(flythrough::outdoor_materials()),
            );
            let (eye, _) = source.spawn(Spawn::Outside);
            (
                world,
                eye,
                svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS,
            )
        }
        Source::Level => {
            let source = CaveSource::new(seed, ChunkExtent::new([0, 0, 0], LEVEL_CHUNKS));
            let world = World::generate(
                source.extent,
                &source,
                &rows(flythrough::with_emissive_ore(&flythrough::cave_materials())),
            );
            (
                world,
                source.spawn(),
                svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS,
            )
        }
        Source::Ruins => {
            let mut base = flythrough::cave_materials();
            flythrough::materials::append_named(
                &mut base,
                &ruins::material_file(),
                ruins::ROW_NAMES,
            );
            let table = rows(base);
            let r = ruins::Rows::from_table(&table).expect("ruins material rows");
            let src = ruins::RuinsSource::new(seed, r);
            let spawn = src
                .shot("lake")
                .map_or(VoxelCoord([1448, 1406, -610]), |s| VoxelCoord(s.eye));
            let veg = ruins::vegetated(src);
            let world = World::generate(ruins_extent(), &veg, &table);
            (
                world,
                spawn,
                svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS,
            )
        }
        Source::Castle => {
            let hills = OutdoorSource::new(seed);
            let site = flythrough::castle::Site::hills(|x, y| hills.height(x, y));
            let table = rows(flythrough::outdoor_castle_materials());
            let stone = flythrough::castle::stone_row(&table).expect("castle material rows");
            let extent = castle_extent();
            let (min, max) = (extent.min.0, extent.max.0);
            let file = flythrough::castle::fortress_vox_where(
                site.fortress,
                4,
                site.tiles_meeting(min.map(|c| c * 64), max.map(|c| c * 64)),
            );
            let placements =
                flythrough::castle::castle_prefabs_on(&file, &site, stone).expect("castle prefabs");
            let world = World::generate(
                extent,
                &flythrough::castle_stamped(hills, &site, stone, placements),
                &table,
            );
            (
                world,
                VoxelCoord([-350, 980, 540]),
                svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS,
            )
        }
    }
}

/// A camera at the centre of voxel `eye`, turned `yaw_deg` and `pitch_deg`, 70 degrees high.
pub fn camera_at(eye: [i32; 3], yaw_deg: f32, pitch_deg: f32) -> Camera {
    Camera {
        position: eye.map(|v| v as f32 + 0.5).into(),
        yaw: yaw_deg.to_radians(),
        pitch: pitch_deg.to_radians(),
        vfov: 70f32.to_radians(),
    }
}

/// The mean sRGB luma of an RGBA8 image, Rec. 709 weights on the encoded values, over 255.
pub fn mean_luma(rgba: &[u8]) -> f64 {
    let sum: f64 = rgba
        .chunks(4)
        .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
        .sum();
    sum / (rgba.len() / 4) as f64
}

pub fn write_png(path: &Path, rgba: &[u8], [w, h]: [u32; 2]) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut wr| wr.write_image_data(rgba))
        .map_err(|e| format!("png: {e}"))
}

/// The adapter whose name contains `adapter` (or the high-performance default), and a device
/// sized for `world`'s pool.
pub fn open_device(
    adapter: Option<&str>,
    world: &World,
) -> Result<(wgpu::Device, wgpu::Queue, String), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let named = adapter.and_then(|want| {
        let all = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
        let found = all.into_iter().find(|a| a.get_info().name.contains(want));
        if found.is_none() {
            eprintln!("--adapter {want:?}: no adapter's name contains it; the default is used");
        }
        found
    });
    let adapter = match named {
        Some(a) => a,
        None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("no adapter: {e}"))?,
    };
    let adapter_name = adapter.get_info().name;
    println!("rendering on {adapter_name}");
    let pool_bytes = flythrough::level_pool_units(world) * svet_render::internals::UNIT_BYTES;
    let (device, queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: svet_render::GpuWorldConfig {
                budget_bytes: pool_bytes,
                ..Default::default()
            }
            .limits(&adapter)
            .map_err(|e| format!("no device: {e}"))?,
            ..Default::default()
        }),
    )
    .map_err(|e| format!("no device: {e}"))?;
    Ok((device, queue, adapter_name))
}

/// The mirror over the whole world, focused on `eye` and synced until its light samples stop
/// changing.
pub fn fill_mirror(
    world: &World,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    light_radius: i32,
    eye: &Camera,
) -> Result<GpuWorld, String> {
    // The bounded path's mirror budget.
    let chunks = world.extent().len() as u64;
    let cfg = GpuWorldConfig {
        budget_bytes: flythrough::level_mirror_budget(world, chunks),
        light_radius,
        ..GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    // The light ranges around the eye take several syncs of the sample budget: sync until the
    // count stops changing.
    let focus = VoxelCoord(eye.position.to_array().map(|v| v.floor() as i32));
    gpu.set_focus(focus);
    let mut syncs = 0;
    let mut last = None;
    while syncs < 256 {
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        gpu.sync(world, &mut enc)
            .map_err(|e| format!("mirror: {e:?}"))?;
        queue.submit([enc.finish()]);
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("poll: {e}"))?;
        syncs += 1;
        let n = gpu.light_samples();
        if last == Some(n) {
            break;
        }
        last = Some(n);
    }
    println!(
        "mirror: {} light samples after {syncs} syncs",
        gpu.light_samples()
    );
    Ok(gpu)
}

/// Material style words for `source` over `world`'s table: outdoor + castle foliage
/// `SHADOW_ABSORB` on `Source::Castle` (and outdoor leaves on `Source::Outdoor`) so tall
/// canopies keep soft voxel-level shadows instead of escalating to 80 cm bricks past
/// `SUN_3D_ESCALATE_M`, empty on other sources.
pub fn material_styles(source: Source, world: &World) -> Vec<u32> {
    match source {
        Source::Castle => flythrough::castle::stone_row(&world.materials())
            .map(|stone| {
                flythrough::outdoor_castle_styles_for(flythrough::LeafShadow::Absorb, true, stone)
            })
            .unwrap_or_default(),
        Source::Outdoor => flythrough::outdoor_styles_for(flythrough::LeafShadow::Absorb, true),
        _ => Vec::new(),
    }
}

/// How the frame is set up: its sizes and upscaler, its lighting and look.
pub struct FrameSetup {
    pub size: [u32; 2],
    pub internal_scale: RenderScale,
    pub sharpen: f32,
    pub probe_spacing: u32,
    pub lighting: Lighting,
    pub look: flythrough::LookPreset,
    /// The sky over the world; `None`, the sky-less frame.
    pub sky: Option<Sky>,
    /// Per-material style words (`Frame::set_material_styles`), set before baking.
    pub material_styles: Vec<u32>,
}

impl FrameSetup {
    /// Whether the frame runs FSR 2: above scale 1, as the fly-through.
    pub fn fsr2(&self) -> bool {
        self.internal_scale != RenderScale::One
    }

    /// A frame set up so, with the whole world baked at the live queue's settings (ADR-0046).
    pub fn frame(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gpu: &mut GpuWorld,
        world: &World,
    ) -> Result<Frame, String> {
        let mut frame = Frame::with_sizes(
            device,
            queue,
            self.internal_scale.internal(self.size),
            self.size,
        );
        frame.set_probe_spacing(self.probe_spacing);
        if self.fsr2() {
            frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
                svet_render::settings::Fsr2Settings {
                    sharpness: self.sharpen,
                    ..svet_render::settings::Fsr2Settings::default()
                },
            ));
        }
        frame.set_lighting(self.lighting);
        frame.set_look(svet_render::settings::LookSettings {
            normal_mode: self.look.normal_mode,
            far_normal: self.look.far_normal,
            ..svet_render::settings::LookSettings::default()
        });
        frame.set_sky(self.sky);
        if !self.material_styles.is_empty() {
            frame.set_material_styles(&self.material_styles);
        }
        let r = frame
            .light_mut()
            .bake_until(
                gpu,
                world,
                world.extent(),
                &svet_render::bake::queue_settings(),
                &mut |_| {},
            )
            .map_err(|e| format!("bake: {e:?}"))?;
        println!("baked {} chunks, {} faces", r.chunks, r.faces);
        Ok(frame)
    }
}
