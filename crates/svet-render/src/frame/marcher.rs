//! The hit pass (`hit.wgsl`): its pipelines and its output layout.

use std::sync::OnceLock;

use super::*;

/// The hit pass: `hit.wgsl`'s `main`, one primary ray per pixel into the hit buffer. Its
/// `ENTITIES`-false pipeline is built with the frame; its `ENTITIES`-true companion is taken by
/// [`Marcher::set_entities`] at start-up or else built on the first frame that draws a part (a
/// driver may take seconds over the entity walk). The steps view takes it with `COUNT_STEPS` on
/// ([`Marcher::get`]), which keeps `ENTITIES` at its default.
pub(crate) struct Marcher {
    bare: wgpu::ComputePipeline,
    entities: OnceLock<wgpu::ComputePipeline>,
    pub(super) out_layout: wgpu::BindGroupLayout,
    /// The pipeline with `COUNT_STEPS` on, built on its first use.
    counting: OnceLock<wgpu::ComputePipeline>,
    /// The modules a reload swapped in ([`Marcher::swap`]), which a later build joins.
    overrides: ModuleOverrides,
}

impl Marcher {
    /// The hit pass's output layout. The far field's raster plane and record sit at 7 and 8,
    /// as `far_field.wgsl` binds them.
    pub(super) fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        use wgpu::TextureFormat::{R32Uint, Rgba16Float, Rgba16Uint, Rgba32Float};
        crate::gpu_util::io_layout_at(
            device,
            "hit out",
            &[
                (0, Io::Store(Rgba32Float)),
                (1, Io::Store(Rgba16Uint)),
                (2, Io::Store(Rgba16Float)),
                (3, Io::Storage),
                (4, Io::Uniform),
                (5, Io::Store(R32Uint)),
                (6, Io::ReadStorage),
                (7, Io::Float),
                (8, Io::Uint),
                (9, Io::Uniform),
                (10, Io::Float),
                (11, Io::Float),
                (12, Io::Uniform),
                (13, Io::ReadStorage),
                (14, Io::Float),
            ],
        )
    }

    /// The hit pass over `out_layout` ([`Marcher::layout`]) with its `ENTITIES`-false pipeline
    /// `bare` ([`Marcher::build_one`] builds it).
    pub(super) fn from_parts(
        out_layout: wgpu::BindGroupLayout,
        bare: wgpu::ComputePipeline,
    ) -> Self {
        Self {
            bare,
            entities: OnceLock::new(),
            out_layout,
            counting: OnceLock::new(),
            overrides: ModuleOverrides::new(),
        }
    }

    /// Takes a reload's rebuilt pipelines (`None` keeps a slot as it is) and the modules later
    /// builds join; the counting variant builds again on its next use.
    pub(super) fn swap(
        &mut self,
        bare: Option<wgpu::ComputePipeline>,
        entities: Option<wgpu::ComputePipeline>,
        overrides: &ModuleOverrides,
    ) {
        if let Some(p) = bare {
            self.bare = p;
        }
        if let Some(p) = entities {
            self.entities = OnceLock::from(p);
        }
        self.counting = OnceLock::new();
        self.overrides.clone_from(overrides);
    }

    /// Whether the `ENTITIES`-true pipeline is built.
    pub(super) fn entities_built(&self) -> bool {
        self.entities.get().is_some()
    }

    /// Whether the `COUNT_STEPS` pipeline is built.
    pub(super) fn counting_built(&self) -> bool {
        self.counting.get().is_some()
    }

    /// Builds the `COUNT_STEPS` pipeline if not already built.
    pub(super) fn ensure_counting(
        &self,
        device: &wgpu::Device,
        world_layout: &wgpu::BindGroupLayout,
    ) -> &wgpu::ComputePipeline {
        self.get(device, world_layout, true, false)
    }

    /// Takes `pipe` (from [`Marcher::build_one`] with `entities`) as the `ENTITIES`-true pipeline
    /// unless one is built.
    pub(super) fn set_entities(&self, pipe: wgpu::ComputePipeline) {
        let _ = self.entities.set(pipe);
    }

    /// The pipeline for a frame that draws entities (`entities`) or none; with `count` its
    /// `COUNT_STEPS` variant (the steps view, `ENTITIES` at its default), built over
    /// `world_layout` on its first use.
    pub(super) fn get(
        &self,
        device: &wgpu::Device,
        world_layout: &wgpu::BindGroupLayout,
        count: bool,
        entities: bool,
    ) -> &wgpu::ComputePipeline {
        if count {
            return self.counting.get_or_init(|| {
                pipeline_over(
                    device,
                    "hit counting",
                    HIT_MODULES,
                    &self.overrides,
                    &[Some(world_layout), Some(&self.out_layout)],
                    "main",
                    &[("COUNT_STEPS", 1.0)],
                )
            });
        }
        if entities {
            self.entities.get_or_init(|| {
                Self::build_one(
                    device,
                    world_layout,
                    &self.out_layout,
                    true,
                    &self.overrides,
                )
            })
        } else {
            &self.bare
        }
    }

    /// The hit pass's pipeline over `world_layout` and `out_layout`, with `ENTITIES` as
    /// `entities`, its modules taken from `overrides` where it holds them ([`pipeline_over`]).
    /// Safe to call from several threads at once: each call builds its own pipeline.
    pub(super) fn build_one(
        device: &wgpu::Device,
        world_layout: &wgpu::BindGroupLayout,
        out_layout: &wgpu::BindGroupLayout,
        entities: bool,
        overrides: &ModuleOverrides,
    ) -> wgpu::ComputePipeline {
        pipeline_over(
            device,
            Self::label(entities),
            HIT_MODULES,
            overrides,
            &[Some(world_layout), Some(out_layout)],
            "main",
            &Self::constants(entities),
        )
    }

    /// [`Marcher::build_one`] inside an error scope ([`checked_pipeline`]).
    pub(super) fn try_build_one(
        device: &wgpu::Device,
        world_layout: &wgpu::BindGroupLayout,
        out_layout: &wgpu::BindGroupLayout,
        entities: bool,
        overrides: &ModuleOverrides,
    ) -> Result<wgpu::ComputePipeline, String> {
        checked_pipeline(
            device,
            Self::label(entities),
            &compose_over_for(HIT_MODULES, overrides, device_has_f16(device)),
            &[Some(world_layout), Some(out_layout)],
            "main",
            &Self::constants(entities),
        )
    }

    /// The pipeline's label for `entities`, which is also its name in the start-up build's times.
    pub(super) fn label(entities: bool) -> &'static str {
        if entities { "hit entities" } else { "hit" }
    }

    fn constants(entities: bool) -> [(&'static str, f64); 1] {
        [("ENTITIES", if entities { 1.0 } else { 0.0 })]
    }
}
