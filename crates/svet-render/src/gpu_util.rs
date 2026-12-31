//! Helpers the passes share: a pass's group layout and bind group from a list of its
//! bindings, texture views and layout entries, and compute pipelines from a WGSL source.

/// A group-2 binding of a frame pass.
#[derive(Clone, Copy)]
pub(crate) enum Io {
    /// A `texture_2d<f32>` read with `textureLoad`.
    Float,
    /// A `texture_3d<f32>` read with `textureLoad`.
    Float3d,
    /// A `texture_2d<u32>`.
    Uint,
    /// A `texture_2d_array<u32>`.
    UintArray,
    /// A write-only 2D storage texture of this format.
    Store(wgpu::TextureFormat),
    /// A write-only 3D storage texture of this format.
    Store3d(wgpu::TextureFormat),
    /// A uniform buffer.
    Uniform,
    /// A read-write storage buffer.
    Storage,
    /// A read-only storage buffer.
    ReadStorage,
}

pub(crate) fn io_layout(device: &wgpu::Device, label: &str, io: &[Io]) -> wgpu::BindGroupLayout {
    let at: Vec<(u32, Io)> = io.iter().enumerate().map(|(i, &k)| (i as u32, k)).collect();
    io_layout_at(device, label, &at)
}

/// A group-2 layout of `io` at explicit binding numbers.
pub(crate) fn io_layout_at(
    device: &wgpu::Device,
    label: &str,
    io: &[(u32, Io)],
) -> wgpu::BindGroupLayout {
    let entries: Vec<wgpu::BindGroupLayoutEntry> = io
        .iter()
        .map(|&(b, k)| match k {
            Io::Float => sampled_texture(b, FLOAT),
            Io::Float3d => sampled_texture_3d(b, FLOAT),
            Io::Uint => sampled_texture(b, UINT),
            Io::UintArray => sampled_texture_array(b, UINT),
            Io::Store(f) => storage_texture(b, f),
            Io::Store3d(f) => storage_texture_3d(b, f),
            Io::Uniform | Io::Storage | Io::ReadStorage => wgpu::BindGroupLayoutEntry {
                binding: b,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: if matches!(k, Io::Uniform) {
                        wgpu::BufferBindingType::Uniform
                    } else {
                        wgpu::BufferBindingType::Storage {
                            read_only: matches!(k, Io::ReadStorage),
                        }
                    },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    })
}

/// One binding of a pass's group-2 bind group.
pub(crate) enum Res<'a> {
    Tex(&'a wgpu::Texture),
    TexArray(&'a wgpu::Texture),
    TexMip(&'a wgpu::Texture, u32),
    Buf(&'a wgpu::Buffer),
}

/// A group-2 bind group of `res` at the binding numbers `at`.
pub(crate) fn bind_io_at(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    at: &[u32],
    res: &[Res<'_>],
) -> wgpu::BindGroup {
    let views: Vec<Option<wgpu::TextureView>> = res
        .iter()
        .map(|r| match r {
            Res::Tex(t) => Some(view(t)),
            Res::TexArray(t) => Some(t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            })),
            Res::TexMip(t, m) => Some(t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_mip_level: *m,
                mip_level_count: Some(1),
                ..Default::default()
            })),
            Res::Buf(_) => None,
        })
        .collect();
    let entries: Vec<wgpu::BindGroupEntry<'_>> = res
        .iter()
        .zip(&views)
        .zip(at)
        .map(|((r, v), &binding)| wgpu::BindGroupEntry {
            binding,
            resource: match (r, v) {
                (Res::Buf(b), _) => b.as_entire_binding(),
                (_, Some(v)) => wgpu::BindingResource::TextureView(v),
                (Res::Tex(_) | Res::TexArray(_) | Res::TexMip(_, _), None) => {
                    unreachable!("a texture binding has its view")
                }
            },
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

/// What a cached bind group binds, one per binding: the resource itself, so a replaced
/// texture or buffer misses.
enum Bound {
    Tex(wgpu::Texture),
    TexArray(wgpu::Texture),
    TexMip(wgpu::Texture, u32),
    Buf(wgpu::Buffer),
}

impl Bound {
    fn is(&self, r: &Res<'_>) -> bool {
        match (self, r) {
            (Bound::Tex(a), Res::Tex(b)) | (Bound::TexArray(a), Res::TexArray(b)) => a == *b,
            (Bound::TexMip(a, ma), Res::TexMip(b, mb)) => a == *b && *ma == *mb,
            (Bound::Buf(a), Res::Buf(b)) => a == *b,
            _ => false,
        }
    }
}

struct Cached {
    layout: wgpu::BindGroupLayout,
    at: Vec<u32>,
    bound: Vec<Bound>,
    group: wgpu::BindGroup,
    /// The [`BindCache::tick`] that last took it.
    used: u64,
}

#[derive(Default)]
struct CacheState {
    entries: Vec<Cached>,
    tick: u64,
    groups: u64,
    views: u64,
}

/// Bind groups kept with the layout and the resources they bind: a pass that binds the same
/// textures and buffers again takes its group back, and a group and its texture views are
/// created only on a miss. A group no [`BindCache::tick`] of the last [`BindCache::KEEP`] took
/// is dropped, so a replaced resource is not held past them, and a group per history parity
/// survives the frame that does not bind it.
#[derive(Default)]
pub(crate) struct BindCache {
    state: std::sync::Mutex<CacheState>,
}

impl BindCache {
    /// Ticks a group outlives its last use: `64` frames retains intermittent passes (`sky`,
    /// `subvoxel`, `fall_map`, `far_sun`) across idle gaps without recreating views or bind
    /// groups (Plan 0218 Phase 4).
    pub(crate) const KEEP: u64 = 64;

    fn lock(&self) -> std::sync::MutexGuard<'_, CacheState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Starts a frame's use: drops the groups the last [`BindCache::KEEP`] ticks did not take.
    pub(crate) fn tick(&self) {
        let mut s = self.lock();
        s.tick += 1;
        let oldest = s.tick.saturating_sub(Self::KEEP);
        s.entries.retain(|e| e.used >= oldest);
    }

    /// Drops every group (the resources they bind were replaced).
    pub(crate) fn clear(&self) {
        self.lock().entries.clear();
    }

    /// Bind groups and texture views created so far.
    pub(crate) fn built(&self) -> (u64, u64) {
        let s = self.lock();
        (s.groups, s.views)
    }

    /// [`BindCache::io_at`] at the binding numbers `0, 1, ..` in turn.
    pub(crate) fn io(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        res: &[Res<'_>],
    ) -> wgpu::BindGroup {
        const AT: [u32; 32] = {
            let mut a = [0; 32];
            let mut i = 0;
            while i < 32 {
                a[i] = i as u32;
                i += 1;
            }
            a
        };
        self.io_at(device, layout, &AT[..res.len()], res)
    }

    /// [`bind_io_at`] through the cache.
    pub(crate) fn io_at(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        at: &[u32],
        res: &[Res<'_>],
    ) -> wgpu::BindGroup {
        let mut s = self.lock();
        let tick = s.tick;
        if let Some(e) = s.entries.iter_mut().find(|e| {
            e.layout == *layout
                && e.at == at
                && e.bound.len() == res.len()
                && e.bound.iter().zip(res).all(|(b, r)| b.is(r))
        }) {
            e.used = tick;
            return e.group.clone();
        }
        let group = bind_io_at(device, layout, at, res);
        s.groups += 1;
        s.views += res
            .iter()
            .filter(|r| matches!(r, Res::Tex(_) | Res::TexArray(_) | Res::TexMip(_, _)))
            .count() as u64;
        s.entries.push(Cached {
            layout: layout.clone(),
            at: at.to_vec(),
            bound: res
                .iter()
                .map(|r| match r {
                    Res::Tex(t) => Bound::Tex((*t).clone()),
                    Res::TexArray(t) => Bound::TexArray((*t).clone()),
                    Res::TexMip(t, m) => Bound::TexMip((*t).clone(), *m),
                    Res::Buf(b) => Bound::Buf((*b).clone()),
                })
                .collect(),
            group: group.clone(),
            used: tick,
        });
        group
    }
}

pub(crate) fn view(t: &wgpu::Texture) -> wgpu::TextureView {
    t.create_view(&wgpu::TextureViewDescriptor::default())
}

pub(crate) fn storage_texture(
    binding: u32,
    format: wgpu::TextureFormat,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}

pub(crate) fn sampled_texture(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn sampled_texture_array(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn storage_texture_3d(
    binding: u32,
    format: wgpu::TextureFormat,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
            view_dimension: wgpu::TextureViewDimension::D3,
        },
        count: None,
    }
}

pub(crate) fn sampled_texture_3d(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) const FLOAT: wgpu::TextureSampleType =
    wgpu::TextureSampleType::Float { filterable: false };

pub(crate) const UINT: wgpu::TextureSampleType = wgpu::TextureSampleType::Uint;

pub(crate) fn compute_pipeline(
    device: &wgpu::Device,
    label: &str,
    source: String,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    entry: &str,
) -> wgpu::ComputePipeline {
    compute_pipeline_with(device, label, source, layouts, entry, &[])
}

/// Compute pipelines [`compute_pipeline_with`] has created in this process (every compute
/// pipeline of the crate goes through it).
static COMPUTE_PIPELINES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Render pipelines [`create_render_pipeline`] has created in this process (every render
/// pipeline of the crate goes through it).
static RENDER_PIPELINES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Compute and render pipelines whose `device.create_*_pipeline` call has finished returning
/// in this process (incremented strictly after compilation returns so loading bars advance
/// per completed pipeline).
static PIPELINES_FINISHED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Compute shader modules [`create_shader_module`] has parsed and created in this process.
static SHADER_MODULES_CREATED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The count of compute `wgpu::ShaderModule`s this process has created (Plan 0218 Phase 4).
pub fn shader_modules_created() -> u64 {
    SHADER_MODULES_CREATED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The count of compute pipelines this process has created, for a reading or a test that a
/// stretch of frames builds none.
pub fn compute_pipelines_created() -> u64 {
    COMPUTE_PIPELINES.load(std::sync::atomic::Ordering::Relaxed)
}

/// The count of render pipelines this process has created, for a reading or a test that a
/// stretch of frames builds none.
pub fn render_pipelines_created() -> u64 {
    RENDER_PIPELINES.load(std::sync::atomic::Ordering::Relaxed)
}

/// The count of compute and render pipelines whose creation call has finished returning.
pub fn pipelines_finished() -> u64 {
    PIPELINES_FINISHED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Creates a render pipeline on `device` and increments [`render_pipelines_created`].
pub(crate) fn create_render_pipeline(
    device: &wgpu::Device,
    desc: &wgpu::RenderPipelineDescriptor<'_>,
) -> wgpu::RenderPipeline {
    RENDER_PIPELINES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pipe = device.create_render_pipeline(desc);
    PIPELINES_FINISHED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    pipe
}

/// One device's pipeline cache entry: keyed by [`wgpu::Device`] identity so multi-device
/// setups never pass device A's cache handle to device B's pipeline creation.
struct DeviceCache {
    device: wgpu::Device,
    cache: wgpu::PipelineCache,
    token: u64,
}

static NEXT_CACHE_TOKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The pipeline caches compute and render pipelines are created through while set
/// ([`crate::ShaderCache`] or test hooks): keyed per device, never owned by `Frame`.
static PIPELINE_CACHES: std::sync::Mutex<Vec<DeviceCache>> = std::sync::Mutex::new(Vec::new());

/// Registers `cache` for `device` and returns a unique token that [`clear_pipeline_cache_token`]
/// uses on drop so an older handle cannot detach a newer registration on the same device.
pub(crate) fn register_pipeline_cache(device: &wgpu::Device, cache: wgpu::PipelineCache) -> u64 {
    let token = NEXT_CACHE_TOKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut caches = PIPELINE_CACHES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    caches.retain(|entry| entry.device != *device);
    caches.push(DeviceCache {
        device: device.clone(),
        cache,
        token,
    });
    token
}

/// Removes `device`'s pipeline cache entry if it still carries `token`.
pub(crate) fn clear_pipeline_cache_token(device: &wgpu::Device, token: u64) {
    let mut caches = PIPELINE_CACHES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    caches.retain(|entry| !(entry.device == *device && entry.token == token));
}

/// Sets (or with `None` clears) the pipeline cache for `device`. Only pipelines created on
/// `device` read this cache; other devices in the same process keep their own entry or none.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn set_pipeline_cache(device: &wgpu::Device, cache: Option<wgpu::PipelineCache>) {
    match cache {
        Some(cache) => {
            let _ = register_pipeline_cache(device, cache);
        }
        None => {
            let mut caches = PIPELINE_CACHES
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            caches.retain(|entry| entry.device != *device);
        }
    }
}

/// The pipeline cache currently bound to `device`, if any.
pub(crate) fn pipeline_cache(device: &wgpu::Device) -> Option<wgpu::PipelineCache> {
    PIPELINE_CACHES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|entry| entry.device == *device)
        .map(|entry| entry.cache.clone())
}

/// The data of the cache bound to `device`, where the backend gives one.
pub fn pipeline_cache_data(device: &wgpu::Device) -> Option<Vec<u8>> {
    pipeline_cache(device).and_then(|cache| cache.get_data())
}

/// Creates a compute [`wgpu::ShaderModule`] from `source` and increments
/// [`shader_modules_created`].
pub(crate) fn create_shader_module(
    device: &wgpu::Device,
    label: &str,
    source: String,
) -> wgpu::ShaderModule {
    SHADER_MODULES_CREATED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

/// Creates a compute pipeline from an existing `module` with pipeline-overridable `constants`
/// (allowing specialization variants such as `LIGHT_MODULES` to share one parsed module,
/// Plan 0218 Phase 4).
pub(crate) fn compute_pipeline_from_module(
    device: &wgpu::Device,
    label: &str,
    module: &wgpu::ShaderModule,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    entry: &str,
    constants: &[(&str, f64)],
) -> wgpu::ComputePipeline {
    COMPUTE_PIPELINES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: layouts,
        immediate_size: 0,
    });
    let cache = pipeline_cache(device);
    let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        module,
        entry_point: Some(entry),
        compilation_options: wgpu::PipelineCompilationOptions {
            constants,
            ..Default::default()
        },
        cache: cache.as_ref(),
    });
    PIPELINES_FINISHED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    pipe
}

/// [`compute_pipeline`] with the pipeline-overridable constants `constants`.
pub(crate) fn compute_pipeline_with(
    device: &wgpu::Device,
    label: &str,
    source: String,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    entry: &str,
    constants: &[(&str, f64)],
) -> wgpu::ComputePipeline {
    let module = create_shader_module(device, label, source);
    compute_pipeline_from_module(device, label, &module, layouts, entry, constants)
}
