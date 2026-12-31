//! The frame's exposure (ADR-0033): the composite's meter, the exposure pass that turns it into
//! the state the next frame reads, and a ring of read-back buffers that hands that state to the
//! CPU a few frames late without waiting.
//!
//! The meter: in the shaded view the composite adds, per 8 x 8 workgroup of the internal
//! target, `clamp(log2(max(Y, 2^-16)), -16, 16)` of each pixel's radiance before exposure and
//! before the tone map (Rec. 709 luminance `Y`), a count of 1 and a sky count of 1 for a pixel
//! that is sky (a miss), into one tile each (four `f32`, the last 0). The exposure pass
//! (`exposure.wgsl`, one workgroup of 256, run last in the frame) weights tile `i` by
//! [`Metering::weight`] and writes `sum(w S) / sum(w n)` into the state's `metered_log2` and
//! `sum(w k) / sum(w n)`, the share of the view that is sky, into its `sky`.
//!
//! The exposure is [`Exposure::Manual`] or [`Exposure::Auto`]. In auto the pass steps an adapted
//! level `a` (log2 luminance) toward the meter `t` by [`AutoExposure::step`] over the caller's
//! `dt` (`Frame::set_dt`), and the next frame's exposure is [`AutoExposure::exposure`] of it.
//!
//! **Pre-exposure.** Lighting math is in absolute units. Every value a pass stores into an
//! `rgba16float` HDR target is multiplied by the frame's exposure (`exposure_now` in
//! `common.wgsl`) and clamped at 60 000; a pass that reads a value an earlier frame stored
//! multiplies it by `current / previous` (`exposure_ratio`) first, a second moment by its
//! square, and a second moment is of the luminance clamped at 255. Terms that stay absolute
//! (emission, translucent layers, the probe atlases and their gathered irradiance, reservoirs)
//! are multiplied by the exposure where they join a pre-exposed value. A new pass that keeps HDR
//! history follows the same rule, or its history pulses on every exposure change.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::gpu_util::{Io, compute_pipeline, io_layout};

/// The GPU contract the white-box tests read (re-exported from `internals`).
pub(crate) mod contract {
    /// The exposure pass, compiled after the prelude (`super::exposure_source`).
    pub(crate) const EXPOSURE_WGSL: &str = include_str!("shaders/exposure.wgsl");
    /// `ExposureState::flags` bit: the last pass metered nothing (another view than the shaded
    /// one) and held the adapted and metered levels.
    pub const STATE_HELD: u32 = 1;
}
pub(crate) use contract::*;

/// The exposure pass's modules after the prelude.
const EXPOSURE_MODULES: &[&str] = &[EXPOSURE_WGSL];

/// The exposure pass's composed source: the precision prelude, then [`EXPOSURE_WGSL`].
pub(crate) fn exposure_source_for(shader_f16: bool) -> String {
    crate::frame::compose_for(EXPOSURE_MODULES, shader_f16)
}

/// The exposure pass's composed source under `alias hf = f32;`.
#[cfg(test)]
pub(crate) fn exposure_source() -> String {
    exposure_source_for(false)
}

/// Pixels on a meter tile's edge: the composite's workgroup.
pub(crate) const METER_TILE: u32 = 8;
/// Bytes of one meter tile: the log2 sum, the count, the sky count and 0, as `f32`.
pub(crate) const METER_TILE_BYTES: u64 = 16;

/// How the exposure pass weights the meter's tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Metering {
    /// Tile `i` weighs `1 + strength exp(-r_i^2 / (2 sigma^2))`, `r_i` its centre's distance
    /// from its view's centre in units of half the view's height.
    CenterWeighted {
        /// The centre's extra weight; 0 weighs every tile 1.
        strength: f32,
        /// The falloff's width, in half view heights.
        sigma: f32,
    },
    /// Every tile weighs 1 (`strength` 0).
    Average,
}

impl Default for Metering {
    /// Centre-weighted, `strength` 3 and `sigma` 0.5.
    fn default() -> Self {
        Self::CenterWeighted {
            strength: 3.0,
            sigma: 0.5,
        }
    }
}

impl Metering {
    /// `strength` and `sigma`; `Average` is strength 0.
    pub fn params(self) -> (f32, f32) {
        match self {
            Self::CenterWeighted { strength, sigma } => (strength, sigma),
            Self::Average => (0.0, 1.0),
        }
    }

    /// The weight of a tile whose centre lies `r` half-heights from its view's centre.
    pub fn weight(self, r: f32) -> f32 {
        let (strength, sigma) = self.params();
        let s = sigma.max(1e-6);
        1.0 + strength * (-r * r / (2.0 * s * s)).exp()
    }

    /// The lower-case name the fly-through prints and parses.
    pub fn name(self) -> &'static str {
        match self {
            Self::CenterWeighted { .. } => "center",
            Self::Average => "average",
        }
    }
}

/// The frame's exposure: the radiance the tone map sees is the scene's times it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exposure {
    /// A fixed multiplier (the default, 1.0). It applies from the frame it is set on.
    Manual(f32),
    /// Adapted on the GPU from the frame's meter, one frame late (ADR-0033).
    Auto(AutoExposure),
}

impl Default for Exposure {
    fn default() -> Self {
        Self::Manual(1.0)
    }
}

/// The automatic exposure's model (ADR-0033). In log2 luminance, with `k(tau) = 1 - exp(-dt /
/// tau)` (1 for `tau` 0): toward bright `a += (t - a) k(tau_light)`; toward dark `a` decays
/// toward `t` at `tau_cone` while `a > log2 cone_floor` and at `tau_rod` once below, a step that
/// crosses the floor spending `tau_cone ln((a - t) / (f - t))` of its `dt` reaching it. The
/// exposure is `key 2^compensation_ev / 2^a` clamped to `[min, max]`.
///
/// The level `a` steps toward is the meter pulled toward a pivot by
/// [`AutoExposure::strength`] ([`AutoExposure::target`]), before the step and before every
/// clamp: the limits and the rate cap act on the result as they act on the meter at strength
/// 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoExposure {
    /// The frame luminance a settled scene is exposed to (0.18).
    pub key: f32,
    /// The game's bias in EV (0).
    pub compensation_ev: f32,
    /// The least exposure, a multiplier on radiance.
    pub min: f32,
    /// The most exposure, a multiplier on radiance.
    pub max: f32,
    /// Time constants in seconds: toward bright, toward dark above the floor, below it.
    pub tau_light: f32,
    /// The dark time constant above `cone_floor`, in seconds.
    pub tau_cone: f32,
    /// The dark time constant below `cone_floor`, in seconds.
    pub tau_rod: f32,
    /// The frame luminance where dark adaptation turns from `tau_cone` to `tau_rod`; 0 is one
    /// dark stage at `tau_cone`.
    pub cone_floor: f32,
    /// How the meter weights its tiles.
    pub metering: Metering,
    /// The most the adapted level moves toward its target per second, in EV (ADR-0076 rule 5): a frame's step is clamped to
    /// `rate_ev_s * min(dt, MAX_RATE_DT)`, so a hitch does not step further than a 15 fps
    /// frame. 0 is no cap (ADR-0033's speed alone).
    pub rate_ev_s: f32,
    /// How far the eye compensates, `k` in `(0, 1]`: the adapted level steps toward
    /// `p + k (t - p)` in log2, `t` the meter and `p` the pivot ([`AutoExposure::pivot_log2`]),
    /// so at 0.5 a scene 3 EV off the pivot moves the eye 1.5 EV and reads 1.5 EV darker or
    /// brighter than at 1. 1 is the meter itself, bit for bit; the default is
    /// `DEFAULT_EXPOSURE_STRENGTH`. How far, not how fast: the time constants and
    /// [`AutoExposure::rate_ev_s`] act on the pulled target.
    pub strength: f32,
}

/// [`AutoExposure::rate_ev_s`]'s default: 1/16 EV a frame at 60 Hz, a step that moves a pixel
/// at 180 of 255 by about 8 levels; a 6 EV change takes about 1.6 s.
pub(crate) const DEFAULT_EXPOSURE_RATE_EV_S: f32 = 3.75;

/// The longest frame step the rate cap pays for, in seconds (a 15 fps frame).
pub(crate) const MAX_RATE_DT: f32 = 1.0 / 15.0;

/// [`AutoExposure::strength`]'s default: the eye compensates half of a scene's distance from
/// the pivot (the owner's window of 2026-12-04, pit and cave).
pub(crate) const DEFAULT_EXPOSURE_STRENGTH: f32 = 0.5;

/// The defaults its `Default` gives, by name.
impl AutoExposure {
    /// [`AutoExposure::rate_ev_s`]'s default: 1/16 EV a frame at 60 Hz, a step that moves a pixel
    /// at 180 of 255 by about 8 levels; a 6 EV change takes about 1.6 s.
    pub const DEFAULT_EXPOSURE_RATE_EV_S: f32 = DEFAULT_EXPOSURE_RATE_EV_S;
    /// [`AutoExposure::strength`]'s default: the eye compensates half of a scene's distance
    /// from the pivot (the owner's window of 2026-12-04, pit and cave).
    pub const DEFAULT_EXPOSURE_STRENGTH: f32 = DEFAULT_EXPOSURE_STRENGTH;
}

impl Default for AutoExposure {
    fn default() -> Self {
        Self::eye()
    }
}

impl AutoExposure {
    /// The eye: key 0.18, limits 2^-6 and 2^4, constants 0.15, 2 and 10 s, floor 2^-6,
    /// centre-weighted, the step capped at `DEFAULT_EXPOSURE_RATE_EV_S`, strength
    /// `DEFAULT_EXPOSURE_STRENGTH`.
    pub fn eye() -> Self {
        Self {
            key: 0.18,
            compensation_ev: 0.0,
            min: 2f32.powi(-6),
            max: 2f32.powi(4),
            tau_light: 0.15,
            tau_cone: 2.0,
            tau_rod: 10.0,
            cone_floor: 2f32.powi(-6),
            metering: Metering::default(),
            rate_ev_s: DEFAULT_EXPOSURE_RATE_EV_S,
            strength: DEFAULT_EXPOSURE_STRENGTH,
        }
    }

    /// One rate both ways: every constant `1 / speed` seconds, no floor, no rate cap.
    pub fn symmetric(speed: f32) -> Self {
        let tau = 1.0 / speed;
        Self {
            tau_light: tau,
            tau_cone: tau,
            tau_rod: tau,
            cone_floor: 0.0,
            rate_ev_s: 0.0,
            ..Self::eye()
        }
    }

    /// Every constant 0: the exposure follows the meter at once.
    pub fn instant() -> Self {
        Self::symmetric(f32::INFINITY)
    }

    /// `log2 cone_floor`, or minus infinity for a floor of 0.
    pub fn floor_log2(&self) -> f64 {
        if self.cone_floor > 0.0 {
            f64::from(self.cone_floor).log2()
        } else {
            f64::NEG_INFINITY
        }
    }

    /// The adapted level after `dt` seconds toward the meter `metered_log2` from
    /// `adapted_log2`, the step clamped by [`AutoExposure::rate_ev_s`]; `dt` 0 returns it
    /// unchanged.
    pub fn step(&self, adapted_log2: f64, metered_log2: f64, dt: f64) -> f64 {
        let a = adapted_log2;
        let next = self.step_uncapped(adapted_log2, metered_log2, dt);
        if self.rate_ev_s <= 0.0 || dt <= 0.0 {
            return next;
        }
        let r = f64::from(self.rate_ev_s) * dt.min(f64::from(MAX_RATE_DT));
        a + (next - a).clamp(-r, r)
    }

    /// The pivot level [`AutoExposure::strength`] pulls the meter toward, log2 of frame
    /// luminance, over a frame whose sunlit ground's irradiance is `ground`
    /// ([`ground_irradiance`]; `None` with no sky set). With a ground over 0 it is
    /// `log2(0.5 ground / pi)`, the luminance of a sunlit horizontal face of albedo 0.5. Else
    /// (no sky, as in a cave, or a ground of 0) it is `log2(key 2^compensation_ev)`, the level whose exposure is 1.0. The
    /// exposure pass computes the same in f32 from `E_sky`.
    pub fn pivot_log2(&self, ground: Option<f32>) -> f64 {
        match ground {
            Some(g) if g > 0.0 => (0.5 * f64::from(g) / std::f64::consts::PI).log2(),
            _ => (f64::from(self.key) * f64::from(self.compensation_ev).exp2()).log2(),
        }
    }

    /// The level the adapted level steps toward from the meter `metered_log2` about the pivot
    /// `pivot_log2` ([`AutoExposure::pivot_log2`]): `p + k (t - p)` with `k`
    /// [`AutoExposure::strength`]; at `k` 1 the meter itself, bit for bit.
    pub fn target(&self, metered_log2: f64, pivot_log2: f64) -> f64 {
        if self.strength == 1.0 {
            return metered_log2;
        }
        pivot_log2 + f64::from(self.strength) * (metered_log2 - pivot_log2)
    }

    /// [`AutoExposure::step`] at ADR-0033's speed alone.
    fn step_uncapped(&self, adapted_log2: f64, metered_log2: f64, dt: f64) -> f64 {
        let (a, t) = (adapted_log2, metered_log2);
        if dt <= 0.0 {
            return a;
        }
        let decay = |dt: f64, tau: f32| {
            if tau > 0.0 {
                (-dt / f64::from(tau)).exp()
            } else {
                0.0
            }
        };
        if t >= a {
            return t + (a - t) * decay(dt, self.tau_light);
        }
        let f = self.floor_log2();
        if a > f {
            if t >= f {
                return t + (a - t) * decay(dt, self.tau_cone);
            }
            let to_floor = if self.tau_cone > 0.0 {
                f64::from(self.tau_cone) * ((a - t) / (f - t)).ln()
            } else {
                0.0
            };
            if dt <= to_floor {
                return t + (a - t) * decay(dt, self.tau_cone);
            }
            return t + (f - t) * decay(dt - to_floor, self.tau_rod);
        }
        t + (a - t) * decay(dt, self.tau_rod)
    }

    /// The exposure at the adapted level `adapted_log2`: `key 2^compensation_ev / 2^a`
    /// clamped to `[min, max(max, min)]`.
    pub fn exposure(&self, adapted_log2: f64) -> f64 {
        let e = f64::from(self.key) * f64::from(self.compensation_ev).exp2() / adapted_log2.exp2();
        let lo = f64::from(self.min);
        e.clamp(lo, f64::from(self.max).max(lo))
    }
}

/// The irradiance a sunlit horizontal face at the sky's base altitude receives, in luminance
/// (Rec. 709): the sky's `E_sky(+z)` (`e_sky_up`) and the key light's `key_horizontal` (its
/// illuminance times the transmittance toward it times the cosine of its zenith angle, 0 with
/// no key light). The irradiance pass writes the key light's share into `E_sky(+z)`'s `w`.
pub fn ground_irradiance(e_sky_up: [f32; 3], key_horizontal: f32) -> f32 {
    0.2126 * e_sky_up[0] + 0.7152 * e_sky_up[1] + 0.0722 * e_sky_up[2] + key_horizontal
}

/// `ExState` in `exposure.wgsl`, field for field: 28 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ExposureState {
    /// The exposure the next frame's passes use.
    pub current: f32,
    /// The exposure the last frame's passes used.
    pub previous: f32,
    /// The adapted level, log2 of frame luminance.
    pub adapted_log2: f32,
    /// The last metered level, log2 of frame luminance.
    pub metered_log2: f32,
    /// Exposure passes run since the frame was made.
    pub frame: u32,
    /// [`STATE_HELD`].
    pub flags: u32,
    /// The last metered share of the view that is sky, under the meter's weights.
    pub sky: f32,
}

impl ExposureState {
    /// The state as the frame starts: exposure 1.0, nothing metered.
    pub fn initial() -> Self {
        Self {
            current: 1.0,
            previous: 1.0,
            flags: STATE_HELD,
            ..Self::default()
        }
    }

    /// The state from its 28 bytes, as a blocking read of [`crate::debug::exposure_state`]
    /// returns them.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        bytemuck::pod_read_unaligned(&bytes[..size_of::<Self>()])
    }

    /// The state as a [`ExposureReadout`].
    pub fn readout(&self) -> ExposureReadout {
        ExposureReadout {
            exposure: self.current,
            adapted_log2: self.adapted_log2,
            metered_log2: self.metered_log2,
            frame: self.frame,
            held: self.flags & STATE_HELD != 0,
            sky_share: self.sky,
        }
    }
}

/// The exposure state as the CPU last read it back ([`crate::Frame::exposure_readout`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExposureReadout {
    /// The exposure the frame after the read one uses.
    pub exposure: f32,
    /// The adapted level, log2 of frame luminance.
    pub adapted_log2: f32,
    /// The last metered level, log2 of frame luminance.
    pub metered_log2: f32,
    /// Exposure passes run up to the read one.
    pub frame: u32,
    /// The read pass metered nothing and held the levels.
    pub held: bool,
    /// The read pass's metered share of sky ([`ExposureState::sky`]).
    pub sky_share: f32,
}

/// `ExUniform` in `exposure.wgsl`, field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ExposureUniform {
    pub tiles: [u32; 2],
    pub view_count: u32,
    pub mode: u32,
    pub rects: [[f32; 4]; 2],
    pub manual: f32,
    pub strength: f32,
    pub sigma: f32,
    pub dt: f32,
    /// `key 2^compensation_ev`, the limits, the time constants and `log2 cone_floor` (a large
    /// negative number for no floor).
    pub key: f32,
    pub min: f32,
    pub max: f32,
    pub tau_light: f32,
    pub tau_cone: f32,
    pub tau_rod: f32,
    pub floor_log2: f32,
    /// [`AutoExposure::rate_ev_s`] (0: no cap) and the longest step it pays for.
    pub rate_ev_s: f32,
    pub max_rate_dt: f32,
    /// [`AutoExposure::strength`]: the meter's pull toward the pivot (1: the meter itself).
    pub ev_strength: f32,
    /// 1 while the frame holds a sky and the strength is not 1 (the pivot is the sunlit
    /// ground's where its irradiance is over 0, [`AutoExposure::pivot_log2`]), else 0: at
    /// strength 1 the pivot is unread, and the uniform does not depend on the sky.
    pub pivot_sky: f32,
    pub _pad: f32,
}

/// `ExUniform::mode` bit: the exposure is automatic.
pub(crate) const EX_AUTO: u32 = 1;
/// `ExUniform::mode` bit: the shaded view ran and its tiles hold the meter.
pub(crate) const EX_METER: u32 = 2;
/// `ExUniform::mode` bit: the adapted level jumps to the meter.
pub(crate) const EX_RESET: u32 = 4;

impl ExposureUniform {
    /// The auto fields of `auto`, over a frame that holds a sky when `sky`.
    /// Clamps `key` and `min` to finite `>= 1e-6` (`max >= min`) so `exposure.wgsl`'s
    /// `log2(ex.key)` and exposure clamp can never poison GPU state with `-Inf` or `NaN`.
    pub(crate) fn set_auto(&mut self, auto: &AutoExposure, sky: bool) {
        let key = if auto.key.is_finite() { auto.key } else { 1e-6 }.max(1e-6);
        let comp = if auto.compensation_ev.is_finite() {
            auto.compensation_ev
        } else {
            0.0
        };
        let eff_key = key * comp.exp2();
        self.key = if eff_key.is_finite() { eff_key } else { 1e-6 }.max(1e-6);
        let min = if auto.min.is_finite() { auto.min } else { 1e-6 }.max(1e-6);
        let max = if auto.max.is_finite() { auto.max } else { min }.max(min);
        self.min = min;
        self.max = max;
        self.tau_light = auto.tau_light;
        self.tau_cone = auto.tau_cone;
        self.tau_rod = auto.tau_rod;
        self.floor_log2 = auto.floor_log2().max(-1e30) as f32;
        self.rate_ev_s = auto.rate_ev_s.max(0.0);
        self.max_rate_dt = MAX_RATE_DT;
        self.ev_strength = auto.strength;
        self.pivot_sky = if sky && auto.strength != 1.0 {
            1.0
        } else {
            0.0
        };
    }
}

/// Read-back buffers in the ring.
const RING: usize = 3;
/// Bytes of one read-back buffer.
const RING_BYTES: u64 = 256;

/// A ring slot's progress.
enum Phase {
    Idle,
    /// The state was copied in by the encode of this index; not yet asked to map.
    Copied(u64),
    /// Asked to map: 0 pending, 1 mapped, 2 failed.
    Mapping(Arc<AtomicU8>),
}

struct Slot {
    buffer: wgpu::Buffer,
    phase: Phase,
}

struct Ring {
    slots: Vec<Slot>,
    /// Encodes so far.
    encodes: u64,
    latest: Option<ExposureReadout>,
}

/// The exposure pass, its state and its read-back ring.
pub(crate) struct ExposurePass {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    /// The state the pass writes (`STORAGE | COPY_SRC`).
    state: wgpu::Buffer,
    /// The copy of the state every frame pass reads through group 0 (`UNIFORM | COPY_DST`).
    state_uniform: wgpu::Buffer,
    ring: Mutex<Ring>,
    /// The pass's bind group, built again only when the tiles buffer is replaced.
    binds: crate::gpu_util::BindCache,
}

impl ExposurePass {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = io_layout(
            device,
            "exposure",
            &[Io::Uniform, Io::Storage, Io::ReadStorage, Io::ReadStorage],
        );
        let pipeline = compute_pipeline(
            device,
            "exposure",
            exposure_source_for(crate::frame::device_has_f16(device)),
            &[Some(&layout)],
            "exposure",
        );
        let init = |label, usage| {
            wgpu::util::DeviceExt::create_buffer_init(
                device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytemuck::bytes_of(&ExposureState::initial()),
                    usage,
                },
            )
        };
        let state = init(
            "exposure state",
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        );
        let state_uniform = init(
            "exposure state uniform",
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exposure params"),
            size: size_of::<ExposureUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let slots = (0..RING)
            .map(|_| Slot {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("exposure readback"),
                    size: RING_BYTES,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                phase: Phase::Idle,
            })
            .collect();
        Self {
            pipeline,
            layout,
            uniform,
            state,
            state_uniform,
            binds: crate::gpu_util::BindCache::default(),
            ring: Mutex::new(Ring {
                slots,
                encodes: 0,
                latest: None,
            }),
        }
    }

    pub(crate) fn state(&self) -> &wgpu::Buffer {
        &self.state
    }

    /// Rebuilds the exposure pipeline under `overrides` inside a validation error scope when
    /// `changed` touches `exposure.wgsl`.
    pub(crate) fn rebuild(
        &self,
        device: &wgpu::Device,
        changed: &[&'static str],
        overrides: &crate::ModuleOverrides,
    ) -> Result<Option<wgpu::ComputePipeline>, String> {
        if !crate::frame::joins(EXPOSURE_MODULES, changed) {
            return Ok(None);
        }
        let composed = crate::frame::compose_over_for(
            EXPOSURE_MODULES,
            overrides,
            crate::frame::device_has_f16(device),
        );
        crate::frame::checked_pipeline(
            device,
            "exposure",
            &composed,
            &[Some(&self.layout)],
            "exposure",
            &[],
        )
        .map(Some)
    }

    /// Swaps in a rebuilt exposure pipeline ([`ExposurePass::rebuild`]).
    pub(crate) fn swap(&mut self, pipeline: wgpu::ComputePipeline) {
        self.pipeline = pipeline;
    }

    /// Writes a new pass's state and its copy the frame passes read.
    #[cfg(feature = "test-support")]
    pub(crate) fn restore_initial(&self, queue: &wgpu::Queue) {
        let s = ExposureState::initial();
        queue.write_buffer(&self.state, 0, bytemuck::bytes_of(&s));
        queue.write_buffer(&self.state_uniform, 0, bytemuck::bytes_of(&s));
    }

    pub(crate) fn state_uniform(&self) -> &wgpu::Buffer {
        &self.state_uniform
    }

    /// Bind groups and texture views the pass created so far.
    pub(crate) fn binds_built(&self) -> (u64, u64) {
        self.binds.built()
    }

    /// Bytes the state, its uniform copy, the pass's parameters and the ring occupy.
    pub(crate) fn bytes(&self) -> u64 {
        2 * size_of::<ExposureState>() as u64
            + size_of::<ExposureUniform>() as u64
            + RING as u64 * RING_BYTES
    }

    /// Writes the pass's parameters for this frame and records it over `tiles` and `E_sky`
    /// (`sky_e`, read for the pivot; its group built again only for other buffers), then the state's copies: into the uniform the next frame reads, and into a
    /// free ring slot.
    /// Slots copied by an earlier encode are asked to map first: every encode's commands are
    /// submitted before the next encode.
    /// Prepares the uniform and bind group for the exposure dispatch.
    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        [tiles, sky_e]: [&wgpu::Buffer; 2],
        uniform: &ExposureUniform,
    ) -> wgpu::BindGroup {
        use crate::gpu_util::Res;
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(uniform));
        self.binds.tick();
        self.binds.io(
            device,
            &self.layout,
            &[
                Res::Buf(&self.uniform),
                Res::Buf(&self.state),
                Res::Buf(tiles),
                Res::Buf(sky_e),
            ],
        )
    }

    /// Dispatches the exposure shader inside an open `ComputePass`.
    pub(crate) fn dispatch(&self, pass: &mut wgpu::ComputePass<'_>, bind: &wgpu::BindGroup) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }

    /// Copies the updated exposure state to the uniform copy and the readback ring.
    pub(crate) fn finish(&self, encoder: &mut wgpu::CommandEncoder) {
        let bytes = size_of::<ExposureState>() as u64;
        encoder.copy_buffer_to_buffer(&self.state, 0, &self.state_uniform, 0, bytes);
        let mut ring = self
            .ring
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = ring.encodes;
        ring.request_maps(now);
        if let Some(slot) = ring
            .slots
            .iter_mut()
            .find(|s| matches!(s.phase, Phase::Idle))
        {
            encoder.copy_buffer_to_buffer(&self.state, 0, &slot.buffer, 0, bytes);
            slot.phase = Phase::Copied(now);
        }
        ring.encodes += 1;
    }

    pub(crate) fn encode(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        inputs: [&wgpu::Buffer; 2],
        uniform: &ExposureUniform,
        timestamp_writes: Option<wgpu::ComputePassTimestampWrites<'_>>,
    ) {
        let bind = self.prepare(device, queue, inputs, uniform);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("exposure"),
                timestamp_writes,
            });
            self.dispatch(&mut pass, &bind);
        }
        self.finish(encoder);
    }

    /// Requests async maps for prior exposure readback slots without polling the device.
    pub(crate) fn request_readout_maps(&self) {
        let mut ring = self
            .ring
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let last = ring.encodes.saturating_sub(1);
        ring.request_maps(last);
    }

    /// Collects finished exposure readback slots without polling the device.
    pub(crate) fn collect_readout(&self) -> Option<ExposureReadout> {
        let mut ring = self
            .ring
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut newest: Option<ExposureReadout> = ring.latest;
        for slot in &mut ring.slots {
            let Phase::Mapping(done) = &slot.phase else {
                continue;
            };
            match done.load(Ordering::Acquire) {
                0 => {
                    if Arc::strong_count(done) == 1 {
                        newest = None;
                        slot.phase = Phase::Idle;
                    }
                    continue;
                }
                1 => {
                    let n = size_of::<ExposureState>() as u64;
                    let r = slot
                        .buffer
                        .get_mapped_range(..n)
                        .ok()
                        .map(|bytes| ExposureState::from_bytes(&bytes).readout());
                    slot.buffer.unmap();
                    if let Some(r) = r {
                        if newest.is_none_or(|n| r.frame.wrapping_sub(n.frame) as i32 > 0) {
                            newest = Some(r);
                        }
                    } else {
                        newest = None;
                    }
                }
                _ => {
                    newest = None;
                }
            }
            slot.phase = Phase::Idle;
        }
        ring.latest = newest;
        newest
    }

    /// The newest state a ring slot has finished mapping, after a non-blocking poll; slots
    /// copied before the last encode are asked to map first.
    pub(crate) fn readout(&self, device: &wgpu::Device) -> Option<ExposureReadout> {
        self.request_readout_maps();
        let _ = device.poll(wgpu::PollType::Poll);
        self.collect_readout()
    }
}

impl Ring {
    /// Asks every slot copied by an encode before index `before` to map.
    fn request_maps(&mut self, before: u64) {
        for slot in &mut self.slots {
            if let Phase::Copied(at) = slot.phase
                && at < before
            {
                let done = Arc::new(AtomicU8::new(0));
                let flag = done.clone();
                slot.buffer.map_async(wgpu::MapMode::Read, .., move |r| {
                    flag.store(if r.is_ok() { 1 } else { 2 }, Ordering::Release);
                });
                slot.phase = Phase::Mapping(done);
            }
        }
    }
}

#[cfg(test)]
mod tests;
