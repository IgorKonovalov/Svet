//! The sky's GPU side (ADR-0026): its uniform, its LUTs and the passes that build them, and
//! [`Frame::set_sky`]. With no sky ever set the LUTs are 1 x 1 placeholders, no LUT pipeline
//! is built and no LUT pass runs.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use super::*;
use crate::sky::{Sky, SkyKey, SkyUniform};

pub(crate) const SKY_ATMOSPHERE_WGSL: &str = include_str!("../shaders/sky_atmosphere.wgsl");
pub(crate) const SKY_WGSL: &str = include_str!("../shaders/sky.wgsl");
const SKY_TRANSMITTANCE_WGSL: &str = include_str!("../shaders/sky_transmittance.wgsl");
const SKY_MULTISCATTER_WGSL: &str = include_str!("../shaders/sky_multiscatter.wgsl");
const SKY_VIEW_WGSL: &str = include_str!("../shaders/sky_view.wgsl");
const SKY_IRRADIANCE_WGSL: &str = include_str!("../shaders/sky_irradiance.wgsl");
pub(crate) const SKY_AERIAL_WGSL: &str = include_str!("../shaders/sky_aerial.wgsl");

/// The aerial-perspective volume's froxels across view 0 on an edge and its depth slices
/// (`sky.wgsl`'s `AERIAL_XY`).
pub(super) const AERIAL_XY: u32 = 32;

/// Bytes of `E_sky` (ADR-0070): six `vec4<f32>`, the sky's irradiance about each axis.
pub(crate) const SKY_E_BYTES: u64 = 6 * 16;

/// The LUTs' sizes, as `sky_atmosphere.wgsl` declares them.
pub(crate) const TRANSMITTANCE_SIZE: [u32; 2] = [256, 64];
pub(crate) const MULTISCATTER_SIZE: [u32; 2] = [32, 32];
pub(crate) const SKY_VIEW_SIZE: [u32; 2] = [192, 108];

const F16: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The LUT passes and the irradiance reduction after them: label, modules after the prelude,
/// entry point.
pub(crate) const SKY_PASSES: [(&str, &[&str], &str); 4] = [
    (
        "sky transmittance",
        &[SKY_ATMOSPHERE_WGSL, SKY_TRANSMITTANCE_WGSL],
        "sky_transmittance",
    ),
    (
        "sky multiscatter",
        &[SKY_ATMOSPHERE_WGSL, SKY_MULTISCATTER_WGSL],
        "sky_multiscatter",
    ),
    (
        "sky view",
        &[SKY_ATMOSPHERE_WGSL, SKY_VIEW_WGSL],
        "sky_view",
    ),
    (
        "sky irradiance",
        &[SKY_ATMOSPHERE_WGSL, SKY_IRRADIANCE_WGSL],
        "sky_irradiance",
    ),
];

/// The sky-view LUT's format: a night sky's radiance is 1 / 400 000 of a day's, under
/// rgba16float's normal range at the day's scale.
const F32: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;

fn lut(device: &wgpu::Device, label: &str, size: [u32; 2]) -> wgpu::Texture {
    lut_of(device, label, size, F16)
}

fn lut_of(
    device: &wgpu::Device,
    label: &str,
    size: [u32; 2],
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Quarter-res target dimensions for the near volumetric shaft pass (`sky_shaft` in
/// `sky_aerial.wgsl`, Plan 0155 Phase 3): `ceil(internal / 4)`, capped at `480 x 270`
/// (`<= 1.04 MB` Rgba16Float).
fn shaft_size(internal: [u32; 2]) -> [u32; 2] {
    [
        internal[0].div_ceil(4).clamp(1, 480),
        internal[1].div_ceil(4).clamp(1, 270),
    ]
}

/// The LUTs at their sizes, allocated at the first [`Frame::set_sky`] with a sky.
pub(super) struct SkyLuts {
    pub(super) transmittance: wgpu::Texture,
    pub(super) multiscatter: wgpu::Texture,
    pub(super) view: wgpu::Texture,
    /// The aerial-perspective volume, [`AERIAL_XY`] by [`AERIAL_XY`] froxels by as many slices.
    pub(super) aerial: wgpu::Texture,
    /// Quarter-res near 3D-shadowed volumetric shafts (Plan 0155 Phase 3).
    pub(super) shaft: wgpu::Texture,
}

impl SkyLuts {
    fn bytes(&self) -> u64 {
        [
            &self.transmittance,
            &self.multiscatter,
            &self.view,
            &self.aerial,
            &self.shaft,
        ]
        .iter()
        .map(|t| {
            u64::from(t.format().block_copy_size(None).unwrap_or(8))
                * u64::from(t.width())
                * u64::from(t.height())
        })
        .sum()
    }
}

/// The LUT passes' layouts and pipelines.
struct SkyPipes {
    layouts: Vec<wgpu::BindGroupLayout>,
    pipes: Vec<wgpu::ComputePipeline>,
}

/// The frame's sky: what was set, the uniform, the LUTs and their passes.
pub(super) struct SkyState {
    pub(super) sky: Option<Sky>,
    pub(super) uniform: wgpu::Buffer,
    /// `E_sky` ([`SKY_E_BYTES`]), written by the irradiance pass after the sky view's each
    /// frame a sky is set; the temporal pass reads it (`sky_e`), the exposure pass its `+z`
    /// (the pivot, with the key light's horizontal irradiance in its w). Zero
    /// before the first sky.
    pub(super) irradiance: wgpu::Buffer,
    pub(super) luts: Option<SkyLuts>,
    placeholder: wgpu::Texture,
    /// The atmosphere changed since the transmittance and multiple-scattering LUTs were built.
    dirty: AtomicBool,
    /// The sky-view pass adds the multiple-scattering term ([`Frame::set_sky_multiscatter`]).
    multiscatter: bool,
    pipes: OnceLock<SkyPipes>,
    /// The modules a reload swapped in, which lazy sky pipeline builds join.
    overrides: ModuleOverrides,
    /// The change rule's key: the last encode with history's.
    keys: Mutex<Option<SkyKey>>,
    /// The last encode with history raised [`LIGHTING_SKY_CHANGED`].
    pub(super) changed: AtomicBool,
    /// The aerial perspective ([`crate::RenderSettings::aerial`]).
    pub(super) aerial: bool,
    /// The brute-force hook's per-pixel target ([`Frame::set_aerial_brute_force`]).
    brute: Option<wgpu::Texture>,
}

impl SkyState {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        Self {
            sky: None,
            uniform: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sky uniform"),
                size: size_of::<SkyUniform>() as u64,
                // COPY_SRC: `debug::encoded_voxel_size` reads the uniform back.
                usage: wgpu::BufferUsages::UNIFORM
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            irradiance: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sky irradiance"),
                size: SKY_E_BYTES,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::UNIFORM
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            luts: None,
            placeholder: lut(device, "sky lut placeholder", [1, 1]),
            dirty: AtomicBool::new(false),
            multiscatter: true,
            pipes: OnceLock::new(),
            overrides: ModuleOverrides::new(),
            keys: Mutex::new(None),
            changed: AtomicBool::new(false),
            aerial: false,
            brute: None,
        }
    }

    /// The texture the composite binds at 15: the brute-force target, the volume, or the
    /// placeholder.
    pub(super) fn bound_aerial(&self) -> &wgpu::Texture {
        match (&self.brute, &self.luts) {
            (Some(b), _) => b,
            (None, Some(l)) => &l.aerial,
            (None, None) => &self.placeholder,
        }
    }

    /// The texture the composite binds at 16: the quarter-res near shaft target, or the
    /// placeholder.
    pub(super) fn bound_shaft(&self) -> &wgpu::Texture {
        match &self.luts {
            Some(l) => &l.shaft,
            None => &self.placeholder,
        }
    }

    /// Resizes the quarter-res shaft target when internal render dimensions change.
    pub(super) fn resize_shaft(&mut self, device: &wgpu::Device, internal: [u32; 2]) {
        if let Some(l) = &mut self.luts {
            let want = shaft_size(internal);
            if [l.shaft.width(), l.shaft.height()] != want {
                l.shaft = lut(device, "sky shaft", want);
            }
        }
    }

    /// The bytes of the LUTs and the uniform, 0 while no sky was ever set.
    pub(super) fn bytes(&self) -> u64 {
        self.luts.as_ref().map_or(0, |l| {
            l.bytes() + size_of::<SkyUniform>() as u64 + SKY_E_BYTES
        })
    }

    /// The textures group 0 binds at 17 and 18: the LUTs, or the placeholder.
    pub(super) fn bound(&self) -> [&wgpu::Texture; 2] {
        match &self.luts {
            Some(l) => [&l.transmittance, &l.view],
            None => [&self.placeholder, &self.placeholder],
        }
    }

    fn pipes(&self, device: &wgpu::Device) -> &SkyPipes {
        self.pipes.get_or_init(|| {
            let ios: [&[Io]; 4] = [
                &[Io::Uniform, Io::Store(F16)],
                &[Io::Uniform, Io::Float, Io::Store(F16)],
                &[Io::Uniform, Io::Float, Io::Float, Io::Store(F32)],
                &[Io::Uniform, Io::Float, Io::Storage, Io::Float],
            ];
            let layouts: Vec<_> = SKY_PASSES
                .iter()
                .zip(ios)
                .map(|((label, ..), io)| io_layout(device, label, io))
                .collect();
            let pipes = SKY_PASSES
                .iter()
                .zip(&layouts)
                .map(|((label, modules, entry), layout)| {
                    pipeline_over(
                        device,
                        label,
                        modules,
                        &self.overrides,
                        &[Some(layout)],
                        entry,
                        &[],
                    )
                })
                .collect();
            SkyPipes { layouts, pipes }
        })
    }

    /// Rebuilds every built sky LUT pipeline that joins a module of `changed` under `overrides`,
    /// inside a validation error scope.
    pub(super) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<Vec<(usize, &'static str, wgpu::ComputePipeline)>, String> {
        let Some(p) = self.pipes.get() else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (i, &(label, modules, entry)) in SKY_PASSES.iter().enumerate() {
            if joins(modules, changed) {
                let pipe = checked_pipeline(
                    device,
                    label,
                    &compose_over(modules, overrides),
                    &[Some(&p.layouts[i])],
                    entry,
                    &[],
                )?;
                out.push((i, label, pipe));
            }
        }
        Ok(out)
    }

    /// Swaps in rebuilt sky LUT pipelines and stores `overrides` for later lazy builds; marks the
    /// transmittance and multiple-scattering LUTs dirty when either pass was rebuilt.
    pub(super) fn swap(
        &mut self,
        rebuilt: Vec<(usize, &'static str, wgpu::ComputePipeline)>,
        overrides: &ModuleOverrides,
    ) {
        if let Some(p) = self.pipes.get_mut() {
            for (i, _, pipe) in rebuilt {
                p.pipes[i] = pipe;
                if i < 2 {
                    self.dirty.store(true, Ordering::Relaxed);
                }
            }
        }
        self.overrides.clone_from(overrides);
    }

    /// The change rule at an encode with history: whether the sky jumped since the last one
    /// (`SkyKey::jumped_from`), the keys moved on a frame.
    pub(super) fn step(&self) -> bool {
        let now = SkyKey::of(self.sky.as_ref());
        let mut k = self
            .keys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let jumped = k.is_some_and(|old| now.jumped_from(&old));
        *k = Some(now);
        self.changed.store(jumped, Ordering::Relaxed);
        jumped
    }

    /// Whether the sky adds to the direct part at `sky_rays` sky rays: a sky is set and
    /// casts sky rays, or its key light is up.
    pub(super) fn lights_direct(&self, sky_rays: u32) -> bool {
        self.sky
            .as_ref()
            .is_some_and(|s| sky_rays > 0 || s.key_light().is_some())
    }

    /// Writes the uniform for a camera at world z `camera_z` over a mirror of voxels
    /// `voxel_size` metres on an edge ([`crate::GpuWorld::voxel_size`]), with the sky rays'
    /// count from `state`, and returns the LUT passes' bind groups, `None` with no sky.
    pub(super) fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        binds: &BindCache,
        [camera_z, voxel_size]: [f32; 2],
        state: &FrameState,
        airglow: [f32; 3],
    ) -> Option<[wgpu::BindGroup; 4]> {
        let now = SkyKey::of(self.sky.as_ref());
        let u = SkyUniform::of(self.sky.as_ref(), camera_z, voxel_size, self.multiscatter)
            .with_keys(
                &now,
                state.lighting.sky_rays.min(MAX_SKY_RAYS),
                state.lighting.sky_history.clamp(1, MAX_SKY_HISTORY),
                state.lighting.key_history.clamp(1, MAX_SKY_HISTORY),
            )
            .with_media(self.aerial, self.brute.is_some())
            .with_airglow(airglow);
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&u));
        let (_, luts) = (self.sky.as_ref()?, self.luts.as_ref()?);
        let p = self.pipes(device);
        Some([
            binds.io(
                device,
                &p.layouts[0],
                &[Res::Buf(&self.uniform), Res::Tex(&luts.transmittance)],
            ),
            binds.io(
                device,
                &p.layouts[1],
                &[
                    Res::Buf(&self.uniform),
                    Res::Tex(&luts.transmittance),
                    Res::Tex(&luts.multiscatter),
                ],
            ),
            binds.io(
                device,
                &p.layouts[2],
                &[
                    Res::Buf(&self.uniform),
                    Res::Tex(&luts.transmittance),
                    Res::Tex(&luts.multiscatter),
                    Res::Tex(&luts.view),
                ],
            ),
            binds.io(
                device,
                &p.layouts[3],
                &[
                    Res::Buf(&self.uniform),
                    Res::Tex(&luts.view),
                    Res::Buf(&self.irradiance),
                    Res::Tex(&luts.transmittance),
                ],
            ),
        ])
    }

    /// The LUT passes' dispatches over `groups` ([`SkyState::prepare`]): the transmittance and
    /// multiple-scattering LUTs' when the atmosphere changed (the flag then cleared), the sky
    /// view's and the irradiance reduction's (one workgroup a direction) every frame; empty
    /// with no sky.
    pub(super) fn dispatches<'a>(
        &'a self,
        device: &wgpu::Device,
        groups: Option<&'a [wgpu::BindGroup; 4]>,
    ) -> [Dispatches<'a>; 4] {
        let mut out = [Dispatches::default(); 4];
        let Some(groups) = groups else {
            return out;
        };
        let p = self.pipes(device);
        let sizes = [
            TRANSMITTANCE_SIZE,
            MULTISCATTER_SIZE,
            SKY_VIEW_SIZE,
            [6 * WORKGROUP, WORKGROUP],
        ];
        let rebuild = self.dirty.swap(false, Ordering::Relaxed);
        for (i, slot) in out.iter_mut().enumerate() {
            if i < 2 && !rebuild {
                continue;
            }
            slot.push(Dispatch {
                pipeline: &p.pipes[i],
                groups: [Some(&groups[i]), None, None, None],
                workgroups: sizes[i].map(|n| n.div_ceil(WORKGROUP)),
                indirect: None,
            });
        }
        out
    }
}

impl Frame {
    /// Sets the sky the frame draws on a miss and lights with (ADR-0026), or none. With `None`
    /// (the default) the frame renders exactly as without a sky. The first sky allocates the
    /// LUTs; an atmosphere that differs from the last rebuilds the transmittance LUT on the
    /// next encode.
    pub fn set_sky(&mut self, sky: Option<Sky>) {
        let internal = self.internal_size();
        let s = &mut self.sky;
        if let Some(new) = &sky {
            if s.luts.is_none() {
                s.luts = Some(SkyLuts {
                    transmittance: lut(&self.device, "sky transmittance", TRANSMITTANCE_SIZE),
                    multiscatter: lut(&self.device, "sky multiscatter", MULTISCATTER_SIZE),
                    view: lut_of(&self.device, "sky view", SKY_VIEW_SIZE, F32),
                    aerial: lut(
                        &self.device,
                        "sky aerial",
                        [AERIAL_XY * AERIAL_XY, AERIAL_XY],
                    ),
                    shaft: lut(&self.device, "sky shaft", shaft_size(internal)),
                });
                s.dirty.store(true, Ordering::Relaxed);
            }
            if s.sky.is_none_or(|old| old.atmosphere != new.atmosphere) {
                s.dirty.store(true, Ordering::Relaxed);
            }
        }
        s.sky = sky;
    }

    /// Whether the sky-view LUT adds the multiple-scattering term (on by default); a test
    /// hook that reads single scattering alone.
    pub fn set_sky_multiscatter(&mut self, on: bool) {
        self.sky.multiscatter = on;
    }

    /// The sky [`Frame::set_sky`] last set.
    pub fn sky(&self) -> Option<&Sky> {
        self.sky.sky.as_ref()
    }

    /// Sets the aerial perspective ([`crate::RenderSettings::aerial`]).
    pub(crate) fn set_aerial(&mut self, on: bool) {
        self.sky.aerial = on;
    }

    /// The brute-force hook: with `on`, the aerial term integrated along each internal
    /// pixel's ray to its hit with the volume's step (`sky_aerial_brute`) in place of the
    /// volume, into a target of the internal size now (set it again after a resize).
    pub(super) fn set_aerial_brute_force(&mut self, on: bool) {
        self.sky.brute = on.then(|| lut(&self.device, "sky aerial brute", self.internal_size()));
    }

    /// The sky's bind groups at a frame over voxels `voxel_size` metres on an edge, its view 0
    /// at world z `camera_z`: the LUT passes' ([`SkyState::prepare`]), the aerial pass's, and
    /// the quarter-res near shaft pass's on `hit_pos`; `None` with no sky.
    pub(super) fn sky_binds(
        &self,
        [camera_z, voxel_size]: [f32; 2],
        hit_pos: &wgpu::Texture,
    ) -> Option<([wgpu::BindGroup; 4], wgpu::BindGroup, wgpu::BindGroup)> {
        let s = &self.sky;
        let luts = s.prepare(
            &self.device,
            &self.queue,
            &self.binds,
            [camera_z, voxel_size],
            &self.state,
            self.night.background(),
        )?;
        let sky_luts = s.luts.as_ref()?;
        let ms = &sky_luts.multiscatter;
        let aerial = self.binds.io(
            &self.device,
            self.pipes.layout(P_SKY_AERIAL),
            &[Res::Tex(ms), Res::Tex(s.bound_aerial()), Res::Tex(hit_pos)],
        );
        let shaft = self.binds.io(
            &self.device,
            self.pipes.layout(P_SKY_AERIAL),
            &[Res::Tex(ms), Res::Tex(&sky_luts.shaft), Res::Tex(hit_pos)],
        );
        Some((luts, aerial, shaft))
    }

    /// The near shaft pass index for the active profile (`Portable`: 6 steps, `Floor`: 10 steps,
    /// `Rich`: 18 steps; +0 knobs).
    fn shaft_pass(&self) -> usize {
        if self.sun_half_res() {
            P_SKY_SHAFT_PORTABLE
        } else if self.up.bloom_knobs.levels >= 5 {
            P_SKY_SHAFT_RICH
        } else {
            P_SKY_SHAFT_FLOOR
        }
    }

    /// The LUT passes' dispatches ([`SkyState::dispatches`]) and the aerial/shaft passes', on
    /// `binds` ([`Frame::sky_binds`]): the volume's plus quarter-res shafts with the aerial
    /// perspective on, or the brute-force pass's over the internal size under the hook; empty
    /// with no sky.
    pub(super) fn sky_dispatches<'a>(
        &'a self,
        world: &'a wgpu::BindGroup,
        binds: Option<&'a ([wgpu::BindGroup; 4], wgpu::BindGroup, wgpu::BindGroup)>,
    ) -> ([Dispatches<'a>; 4], Dispatches<'a>) {
        let luts = self.sky.dispatches(&self.device, binds.map(|b| &b.0));
        let mut aerial = Dispatches::default();
        if let Some((_, aerial_bind, shaft_bind)) = binds
            && self.sky.aerial
        {
            match self.sky.brute {
                Some(_) => {
                    let pipe = self.pipes.pipeline(&self.device, P_SKY_AERIAL_BRUTE);
                    aerial.push(frame_pass(
                        world,
                        pipe,
                        aerial_bind,
                        2,
                        self.internal_size().map(|n| n.div_ceil(WORKGROUP)),
                    ));
                }
                None => {
                    let pipe = self.pipes.pipeline(&self.device, P_SKY_AERIAL);
                    aerial.push(frame_pass(
                        world,
                        pipe,
                        aerial_bind,
                        2,
                        [AERIAL_XY; 2].map(|n| n.div_ceil(WORKGROUP)),
                    ));
                    if let Some(sl) = &self.sky.luts {
                        let s_pipe = self.pipes.pipeline(&self.device, self.shaft_pass());
                        let s_size = [sl.shaft.width(), sl.shaft.height()];
                        aerial.push(frame_pass(
                            world,
                            s_pipe,
                            shaft_bind,
                            2,
                            s_size.map(|n| n.div_ceil(WORKGROUP)),
                        ));
                    }
                }
            }
        }
        (luts, aerial)
    }
}

/// A probe's source: the composite's modules then `entry`, a compute entry point that calls
/// the media section's functions. A test compiles it with an automatic layout, which binds
/// only what `entry` uses.
pub fn media_probe_source(entry: &str) -> String {
    let mut modules = PASSES[P_COMPOSITE].modules.to_vec();
    modules.push(entry);
    compose(&modules)
}
