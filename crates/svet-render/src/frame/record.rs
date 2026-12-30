//! Frame pass recording and ComputePass coalescing extracted from `encode.rs`.

use super::*;

impl Frame {
    /// FSR 2's bind groups for the frame `p` over voxels `voxel_size` metres on an edge, its
    /// inputs prepared and its exposure copied in; `None` outside FSR mode.
    pub(super) fn fsr_frame(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        p: &Params,
        bloom: bool,
        voxel_size: f32,
        liquid_active: bool,
    ) -> Option<(&Fsr2, crate::fsr2::Fsr2Binds)> {
        let device = &self.device;
        let queue = &self.queue;
        let t = &self.targets;
        let c = self.cur;
        let fsr_binds = self.up.fsr.as_ref().map(|f| {
            (
                f,
                f.prepare(
                    device,
                    queue,
                    p,
                    &crate::fsr2::FrameInputs {
                        hit_pos: &t.hit_pos[c],
                        hit_info: &t.hit_info[c],
                        layer: &t.layer,
                        edits: &self.state.edits,
                        liquid_rec: self.liquid.rec_buffer(liquid_active),
                        subvoxel_uniform: &self.subvoxel.hit_uniform,
                        output: &t.output,
                        blue_noise: &self.state.blue_noise,
                        cur: c,
                        dt: self.dt,
                        binds: &self.binds,
                        bloomed: self.bloom().filter(|_| bloom).and_then(Bloom::output),
                        voxel_size,
                    },
                ),
            )
        });
        if let Some(f) = &self.up.fsr {
            f.copy_exposure(
                encoder,
                self.exposure.state(),
                matches!(self.state.lighting.exposure, Exposure::Auto(_)),
                p.history & 2 == 0,
            );
        }
        fsr_binds
    }

    /// The filter's dispatches (the variance pass and the a-trous iterations), empty when it
    /// does not run.
    pub(super) fn filter_dispatches<'a>(&'a self, binds: &'a Binds<'_>) -> Dispatches<'a> {
        let device = &self.device;
        let t = &self.targets;
        let world = &binds.world_bind;
        let full = [t.width, t.height].map(|n| n.div_ceil(WORKGROUP));
        let mut atrous = Dispatches::default();
        if binds.filtering {
            atrous.push(frame_pass(
                world,
                self.pipes.pipeline(device, P_VARIANCE),
                &binds.variance_bind,
                2,
                full,
            ));
            for b in &binds.atrous_binds {
                atrous.push(frame_pass(
                    world,
                    self.pipes.pipeline(device, P_ATROUS),
                    b,
                    2,
                    full,
                ));
            }
        }
        let iterations = if binds.filtering {
            binds.atrous_binds.len() as u32
        } else {
            0
        };
        self.state
            .atrous_dispatches
            .store(iterations, std::sync::atomic::Ordering::Relaxed);
        atrous
    }

    /// Records each pass of `passes` in [`FRAME_PASSES`] order, the composite's capture after
    /// the composite, post-FSR 2 render passes (`"rubble draw"`, `"lightning"`, `"precip"`), and
    /// the exposure pass last. Untimed and [`PassTimer::whole_frame`] encodes coalesce consecutive
    /// compute dispatches (including exposure when `"rubble draw"` and `"lightning"` are absent)
    /// into one `ComputePass`, splitting around encoder-level texture copies and before
    /// `"rubble draw"`/`"lightning"` so both read this frame's exposure state before `"exposure"`
    /// updates it; per-pass timed encodes skip 0-dispatch passes so `PassTimer::resolve` resolves
    /// only written timestamp pairs (Plan 0151 Phase 5, Plan 0218 Phase 3).
    pub(super) fn record_passes<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        passes: impl Iterator<Item = Dispatches<'a>>,
        p: &Params,
        binds: &Binds<'_>,
        timer: Option<&PassTimer>,
    ) {
        let pass_count = match timer {
            Some(timer) if !timer.whole_frame() => {
                self.record_passes_timed(encoder, passes, p, binds, timer)
            }
            whole => self.record_passes_untimed(encoder, passes, p, binds, whole),
        };
        self.state
            .compute_passes
            .store(pass_count, std::sync::atomic::Ordering::Relaxed);
    }

    fn record_passes_timed<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        passes: impl Iterator<Item = Dispatches<'a>>,
        p: &Params,
        binds: &Binds<'_>,
        timer: &PassTimer,
    ) -> u32 {
        let device = &self.device;
        let queue = &self.queue;
        let t = &self.targets;
        let rubble_draw_pass = FRAME_PASSES.len() as u32 - 5;
        let thermal_draw_pass = FRAME_PASSES.len() as u32 - 4;
        let lightning_pass = FRAME_PASSES.len() as u32 - 3;
        let precip_pass = FRAME_PASSES.len() as u32 - 2;
        let exposure_pass = FRAME_PASSES.len() as u32 - 1;
        let mut pass_count = 0u32;
        for (i, dispatches) in passes.enumerate() {
            if FRAME_PASSES[i] == BLOOM_PASSES[0] {
                self.copy_tone_input(encoder);
            }
            if dispatches.is_empty() {
                continue;
            }
            // The far raster pass wrote its own timestamps when it drew.
            if FRAME_PASSES[i] == "far raster" && self.far.recorded() {
                continue;
            }
            pass_count += 1;
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(FRAME_PASSES[i]),
                timestamp_writes: Some(timer.writes_at(i as u32)),
            });
            for d in dispatches.iter() {
                d.record(&mut pass);
            }
            drop(pass);
            if FRAME_PASSES[i] == "composite"
                && self.up.fsr.is_none()
                && let Some(capture) = &self.composite_capture
            {
                encoder.copy_texture_to_texture(
                    t.output.as_image_copy(),
                    capture.as_image_copy(),
                    capture.size(),
                );
            }
        }
        if let Some(plan) = binds.rubble_draw.as_ref() {
            self.rubble.encode_draw(
                device,
                encoder,
                &t.output_view,
                plan,
                (timer.passes() > rubble_draw_pass)
                    .then(|| timer.render_writes_at(rubble_draw_pass)),
            );
        }
        if let Some(plan) = binds.thermal_draw.as_ref() {
            self.encode_thermal_draw(
                encoder,
                plan,
                (timer.passes() > thermal_draw_pass)
                    .then(|| timer.render_writes_at(thermal_draw_pass)),
            );
        }
        if let Some(plan) = binds.lightning.as_ref() {
            self.encode_lightning(
                encoder,
                plan,
                (timer.passes() > lightning_pass).then(|| timer.render_writes_at(lightning_pass)),
            );
        }
        if let Some(plan) = binds.precip.as_ref() {
            self.encode_precip(
                encoder,
                plan,
                (timer.passes() > precip_pass).then(|| timer.render_writes_at(precip_pass)),
            );
        }
        pass_count += 1;
        self.exposure.encode(
            device,
            queue,
            encoder,
            [&t.tiles, &self.sky.irradiance],
            &self.exposure_uniform(p),
            (timer.passes() > exposure_pass).then(|| timer.writes_at(exposure_pass)),
        );
        pass_count
    }

    fn record_passes_untimed<'a>(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        passes: impl Iterator<Item = Dispatches<'a>>,
        p: &Params,
        binds: &Binds<'_>,
        whole: Option<&PassTimer>,
    ) -> u32 {
        let device = &self.device;
        let queue = &self.queue;
        let t = &self.targets;
        let mut pass_count = 0u32;
        let exp_bind = self.exposure.prepare(
            device,
            queue,
            [&t.tiles, &self.sky.irradiance],
            &self.exposure_uniform(p),
        );
        let want_tone_copy = self.up.tone_input.is_some() && self.up.fsr.is_some();
        let want_capture = self.up.fsr.is_none() && self.composite_capture.is_some();
        let mut tone_copied = false;
        let mut captured = false;
        let defer_exposure = binds.rubble_draw.is_some()
            || binds.thermal_draw.is_some()
            || binds.lightning.is_some();
        let mut iter = passes.enumerate().peekable();
        loop {
            let mut do_tone_copy = false;
            let mut do_capture = false;
            let mut done = false;
            let will_split = (want_tone_copy && !tone_copied) || (want_capture && !captured);
            let is_final_pass = !will_split && !defer_exposure && binds.precip.is_none();
            {
                pass_count += 1;
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("frame compute"),
                    timestamp_writes: whole.and_then(|w| w.compute_whole_frame(is_final_pass)),
                });
                loop {
                    let Some(&(i, _)) = iter.peek() else {
                        if !defer_exposure {
                            self.exposure.dispatch(&mut pass, &exp_bind);
                        }
                        done = true;
                        break;
                    };
                    if want_tone_copy && !tone_copied && FRAME_PASSES[i] == BLOOM_PASSES[0] {
                        do_tone_copy = true;
                        tone_copied = true;
                        break;
                    }
                    let (i, dispatches) = iter.next().expect("peeked above");
                    if dispatches.is_empty()
                        || (FRAME_PASSES[i] == "far raster" && self.far.recorded())
                    {
                        continue;
                    }
                    for d in dispatches.iter() {
                        d.record(&mut pass);
                    }
                    if want_capture && !captured && FRAME_PASSES[i] == "composite" {
                        do_capture = true;
                        captured = true;
                        break;
                    }
                }
            }
            if do_tone_copy {
                self.copy_tone_input(encoder);
            }
            if do_capture && let Some(capture) = &self.composite_capture {
                encoder.copy_texture_to_texture(
                    t.output.as_image_copy(),
                    capture.as_image_copy(),
                    capture.size(),
                );
            }
            if done {
                break;
            }
        }
        if defer_exposure {
            if let Some(plan) = binds.rubble_draw.as_ref() {
                self.rubble
                    .encode_draw(device, encoder, &t.output_view, plan, None);
            }
            if let Some(plan) = binds.thermal_draw.as_ref() {
                self.encode_thermal_draw(encoder, plan, None);
            }
            if let Some(plan) = binds.lightning.as_ref() {
                self.encode_lightning(encoder, plan, None);
            }
            if let Some(plan) = binds.precip.as_ref() {
                self.encode_precip(encoder, plan, None);
            }
            pass_count += 1;
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("exposure"),
                    timestamp_writes: whole.and_then(|w| w.compute_whole_frame(true)),
                });
                self.exposure.dispatch(&mut pass, &exp_bind);
            }
            self.exposure.finish(encoder);
        } else {
            self.exposure.finish(encoder);
            if let Some(plan) = binds.precip.as_ref() {
                self.encode_precip(
                    encoder,
                    plan,
                    whole.and_then(PassTimer::end_whole_frame_render),
                );
            }
        }
        pass_count
    }

    /// Encodes the frame `input` describes over `world` alone, with no history, and submits
    /// the work; the frame loop's history is left as it was.
    #[cfg(feature = "test-support")]
    pub(crate) fn submit_alone(&self, world: &GpuWorld, input: &FrameInput) {
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let params = &input.uniform;
        self.encode_with(&mut enc, world, params, None, Keep::Alone);
        self.queue.submit([enc.finish()]);
    }
}
