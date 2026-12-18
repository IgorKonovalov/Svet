//! The hit pass (`hit.wgsl`): its pipelines and its output layout.

use std::sync::OnceLock;

use super::*;

/// A pair of the hit pass's pipelines: with `FAR_WALK` (`far_field.wgsl`) false and true,
/// indexed by it.
pub(super) type HitPair = [wgpu::ComputePipeline; 2];

/// The hit pass: `hit.wgsl`'s `main`, one primary ray per pixel into the hit buffer. Its
/// `ENTITIES`-false, `FAR_WALK`-false pipeline is built with the frame; its `FAR_WALK`-true
/// companion builds on its first active encode. Its `ENTITIES`-true pair is taken by
/// [`Marcher::set_entities`] at start-up or else built on the first frame that draws a part (a
/// driver may take seconds over the entity walk). The steps view takes it with `COUNT_STEPS` on
/// ([`Marcher::get`]), which keeps `ENTITIES` and `FAR_WALK` at their defaults.
pub(crate) struct Marcher {
    bare: [OnceLock<wgpu::ComputePipeline>; 2],
    entities: OnceLock<HitPair>,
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
                (5, Io::Store(R32Uint)),
                (6, Io::ReadStorage),
                (7, Io::Float),
                (8, Io::Uint),
            ],
        )
    }

    /// The hit pass over `out_layout` ([`Marcher::layout`]) with its `ENTITIES`-false,
    /// `FAR_WALK`-false pipeline `bare` ([`Marcher::build_one`] builds it); `FAR_WALK`-true
    /// builds lazily on first use.
    pub(super) fn from_parts(
        out_layout: wgpu::BindGroupLayout,
        bare: wgpu::ComputePipeline,
    ) -> Self {
        Self {
            bare: [OnceLock::from(bare), OnceLock::new()],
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
        bare: [Option<wgpu::ComputePipeline>; 2],
        entities: Option<HitPair>,
        overrides: &ModuleOverrides,
    ) {
        for (slot, pipe) in self.bare.iter_mut().zip(bare) {
            if let Some(p) = pipe {
                *slot = OnceLock::from(p);
            }
        }
        if let Some(pipe) = entities {
            self.entities = OnceLock::from(pipe);
        }
        self.counting = OnceLock::new();
        self.overrides.clone_from(overrides);
    }

    /// Whether the `ENTITIES`-false, `FAR_WALK`-true pipeline is built.
    pub(super) fn bare_walk_built(&self) -> bool {
        self.bare[1].get().is_some()
    }

    /// Whether the `ENTITIES`-true pair is built.
    pub(super) fn entities_built(&self) -> bool {
        self.entities.get().is_some()
    }

    /// Takes `pair` (from [`Marcher::build_one`] with `entities`) as the `ENTITIES`-true pair
    /// unless one is built.
    pub(super) fn set_entities(&self, pair: HitPair) {
        let _ = self.entities.set(pair);
    }

    /// The pipeline for a frame that draws entities (`entities`) or none, with the far hit's
    /// walk (`walk`, `FAR_WALK`) or without; with `count` its `COUNT_STEPS` variant (the steps
    /// view, `ENTITIES` and `FAR_WALK` at their defaults), built over `world_layout` on its first
    /// use.
    pub(super) fn get(
        &self,
        device: &wgpu::Device,
        world_layout: &wgpu::BindGroupLayout,
        count: bool,
        entities: bool,
        walk: bool,
    ) -> &wgpu::ComputePipeline {
        if count {
            return self.counting.get_or_init(|| {
                pipeline_over(
                    device,
                    "hit counting",
                    (HIT_MODULES, false),
                    &self.overrides,
                    &[Some(world_layout), Some(&self.out_layout)],
                    "main",
                    &[("COUNT_STEPS", 1.0)],
                )
            });
        }
        if entities {
            let pair = self.entities.get_or_init(|| {
                [false, true].map(|w| {
                    Self::build_one(
                        device,
                        world_layout,
                        &self.out_layout,
                        (true, w),
                        &self.overrides,
                    )
                })
            });
            &pair[usize::from(walk)]
        } else {
            self.bare[usize::from(walk)].get_or_init(|| {
                Self::build_one(
                    device,
                    world_layout,
                    &self.out_layout,
                    (false, walk),
                    &self.overrides,
                )
            })
        }
    }

    /// The hit pass's pipeline over `world_layout` and `out_layout`, with `ENTITIES` and
    /// `FAR_WALK` as `arm`, its modules taken from `overrides` where it holds them
    /// ([`pipeline_over`]). Safe to call from several threads at once: each call builds its
    /// own pipeline.
    pub(super) fn build_one(
        device: &wgpu::Device,
        world_layout: &wgpu::BindGroupLayout,
        out_layout: &wgpu::BindGroupLayout,
        arm: (bool, bool),
        overrides: &ModuleOverrides,
    ) -> wgpu::ComputePipeline {
        pipeline_over(
            device,
            Self::label(arm),
            (HIT_MODULES, false),
            overrides,
            &[Some(world_layout), Some(out_layout)],
            "main",
            &Self::constants(arm),
        )
    }

    /// [`Marcher::build_one`] inside an error scope ([`checked_pipeline`]).
    pub(super) fn try_build_one(
        device: &wgpu::Device,
        world_layout: &wgpu::BindGroupLayout,
        out_layout: &wgpu::BindGroupLayout,
        arm: (bool, bool),
        overrides: &ModuleOverrides,
    ) -> Result<wgpu::ComputePipeline, String> {
        checked_pipeline(
            device,
            Self::label(arm),
            &compose_over(HIT_MODULES, false, overrides),
            &[Some(world_layout), Some(out_layout)],
            "main",
            &Self::constants(arm),
        )
    }

    /// The pipeline's label for `arm` (`ENTITIES`, `FAR_WALK`), which is also its name in the
    /// start-up build's times.
    pub(super) fn label(arm: (bool, bool)) -> &'static str {
        match arm {
            (false, false) => "hit",
            (false, true) => "hit walk",
            (true, false) => "hit entities",
            (true, true) => "hit entities walk",
        }
    }

    fn constants((entities, walk): (bool, bool)) -> [(&'static str, f64); 2] {
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        [("ENTITIES", on(entities)), ("FAR_WALK", on(walk))]
    }
}
