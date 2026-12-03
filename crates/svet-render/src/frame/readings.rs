//! The frame's readings: raw targets, counters, timers and the light summaries, as free
//! functions over a [`Frame`], re-exported by [`crate::debug`]. For tools and tests that
//! measure the renderer; the frame's own surface is what a consumer drives it with.

use super::*;

/// The temporal pass's accumulated irradiance (rgba16float: the emissive part in rgb; in a
/// 1 at a fresh pixel, as [`Frame::irradiance`], else 0).
pub fn accumulated(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.accum[frame.cur]
}

/// The light pass's direct part (rgba16float: the list of lights' terms, each times its
/// colour, in rgb; their luminance in a; pre-exposed).
pub fn direct(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.direct
}

/// The temporal pass's accumulated direct part (rgba16float: as [`Frame::direct`]).
pub fn direct_accumulated(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.direct_accum[frame.cur]
}

/// The filter's output, the irradiance the composite shades with when the filter runs
/// (rgba16float: irradiance rgb, variance a): the target the last of
/// [`Lighting::atrous_iterations`] wrote.
pub fn filtered(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.filter[frame.state.lighting.atrous_count() % 2]
}

/// The hit buffer's position texture the next or last encode writes (rgba32float: world
/// position in voxels, then `t`, `3e38` on a miss).
pub fn hit_positions(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.hit_pos[frame.cur]
}

/// The hit buffer's record texture (rgba16uint: octahedral normal u and v as snorm16
/// bits, material id, flags: bit 0 hit, bit 1 field-surface hit, bit 2 translucent layers
/// in front, bits 3..5 the entry face's axis plus one, 0 for none).
pub fn hit_records(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.hit_info[frame.cur]
}

/// The light pass's irradiance (rgba16float: the emissive sample in rgb; in a 1 at a fresh
/// pixel, one whose shadow ray entered the box of an entity with a moved part or whose hit
/// is a moved part's voxel, else 0; in the steps view the list's shadow rays' counters, the
/// rays cast in a).
pub fn irradiance(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.irradiance
}

/// The translucent solid in front of each hit (rgba16float: its reflected light before
/// exposure in rgb, the luminance of its transmittance in a; ADR-0047).
pub fn layers(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.layer
}

/// The lighting grid's hit positions the next or last encode writes: [`Frame::hit_positions`]
/// at the full tier, the half tier's downsampled hits otherwise; the pixels of
/// [`Frame::irradiance`], [`Frame::accumulated`] and [`Frame::filtered`].
pub fn light_hit_positions(frame: &Frame) -> &wgpu::Texture {
    frame.targets.lit_pos(frame.cur)
}

/// The temporal pass's moments (rgba16float: luminance, its square, the age in frames).
pub fn moments(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.moments[frame.cur]
}

/// The temporal pass's visibility pair (rgba16float, ADR-0070): the sky visibility's
/// running mean in r, the key light's in g (0), the sky's short mean in b, its age in a.
pub fn visibility_pair(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.pair[frame.cur]
}

/// The light pass's visibility samples (rgba8unorm, ADR-0070): the sky rays' share that
/// reached the sky in r, and 1 in a where the sky rays were cast this frame, else 0.
pub fn visibility_samples(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.vis
}

/// The copy of the double-buffered targets the last (or next) encode writes.
pub fn current_copy(frame: &Frame) -> usize {
    frame.cur
}

/// The composite capture the last encode wrote, or `None` while it is off.
pub fn composite_capture(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.composite_capture.as_ref()
}

/// The a-trous iterations the last encode recorded: [`Lighting::atrous_count`] while the
/// filter runs, 0 while it is off or the view does not shade.
pub fn atrous_dispatches(frame: &Frame) -> u32 {
    frame
        .state
        .atrous_dispatches
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// Bind groups the frame's passes created so far, FSR 2's and the exposure pass's
/// included: a pass takes its group back while what it binds is unchanged, so an encode
/// whose targets, buffers and passes the last two encodes also had creates none.
pub fn bind_groups_built(frame: &Frame) -> u64 {
    frame.binds.built().0 + frame.exposure.binds_built().0
}

/// Texture views the frame's bind groups created so far ([`Frame::bind_groups_built`]).
pub fn views_built(frame: &Frame) -> u64 {
    frame.binds.built().1 + frame.exposure.binds_built().1
}

/// The gradient pass's strata, one texel per 3 x 3 lighting pixels (rgba16float: lambda,
/// the re-shaded and the last frame's direct luminance, 0); all 0 outside the gradient mode.
pub fn gradient_strata(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.strata
}

/// The restarts of the temporal history so far: each [`Frame::reset_history`] (a size, an
/// upscaler, a jitter or a lighting resolution change makes one) and each drop of the
/// upscaler's history alone ([`Frame::reset_upscaler_history`], a change of view). An
/// edit's history kill is not one.
pub fn history_restarts(frame: &Frame) -> u64 {
    frame.restarts
}

/// `Params.history` (bit 0 the lighting history, bit 1 the upscaler's) and `Params.lighting`
/// as the last encode wrote them to the GPU: a reading of which frame-wide flags a frame
/// raised.
pub fn last_encoded_flags(frame: &Frame) -> (u32, u32) {
    let [h, l] = &frame.state.last_flags;
    (
        h.load(std::sync::atomic::Ordering::Relaxed),
        l.load(std::sync::atomic::Ordering::Relaxed),
    )
}

/// Each pipeline the frame's start-up builds have created so far (its creation, then
/// [`Frame::prepare_entities`] and [`Frame::prepare_light_arms`]), by label, with its wall
/// time in ms, in build order: a reading of the driver's compile times. A pipeline built
/// on its first use is not listed.
pub fn pipeline_build_times(frame: &Frame) -> Vec<(&'static str, f64)> {
    frame.pipes.build_times()
}

/// The exposure's highlight state the exposure pass writes (16 bytes, `COPY_SRC`:
/// [`crate::exposure::ExposureHighlight::from_bytes`] reads a copy), for tests and tools.
pub fn exposure_highlight(frame: &Frame) -> &wgpu::Buffer {
    frame.exposure.highlight()
}

/// The exposure state buffer the exposure pass writes (32 bytes, `COPY_SRC`:
/// [`crate::exposure::ExposureState::from_bytes`] reads a copy), for tests and tools.
pub fn exposure_state(frame: &Frame) -> &wgpu::Buffer {
    frame.exposure.state()
}

/// The meter's tiles the composite writes (`COPY_SRC`): per 8 x 8 workgroup of the
/// internal target, row-major over `ceil(w / 8) x ceil(h / 8)`, the sum of its pixels'
/// clamped log2 luminance, their count, the count of those that are sky (a miss) and 0, as
/// four `f32`.
pub fn exposure_tiles(frame: &Frame) -> &wgpu::Buffer {
    &frame.targets.tiles
}

/// The transmittance LUT (rgba16float, 256 x 64, by `transmittance_uv` in
/// `sky_atmosphere.wgsl`), the sky-view LUT (rgba32float, 192 x 108, radiance times
/// the sky's view scale) and the multiple-scattering LUT (rgba16float, 32 x 32), `None`
/// before the first sky.
pub fn sky_luts(frame: &Frame) -> Option<[&wgpu::Texture; 3]> {
    frame
        .sky
        .luts
        .as_ref()
        .map(|l| [&l.transmittance, &l.view, &l.multiscatter])
}

/// `E_sky` (ADR-0070): six `vec4<f32>`, the sky's cosine-weighted irradiance about each
/// axis in face order (2 k toward -k, 2 k + 1 toward +k) in xyz, written by the last encode
/// with a sky set; zero before the first. `+z`'s w is the key light's irradiance on a
/// horizontal face at the base altitude, in luminance (the exposure's anchored ceiling).
pub fn sky_irradiance(frame: &Frame) -> &wgpu::Buffer {
    &frame.sky.irradiance
}

/// The probe trace, blend and gather dispatches the last encode recorded: 0 with the lamp
/// off or the channel off.
pub fn probe_dispatches(frame: &Frame) -> u32 {
    frame
        .probe
        .dispatches
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// Probe rays the last encode dispatched (update-list entries times
/// [`Lighting::probe_rays`]); 0 with the channel or the lamp off, or the update off.
pub fn traced_probe_rays(frame: &Frame) -> u64 {
    frame
        .probe
        .traced_rays
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the last encode's probe update ran inside a light-change window: the channel
/// starting (the lamp switched on, the channel turned on, the volume rebuilt) or a change of
/// the lamp's parameters or shadow walk clears every probe's state and opens one for
/// [`crate::probes::WINDOW_FRAMES`] encoded frames with a probe update; a change inside it
/// restarts it. In the window the update refreshes one probe in
/// [`crate::probes::WINDOW_SLICES`] a frame, so the channel fills from zero faster.
pub fn probe_light_window(frame: &Frame) -> bool {
    frame
        .probe
        .light_window
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// The gather's indirect irradiance on the lighting grid (rgba16float, rgb).
pub fn indirect_irradiance(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.indirect
}

/// Whether the last encode with history found the headlamp's light changed: the lamp's
/// switch, its parameters or its shadow walk differ from the encode before. Such a frame
/// sets [`LIGHTING_LIGHTS_CHANGED`], as a changed list does ([`Frame::lights_changed`]).
pub fn lamp_changed(frame: &Frame) -> bool {
    frame
        .state
        .lamp_changed
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the last encode with history raised the sky-change bit: the sky jumped (its
/// key light turned by more than its angular radius, switched body or changed
/// illuminance, its scale changed, or it was set or cleared). A drift raises nothing.
pub fn sky_changed(frame: &Frame) -> bool {
    frame.sky.changed.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the last encode with history found the list changed ([`LIGHTING_LIGHTS_CHANGED`]):
/// a list light added, removed or changed in any field, the lamp switched, its parameters
/// or its shadow walk changed. The headlamp following the camera is not a change.
pub fn lights_changed(frame: &Frame) -> bool {
    frame
        .state
        .lights
        .changed
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// The lights of the last [`Frame::set_lights`] past the cap: past fifteen while the lamp
/// is on, past sixteen while it is off, under the default cap.
pub fn lights_over_cap(frame: &Frame) -> u32 {
    let cap = frame
        .state
        .lights
        .cap
        .saturating_sub(usize::from(frame.state.lighting.lamp));
    frame.state.lights.given_len.saturating_sub(cap) as u32
}

impl Frame {
    /// Moved to [`crate::debug::accumulated`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::accumulated`")]
    pub fn accumulated(&self) -> &wgpu::Texture {
        crate::debug::accumulated(self)
    }

    /// Moved to [`crate::debug::direct`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::direct`")]
    pub fn direct(&self) -> &wgpu::Texture {
        crate::debug::direct(self)
    }

    /// Moved to [`crate::debug::direct_accumulated`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::direct_accumulated`"
    )]
    pub fn direct_accumulated(&self) -> &wgpu::Texture {
        crate::debug::direct_accumulated(self)
    }

    /// Moved to [`crate::debug::filtered`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::filtered`")]
    pub fn filtered(&self) -> &wgpu::Texture {
        crate::debug::filtered(self)
    }

    /// Moved to [`crate::debug::hit_positions`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::hit_positions`")]
    pub fn hit_positions(&self) -> &wgpu::Texture {
        crate::debug::hit_positions(self)
    }

    /// Moved to [`crate::debug::hit_records`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::hit_records`")]
    pub fn hit_records(&self) -> &wgpu::Texture {
        crate::debug::hit_records(self)
    }

    /// Moved to [`crate::debug::irradiance`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::irradiance`")]
    pub fn irradiance(&self) -> &wgpu::Texture {
        crate::debug::irradiance(self)
    }

    /// Moved to [`crate::debug::layers`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::layers`")]
    pub fn layers(&self) -> &wgpu::Texture {
        crate::debug::layers(self)
    }

    /// Moved to [`crate::debug::light_hit_positions`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::light_hit_positions`"
    )]
    pub fn light_hit_positions(&self) -> &wgpu::Texture {
        crate::debug::light_hit_positions(self)
    }

    /// Moved to [`crate::debug::moments`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::moments`")]
    pub fn moments(&self) -> &wgpu::Texture {
        crate::debug::moments(self)
    }

    /// Moved to [`crate::debug::visibility_pair`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::visibility_pair`")]
    pub fn visibility_pair(&self) -> &wgpu::Texture {
        crate::debug::visibility_pair(self)
    }

    /// Moved to [`crate::debug::visibility_samples`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::visibility_samples`"
    )]
    pub fn visibility_samples(&self) -> &wgpu::Texture {
        crate::debug::visibility_samples(self)
    }

    /// Moved to [`crate::debug::current_copy`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::current_copy`")]
    pub fn current_copy(&self) -> usize {
        crate::debug::current_copy(self)
    }

    /// Moved to [`crate::debug::composite_capture`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::composite_capture`")]
    pub fn composite_capture(&self) -> Option<&wgpu::Texture> {
        crate::debug::composite_capture(self)
    }

    /// Moved to [`crate::debug::atrous_dispatches`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::atrous_dispatches`")]
    pub fn atrous_dispatches(&self) -> u32 {
        crate::debug::atrous_dispatches(self)
    }

    /// Moved to [`crate::debug::bind_groups_built`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::bind_groups_built`")]
    pub fn bind_groups_built(&self) -> u64 {
        crate::debug::bind_groups_built(self)
    }

    /// Moved to [`crate::debug::views_built`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::views_built`")]
    pub fn views_built(&self) -> u64 {
        crate::debug::views_built(self)
    }

    /// Moved to [`crate::debug::gradient_strata`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::gradient_strata`")]
    pub fn gradient_strata(&self) -> &wgpu::Texture {
        crate::debug::gradient_strata(self)
    }

    /// Moved to [`crate::debug::history_restarts`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::history_restarts`")]
    pub fn history_restarts(&self) -> u64 {
        crate::debug::history_restarts(self)
    }

    /// Moved to [`crate::debug::last_encoded_flags`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::last_encoded_flags`"
    )]
    pub fn last_encoded_flags(&self) -> (u32, u32) {
        crate::debug::last_encoded_flags(self)
    }

    /// Moved to [`crate::debug::pipeline_build_times`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::pipeline_build_times`"
    )]
    pub fn pipeline_build_times(&self) -> Vec<(&'static str, f64)> {
        crate::debug::pipeline_build_times(self)
    }

    /// Moved to [`crate::debug::exposure_highlight`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::exposure_highlight`"
    )]
    pub fn exposure_highlight(&self) -> &wgpu::Buffer {
        crate::debug::exposure_highlight(self)
    }

    /// Moved to [`crate::debug::exposure_state`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::exposure_state`")]
    pub fn exposure_state(&self) -> &wgpu::Buffer {
        crate::debug::exposure_state(self)
    }

    /// Moved to [`crate::debug::exposure_tiles`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::exposure_tiles`")]
    pub fn exposure_tiles(&self) -> &wgpu::Buffer {
        crate::debug::exposure_tiles(self)
    }

    /// Moved to [`crate::debug::sky_luts`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::sky_luts`")]
    pub fn sky_luts(&self) -> Option<[&wgpu::Texture; 3]> {
        crate::debug::sky_luts(self)
    }

    /// Moved to [`crate::debug::sky_irradiance`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::sky_irradiance`")]
    pub fn sky_irradiance(&self) -> &wgpu::Buffer {
        crate::debug::sky_irradiance(self)
    }

    /// Moved to [`crate::debug::probe_dispatches`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::probe_dispatches`")]
    pub fn probe_dispatches(&self) -> u32 {
        crate::debug::probe_dispatches(self)
    }

    /// Moved to [`crate::debug::traced_probe_rays`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::traced_probe_rays`")]
    pub fn traced_probe_rays(&self) -> u64 {
        crate::debug::traced_probe_rays(self)
    }

    /// Moved to [`crate::debug::probe_light_window`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::probe_light_window`"
    )]
    pub fn probe_light_window(&self) -> bool {
        crate::debug::probe_light_window(self)
    }

    /// Moved to [`crate::debug::indirect_irradiance`].
    #[deprecated(
        since = "0.92.0",
        note = "use `svet_render::debug::indirect_irradiance`"
    )]
    pub fn indirect_irradiance(&self) -> &wgpu::Texture {
        crate::debug::indirect_irradiance(self)
    }

    /// Moved to [`crate::debug::lamp_changed`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::lamp_changed`")]
    pub fn lamp_changed(&self) -> bool {
        crate::debug::lamp_changed(self)
    }

    /// Moved to [`crate::debug::sky_changed`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::sky_changed`")]
    pub fn sky_changed(&self) -> bool {
        crate::debug::sky_changed(self)
    }

    /// Moved to [`crate::debug::lights_changed`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::lights_changed`")]
    pub fn lights_changed(&self) -> bool {
        crate::debug::lights_changed(self)
    }

    /// Moved to [`crate::debug::lights_over_cap`].
    #[deprecated(since = "0.92.0", note = "use `svet_render::debug::lights_over_cap`")]
    pub fn lights_over_cap(&self) -> u32 {
        crate::debug::lights_over_cap(self)
    }
}
