//! Pipeline creation, lazy build helpers and group layouts for [`PASSES`].

use std::sync::OnceLock;

use super::*;

/// Every frame pass's layout and pipeline, built from [`PASSES`], with the world's and the
/// probe volume's group layouts and the hit pass.
pub(super) struct Pipelines {
    pub(super) world_layout: wgpu::BindGroupLayout,
    pub(super) hit: Marcher,
    /// The probe volume's group-3 layout, which the probe passes and the gather bind.
    pub(super) probe_layout: wgpu::BindGroupLayout,
    /// `@group(1)` cloud consumer layout (`CloudUniform`, `cloud_frame`, `cloud_sky`).
    pub(super) clouds_layout: wgpu::BindGroupLayout,
    /// `@group(1)` Beer Shadow Map layout (`CloudUniform`, `cloud_bsm`, `cloud_bsm_prev`).
    pub(super) clouds_bsm_layout: wgpu::BindGroupLayout,
    /// `@group(1)` cloud producer layout (`CloudUniform` only).
    pub(super) clouds_uniform_layout: wgpu::BindGroupLayout,
    /// Each pass's own group layout, `None` for a pass with no group of its own.
    layouts: [Option<wgpu::BindGroupLayout>; PASSES.len()],
    /// Each pass's pipeline, built with the frame unless the pass is lazy.
    built: [OnceLock<wgpu::ComputePipeline>; PASSES.len()],
    /// The threads a start-up build ([`Pipelines::new`], [`Pipelines::prepare_entities`],
    /// [`Pipelines::prepare_light_arms`]) creates its pipelines on.
    pub(super) threads: usize,
    /// Each pipeline a start-up build created, by label, with its wall time in ms, in the
    /// order of the build's jobs.
    times: std::sync::Mutex<Vec<(&'static str, f64)>>,
    /// The modules [`Frame::reload_shaders`] last swapped in, each differing from its built-in
    /// text; a pass built later joins them ([`pipeline_over`]).
    overrides: ModuleOverrides,
}

/// The most threads a start-up build takes.
pub(super) const MAX_BUILD_THREADS: usize = 8;

/// One pipeline of a start-up build.
#[derive(Clone, Copy)]
enum Job {
    /// The hit pass's pipeline, with `ENTITIES` true or false.
    Hit(bool),
    /// Pass `p` of [`PASSES`].
    Pass(usize),
    /// The composite's FSR 2 variant ([`composite_hdr_pass`]).
    CompositeHdr,
}

impl Job {
    fn label(self) -> &'static str {
        match self {
            Self::Hit(entities) => Marcher::label(entities),
            Self::Pass(p) => PASSES[p].label,
            Self::CompositeHdr => "composite hdr",
        }
    }
}

impl Pipelines {
    /// The layouts and every pipeline but the lazy passes', created on `threads` scoped
    /// threads (clamped to 1..=[`MAX_BUILD_THREADS`]; 1 builds on the calling thread).
    pub(super) fn new(device: &wgpu::Device, threads: usize) -> Self {
        let threads = threads.clamp(1, MAX_BUILD_THREADS);
        let world_layout = world_layout(device);
        let hit_layout = Marcher::layout(device);
        let layouts = PASSES.each_ref().map(|spec| {
            spec.groups.iter().find_map(|g| match *g {
                Group::Own(io) => Some(io_layout(device, spec.label, io)),
                Group::OwnAt(io) => Some(io_layout_at(device, spec.label, io)),
                _ => None,
            })
        });
        let probe_layout = probe_layout(device);
        let clouds_layout = clouds_layout(device);
        let clouds_bsm_layout = clouds_bsm_layout(device);
        let clouds_uniform_layout = clouds_uniform_layout(device);
        let built: [OnceLock<wgpu::ComputePipeline>; PASSES.len()] =
            std::array::from_fn(|_| OnceLock::new());
        let bare: OnceLock<wgpu::ComputePipeline> = OnceLock::new();
        let jobs: Vec<Job> = std::iter::once(Job::Hit(false))
            .chain(
                (0..PASSES.len())
                    .filter(|&p| !PASSES[p].lazy)
                    .map(Job::Pass),
            )
            .collect();
        let ms = run_jobs(threads, jobs.len(), |j| match jobs[j] {
            Job::Hit(entities) => {
                let pipe =
                    Marcher::build_one(device, &world_layout, &hit_layout, entities, &NO_OVERRIDES);
                let _ = bare.set(pipe);
            }
            Job::Pass(p) => {
                built[p].get_or_init(|| {
                    let groups = pass_groups(
                        p,
                        &world_layout,
                        &probe_layout,
                        &clouds_layout,
                        &clouds_bsm_layout,
                        &clouds_uniform_layout,
                        &layouts,
                    );
                    build_pass(device, p, &groups, &NO_OVERRIDES)
                });
            }
            Job::CompositeHdr => {}
        });
        let bare = bare.into_inner().expect("the hit job ran");
        Self {
            world_layout,
            hit: Marcher::from_parts(hit_layout, bare),
            probe_layout,
            clouds_layout,
            clouds_bsm_layout,
            clouds_uniform_layout,
            layouts,
            built,
            threads,
            times: std::sync::Mutex::new(labeled(&jobs, &ms)),
            overrides: ModuleOverrides::new(),
        }
    }

    /// Builds the hit pass's `ENTITIES`-true pipeline and the active light pipelines
    /// (`P_LIGHT_RICH` and `P_LIGHT_RICH_BARE` when `rich` is true, else `P_LIGHT` and
    /// `P_LIGHT_BARE`) unless they are built, on [`Pipelines::threads`] threads, so no later
    /// frame at the active profile, with entities or without, builds a pipeline outside the
    /// steps view and the store counters.
    pub(super) fn prepare_entities(&self, device: &wgpu::Device, rich: bool, froxels: bool) {
        let ent: OnceLock<wgpu::ComputePipeline> = OnceLock::new();
        let hits = if self.hit.entities_built() {
            Vec::new()
        } else {
            vec![Job::Hit(true)]
        };
        let light_pair = if rich {
            [P_LIGHT_RICH, P_LIGHT_RICH_BARE]
        } else {
            [P_LIGHT, P_LIGHT_BARE]
        };
        let mut jobs: Vec<Job> = hits.into_iter().chain(self.unbuilt(light_pair)).collect();
        if froxels {
            jobs.extend(self.unbuilt([P_FROXEL_DEPTH, P_FROXEL_SCATTER, P_FROXEL_INTEGRATE]));
        }
        let ms = run_jobs(self.threads, jobs.len(), |j| match jobs[j] {
            Job::Hit(entities) => {
                let pipe = Marcher::build_one(
                    device,
                    &self.world_layout,
                    &self.hit.out_layout,
                    entities,
                    &self.overrides,
                );
                let _ = ent.set(pipe);
            }
            Job::Pass(p) => {
                self.pipeline(device, p);
            }
            Job::CompositeHdr => {}
        });
        if let Some(pipe) = ent.into_inner() {
            self.hit.set_entities(pipe);
        }
        self.note(&jobs, &ms);
    }

    /// Builds the light pass's variants with the default-off arms compiled in
    /// (`P_LIGHT_RICH_ARMS` and `P_LIGHT_RICH_BARE_ARMS` when `rich` is true, else
    /// `P_LIGHT_ARMS` and `P_LIGHT_BARE_ARMS`) unless they are built, on
    /// [`Pipelines::threads`] threads.
    pub(super) fn prepare_light_arms(&self, device: &wgpu::Device, rich: bool) {
        let pair = if rich {
            [P_LIGHT_RICH_ARMS, P_LIGHT_RICH_BARE_ARMS]
        } else {
            [P_LIGHT_ARMS, P_LIGHT_BARE_ARMS]
        };
        let jobs: Vec<Job> = self.unbuilt(pair).collect();
        let ms = run_jobs(self.threads, jobs.len(), |j| {
            if let Job::Pass(p) = jobs[j] {
                self.pipeline(device, p);
            }
        });
        self.note(&jobs, &ms);
    }

    /// The passes of `passes` whose pipelines are not built, as jobs.
    fn unbuilt<const N: usize>(&self, passes: [usize; N]) -> impl Iterator<Item = Job> + '_ {
        passes
            .into_iter()
            .filter(|&p| self.built[p].get().is_none())
            .map(Job::Pass)
    }

    /// Appends the jobs' times to [`Pipelines::times`].
    fn note(&self, jobs: &[Job], ms: &[f64]) {
        self.times
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(labeled(jobs, ms));
    }

    /// Every pipeline the start-up builds have created so far, by label, with its wall time
    /// in ms, in build order.
    pub(super) fn build_times(&self) -> Vec<(&'static str, f64)> {
        self.times
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Pass `p`'s own group layout, or the layout it shares.
    pub(super) fn layout(&self, p: usize) -> &wgpu::BindGroupLayout {
        pass_layout(&self.layouts, p)
    }

    /// Pass `p`'s pipeline, built on its first use.
    pub(super) fn pipeline(&self, device: &wgpu::Device, p: usize) -> &wgpu::ComputePipeline {
        self.built[p].get_or_init(|| {
            let groups = pass_groups(
                p,
                &self.world_layout,
                &self.probe_layout,
                &self.clouds_layout,
                &self.clouds_bsm_layout,
                &self.clouds_uniform_layout,
                &self.layouts,
            );
            build_pass(device, p, &groups, &self.overrides)
        })
    }

    /// The modules [`Frame::reload_shaders`] last swapped in.
    pub(super) fn overrides(&self) -> &ModuleOverrides {
        &self.overrides
    }

    /// Builds again, under `overrides`, every built pipeline that joins a module of `changed`:
    /// the passes of [`PASSES`] (a lazy pass not yet built stays lazy), the hit pass's pipelines
    /// and, given its layout `hdr`, the composite's FSR 2 variant. Each is created inside a
    /// validation error scope on [`Pipelines::threads`] threads; the first error, by job
    /// order, is returned and nothing is kept. Nothing in `self` changes either way
    /// ([`Pipelines::swap`] takes the result).
    pub(super) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
        hdr: Option<&wgpu::BindGroupLayout>,
    ) -> Result<Rebuilt, ShaderError> {
        let joins_changed = |modules: &[&str]| joins(modules, changed);
        let mut jobs: Vec<Job> = Vec::new();
        if joins_changed(HIT_MODULES) {
            jobs.push(Job::Hit(false));
            if self.hit.entities_built() {
                jobs.push(Job::Hit(true));
            }
        }
        jobs.extend(
            (0..PASSES.len())
                .filter(|&p| joins_changed(PASSES[p].modules) && self.built[p].get().is_some())
                .map(Job::Pass),
        );
        if hdr.is_some() && joins_changed(COMPOSITE_HDR_MODULES) {
            jobs.push(Job::CompositeHdr);
        }
        let out: Vec<OnceLock<Result<wgpu::ComputePipeline, String>>> =
            jobs.iter().map(|_| OnceLock::new()).collect();
        run_jobs(self.threads, jobs.len(), |j| {
            let pipe = match jobs[j] {
                Job::Hit(entities) => Marcher::try_build_one(
                    device,
                    &self.world_layout,
                    &self.hit.out_layout,
                    entities,
                    overrides,
                ),
                Job::Pass(p) => {
                    let groups = pass_groups(
                        p,
                        &self.world_layout,
                        &self.probe_layout,
                        &self.clouds_layout,
                        &self.clouds_bsm_layout,
                        &self.clouds_uniform_layout,
                        &self.layouts,
                    );
                    try_build_pass(device, p, &groups, overrides)
                }
                Job::CompositeHdr => try_composite_hdr(
                    device,
                    &self.world_layout,
                    &self.clouds_layout,
                    hdr.expect("a CompositeHdr job has its layout"),
                    overrides,
                ),
            };
            let _ = out[j].set(pipe);
        });
        let mut rebuilt = Rebuilt {
            jobs: jobs.clone(),
            pipes: Vec::with_capacity(jobs.len()),
        };
        for r in out {
            match r.into_inner().expect("every rebuild job ran") {
                Ok(p) => rebuilt.pipes.push(p),
                Err(message) => {
                    return Err(ShaderError {
                        modules: changed.iter().map(|n| (*n).to_string()).collect(),
                        message,
                    });
                }
            }
        }
        Ok(rebuilt)
    }

    /// Takes `rebuilt`'s pipelines in place of the ones they rebuilt, `overrides` as the
    /// modules later builds join, and returns the composite's FSR 2 variant if it was rebuilt.
    /// A lazy pass not yet built, and the hit pass's counting variant, build on their next
    /// use under `overrides`.
    pub(super) fn swap(
        &mut self,
        rebuilt: Rebuilt,
        overrides: ModuleOverrides,
    ) -> Option<wgpu::ComputePipeline> {
        let mut bare = None;
        let mut entities = None;
        let mut hdr = None;
        for (job, pipe) in rebuilt.jobs.into_iter().zip(rebuilt.pipes) {
            match job {
                Job::Hit(false) => bare = Some(pipe),
                Job::Hit(true) => entities = Some(pipe),
                Job::Pass(p) => self.built[p] = OnceLock::from(pipe),
                Job::CompositeHdr => hdr = Some(pipe),
            }
        }
        self.hit.swap(bare, entities, &overrides);
        self.overrides = overrides;
        hdr
    }
}

/// The pipelines [`Pipelines::rebuild`] built, one per job.
pub(super) struct Rebuilt {
    jobs: Vec<Job>,
    pipes: Vec<wgpu::ComputePipeline>,
}

impl Rebuilt {
    /// Each rebuilt pipeline's label, in job order.
    pub(super) fn labels(&self) -> Vec<&'static str> {
        self.jobs.iter().map(|j| j.label()).collect()
    }
}

/// Each job's label beside its time.
fn labeled(jobs: &[Job], ms: &[f64]) -> Vec<(&'static str, f64)> {
    jobs.iter()
        .map(|j| j.label())
        .zip(ms.iter().copied())
        .collect()
}

/// Pass `p`'s own group layout of `layouts`, or the layout it shares.
fn pass_layout(
    layouts: &[Option<wgpu::BindGroupLayout>; PASSES.len()],
    p: usize,
) -> &wgpu::BindGroupLayout {
    let at = PASSES[p]
        .groups
        .iter()
        .find_map(|g| match *g {
            Group::SharedWith(q) => Some(q),
            _ => None,
        })
        .unwrap_or(p);
    layouts[at]
        .as_ref()
        .expect("PASSES gives every pass whose layout is read a group of its own")
}

/// Pass `p`'s bind group layouts over the world's, the cloud group's, the probe volume's and
/// the passes'.
fn pass_groups<'a>(
    p: usize,
    world_layout: &'a wgpu::BindGroupLayout,
    probe_layout: &'a wgpu::BindGroupLayout,
    clouds_layout: &'a wgpu::BindGroupLayout,
    clouds_bsm_layout: &'a wgpu::BindGroupLayout,
    clouds_uniform_layout: &'a wgpu::BindGroupLayout,
    layouts: &'a [Option<wgpu::BindGroupLayout>; PASSES.len()],
) -> Vec<Option<&'a wgpu::BindGroupLayout>> {
    PASSES[p]
        .groups
        .iter()
        .map(|g| match g {
            Group::World => Some(world_layout),
            Group::Empty => None,
            Group::Own(_) | Group::OwnAt(_) | Group::SharedWith(_) => Some(pass_layout(layouts, p)),
            Group::Probes => Some(probe_layout),
            Group::Clouds => Some(clouds_layout),
            Group::CloudsBsm => Some(clouds_bsm_layout),
            Group::CloudsUniform => Some(clouds_uniform_layout),
        })
        .collect()
}

/// Pass `p`'s pipeline over `groups` ([`pass_groups`]) under `overrides` ([`pipeline_over`]).
fn build_pass(
    device: &wgpu::Device,
    p: usize,
    groups: &[Option<&wgpu::BindGroupLayout>],
    overrides: &ModuleOverrides,
) -> wgpu::ComputePipeline {
    let spec = &PASSES[p];
    pipeline_over(
        device,
        spec.label,
        spec.modules,
        overrides,
        groups,
        spec.entry,
        spec.constants,
    )
}

/// [`build_pass`] inside an error scope ([`checked_pipeline`]).
fn try_build_pass(
    device: &wgpu::Device,
    p: usize,
    groups: &[Option<&wgpu::BindGroupLayout>],
    overrides: &ModuleOverrides,
) -> Result<wgpu::ComputePipeline, String> {
    let spec = &PASSES[p];
    checked_pipeline(
        device,
        spec.label,
        &compose_over(spec.modules, overrides),
        groups,
        spec.entry,
        spec.constants,
    )
}

/// The pipeline over `modules` as [`compute_pipeline_with`] builds it. When `overrides` holds one
/// of the modules the source joins it, built inside an error scope ([`checked_pipeline`]); if that
/// does not compile, the built-in source is built instead, so a pass first used after a reload
/// never meets the uncaptured-error handler.
pub(super) fn pipeline_over(
    device: &wgpu::Device,
    label: &str,
    modules: &[&str],
    overrides: &ModuleOverrides,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    entry: &str,
    constants: &[(&str, f64)],
) -> wgpu::ComputePipeline {
    if touches(modules, overrides) {
        let composed = compose_over(modules, overrides);
        if let Ok(pipe) = checked_pipeline(device, label, &composed, layouts, entry, constants) {
            return pipe;
        }
    }
    let source = compose_over(modules, &NO_OVERRIDES).source;
    compute_pipeline_with(device, label, source, layouts, entry, constants)
}

/// [`compute_pipeline_with`] over `composed` inside a validation error scope, which is
/// thread-local: wgpu's message, located in its module ([`locate_message`]), on an error.
/// Native wgpu reports a module's or a pipeline's validation error as the call returns, so
/// the scope's future is ready when it is popped.
pub(crate) fn checked_pipeline(
    device: &wgpu::Device,
    label: &str,
    composed: &Composed,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    entry: &str,
    constants: &[(&str, f64)],
) -> Result<wgpu::ComputePipeline, String> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipe = compute_pipeline_with(
        device,
        label,
        composed.source.clone(),
        layouts,
        entry,
        constants,
    );
    match pollster::block_on(scope.pop()) {
        None => Ok(pipe),
        Some(e) => Err(locate_message(composed, label, &e.to_string())),
    }
}

/// Runs `job(i)` once for every `i` in `0..count`: in index order on the calling thread when
/// `threads` is 1 (or there is one job), else on `min(threads, count)` scoped threads, each
/// taking the next unclaimed index until none is left. Returns each job's wall time in ms, by
/// index. The threads end with the call; a job's panic resumes on the caller.
pub(crate) fn run_jobs(threads: usize, count: usize, job: impl Fn(usize) + Sync) -> Vec<f64> {
    let ms: Vec<OnceLock<f64>> = (0..count).map(|_| OnceLock::new()).collect();
    let timed = |i: usize| {
        let t = stopwatch();
        job(i);
        let _ = ms[i].set(ms_since(t));
    };
    if threads <= 1 || count <= 1 {
        (0..count).for_each(timed);
    } else {
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for w in 0..threads.min(count) {
                crate::threads::spawn_scoped_named(s, format!("pipelines {w}"), || {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= count {
                            break;
                        }
                        timed(i);
                    }
                });
            }
        });
    }
    ms.into_iter()
        .map(|m| m.into_inner().unwrap_or(0.0))
        .collect()
}

#[allow(
    clippy::disallowed_methods,
    reason = "a start-up build reports each pipeline's wall time, a reading; nothing branches on it"
)]
pub(super) fn stopwatch() -> std::time::Instant {
    std::time::Instant::now()
}

#[allow(
    clippy::disallowed_methods,
    reason = "a start-up build reports each pipeline's wall time, a reading; nothing branches on it"
)]
pub(super) fn ms_since(t: std::time::Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

impl Frame {
    /// Group 0 of the frame's shaders over `world`, binding the `1 x 1` fall-map sentinel at
    /// slot 23 (used by bake and producer passes that never sample `FallMap`).
    pub(super) fn world_bind(&self, world: &GpuWorld) -> wgpu::BindGroup {
        self.world_bind_with(world, self.weather.fall_map.sentinel())
    }

    /// Group 0 of the frame's shaders over `world`, binding `fall_tex` at slot 23.
    pub(super) fn world_bind_with(
        &self,
        world: &GpuWorld,
        fall_tex: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        let device = &self.device;
        self.binds.io_at(
            device,
            &self.pipes.world_layout,
            &[
                0, 1, 7, 8, 9, 2, 3, 4, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
                25, 26,
            ],
            &[
                Res::Buf(&self.state.params),
                Res::Buf(world.pool_shard(0)),
                Res::Buf(world.pool_shard(1)),
                Res::Buf(world.pool_shard(2)),
                Res::Buf(world.pool_shard(3)),
                Res::Buf(world.records()),
                Res::Buf(world.table()),
                Res::Buf(world.materials()),
                Res::Buf(world.light_buffer()),
                Res::Buf(&self.state.emission_scale),
                Res::Tex(&self.state.blue_noise),
                Res::Buf(self.exposure.state_uniform()),
                Res::Buf(&self.state.lights.buffer),
                Res::Buf(self.entities.buffer()),
                Res::Buf(&self.sky.uniform),
                Res::Tex(self.sky.bound()[0]),
                Res::Tex(self.sky.bound()[1]),
                Res::Tex(world.column_map()),
                Res::Buf(&self.far.uniform),
                Res::Tex(world.level_columns()),
                Res::Tex(world.sun_store()[0]),
                Res::Tex(fall_tex),
                Res::Tex(world.sun_store()[1]),
                Res::Buf(&self.night.uniform),
                Res::Buf(&self.weather.uniform),
            ],
        )
    }
}

/// The world's group 0, as `common.wgsl` declares it: the frame's parameters (0), the mirror's
/// pools, records, table and materials, the light samples and the emission scales, the blue
/// noise (12), the exposure state (13), the list of lights (14), the entity mirror (15), and the
/// sky's uniform (16) and LUTs (17, 18) as `sky.wgsl` declares them, the mirror's column map
/// (19), the far field's uniform (20), the clip levels' column tiles (21) and the prefiltered
/// store's levels (22), near map (23) and mips over level 3 (24), as `common.wgsl` declares them.
fn world_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let storage = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("world"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            storage(1),
            storage(2),
            storage(3),
            storage(4),
            storage(7),
            storage(8),
            storage(9),
            storage(10),
            storage(11),
            storage(15),
            sampled_texture(12, FLOAT),
            sampled_texture(17, FLOAT),
            sampled_texture(18, FLOAT),
            sampled_texture(19, wgpu::TextureSampleType::Sint),
            sampled_texture(23, FLOAT),
            sampled_texture(24, wgpu::TextureSampleType::Uint),
            wgpu::BindGroupLayoutEntry {
                binding: 22,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Uint,
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 21,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Sint,
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 16,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 13,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 20,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 14,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 25,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 26,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// The probe volume's group 3: its data and scratch buffers (read-write) and its uniform.
fn probe_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let probe_storage = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("probes"),
        entries: &[
            probe_storage(0),
            probe_storage(1),
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}
