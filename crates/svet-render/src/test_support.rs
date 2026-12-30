//! Devices for the renderer's tests and the tests of crates that render, behind the
//! `test-support` feature.
//!
//! One rule for every helper: an adapter it cannot find is a printed skip (`None`), unless
//! `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, where it panics; with that variable set the helpers for
//! asserting tests also take only the software Vulkan adapter (lavapipe, where goldens are
//! blessed), so a CI arm that promises image comparisons cannot pass by skipping them or by
//! running them elsewhere. `SVET_TEST_ADAPTER_FILTER`, when set, keeps only the adapters whose name holds
//! it (ignoring case): a filter that matches nothing stands in for a machine without the
//! adapter.
//!
//! `SVET_TEST_ADAPTER`, when it names a hardware adapter (`rtx`, any part of a Vulkan adapter's
//! name), moves the asserting tests onto it: [`software_device`] and [`any_adapter`] take it
//! in lavapipe's place. That is the fast run of a phase (`scripts/test-changed.mjs --adapter
//! rtx`); a comparison blessed on lavapipe (a golden) is left out of such a run
//! ([`hardware_named`]). [`REQUIRE_SOFTWARE`] outranks it, so a gate stays on lavapipe.

/// The variable that turns a missing software adapter from a skip into a panic.
pub const REQUIRE_SOFTWARE: &str = "SVET_REQUIRE_SOFTWARE_ADAPTER";

/// The variable that keeps only the adapters whose name holds its value.
pub const ADAPTER_FILTER: &str = "SVET_TEST_ADAPTER_FILTER";

/// The variable that names the hardware adapter the asserting tests run on in lavapipe's place.
pub const TEST_ADAPTER: &str = "SVET_TEST_ADAPTER";

/// The adapter name [`TEST_ADAPTER`] asks for, lower case: `None` when it is unset, empty,
/// `fallback` or `lavapipe` (the software adapter's own names), or under [`REQUIRE_SOFTWARE`].
fn hardware_name() -> Option<String> {
    let want = std::env::var(TEST_ADAPTER)
        .unwrap_or_default()
        .to_lowercase();
    let software = ["", "fallback", "lavapipe", "llvmpipe"].contains(&want.as_str());
    (!software && !software_required()).then_some(want)
}

/// Whether [`TEST_ADAPTER`] names a hardware adapter for this run: a comparison against an
/// image blessed on lavapipe skips itself then, with a printed line.
pub fn hardware_named() -> bool {
    hardware_name().is_some()
}

/// The Vulkan adapter [`TEST_ADAPTER`] names, when it names one. A name no adapter carries
/// is printed and gives `None`, so the caller falls back to its usual pick.
fn named_adapter() -> Option<wgpu::Adapter> {
    let want = hardware_name()?;
    let all = adapters(wgpu::Backends::VULKAN);
    let names: Vec<String> = all.iter().map(|a| a.get_info().name).collect();
    let found = all
        .into_iter()
        .find(|a| a.get_info().name.to_lowercase().contains(&want));
    if found.is_none() {
        println!("{TEST_ADAPTER}={want} matches no adapter of {names:?}; the usual pick instead");
    }
    found
}

/// Whether `SVET_REQUIRE_SOFTWARE_ADAPTER=1`.
pub fn software_required() -> bool {
    std::env::var(REQUIRE_SOFTWARE).as_deref() == Ok("1")
}

/// The adapters of `backends` that pass [`ADAPTER_FILTER`]. Reuses one process-wide
/// [`wgpu::Instance`] so every [`wgpu::Device`] opened in a test process lives in the same
/// `wgpu-core` registry and receives a distinct [`wgpu::Device`] identity for per-device
/// pipeline cache keying.
fn adapters(backends: wgpu::Backends) -> Vec<wgpu::Adapter> {
    static INSTANCE: std::sync::OnceLock<wgpu::Instance> = std::sync::OnceLock::new();
    let instance = INSTANCE.get_or_init(|| {
        wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        })
    });
    let filter = std::env::var(ADAPTER_FILTER)
        .unwrap_or_default()
        .to_lowercase();
    pollster::block_on(instance.enumerate_adapters(backends))
        .into_iter()
        .filter(|a| a.get_info().name.to_lowercase().contains(&filter))
        .collect()
}

/// Skips (`None`, printed) or, under [`REQUIRE_SOFTWARE`], panics, naming what was `wanted`.
fn missing<T>(wanted: &str) -> Option<T> {
    let filter = std::env::var(ADAPTER_FILTER).unwrap_or_default();
    let by = if filter.is_empty() {
        String::new()
    } else {
        format!(" ({ADAPTER_FILTER}={filter})")
    };
    if software_required() {
        panic!("{REQUIRE_SOFTWARE}=1 but there is no {wanted}{by}");
    }
    println!("skipped: no {wanted}{by}");
    None
}

/// The software Vulkan adapter (lavapipe), or the skip-or-require rule's answer.
pub fn software_adapter() -> Option<wgpu::Adapter> {
    adapters(wgpu::Backends::VULKAN)
        .into_iter()
        .find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)
        .or_else(|| missing("software Vulkan adapter"))
}

/// A device on `adapter` with the frame's limits for a brick pool of `pool_bytes`
/// ([`crate::GpuWorldConfig::limits`] of a config whose `budget_bytes` is `pool_bytes`), the
/// features of `features` the adapter has, and `wgpu::Features::SHADER_F16` whenever `adapter`
/// offers it (ADR-0088); the adapter's name and driver are printed. On any adapter (hardware
/// or CPU) whose backend supports `PIPELINE_CACHE`, every pipeline the renderer builds on the
/// device goes through the file cache of [`pipeline_cache_file`] (opened here, keyed per
/// device, written back when the calling thread ends or on [`write_back_pipeline_cache`]).
pub fn device_on(
    adapter: &wgpu::Adapter,
    pool_bytes: u64,
    features: wgpu::Features,
) -> (wgpu::Device, wgpu::Queue) {
    device_on_with_f16(
        adapter,
        pool_bytes,
        features,
        adapter.features().contains(wgpu::Features::SHADER_F16),
    )
}

/// [`device_on`] with explicit control over `wgpu::Features::SHADER_F16` (ADR-0088): `true`
/// requests `SHADER_F16` when `adapter` offers it, while `false` omits `SHADER_F16` even if
/// `features` or `adapter` offers it, using a distinct pipeline cache file so `f32` and `f16`
/// devices on the same adapter never collide on cached pipeline blobs.
pub fn device_on_with_f16(
    adapter: &wgpu::Adapter,
    pool_bytes: u64,
    features: wgpu::Features,
    shader_f16: bool,
) -> (wgpu::Device, wgpu::Queue) {
    let use_f16 = shader_f16 && adapter.features().contains(wgpu::Features::SHADER_F16);
    let requested = if use_f16 {
        features | wgpu::Features::SHADER_F16
    } else {
        features - wgpu::Features::SHADER_F16
    };
    let file = pipeline_cache_file_for(adapter, use_f16);
    let extra = if file.is_some() {
        wgpu::Features::PIPELINE_CACHE
    } else {
        wgpu::Features::empty()
    };
    let (device, queue) = device_on_uncached(adapter, pool_bytes, requested | extra);
    if let Some(file) = file {
        open_pipeline_cache(&device, file);
    }
    (device, queue)
}

/// [`device_on`] without the file cache: a device whose pipelines are built through no cache
/// unless the caller sets one (`debug::set_pipeline_cache`).
pub fn device_on_uncached(
    adapter: &wgpu::Adapter,
    pool_bytes: u64,
    features: wgpu::Features,
) -> (wgpu::Device, wgpu::Queue) {
    let info = adapter.get_info();
    println!(
        "adapter: {} ({:?}, driver {} {})",
        info.name, info.backend, info.driver, info.driver_info
    );
    let desc = wgpu::DeviceDescriptor {
        required_features: adapter.features() & features,
        required_limits: crate::GpuWorldConfig {
            budget_bytes: pool_bytes,
            ..Default::default()
        }
        .limits(adapter)
        .expect("the frame's limits"),
        ..Default::default()
    };
    pollster::block_on(adapter.request_device(&desc)).expect("a device on the adapter")
}

/// The pipeline cache file [`device_on_with_f16`] uses for `adapter` and `shader_f16`:
/// `<target>/svet-pipeline-cache/<wgpu's key for the adapter>/<hash of shader_f16, composed
/// shader sources and driver_info>.bin`, or `None` for a backend without `PIPELINE_CACHE` or a
/// test binary outside a cargo target directory. A changed shader, precision mode or driver
/// names a new file, so a stale cache is a cold start, never a load of old pipelines.
pub fn pipeline_cache_file_for(
    adapter: &wgpu::Adapter,
    shader_f16: bool,
) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let info = adapter.get_info();
    if !adapter.features().contains(wgpu::Features::PIPELINE_CACHE) {
        return None;
    }
    let key = wgpu::util::pipeline_cache_key(&info)?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    shader_f16.hash(&mut hasher);
    for s in crate::frame::shader_sources_for(shader_f16) {
        s.label.hash(&mut hasher);
        s.source.hash(&mut hasher);
        s.entry.hash(&mut hasher);
    }
    info.driver_info.hash(&mut hasher);
    Some(
        pipeline_cache_root()?
            .join(key)
            .join(format!("{:016x}.bin", hasher.finish())),
    )
}

/// The pipeline cache file [`device_on`] uses for `adapter` (using `SHADER_F16` when `adapter`
/// offers it, ADR-0088).
pub fn pipeline_cache_file(adapter: &wgpu::Adapter) -> Option<std::path::PathBuf> {
    pipeline_cache_file_for(
        adapter,
        adapter.features().contains(wgpu::Features::SHADER_F16),
    )
}

/// `<target>/svet-pipeline-cache`: under `CARGO_TARGET_DIR` when it is set, else beside the
/// profile directory the running test binary sits in (`<target>/<profile>/deps/<binary>`).
pub fn pipeline_cache_root() -> Option<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return Some(std::path::PathBuf::from(dir).join("svet-pipeline-cache"));
    }
    let exe = std::env::current_exe().ok()?;
    let parent = exe.ancestors().find(|p| {
        p.file_name()
            .is_some_and(|n| n == "deps" || n == "examples")
    })?;
    Some(parent.parent()?.parent()?.join("svet-pipeline-cache"))
}

/// Writes every open file cache opened on this thread back when dropped: held in a
/// thread-local so each thread's devices flush independently without disturbing other threads.
struct CacheWriteBack {
    entries: std::cell::RefCell<Vec<(wgpu::Device, std::path::PathBuf)>>,
}

impl CacheWriteBack {
    fn drain(&self) -> Vec<(wgpu::Device, std::path::PathBuf)> {
        std::mem::take(&mut *self.entries.borrow_mut())
    }
}

impl Drop for CacheWriteBack {
    fn drop(&mut self) {
        flush_pipeline_caches(self.drain());
    }
}

thread_local! {
    static WRITE_BACK: CacheWriteBack = const {
        CacheWriteBack {
            entries: std::cell::RefCell::new(Vec::new()),
        }
    };
}

/// Unique suffix counter for atomic write-back temp files across concurrent threads.
static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Opens `file` as `device`'s pipeline cache (an absent, unreadable or refused file is an
/// empty cache: `fallback`). Other devices on this or other threads keep their own caches.
fn open_pipeline_cache(device: &wgpu::Device, file: std::path::PathBuf) {
    let data = std::fs::read(&file).ok();
    // SAFETY: the data is a file this helper wrote from `PipelineCache::get_data` on an
    // adapter with the same wgpu key, driver info and shader sources; wgpu checks its header
    // against the adapter and driver, and `fallback` makes a refused or truncated file an empty
    // cache.
    let cache = unsafe {
        device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
            label: Some("test pipeline cache"),
            data: data.as_deref(),
            fallback: true,
        })
    };
    println!(
        "pipeline cache: {} ({})",
        file.display(),
        match &data {
            Some(d) => format!("{} B read", d.len()),
            None => "cold".to_owned(),
        }
    );
    crate::gpu_util::set_pipeline_cache(device, Some(cache));
    WRITE_BACK.with(|w| w.entries.borrow_mut().push((device.clone(), file)));
}

/// Writes `entries`' caches back to their files (through a temporary file and rename, so a
/// reader never sees half a file) and clears each device's cache.
fn flush_pipeline_caches(entries: Vec<(wgpu::Device, std::path::PathBuf)>) {
    for (device, file) in entries {
        let data = crate::gpu_util::pipeline_cache_data(&device);
        crate::gpu_util::set_pipeline_cache(&device, None);
        let Some(data) = data.filter(|d| !d.is_empty()) else {
            continue;
        };
        let existing = std::fs::metadata(&file).map_or(0, |m| m.len());
        if (data.len() as u64) < existing {
            continue;
        }
        let Some(dir) = file.parent() else { continue };
        let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = file.with_extension(format!("{}.{seq}.tmp", std::process::id()));
        let written = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&tmp, &data))
            .and_then(|()| std::fs::rename(&tmp, &file));
        if let Err(e) = written {
            println!("pipeline cache: not written to {}: {e}", file.display());
        }
    }
}

/// Writes every open file cache on the calling thread back to its file and clears those devices'
/// caches; nothing when none is open on this thread.
pub fn write_back_pipeline_cache() {
    let entries = WRITE_BACK.with(CacheWriteBack::drain);
    flush_pipeline_caches(entries);
}

/// The file the calling thread's latest [`device_on`] cache is open from, if one is.
pub fn open_pipeline_cache_file() -> Option<std::path::PathBuf> {
    WRITE_BACK.with(|w| w.entries.borrow().last().map(|(_, f)| f.clone()))
}

/// A device on the software Vulkan adapter ([`software_adapter`], [`device_on`]): the adapter
/// goldens and exact pixel counts are blessed on. When [`TEST_ADAPTER`] names a hardware
/// adapter the device is on that one instead ([`hardware_named`]).
pub fn software_device(
    pool_bytes: u64,
    features: wgpu::Features,
) -> Option<(wgpu::Device, wgpu::Queue)> {
    let adapter = named_adapter().or_else(software_adapter)?;
    Some(device_on(&adapter, pool_bytes, features))
}

/// The software adapter where there is one, else (without [`REQUIRE_SOFTWARE`]) the first
/// adapter of any backend: for tests whose assertions hold on any adapter. The hardware adapter
/// [`TEST_ADAPTER`] names comes first, when it names one.
pub fn any_adapter() -> Option<wgpu::Adapter> {
    if software_required() {
        return software_adapter();
    }
    if let Some(named) = named_adapter() {
        return Some(named);
    }
    let all = adapters(wgpu::Backends::all());
    let software = all.iter().position(|a| {
        let i = a.get_info();
        i.device_type == wgpu::DeviceType::Cpu && i.backend == wgpu::Backend::Vulkan
    });
    match software {
        Some(i) => all.into_iter().nth(i),
        None => all.into_iter().next().or_else(|| missing("adapter")),
    }
}

/// A device on [`any_adapter`] ([`device_on`]).
pub fn any_device(
    pool_bytes: u64,
    features: wgpu::Features,
) -> Option<(wgpu::Device, wgpu::Queue)> {
    let adapter = any_adapter()?;
    Some(device_on(&adapter, pool_bytes, features))
}

/// The fastest Vulkan adapter (a discrete GPU, then an integrated one, then any), or the
/// skip-or-require rule's answer: for readings, which name the adapter they ran on.
/// `VK_DRIVER_FILES` naming one driver's manifest leaves the loader that driver's adapter.
pub fn high_performance_adapter() -> Option<wgpu::Adapter> {
    let rank = |a: &wgpu::Adapter| match a.get_info().device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::Cpu => 3,
    };
    adapters(wgpu::Backends::VULKAN)
        .into_iter()
        .min_by_key(rank)
        .or_else(|| missing("Vulkan adapter"))
}

/// A device on [`high_performance_adapter`] ([`device_on`]) and the adapter's name.
pub fn high_performance_device(
    pool_bytes: u64,
    features: wgpu::Features,
) -> Option<(wgpu::Device, wgpu::Queue, String)> {
    let adapter = high_performance_adapter()?;
    let (device, queue) = device_on(&adapter, pool_bytes, features);
    Some((device, queue, adapter.get_info().name))
}

// ---- A world on the GPU: the rig a renderer test starts from ----

use crate::{
    Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, SyncStats,
    bake::{QueueStats, QueueView},
};
use svet_world::{ChunkExtent, FnSource, Material, MaterialTable, VoxelCoord, World};

/// The rows of [`seeded_world`]: stone at 1, a darker stone at 2.
pub fn seeded_table() -> MaterialTable {
    let mut t = MaterialTable::new();
    t.push(Material::named("stone"));
    let mut dark = Material::named("dark stone");
    dark.albedo = [0.25; 3];
    t.push(dark);
    t
}

/// A seeded hash of a voxel: the same `seed` and voxel give the same bits on every machine.
fn voxel_hash(seed: u64, [x, y, z]: [i32; 3]) -> u64 {
    let h = seed ^ (x as u64) << 42 ^ (y as u64) << 21 ^ z as u64;
    h.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// A world of `chunks` chunks from a seeded [`FnSource`] over [`seeded_table`]: stone below a
/// floor whose height steps by 8 x 8 voxel columns (16 to 31 voxels, by `seed`) and above a
/// ceiling 16 voxels under the top, air between; one stone voxel in four is the darker row.
pub fn seeded_world(seed: u64, chunks: [i32; 3]) -> World {
    let top = chunks[2] * svet_world::CHUNK_EDGE - 16;
    let source = FnSource(move |v: [i32; 3]| {
        let floor = 16 + (voxel_hash(seed, [v[0] >> 3, v[1] >> 3, 0]) >> 60) as i32;
        if v[2] >= floor && v[2] < top {
            svet_world::AIR
        } else if voxel_hash(seed, v) >> 62 == 0 {
            2
        } else {
            1
        }
    });
    World::generate(ChunkExtent::new([0; 3], chunks), &source, &seeded_table())
}

/// A camera at `position` (voxels) looking along +x, 70 degrees vertical field of view.
pub fn camera_looking_x(position: [f32; 3]) -> Camera {
    Camera {
        position: position.into(),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 70f32.to_radians(),
    }
}

/// A camera at the centre of `world`'s extent looking along +x ([`camera_looking_x`]).
pub fn camera_at_center(world: &World) -> Camera {
    let e = world.extent();
    let edge = svet_world::CHUNK_EDGE as f32;
    let size = e.size();
    camera_looking_x([0, 1, 2].map(|k| (e.min.0[k] as f32 + size[k] as f32 / 2.0) * edge + 0.5))
}

/// Brick-pool bytes a device needs for `world` mirrored whole: its full bricks and 4096 more
/// at 512 B each, at least 64 MiB.
pub fn pool_bytes_for(world: &World) -> u64 {
    let full = world.stats().full_bricks as u64;
    ((full + 4096) * 512).max(64 << 20)
}

/// A sync outside a frame: recorded into an encoder of its own on the mirror's device,
/// submitted to its queue and waited for, so the belt's chunks come back before the next sync.
pub fn sync_now(gpu: &mut GpuWorld, world: &World) -> Result<SyncStats, crate::GpuWorldError> {
    let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let r = gpu.sync(world, &mut enc);
    queue.submit([enc.finish()]);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll after a sync");
    r
}

/// The texels of a 32-bit float texture (r32float, rg32float or rgba32float) as `f32`, rows
/// top to bottom, every channel.
pub fn read_f32_texels(device: &wgpu::Device, queue: &wgpu::Queue, t: &wgpu::Texture) -> Vec<f32> {
    let channels = match t.format() {
        wgpu::TextureFormat::R32Float => 1,
        wgpu::TextureFormat::Rg32Float => 2,
        wgpu::TextureFormat::Rgba32Float => 4,
        f => panic!("{f:?} is not a 32-bit float format"),
    };
    let row = 4 * channels * t.width();
    let padded = row.div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("f32 texels"),
        size: u64::from(padded * t.height()),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        t.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(t.height()),
            },
        },
        t.size(),
    );
    queue.submit([enc.finish()]);
    let bytes = crate::debug::read_buffer(device, queue, &buffer, 0, buffer.size());
    bytes
        .chunks(padded as usize)
        .flat_map(|r| r[..row as usize].chunks(4))
        .map(|b| f32::from_le_bytes(b.try_into().expect("four bytes")))
        .collect()
}

/// `p` projected through `v` to a fractional pixel of the target, pixel centres at integer +
/// 0.5, the jitter ignored (`project_prev` in `hitrec.wgsl`); `None` behind the view.
pub fn project(v: &crate::View, p: [f32; 3]) -> Option<[f64; 2]> {
    let d: Vec<f64> = (0..3).map(|k| f64::from(p[k] - v.origin[k])).collect();
    let dot = |a: [f32; 3]| (0..3).map(|k| d[k] * f64::from(a[k])).sum::<f64>();
    let z = dot(v.fwd);
    if z <= 1e-4 {
        return None;
    }
    let (x, y) = (dot(v.right) / z, dot(v.up) / z);
    let (tl, tr, tu, td) = (
        f64::from(v.tan_left),
        f64::from(v.tan_right),
        f64::from(v.tan_up),
        f64::from(v.tan_down),
    );
    let u = (x + tl) / (tl + tr);
    let w = (tu - y) / (tu + td);
    Some([
        f64::from(v.rect[0]) + u * f64::from(v.rect[2]),
        f64::from(v.rect[1]) + w * f64::from(v.rect[3]),
    ])
}

/// The octahedral snorm16 normal of a hit record (`octa16_decode` in `hitrec.wgsl`).
pub fn octa16_normal(u: u16, v: u16) -> [f32; 3] {
    let p = [u as i16, v as i16].map(|q| f32::from(q) / 32767.0);
    let mut n = [p[0], p[1], 1.0 - p[0].abs() - p[1].abs()];
    if n[2] < 0.0 {
        let s = |x: f32| if x >= 0.0 { 1.0 } else { -1.0 };
        n = [
            (1.0 - n[1].abs()) * s(n[0]),
            (1.0 - n[0].abs()) * s(n[1]),
            n[2],
        ];
    }
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    n.map(|c| c / l)
}

/// A world mirrored on a device with a frame over it, and a camera: the rig a renderer test
/// starts from, with no scene of the testbed's. Its parts are public, so a test drives the
/// frame (`frame.step`), the mirror and the bake queue as a consumer would.
pub struct WorldRig {
    /// The device the rig renders on.
    pub device: wgpu::Device,
    /// The device's queue.
    pub queue: wgpu::Queue,
    /// The world the mirror holds (a test that edits it keeps the world's writer).
    pub world: std::sync::Arc<World>,
    /// The world's GPU mirror.
    pub gpu: GpuWorld,
    /// The frame over the mirror.
    pub frame: Frame,
    /// The camera the frame renders from.
    pub camera: Camera,
}

impl WorldRig {
    /// `world` on the software adapter ([`software_device`], [`pool_bytes_for`]) under a
    /// fixed mirror window over its extent synced to full residency ([`WorldRig::sync`]), a
    /// frame rendering at `internal` for an `output` image ([`Frame::with_sizes`]), and
    /// `camera`; `None` with the skip-or-require rule's answer when there is no adapter.
    pub fn new(
        world: impl Into<std::sync::Arc<World>>,
        internal: [u32; 2],
        output: [u32; 2],
        camera: Camera,
    ) -> Option<Self> {
        let world = world.into();
        let cfg = GpuWorldConfig::new(crate::MirrorWindow::Fixed(world.extent()));
        Self::with_config(world, cfg, internal, output, camera)
    }

    /// [`WorldRig::new`] under the mirror config `cfg`.
    pub fn with_config(
        world: impl Into<std::sync::Arc<World>>,
        cfg: GpuWorldConfig,
        internal: [u32; 2],
        output: [u32; 2],
        camera: Camera,
    ) -> Option<Self> {
        let world = world.into();
        let (device, queue) = software_device(pool_bytes_for(&world), wgpu::Features::empty())?;
        let frame = Frame::with_sizes(&device, &queue, internal, output);
        let mut rig = Self::on(device, queue, world, cfg, frame, camera);
        rig.sync();
        Some(rig)
    }

    /// The rig's parts on `device`: a mirror of `cfg` (not yet synced; set its focus, then
    /// [`WorldRig::sync`]) and `frame`.
    pub fn on(
        device: wgpu::Device,
        queue: wgpu::Queue,
        world: impl Into<std::sync::Arc<World>>,
        cfg: GpuWorldConfig,
        frame: Frame,
        camera: Camera,
    ) -> Self {
        let world = world.into();
        let gpu = GpuWorld::with_config(&device, &queue, cfg);
        Self {
            device,
            queue,
            world,
            gpu,
            frame,
            camera,
        }
    }

    /// Syncs the mirror ([`sync_now`]) until no chunk waits for an upload: one sync when the
    /// window's budget takes every chunk. The last sync's stats.
    pub fn sync(&mut self) -> SyncStats {
        for _ in 0..1024 {
            let st = sync_now(&mut self.gpu, &self.world).expect("the mirror fits");
            if self.gpu.pending_chunks() == 0 {
                return st;
            }
        }
        panic!(
            "{} chunks still wait for an upload after 1024 syncs",
            self.gpu.pending_chunks()
        );
    }

    /// One frame of the rig's camera lit by `light` ([`Frame::render_once`]), followed by a
    /// device wait so queued readbacks advance as in the windowed loop.
    pub fn step(&mut self, light: &LightSettings) {
        self.frame.render_once(&self.gpu, &self.camera, light);
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
    }

    /// An rgba8 target read back, rows top to bottom.
    pub fn read_rgba8(&self, target: &wgpu::Texture) -> Vec<u8> {
        crate::debug::read_rgba8(&self.device, &self.queue, target)
    }

    /// A 32-bit float target read back ([`read_f32_texels`]).
    pub fn read_f32(&self, target: &wgpu::Texture) -> Vec<f32> {
        read_f32_texels(&self.device, &self.queue, target)
    }

    /// The mirror's bytes: its chunk records, its brick table and every pool shard in use.
    pub fn mirror_bytes(&self) -> Vec<u8> {
        let read =
            |b: &wgpu::Buffer| crate::debug::read_buffer(&self.device, &self.queue, b, 0, b.size());
        let mut out = read(self.gpu.records());
        out.extend(read(self.gpu.table()));
        for k in 0..self.gpu.shards_in_use() {
            out.extend(read(self.gpu.pool_shard(k)));
        }
        out
    }

    /// The view the bake queue orders by, as a window's frame hands it: the rig's camera, a
    /// fixed 60 Hz frame, the output's aspect, every chunk resident.
    pub fn queue_view(&self) -> QueueView {
        let [w, h] = self.frame.output_size();
        QueueView {
            eye: self.camera.position.to_array(),
            forward: self.camera.basis().0.to_array(),
            resident: None,
            samples: None,
            hold: None,
            half_angle: crate::internals::view_half_angle(self.camera.vfov, w as f32 / h as f32),
            frustum: None,
            full_radius: None,
            lod_radius: None,
            focal_px: None,
        }
    }

    /// One frame's bake-queue step as a window's frame takes it: the mirror's focus moved to
    /// the camera and synced, then [`crate::LightStoreMut::bake_queue_step`] over `view` with no sample count,
    /// then the device waited on, so the next step reads this one's submit back. The queue is
    /// the frame's (`crate::LightStoreMut::start_bake_queue`).
    pub fn queue_step(&mut self, view: &QueueView) -> QueueStats {
        let eye = self.camera.position.to_array();
        self.gpu
            .set_focus(VoxelCoord(eye.map(|v| v.floor() as i32)));
        sync_now(&mut self.gpu, &self.world).expect("the mirror fits");
        let st = self
            .frame
            .light_mut()
            .bake_queue_step(&mut self.gpu, &self.world, view)
            .expect("the queue runs")
            .expect("the queue's step");
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
        st
    }
}

/// The per-field setters and getters of [`crate::RenderSettings`] on a [`Frame`], for tests and
/// reading tools that pin one setter's effect (a reset, a rebuild, a no-op) or drive one knob
/// a frame at a time. The library's path is [`Frame::settings`] and [`Frame::apply_settings`];
/// each method here is that setter as `apply_settings` calls it, and each getter reads
/// [`Frame::settings`].
pub trait FrameSetters {
    /// [`crate::RenderSettings::lighting`]; a change of the store's pool rebuilds it empty.
    fn set_lighting(&mut self, lighting: crate::settings::Lighting);
    /// [`crate::RenderSettings::lighting`] as the frame holds it.
    fn lighting(&self) -> crate::settings::Lighting;
    /// [`crate::RenderSettings::look`]; a change of view drops the upscaler's history.
    fn set_look(&mut self, look: crate::settings::LookSettings);
    /// [`crate::RenderSettings::look`] as the frame holds it.
    fn look(&self) -> crate::settings::LookSettings;
    /// [`crate::RenderSettings::color`].
    fn set_color(&mut self, layers: crate::settings::ColorLayers);
    /// [`crate::RenderSettings::lod`].
    fn set_lod(&mut self, lod: crate::settings::LodSettings);
    /// Walks every LOD-only chunk at `level` (`Some(1..=3)`), or `None` for distance selection.
    fn set_forced_level(&mut self, level: Option<u32>);
    /// [`crate::RenderSettings::upscaler`] and [`crate::RenderSettings::fsr2`] as one kind.
    fn set_upscaler_kind(&mut self, kind: crate::settings::UpscalerKind);
    /// The upscaler the frame runs.
    fn upscaler_kind(&self) -> crate::settings::UpscalerKind;
    /// How the exposure pass weights the meter under a manual exposure.
    fn set_metering(&mut self, metering: crate::exposure::Metering);
    /// [`crate::RenderSettings::probe_spacing`]; rebuilds the probe volume.
    fn set_probe_spacing(&mut self, spacing: u32);
    /// Fixes the probe volume's side at `axis` probes, or `None` to follow `lamp_reach`.
    fn set_probe_axis(&mut self, axis: Option<u32>);
    /// [`crate::RenderSettings::bloom_levels`].
    fn set_bloom_levels(&mut self, levels: u32);
    /// [`crate::RenderSettings::bloom_threshold`].
    fn set_bloom_threshold(&mut self, threshold: f32);
    /// [`crate::RenderSettings::bloom_knee`].
    fn set_bloom_knee(&mut self, knee: f32);
    /// [`crate::RenderSettings::bloom_strength`].
    fn set_bloom_strength(&mut self, strength: f32);
    /// The bloom's levels, threshold, knee and strength.
    fn bloom_settings(&self) -> (u32, f32, f32, f32);
    /// [`crate::RenderSettings::water_reflection`].
    fn set_water_reflection(&mut self, mode: crate::settings::WaterReflection);
    /// [`crate::RenderSettings::volumetrics`].
    fn set_volumetrics(&mut self, quality: crate::VolumetricQuality);
    /// [`crate::RenderSettings::clouds`].
    fn set_clouds_quality(&mut self, quality: crate::CloudQuality);
    /// [`crate::RenderSettings::weather`].
    fn set_weather_quality(&mut self, quality: crate::WeatherQuality);
}

impl FrameSetters for Frame {
    fn set_lighting(&mut self, lighting: crate::settings::Lighting) {
        Frame::set_lighting(self, lighting);
    }
    fn lighting(&self) -> crate::settings::Lighting {
        self.settings().lighting
    }
    fn set_look(&mut self, look: crate::settings::LookSettings) {
        Frame::set_look(self, look);
    }
    fn look(&self) -> crate::settings::LookSettings {
        self.settings().look
    }
    fn set_color(&mut self, layers: crate::settings::ColorLayers) {
        Frame::set_color(self, layers);
    }
    fn set_lod(&mut self, lod: crate::settings::LodSettings) {
        Frame::set_lod(self, lod);
    }
    fn set_forced_level(&mut self, level: Option<u32>) {
        crate::debug::set_forced_level(self, level);
    }
    fn set_upscaler_kind(&mut self, kind: crate::settings::UpscalerKind) {
        Frame::set_upscaler_kind(self, kind);
    }
    fn upscaler_kind(&self) -> crate::settings::UpscalerKind {
        let s = self.settings();
        s.upscaler.kind(s.fsr2)
    }
    fn set_metering(&mut self, metering: crate::exposure::Metering) {
        Frame::set_metering(self, metering);
    }
    fn set_probe_spacing(&mut self, spacing: u32) {
        Frame::set_probe_spacing(self, spacing);
    }
    fn set_probe_axis(&mut self, axis: Option<u32>) {
        crate::debug::set_probe_axis(self, axis);
    }
    fn set_bloom_levels(&mut self, levels: u32) {
        Frame::set_bloom_levels(self, levels);
    }
    fn set_bloom_threshold(&mut self, threshold: f32) {
        Frame::set_bloom_threshold(self, threshold);
    }
    fn set_bloom_knee(&mut self, knee: f32) {
        Frame::set_bloom_knee(self, knee);
    }
    fn set_bloom_strength(&mut self, strength: f32) {
        Frame::set_bloom_strength(self, strength);
    }
    fn bloom_settings(&self) -> (u32, f32, f32, f32) {
        let s = self.settings();
        (
            s.bloom_levels,
            s.bloom_threshold,
            s.bloom_knee,
            s.bloom_strength,
        )
    }
    fn set_water_reflection(&mut self, mode: crate::settings::WaterReflection) {
        Frame::set_water_reflection(self, mode);
    }
    fn set_volumetrics(&mut self, quality: crate::VolumetricQuality) {
        Frame::set_volumetrics(self, quality);
    }
    fn set_clouds_quality(&mut self, quality: crate::CloudQuality) {
        Frame::set_clouds_quality(self, quality);
    }
    fn set_weather_quality(&mut self, quality: crate::WeatherQuality) {
        Frame::set_weather_quality(self, quality);
    }
}

/// One frame drawn alone, with no history, for tests and reading tools that render a still
/// or one setting's effect. A frame loop uses [`Frame::render_once`] or [`Frame::encode`] and
/// [`Frame::advance`].
pub trait FrameOnce {
    /// Renders `camera` over `world` lit by `light` as one frame alone, with no history, and
    /// submits the work; the frame loop's history is left as it was.
    fn render(&self, world: &crate::GpuWorld, camera: &crate::Camera, light: &crate::LightSettings);
    /// Renders the frame `input` describes over `world` alone, with no history, and submits
    /// the work.
    fn submit(&self, world: &crate::GpuWorld, input: &crate::FrameInput);
}

impl FrameOnce for Frame {
    fn render(
        &self,
        world: &crate::GpuWorld,
        camera: &crate::Camera,
        light: &crate::LightSettings,
    ) {
        let input = self.params(world, camera, light);
        self.submit_alone(world, &input);
    }
    fn submit(&self, world: &crate::GpuWorld, input: &crate::FrameInput) {
        self.submit_alone(world, input);
    }
}

/// The bake knobs of [`crate::RenderSettings::bake`], [`crate::RenderSettings::missing_light`]
/// and [`crate::RenderSettings::bake_thread`] one at a time on a [`crate::LightStoreMut`], as
/// [`Frame::apply_settings`] sets them; for the tests and reading tools [`FrameSetters`] is
/// for.
pub trait LightSetters {
    /// The bake's slice a frame.
    fn set_bake_slice(&mut self, slice: crate::bake::Slice);
    /// The coarse samples and the ring they hold to (the full-first ring follows it).
    fn set_bake_coarse(&mut self, samples: u32, near: i32);
    /// The ring baked in full first.
    fn set_bake_full_first(&mut self, radius: Option<i32>);
    /// The queue's reach mode.
    fn set_bake_reach(&mut self, mode: crate::bake::ReachMode);
    /// The rays per tier.
    fn set_bake_tiers(&mut self, tiers: [u32; 3]);
    /// Whether a dig's ring reaches.
    fn set_bake_dig_reach(&mut self, reach_ring: bool);
    /// What a pixel shows where the store holds no light yet.
    fn set_missing_light(&mut self, mode: crate::settings::MissingLight);
    /// Whether the bake runs on its own thread.
    fn set_bake_thread(&mut self, on: bool);
}

impl LightSetters for crate::LightStoreMut<'_> {
    fn set_bake_slice(&mut self, slice: crate::bake::Slice) {
        crate::LightStoreMut::set_bake_slice(self, slice);
    }
    fn set_bake_coarse(&mut self, samples: u32, near: i32) {
        crate::LightStoreMut::set_bake_coarse(self, samples, near);
    }
    fn set_bake_full_first(&mut self, radius: Option<i32>) {
        crate::LightStoreMut::set_bake_full_first(self, radius);
    }
    fn set_bake_reach(&mut self, mode: crate::bake::ReachMode) {
        crate::LightStoreMut::set_bake_reach(self, mode);
    }
    fn set_bake_tiers(&mut self, tiers: [u32; 3]) {
        crate::LightStoreMut::set_bake_tiers(self, tiers);
    }
    fn set_bake_dig_reach(&mut self, reach_ring: bool) {
        crate::LightStoreMut::set_bake_dig_reach(self, reach_ring);
    }
    fn set_missing_light(&mut self, mode: crate::settings::MissingLight) {
        crate::LightStoreMut::set_missing_light(self, mode);
    }
    fn set_bake_thread(&mut self, on: bool) {
        crate::LightStoreMut::set_bake_thread(self, on);
    }
}
