//! Hot-reloading the frame's WGSL modules ([`Frame::reload_shaders`]) and its result types.

use super::*;

/// What [`Frame::reload_shaders`] swapped in: each rebuilt pipeline's label, in build order,
/// and the reload's wall time in ms (the stall of the frame it ran in).
#[derive(Debug, Clone)]
pub struct Reloaded {
    /// The rebuilt pipelines' labels; empty when no module's text changed.
    pub passes: Vec<&'static str>,
    /// The reload's wall time in ms.
    pub ms: f64,
}

/// A reload that did not compile: the modules whose text changed, and wgpu's message for the
/// first pipeline that failed, led by `file:line: ` where naga names a line
/// (`locate_message`). The frame keeps drawing with its old pipelines.
#[derive(Debug, Clone)]
pub struct ShaderError {
    /// The file names of the modules whose text changed.
    pub modules: Vec<String>,
    /// wgpu's message, located in its module.
    pub message: String,
}

impl std::fmt::Display for ShaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ShaderError {}

impl Frame {
    /// Rebuilds, from `modules` (each module's text by its file name, [`SHADER_MODULES`]),
    /// every built pipeline of the frame that joins a module whose text differs from the one
    /// in force: the hit pass, the frame pass table, the composite's FSR 2 variant, FSR 2,
    /// the sky LUT passes, the far raster pass, the far sun passes and the exposure pass. A
    /// name the table does not list is ignored, and a module absent from `modules` takes its
    /// built-in text. Each pipeline is created inside a validation error scope: on a clean
    /// build every rebuilt pipeline is swapped in, on an error none is and the frame draws on
    /// with its old pipelines. The frame stalls for the build.
    pub fn reload_shaders(&mut self, modules: &ModuleOverrides) -> Result<Reloaded, ShaderError> {
        let start = stopwatch();
        let next: ModuleOverrides = SHADER_MODULES
            .iter()
            .filter_map(|(name, text)| {
                let m = modules.get(*name).filter(|m| m.as_str() != *text)?;
                Some(((*name).to_string(), m.clone()))
            })
            .collect();
        let now = self.pipes.overrides();
        let changed: Vec<&'static str> = SHADER_MODULES
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| now.get(*name) != next.get(*name))
            .collect();
        if changed.is_empty() {
            return Ok(Reloaded {
                passes: Vec::new(),
                ms: ms_since(start),
            });
        }
        let err = |message| ShaderError {
            modules: changed.iter().map(|n| (*n).to_string()).collect(),
            message,
        };
        let hdr = self.up.composite_hdr.as_ref().map(|(layout, _)| layout);
        let rebuilt = self.pipes.rebuild(&self.device, &changed, &next, hdr)?;
        let fsr = match self.up.fsr.as_ref() {
            Some(f) => f
                .rebuild(
                    &self.device,
                    [&self.pipes.world_layout, &self.pipes.clouds_bsm_layout],
                    &changed,
                    &next,
                )
                .map_err(&err)?,
            None => Vec::new(),
        };
        let sky = self
            .sky
            .rebuild(&self.device, &self.pipes.clouds_layout, &changed, &next)
            .map_err(&err)?;
        let far = self
            .far
            .rebuild(&self.device, &changed, &next)
            .map_err(&err)?;
        let far_sun = self
            .far_sun
            .rebuild(&self.device, &changed, &next)
            .map_err(&err)?;
        let exposure = self
            .exposure
            .rebuild(&self.device, &changed, &next)
            .map_err(&err)?;
        let lightning = self
            .weather
            .lightning
            .rebuild(&self.device, &changed, &next)?;
        let precip = self
            .weather
            .precip
            .rebuild(&self.device, &changed, &next)
            .map_err(&err)?;
        let rubble_draw = self
            .rubble
            .rebuild_draw(&self.device, &changed, &next)
            .map_err(&err)?;
        let thermal_draw = self
            .media
            .thermal
            .rebuild(&self.device, &changed, &next)
            .map_err(&err)?;

        let mut passes = rebuilt.labels();
        passes.extend(fsr.iter().map(|(_, label, _)| *label));
        passes.extend(sky.iter().map(|(_, label, _)| *label));
        passes.extend(far.iter().map(|r| r.label));
        if far_sun.0.is_some() {
            passes.push("far sun");
        }
        if far_sun.1.is_some() {
            passes.push("far sun mips");
        }
        if exposure.is_some() {
            passes.push("exposure");
        }
        if lightning.is_some() {
            passes.push("lightning");
        }
        if precip.is_some() {
            passes.push("precip");
        }
        if rubble_draw.is_some() {
            passes.push("rubble draw");
        }
        if thermal_draw.is_some() {
            passes.push("thermal draw");
        }

        if let Some(pipe) = self.pipes.swap(rebuilt, next.clone())
            && let Some((_, old)) = self.up.composite_hdr.as_mut()
        {
            *old = pipe;
        }
        if let Some(f) = self.up.fsr.as_mut() {
            f.swap(fsr);
        }
        self.sky.swap(sky, &next);
        self.far.swap(far, &next);
        self.far_sun.swap(far_sun, &next);
        if let Some(pipe) = exposure {
            self.exposure.swap(pipe);
        }
        self.weather.lightning.swap(lightning, &next);
        self.weather.precip.swap(precip, &next);
        self.rubble.swap_draw(rubble_draw, &next);
        self.media.thermal.swap(thermal_draw, &next);
        Ok(Reloaded {
            passes,
            ms: ms_since(start),
        })
    }
}
