//! FSR 2's pipelines and their layouts, and the bind groups and dispatches of one frame.

use super::*;
use crate::ModuleOverrides;
use crate::frame::{
    CLOUDS_COMMON_WGSL, COMMON_WGSL, Composed, EDITS_WGSL, HITREC_WGSL, NO_OVERRIDES,
    TONE_MAP_WGSL, WEATHER_WGSL, checked_pipeline, compose_over_for, hf_header, join_with_header,
    joins, module_name, touches, uses_hf_alias,
};

/// One FSR pass: its group-1 layout (group 2 for ours) and pipeline.
pub(super) struct Pass {
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) pipeline: wgpu::ComputePipeline,
}

/// The bind groups of one encoded frame.
pub(crate) struct Fsr2Binds {
    pub(super) cb: wgpu::BindGroup,
    pub(super) input: wgpu::BindGroup,
    pub(super) spd_mips: wgpu::BindGroup,
    pub(super) reconstruct: wgpu::BindGroup,
    pub(super) depth_clip: wgpu::BindGroup,
    pub(super) lock: wgpu::BindGroup,
    pub(super) accumulate: wgpu::BindGroup,
    /// With sharpening on: RCAS and its workgroups.
    pub(super) rcas: Option<(wgpu::BindGroup, [u32; 2])>,
    pub(super) tone: wgpu::BindGroup,
    pub(super) bypass: bool,
    pub(super) render_groups: [u32; 2],
    pub(super) display_groups: [u32; 2],
    pub(super) spd_groups: [u32; 2],
}

impl Fsr2Binds {
    /// The dispatches of FSR 2's frame passes ([`FSR2_PASSES`], one slot each), after the
    /// composite, in AMD's order: our input pass, the luminance pyramid (`spd_mips`), reconstruct
    /// previous depth, depth clip, lock, accumulate, then RCAS (which tone maps into the frame's
    /// image) when sharpening is on, else our tone pass. Bypassed, the tone pass alone runs. The
    /// names of the dispatched slots go to [`Fsr2::dispatched`].
    pub(crate) fn passes<'a>(
        &'a self,
        fsr: &'a Fsr2,
        world: &'a wgpu::BindGroup,
        clouds_bsm: &'a wgpu::BindGroup,
    ) -> [Dispatches<'a>; FSR2_PASSES.len()] {
        let fsr_pass = |p: &'a Pass, b: &'a wgpu::BindGroup, workgroups: [u32; 2]| {
            Dispatches::one(Dispatch {
                pipeline: &p.pipeline,
                groups: [Some(&self.cb), Some(b), None, None],
                workgroups: [workgroups[0], workgroups[1], 1],
                indirect: None,
            })
        };
        let tone = Dispatches::one(Dispatch {
            pipeline: &fsr.tone.pipeline,
            groups: [Some(world), None, Some(&self.tone), None],
            workgroups: [self.display_groups[0], self.display_groups[1], 1],
            indirect: None,
        });
        let record = |passes: &[Dispatches<'a>; FSR2_PASSES.len()]| {
            let mut names = fsr
                .dispatched
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            names.clear();
            names.extend(
                FSR2_PASSES
                    .iter()
                    .zip(passes)
                    .filter(|(_, d)| !d.is_empty())
                    .map(|(n, _)| *n),
            );
        };
        if self.bypass {
            let mut passes: [Dispatches<'a>; FSR2_PASSES.len()] = Default::default();
            passes[FSR2_PASSES.len() - 1] = tone;
            record(&passes);
            return passes;
        }
        let (rcas, tone) = match &self.rcas {
            Some((b, workgroups)) => (fsr_pass(&fsr.rcas, b, *workgroups), Dispatches::default()),
            None => (Dispatches::default(), tone),
        };
        let passes = [
            Dispatches::one(Dispatch {
                pipeline: &fsr.input.pipeline,
                groups: [Some(world), Some(clouds_bsm), Some(&self.input), None],
                workgroups: [self.render_groups[0], self.render_groups[1], 1],
                indirect: None,
            }),
            fsr_pass(&fsr.spd_mips, &self.spd_mips, self.spd_groups),
            fsr_pass(&fsr.reconstruct, &self.reconstruct, self.render_groups),
            fsr_pass(&fsr.depth_clip, &self.depth_clip, self.render_groups),
            fsr_pass(&fsr.lock, &self.lock, self.render_groups),
            fsr_pass(&fsr.accumulate, &self.accumulate, self.display_groups),
            rcas,
            tone,
        ];
        record(&passes);
        passes
    }
}

/// Which groups an FSR 2 pass binds: ours read the frame's world at group 0 and the pass's at
/// 2, composed after the prelude ([`compose_over`]); AMD's read the constants at 0 and the
/// pass's at 1, after `const HDR: bool = true;` ([`join_with_header`]).
#[derive(Clone, Copy)]
pub(crate) enum Side {
    Ours,
    Amd,
}

/// One FSR 2 pass: its label, the WGSL modules its source joins in order, its entry point, whose
/// groups it binds, and its own bindings.
pub(crate) struct FsrPassSpec {
    pub(crate) label: &'static str,
    pub(crate) modules: &'static [&'static str],
    pub(crate) entry: &'static str,
    pub(crate) side: Side,
    pub(crate) io: &'static [(u32, Io)],
}

impl FsrPassSpec {
    /// The pass's composed source with `overrides` for `shader_f16`.
    pub(crate) fn compose_with_for(
        &self,
        overrides: &ModuleOverrides,
        shader_f16: bool,
    ) -> Composed {
        match self.side {
            Side::Ours => compose_over_for(self.modules, overrides, shader_f16),
            Side::Amd => {
                let uses_hf = self.modules.iter().any(|m| {
                    let text = module_name(m)
                        .and_then(|n| overrides.get(n))
                        .map_or(*m, String::as_str);
                    uses_hf_alias(text)
                });
                let prefix = if uses_hf { hf_header(shader_f16) } else { "" };
                join_with_header(
                    format!("{prefix}const HDR: bool = true;"),
                    self.modules,
                    overrides,
                )
            }
        }
    }

    /// The pass's built-in composed source for `shader_f16`.
    pub(crate) fn composed_for(&self, shader_f16: bool) -> String {
        self.compose_with_for(&NO_OVERRIDES, shader_f16).source
    }
}

const R32F: Io = Io::Store(wgpu::TextureFormat::R32Float);
const RG32F: Io = Io::Store(wgpu::TextureFormat::Rg32Float);
const RGBA8: Io = Io::Store(wgpu::TextureFormat::Rgba8Unorm);
const RGBA16F: Io = Io::Store(wgpu::TextureFormat::Rgba16Float);

/// FSR 2's passes in the order [`Fsr2::new`] builds them: our input and tone passes, then AMD's
/// luminance pyramid (`spd_mips`), reconstruct previous depth, depth clip, lock, accumulate and
/// RCAS.
pub(crate) const FSR2_PIPES: [FsrPassSpec; 8] = [
    FsrPassSpec {
        label: "fsr2 input",
        modules: &[
            COMMON_WGSL,
            HITREC_WGSL,
            EDITS_WGSL,
            CLOUDS_COMMON_WGSL,
            WEATHER_WGSL,
            FSR2_INPUT_WGSL,
        ],
        entry: "fsr2_input",
        side: Side::Ours,
        io: &[
            (0, Io::Float),
            (1, Io::Uint),
            (2, Io::Float),
            (3, Io::Uniform),
            (4, Io::Uniform),
            (5, R32F),
            (6, RG32F),
            (7, RGBA8),
            (8, Io::ReadStorage),
            (9, Io::Uniform),
        ],
    },
    FsrPassSpec {
        label: "fsr2 tone",
        modules: &[COMMON_WGSL, TONE_MAP_WGSL, FSR2_TONE_WGSL],
        entry: "tone",
        side: Side::Ours,
        io: &[(0, Io::Float), (1, RGBA8)],
    },
    FsrPassSpec {
        label: "fsr2 luminance pyramid",
        modules: &[FSR2_COMMON_WGSL, FSR2_LUMINANCE_PYRAMID_WGSL],
        entry: "spd_mips",
        side: Side::Amd,
        io: &[(0, Io::Float), (1, R32F)],
    },
    FsrPassSpec {
        label: "fsr2 reconstruct previous depth",
        modules: &[
            FSR2_COMMON_WGSL,
            FSR2_MOTION_WGSL,
            FSR2_RECONSTRUCT_ONLY_WGSL,
        ],
        entry: "reconstruct_and_dilate",
        side: Side::Amd,
        io: &[
            (0, Io::Float),
            (1, Io::Float),
            (2, Io::Float),
            (3, Io::Float),
            (4, Io::Storage),
            (5, R32F),
            (6, RG32F),
            (7, R32F),
        ],
    },
    FsrPassSpec {
        label: "fsr2 depth clip",
        modules: &[
            FSR2_COMMON_WGSL,
            FSR2_MOTION_WGSL,
            FSR2_DEPTH_CLIP_ONLY_WGSL,
        ],
        entry: "depth_clip",
        side: Side::Amd,
        io: &[
            (0, Io::Float),
            (1, Io::Float),
            (2, Io::Float),
            (3, Io::Float),
            (4, Io::Float),
            (5, Io::Float),
            (6, Io::Float),
            (7, Io::Float),
            (8, Io::ReadStorage),
            (9, RGBA16F),
            (10, RGBA8),
        ],
    },
    FsrPassSpec {
        label: "fsr2 lock",
        modules: &[FSR2_COMMON_WGSL, FSR2_LOCK_WGSL],
        entry: "compute_lock",
        side: Side::Amd,
        io: &[(0, Io::Float), (1, Io::Storage), (2, Io::Storage)],
    },
    FsrPassSpec {
        label: "fsr2 accumulate",
        modules: &[FSR2_COMMON_WGSL, FSR2_ACCUMULATE_WGSL],
        entry: "accumulate",
        side: Side::Amd,
        io: &[
            (0, Io::Float),
            (1, Io::Float),
            (2, Io::Float),
            (3, Io::Float),
            (4, Io::Float),
            (5, Io::Float),
            (6, Io::Float),
            (7, Io::Float),
            (8, Io::Storage),
            (9, RG32F),
            (10, RGBA16F),
            (11, RGBA8),
            (12, R32F),
        ],
    },
    FsrPassSpec {
        label: "fsr2 rcas",
        modules: &[FSR2_COMMON_WGSL, TONE_MAP_WGSL, FSR2_RCAS_WGSL],
        entry: "rcas",
        side: Side::Amd,
        io: &[(0, Io::Float), (1, Io::Float), (2, RGBA8), (3, Io::Float)],
    },
];

impl Fsr2 {
    /// FSR 2's pipelines and its resources for `render`-sized frames shown at `display`;
    /// `world_layout` is the frame's group 0, which our input and tone passes read.
    /// Builds all 8 compute pipelines across `threads` scoped threads (`crate::threads::run_jobs`,
    /// Plan 0190 Phase 2).
    pub(crate) fn new(
        device: &wgpu::Device,
        [world_layout, clouds_bsm_layout]: [&wgpu::BindGroupLayout; 2],
        render: [u32; 2],
        display: [u32; 2],
        settings: Fsr2Settings,
        overrides: &ModuleOverrides,
        threads: usize,
    ) -> Self {
        let cb_layout = io_layout(device, "fsr2 constants", &[Io::Uniform]);
        let layouts: [wgpu::BindGroupLayout; 8] = FSR2_PIPES
            .each_ref()
            .map(|spec| io_layout_at(device, spec.label, spec.io));
        let built: [std::sync::OnceLock<wgpu::ComputePipeline>; 8] =
            std::array::from_fn(|_| std::sync::OnceLock::new());
        let f16 = crate::frame::device_has_f16(device);
        crate::frame::run_jobs(threads.max(1), FSR2_PIPES.len(), |i| {
            let spec = &FSR2_PIPES[i];
            let groups = match spec.side {
                Side::Ours => vec![
                    Some(world_layout),
                    (i == 0).then_some(clouds_bsm_layout),
                    Some(&layouts[i]),
                ],
                Side::Amd => vec![Some(&cb_layout), Some(&layouts[i])],
            };
            let pipeline = if touches(spec.modules, overrides)
                && let Ok(p) = checked_pipeline(
                    device,
                    spec.label,
                    &spec.compose_with_for(overrides, f16),
                    &groups,
                    spec.entry,
                    &[],
                ) {
                p
            } else {
                compute_pipeline(
                    device,
                    spec.label,
                    spec.composed_for(f16),
                    &groups,
                    spec.entry,
                )
            };
            let _ = built[i].set(pipeline);
        });
        let mut iter = layouts.into_iter().zip(built).map(|(layout, pipe)| Pass {
            layout,
            pipeline: pipe.into_inner().expect("every FSR 2 pipeline job ran"),
        });
        let [
            input,
            tone,
            spd_mips,
            reconstruct,
            depth_clip,
            lock,
            accumulate,
            rcas,
        ] = std::array::from_fn(|_| iter.next().expect("8 FSR 2 passes"));
        // COPY_SRC: `debug::encoded_voxel_size` reads the constants back.
        let buffer = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
        };
        Self {
            cb_layout,
            input,
            spd_mips,
            reconstruct,
            depth_clip,
            lock,
            accumulate,
            rcas,
            tone,
            dispatched: std::sync::Mutex::new(Vec::new()),
            cb: buffer("fsr2 constants", size_of::<Fsr2Constants>() as u64),
            input_tuning: buffer("fsr2 input tuning", size_of::<InputUniform>() as u64),
            res: Resources::new(device, render, display, false),
            settings,
            bypass: false,
            debug: false,
            stages: false,
            pre_exposure: std::sync::Mutex::new(1.0),
        }
    }

    fn pass(&self, i: usize) -> &Pass {
        match i {
            0 => &self.input,
            1 => &self.tone,
            2 => &self.spd_mips,
            3 => &self.reconstruct,
            4 => &self.depth_clip,
            5 => &self.lock,
            6 => &self.accumulate,
            7 => &self.rcas,
            _ => unreachable!("FSR2_PIPES has 8 passes"),
        }
    }

    fn pass_mut(&mut self, i: usize) -> &mut Pass {
        match i {
            0 => &mut self.input,
            1 => &mut self.tone,
            2 => &mut self.spd_mips,
            3 => &mut self.reconstruct,
            4 => &mut self.depth_clip,
            5 => &mut self.lock,
            6 => &mut self.accumulate,
            7 => &mut self.rcas,
            _ => unreachable!("FSR2_PIPES has 8 passes"),
        }
    }

    /// Rebuilds every FSR 2 pipeline that joins a module of `changed` under `overrides` inside a
    /// validation error scope.
    pub(crate) fn rebuild(
        &self,
        device: &wgpu::Device,
        [world_layout, clouds_bsm_layout]: [&wgpu::BindGroupLayout; 2],
        changed: &[&'static str],
        overrides: &ModuleOverrides,
    ) -> Result<Vec<(usize, &'static str, wgpu::ComputePipeline)>, String> {
        let mut out = Vec::new();
        for (i, spec) in FSR2_PIPES.iter().enumerate() {
            if !joins(spec.modules, changed) {
                continue;
            }
            let layout = &self.pass(i).layout;
            let groups = match spec.side {
                Side::Ours => vec![
                    Some(world_layout),
                    (i == 0).then_some(clouds_bsm_layout),
                    Some(layout),
                ],
                Side::Amd => vec![Some(&self.cb_layout), Some(layout)],
            };
            let pipe = checked_pipeline(
                device,
                spec.label,
                &spec.compose_with_for(overrides, crate::frame::device_has_f16(device)),
                &groups,
                spec.entry,
                &[],
            )?;
            out.push((i, spec.label, pipe));
        }
        Ok(out)
    }

    /// Swaps in rebuilt FSR 2 pipelines ([`Fsr2::rebuild`]).
    pub(crate) fn swap(&mut self, rebuilt: Vec<(usize, &'static str, wgpu::ComputePipeline)>) {
        for (i, _, pipe) in rebuilt {
            self.pass_mut(i).pipeline = pipe;
        }
    }
}
