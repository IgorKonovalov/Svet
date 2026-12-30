//! The frame's readings: raw targets, counters, timers and the light summaries, as free
//! functions over a [`Frame`], re-exported by [`crate::debug`]. For tools and tests that
//! measure the renderer; the frame's own surface is what a consumer drives it with.

use super::*;

/// The temporal pass's counted store and column reads over the last submitted encode
/// (`counters[9]` under `COUNT_STORE`; 0 while `set_count_store` is off).
pub fn temporal_store_reads(frame: &Frame) -> u32 {
    let bytes = crate::readback::read_buffer(
        &frame.device,
        &frame.queue,
        &frame.baked.counters,
        super::baked::STORE_STATS_BYTES + super::baked::REJECTION_BYTES,
        4,
    );
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// The temporal pass's accumulated irradiance (rgba16float: the emissive part in rgb; in a
/// 1 at a fresh pixel, as [`irradiance`], else 0).
pub fn accumulated(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.accum[frame.cur]
}

/// The light pass's direct part (rgba16float: the list of lights' terms, each times its
/// colour, in rgb; their luminance in a; pre-exposed).
pub fn direct(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.direct
}

/// The temporal pass's accumulated direct part (rgba16float: as [`direct`]).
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

/// The far raster pass's record target (`r32uint`, the internal size) under the raster draw:
/// per pixel the nearest far fragment's material, face (bits 16..19: axis times 2, plus 1
/// facing +) and level (bits 19..21), with bit 31 set where it drew.
pub fn far_raster_record(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.far.record_target()
}

/// The far raster pass's plane target (`r32float`, the internal size): per pixel the nearest
/// far fragment's face plane in voxels on its axis, where the record has bit 31.
pub fn far_raster_plane(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.far.plane_target()
}

/// Number of `"far skirt"` compute dispatches recorded in the last encoded frame (`0` when
/// inactive or when `WorldSource::macro_surface` returned `None`).
pub fn far_skirt_dispatches(frame: &Frame) -> u32 {
    frame.far_skirt.dispatches()
}

/// Frame-side GPU bytes occupied by the lazy `"far skirt"` output target (`0` when inactive).
pub fn far_skirt_bytes(frame: &Frame) -> u64 {
    frame.far_skirt.bytes()
}

/// The `"far skirt"` pass's output target (`rgba16float`: pre-exposed rgb + `t_km` in a), or
/// `None` before it is lazily allocated.
pub fn far_skirt_output(frame: &Frame) -> Option<&wgpu::Texture> {
    (frame.far_skirt.bytes() > 0).then(|| frame.far_skirt.bound_tex(true))
}

/// The shader's frame of the frame being encoded (`Params.frame`): the clock a landing's fade
/// is stamped in, one more than this at the frame its list is applied in.
pub fn shader_frame(frame: &Frame) -> u32 {
    frame.state.frame
}

/// The light store's pool (`bake::Store`'s words: the header, the chunk table, the parent
/// tables, the blocks) as the frame's passes read it: a blocking read of the whole buffer.
pub fn read_store_pool(frame: &Frame) -> Vec<u32> {
    let pool = &frame.baked.pool;
    let bytes = crate::readback::read_buffer(&frame.device, &frame.queue, pool, 0, pool.size());
    bytemuck::pod_collect_to_vec(&bytes)
}

/// The sun term's pass in the last encoded frame (ADR-0112): the tiles it wrote and their
/// walks.
pub fn sun_term_run(frame: &Frame) -> super::SunTermRun {
    *frame
        .far_sun
        .last
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The far field's clip chunks the last frame's view would draw (inside the frustum and
/// their level's ring) that wait for an upload, uniform air in `world` aside: each a hole the
/// coarser level covers, or sky where none does. 0 before a frame with the far field drawn.
pub fn far_unmirrored_in_view(frame: &Frame, gpu: &GpuWorld, world: &svet_world::World) -> u32 {
    gpu.far_unmirrored_in_view(frame, world)
}

/// The far field's `levels` view when `on`: the shaded image with each hit tinted by its level
/// (near untinted; levels 1, 2 and 3 red, green and blue), from the hit record.
pub fn set_far_levels_view(frame: &mut Frame, on: bool) {
    frame.far.levels_view = on;
}

/// The far raster's control arm: with `on`, the pass draws every direction of each chunk in
/// one draw, as it does without the facing test; the image and the fragments shaded are the
/// same either way, the quads drawn are not ([`crate::RasterDrawn`]).
pub fn set_far_raster_all_faces(frame: &mut Frame, on: bool) {
    frame.far.all_faces = on;
}

/// Sets the far field's dissolve widths, voxels: the band before level 1's start where its
/// cells turn in by their hash, and the ramp past it where a far record's light goes from the
/// store's to the far estimate's (0 and 0: the hard switch; the default `[128, 128]`). For the
/// readings and the tests that compare widths.
pub fn set_far_seam(frame: &mut Frame, band: f32, ramp: f32) {
    frame.far.seam = [band.max(0.0), ramp.max(0.0)];
}

/// The hit buffer's record texture (rgba16uint: octahedral normal u and v as snorm16
/// bits, material id, flags: bit 0 hit, bit 1 field-surface hit, bit 2 translucent layers
/// in front, bits 3..5 the entry face's axis plus one, 0 for none).
pub fn hit_records(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.hit_info[frame.cur]
}

/// The lazy `128^3` `Rgba8Unorm` Perlin-Worley base cloud noise volume, or `None` while
/// clouds are off or not yet baked (ADR-0030).
pub fn cloud_noise_base(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.clouds.noise_base()
}

/// The lazy `32^3` `Rgba8Unorm` Worley detail cloud noise volume, or `None` while clouds are
/// off or not yet baked (ADR-0030).
pub fn cloud_noise_detail(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.clouds.noise_detail()
}

/// Forces `1x1` primary cloud marching when `on` (test hook for deterministic comparisons).
pub fn set_clouds_every_pixel(frame: &mut Frame, on: bool) {
    frame.clouds.every_pixel = on;
}

/// The `192 x 64` `Rgba16Float` upper-hemisphere `cloud_sky` LUT, or `None` while clouds are
/// inactive (ADR-0030).
pub fn cloud_sky_lut(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.clouds.sky_lut()
}

/// The reconstructed quarter-res `Rgba16Float` cumulus frame texture, or `None` while clouds
/// are inactive (ADR-0030).
pub fn cloud_frame(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.clouds.frame_tex(frame.cur)
}

/// The `512 x 512` `Rgba16Float` Beer Shadow Map written on the last encode, or `None` while
/// clouds are inactive (ADR-0030).
pub fn cloud_bsm(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.clouds.bsm_tex(frame.cur)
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

/// The optical liquid pass's additive radiance target (`rgba16float`, pre-exposed reflected +
/// in-scattered light; ADR-0029), `None` on dry worlds whose liquid targets are unallocated.
pub fn liquid_add(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.liquid.targets().map(|t| &t.add)
}

/// The optical liquid pass's multiplicative transmittance target (`rgba16float`: `(1 - F) * T`
/// in rgb, surface `t` in a or `-1` on dry pixels; ADR-0029), `None` on dry worlds.
pub fn liquid_mul(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.liquid.targets().map(|t| &t.mul)
}

/// The hit pass's per-pixel liquid record buffer (`16 B/px` `vec4<u32>`; ADR-0029), `None` on
/// dry worlds.
pub fn liquid_rec(frame: &Frame) -> Option<&wgpu::Buffer> {
    frame.liquid.targets().map(|t| &t.rec)
}

/// The active toroidal shallow-water heightfield texture (`512 x 512` `Rg32Float`:
/// `(eta_m, v_z_m_s)`, ADR-0135), `None` on dry worlds.
pub fn water_wave_height(frame: &Frame) -> Option<wgpu::Texture> {
    frame.liquid.waves.active_height_texture()
}

/// The toroidal shallow-water bathymetry cache (`512 x 512` `Rg32Float`:
/// `(z_surf_m, depth_H_m)`, ADR-0135), `None` on dry worlds.
pub fn water_wave_bathy(frame: &Frame) -> Option<wgpu::Texture> {
    frame.liquid.waves.bathy_texture()
}

/// Compute dispatches recorded inside the `"water wave"` pass slot on the last encode (`0` on dry
/// worlds; `1..=5` on liquid worlds across optional bathymetry refresh + `1..=4` substeps).
pub fn water_wave_dispatches(frame: &Frame) -> u32 {
    frame.liquid.waves.last_dispatches()
}

/// Current global `0.15 m` texel origin `(origin_x, origin_y)` of the `512 x 512` toroidal
/// shallow-water grid on `frame`.
pub fn water_wave_origin(frame: &Frame) -> [i32; 2] {
    frame.liquid.waves.origin_tex()
}

/// Bytes occupied by lazy Tier 3 GPU micro-rubble buffers on `frame` (`0` while idle).
pub fn rubble_bytes(frame: &Frame) -> u64 {
    frame.rubble.bytes()
}

/// Profile-derived chip ring capacity on `frame` (`65,536` `Floor`/`Rich`, `16,384` `Portable`).
pub fn rubble_capacity(frame: &Frame) -> u32 {
    frame.rubble.capacity()
}

/// Number of `"rubble step"` compute dispatches recorded on the last encode (`0` while idle).
pub fn rubble_step_dispatches(frame: &Frame) -> u32 {
    frame.rubble.last_step_dispatches()
}

/// Reads back the populated slots `[0..populated]` of `frame`'s GPU micro-rubble chip ring.
pub fn read_rubble_chips(frame: &Frame) -> Vec<crate::rubble::RubbleChip> {
    frame.rubble.read_chips(&frame.device, &frame.queue)
}

/// The hit positions the lighting passes read, the next or last encode's: the pixels of
/// [`irradiance`], [`accumulated`] and [`filtered`].
pub fn light_hit_positions(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.hit_pos[frame.cur]
}

/// The temporal pass's moments (rgba16float: luminance, its square, the age in frames).
pub fn moments(frame: &Frame) -> &wgpu::Texture {
    &frame.targets.moments[frame.cur]
}

/// The sky term's source words at a hit (`pair.wgsl`'s `SOURCE_*`, written into the
/// [`moments`]' w while the store's reads are counted). This one: no store face, an entity or
/// the sky off.
pub const SOURCE_NONE: u8 = 0;
/// The face's own cell holds a fresh record (no ray).
pub const SOURCE_RECORD: u8 = 1;
/// The face's own cell holds a record marked stale (the ray cast).
pub const SOURCE_RECORD_STALE: u8 = 2;
/// No record: the prior's value from the chunk's own summary (no ray).
pub const SOURCE_OWN_SUMMARY: u8 = 3;
/// No record: the prior's value from the column (no ray).
pub const SOURCE_COLUMN: u8 = 4;
/// No record and no prior's value (the ray cast).
pub const SOURCE_NO_VALUE: u8 = 5;
/// A prior's value where the ray was cast.
pub const SOURCE_MISMATCH: u8 = 6;
/// A held no-record arm's value from the level-1 parent's record.
pub const SOURCE_LEVEL1: u8 = 8;
/// A held no-record arm's value from the level-2 parent's record.
pub const SOURCE_LEVEL2: u8 = 9;
/// A held no-record arm's value from the graded horizon.
pub const SOURCE_HORIZON: u8 = 10;

/// The most a covered face's no-record value from summaries reads (`pair.wgsl`'s
/// `no_record_value`): a face whose hit, lifted along its normal, lies under its own column's
/// top. A summary is one mean by direction over its cell, roof and floor alike.
pub const COVER_CAP: f32 = 0.15;

/// The divisor of the source word in the moments' w (`pair.wgsl`'s `source_fraction`): the w
/// is the pixel's kind (0, 1 or 2, plus 4 where it passes around the spatial filter, ADR-0113)
/// plus the word over this, a fraction under 0.5 for every word.
pub const SOURCE_SCALE: f32 = 32.0;

/// The source word in a [`moments`] texel's w: its fraction times [`SOURCE_SCALE`].
pub fn source_word(w: f32) -> u8 {
    ((w - w.floor()) * SOURCE_SCALE).round() as u8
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

/// The `ComputePass` scopes opened by `Frame::encode`'s pass recorder (including exposure) on the
/// last encode; coalesced across both untimed (`None`) and whole-frame 2-timestamp
/// [`PassTimer::whole_frame`] modes (Plan 0151 Phase 5, Plan 0218 Phase 3).
pub fn compute_passes(frame: &Frame) -> u32 {
    frame
        .state
        .compute_passes
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// Bind groups the frame's passes created so far, FSR 2's and the exposure pass's
/// included: a pass takes its group back while what it binds is unchanged, so an encode
/// whose targets, buffers and passes the last two encodes also had creates none.
pub fn bind_groups_built(frame: &Frame) -> u64 {
    frame.binds.built().0 + frame.exposure.binds_built().0
}

/// Texture views the frame's bind groups and far-raster targets created so far
/// ([`bind_groups_built`]).
pub fn views_built(frame: &Frame) -> u64 {
    frame.binds.built().1 + frame.exposure.binds_built().1 + frame.far.views_built()
}

/// The restarts of the temporal history so far: each [`Frame::reset_history`] (a size, an
/// upscaler or a jitter change makes one) and each drop of the
/// upscaler's history alone ([`Frame::reset_upscaler_history`], a change of view). An
/// edit's history kill is not one.
pub fn history_restarts(frame: &Frame) -> u64 {
    frame.restarts.load(std::sync::atomic::Ordering::Relaxed)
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
/// [`Frame::prepare_startup`], [`Frame::prepare_entities`] and [`Frame::prepare_light_arms`]),
/// by label, with its wall time in ms, in build order: a reading of the driver's compile times.
/// A pipeline built on its first use is not listed.
pub fn pipeline_build_times(frame: &Frame) -> Vec<(&'static str, f64)> {
    frame.pipes.build_times()
}

/// Number of unbuilt pipelines [`Frame::prepare_startup`] would compile for `warmup` on
/// `frame` right now, for exact loading-bar denominators.
pub fn startup_pipeline_count(frame: &Frame, warmup: FrameWarmup) -> u64 {
    frame.startup_jobs(warmup).len() as u64
}

/// The exposure state buffer the exposure pass writes (28 bytes, `COPY_SRC`:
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

/// The aerial-perspective volume (rgba16float, an atlas of 32 x 32 froxels over view 0 a
/// depth slice, slice k at x from 32 k and ending at 32 km ((k + 1) / 32)^2: the light
/// scattered toward the camera times the sky's view scale in rgb, the mean transmittance in
/// a), `None` before the first sky.
pub fn aerial_volume(frame: &Frame) -> Option<&wgpu::Texture> {
    frame.sky.luts.as_ref().map(|l| &l.aerial)
}

/// The sky uniform the last encode wrote (`SkyUniform` in `sky_atmosphere.wgsl`), for a probe
/// that calls the sky's functions.
pub fn sky_uniform(frame: &Frame) -> &wgpu::Buffer {
    &frame.sky.uniform
}

/// Walks every LOD-only chunk at mip level `level` (`Some(1..=3)`) instead of picking by
/// distance, or `None` for distance selection. A test hook moved out of `RenderSettings`
/// (Plan 0158 Phase 2).
pub fn set_forced_level(frame: &mut Frame, level: Option<u32>) {
    frame.state.forced_level = level;
}

/// Fixes the probe volume's side at `axis` probes (a power of two in `4..=32`), or with `None`
/// lets it follow [`Lighting::lamp_reach`]. A test hook moved out of `RenderSettings`
/// (Plan 0158 Phase 2).
pub fn set_probe_axis(frame: &mut Frame, axis: Option<u32>) {
    frame.set_probe_axis(axis);
}

/// The aerial perspective's brute-force hook: with `on`, the aerial term integrated along
/// each internal pixel's ray to its hit with the volume's step in place of the volume (the
/// volume's reference), into a target of the internal size now.
pub fn set_aerial_brute_force(frame: &mut Frame, on: bool) {
    frame.set_aerial_brute_force(on);
}

/// `E_sky` (ADR-0070): six `vec4<f32>`, the sky's cosine-weighted irradiance about each
/// axis in face order (2 k toward -k, 2 k + 1 toward +k) in xyz, written by the last encode
/// with a sky set; zero before the first. `+z`'s w is the key light's irradiance on a
/// horizontal face at the base altitude, in luminance (the exposure's pivot).
pub fn sky_irradiance(frame: &Frame) -> &wgpu::Buffer {
    &frame.sky.irradiance
}

/// The voxel edge in metres the last encode wrote, read back from the GPU: FSR 2's
/// `viewSpaceToMetersFactor` (`None` without an FSR 2 upscaler) and the sky uniform's (0
/// before the first encode with a sky set). Both are the [`GpuWorld::voxel_size`] of the
/// mirror the encode drew. Read through the frame's own device and queue.
pub fn encoded_voxel_size(frame: &Frame) -> (Option<f32>, f32) {
    let word = |buffer: &wgpu::Buffer, at: usize| {
        let b = crate::readback::read_buffer(&frame.device, &frame.queue, buffer, at as u64, 4);
        f32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };
    let fsr = frame.up.fsr.as_ref().map(|f| {
        let at = std::mem::offset_of!(crate::fsr2::Fsr2Constants, view_space_to_meters);
        word(f.constants_buffer(), at)
    });
    let at = std::mem::offset_of!(crate::sky::SkyUniform, voxel_size);
    (fsr, word(&frame.sky.uniform, at))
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
/// [`Lighting::PROBE_RAYS`]); 0 with the channel or the lamp off, or the update off.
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
/// `crate::probes::WINDOW_SLICES` a frame, so the channel fills from zero faster.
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
/// sets `LIGHTING_LIGHTS_CHANGED`, as a changed list does ([`lights_changed`]).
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

/// Whether the last encode with history found the list changed (`LIGHTING_LIGHTS_CHANGED`):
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

/// Active `1024 x 1024` `Rg32Float` weather `FallMap` texture (`.r` `z_top_m`, `.g` `17x17`
/// closed height), or `None` while weather is clear / `WeatherQuality::Off` (`ADR-0031`).
pub fn fall_map(frame: &Frame) -> Option<wgpu::Texture> {
    frame.weather.fall_map_texture()
}

/// Snapshot of `FallMap` dirty-tile and slant-rebuild counters from the last encode.
pub fn fall_map_stats(frame: &Frame) -> crate::fall_map::FallMapStats {
    frame.weather.fall_map_stats()
}

/// Sets the outer sub-voxel ring radius in metres (`4.0..=44.0 m`, default `32.0 m`, `ADR-0129`).
pub fn set_grass_ring_radius_m(frame: &mut Frame, radius_m: f32) {
    frame.subvoxel.set_ring_radius_m(radius_m);
}

/// Fixed up-front VRAM bytes reserved for the sub-voxel directory, pool and work lists (`0`
/// while never activated; `<= 26 MiB` once active, `ADR-0129`).
pub fn subvoxel_reserved_bytes(frame: &Frame) -> u64 {
    frame.subvoxel.reserved_bytes()
}

/// Reads back live slot count, pool bytes and overflow count from the GPU sub-voxel allocator
/// header (`ADR-0129`).
pub fn subvoxel_stats(frame: &Frame) -> crate::subvoxel::SubvoxelStats {
    frame.subvoxel.read_stats(&frame.device, &frame.queue)
}

/// Frame-side GPU bytes occupied by the lazy 3D froxel targets (`0` while
/// [`crate::VolumetricQuality::Off`] or before participating media is active; ADR-0133).
pub fn froxel_bytes(frame: &Frame) -> u64 {
    frame.media.bytes()
}

/// Number of froxel compute dispatches (`0` or `3`) recorded on the last encode (ADR-0133).
pub fn froxel_dispatches(frame: &Frame) -> u32 {
    frame
        .media
        .last_dispatches
        .load(std::sync::atomic::Ordering::Relaxed)
}

/// The 3D `Rgba16Float` `scatter_hist` volume written on the last encode, or `None` before
/// froxel targets are allocated (ADR-0133).
pub fn froxel_scatter_hist(frame: &Frame) -> Option<&wgpu::Texture> {
    frame
        .media
        .targets
        .get()
        .map(|t| &t.scatter_hist[frame.cur])
}

/// Snapshot of `(aabb, frames_left)` currently retained in `History::dig_held` (bounded to
/// `<= MAX_EDITS`, Plan 0218 Phase 4).
pub fn dig_held_boxes(frame: &Frame) -> Vec<([[i32; 3]; 2], u8)> {
    frame
        .state
        .history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .dig_held
        .iter()
        .map(|e| (e.aabb, e.frames_left))
        .collect()
}
