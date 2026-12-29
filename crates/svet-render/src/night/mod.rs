//! Night sky data structures, celestial coordinate frame, lunar phase shading, sky bodies and
//! Purkinje night tint (ADR-0032, Plan 0037).
//!
//! All world directions use `+x` east, `+y` north, `+z` up; celestial equatorial directions use
//! `+x` = (RA 0h, Dec 0), `+y` = (RA 6h, Dec 0), `+z` = north celestial pole.

mod catalog;
mod moon;

pub use catalog::{Star, StarBand, StarCatalog, StarParams};
pub use moon::{MoonMap, MoonMapError};

use bytemuck::{Pod, Zeroable};
use std::f64::consts::PI;

/// Maximum number of consumer-supplied sky bodies (planets, comets, meteors) rendered per frame.
pub const MAX_SKY_BODIES: usize = 16;

/// Cube-grid edge resolution per face for binning catalogue stars (`6 x 32 x 32 = 6144` cells).
pub(crate) const NIGHT_CUBE_RES: u32 = 32;
/// Total cells in the `6 x 32 x 32` star cube grid.
pub(crate) const NIGHT_CELLS: u32 = 6 * NIGHT_CUBE_RES * NIGHT_CUBE_RES;
/// Word offset of the `MAX_SKY_BODIES` body slots (`16 * 16 = 256` words) in `night_data`.
pub(crate) const NIGHT_BODIES_BASE: u32 = 0;
/// Word offset of the `NIGHT_CELLS + 1` cube-cell offset table in `night_data`.
pub(crate) const NIGHT_OFFSETS_BASE: u32 = (MAX_SKY_BODIES * 16) as u32;
/// Word offset of the first packed `GpuStar` (`4` words each) in `night_data`.
pub(crate) const NIGHT_STARS_BASE: u32 = NIGHT_OFFSETS_BASE + NIGHT_CELLS + 1;
/// Scale multiplied into star flux before `rgb9e5_pack` so faint stars (`mag <= 13`) retain full
/// 9-bit mantissa precision while bright stars (`mag >= -8`) stay below `65408`.
pub(crate) const STAR_FLUX_PACK: f32 = 16.0;

/// [`NightUniform::flags`] bit: night sky evaluation is active.
pub(crate) const NIGHT_ON: u32 = 1;
/// [`NightUniform::flags`] bit: moon disc uses Lommel-Seeliger phase shading (`BodyLook::Lit`).
pub(crate) const NIGHT_MOON_LIT: u32 = 2;
/// [`NightUniform::flags`] bit: luminance-preserving Purkinje [`NightTint`] is active.
pub(crate) const NIGHT_TINT_ON: u32 = 4;
/// [`NightUniform::flags`] bit: moon disc uses decoupled [`Night::moon_disc`] surface radiance.
pub(crate) const NIGHT_MOON_DISC: u32 = 8;

/// Packed `GpuBody` flag: disc uses Lommel-Seeliger phase shading (`BodyLook::Lit`).
pub(crate) const BODY_LIT: u32 = 1;
/// Packed `GpuBody` flag: body has an analytic tail.
pub(crate) const BODY_HAS_TAIL: u32 = 2;
/// Packed `GpuBody` flag: tail points away from `sky.sun_dir` rather than along `tail_axis`.
pub(crate) const BODY_TAIL_AWAY_FROM_SUN: u32 = 4;

/// Default Gaussian PSF sigma in internal pixels (verified `<= 10 %` flux spread under FSR 2
/// `RenderScale::Two` and `RenderScale::One` on both RTX and lavapipe while keeping stars
/// sharp pinpoints).
pub(crate) const DEFAULT_STAR_PSF_PX: f32 = 0.52;

/// IAU J2000 Galactic Centre direction `(l = 0, b = 0)` in equatorial coordinates
/// (`RA = 17h 45m 37.2s`, `Dec = -28.936 deg`), matching `night.wgsl::MW_GX`.
#[cfg(test)]
const J2000_GALACTIC_CENTER: [f32; 3] = [-0.054_875_56, -0.873_437_1, -0.483_835];
/// IAU J2000 Galactic `(l = +90 deg, b = 0)` direction in equatorial coordinates, matching
/// `night.wgsl::MW_GY`.
#[cfg(test)]
const J2000_GALACTIC_Y: [f32; 3] = [0.494_109_43, -0.444_829_63, 0.746_982_3];
/// IAU J2000 North Galactic Pole `(b = +90 deg)` in equatorial coordinates
/// (`RA = 192.8595 deg`, `Dec = +27.1283 deg`), matching `night.wgsl::MW_GZ`.
pub(crate) const J2000_GALACTIC_POLE: [f32; 3] = [-0.867_666_1, -0.198_076_37, 0.455_983_8];

/// How a celestial disc (the moon or a sky body) is shaded.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum BodyLook {
    /// Uniform disc radiance `E * T / Omega` (matches flat untextured disc shading).
    #[default]
    Flat,
    /// Lommel-Seeliger phase-shaded sphere lit by `sky.sun_dir`, with optional earthshine on the
    /// dark limb and `MoonMap` albedo contrast (`0` = uniform Lommel-Seeliger sphere; uniform when
    /// no `MoonMap` is uploaded, ADR-0148).
    Lit {
        /// Dark-limb radiance as a fraction of the lit side's mean radiance (`0..1`).
        earthshine: f32,
        /// `MoonMap` albedo contrast (`0..1`, `0` = uniform Lommel-Seeliger sphere; uniform when
        /// no `MoonMap` is uploaded, ADR-0148).
        maria: f32,
    },
}

/// Per-frame night-sky parameters ([`crate::Frame::set_night`], ADR-0032).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Night {
    /// Column-major 3x3 orthonormal rotation from celestial equatorial coordinates to world axes
    /// (`+x` east, `+y` north, `+z` up); see [`celestial_to_world`].
    pub celestial_to_world: [[f32; 3]; 3],
    /// Game clock in seconds, driving atmospheric scintillation (twinkle) only.
    pub time_s: f32,
    /// Top-of-atmosphere illuminance in frame radiance units of a magnitude-0 star.
    pub zero_mag_illuminance: f32,
    /// Multiplicative gain applied to catalogue star flux.
    pub star_gain: f32,
    /// Gaussian PSF sigma in internal pixels (`>= 0.25`).
    pub star_psf_px: f32,
    /// Horizon air-mass twinkle strength (`0..1`).
    pub twinkle: f32,
    /// Procedural galactic-plane Milky Way band radiance scale (`0` = off, `1` = default).
    pub milky_way: f32,
    /// Airglow zenith radiance in frame units, added into `sky_view` and `E_sky`.
    pub background: [f32; 3],
    /// Shading mode for the moon disc (`BodyLook::Lit` for phased moon with maria and earthshine).
    pub moon_look: BodyLook,
    /// Optional eye-adapted top-of-atmosphere mean lit-disc radiance (`None` = physical
    /// `E * T / Omega` flux parity with `BodyLook::Flat`, ADR-0148).
    pub moon_disc: Option<[f32; 3]>,
    /// Crater height-gradient terminator normal strength (`0` = smooth sphere, `1` = default LOLA
    /// relief; automatically damped near full-moon opposition, ADR-0148).
    pub moon_relief: f32,
}

impl Default for Night {
    fn default() -> Self {
        Self {
            celestial_to_world: celestial_to_world(0.0, 45.0_f32.to_radians()),
            time_s: 0.0,
            zero_mag_illuminance: 2.0e-6,
            star_gain: 1.0,
            star_psf_px: DEFAULT_STAR_PSF_PX,
            twinkle: 0.65,
            milky_way: 1.0,
            background: [0.0; 3],
            moon_look: BodyLook::Lit {
                earthshine: 0.025,
                maria: 0.35,
            },
            moon_disc: None,
            moon_relief: 1.0,
        }
    }
}

/// Luminance-preserving Purkinje scotopic night tint ([`crate::Frame::set_night_tint`],
/// ADR-0032): applied per pixel in `composite.wgsl` after `meter_of` (leaving `AutoExposure`
/// invariant) and before tone mapping / FSR 2 `HDR` output, shifting dim chromaticity smoothly
/// in `log10(Y)` toward unit-luminance `hue` while leaving surfaces above `none_above` untouched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NightTint {
    /// Maximum chromaticity shift strength (`0..=1`; `0` disables the tint).
    pub strength: f32,
    /// Target cool tint hue in linear Rec. 709 RGB (normalized to unit Rec. 709 luminance on
    /// upload so pixel luminance `Y` is preserved).
    pub hue: [f32; 3],
    /// Pre-exposure scene luminance `Y` at or below which full `strength` applies (`> 0`).
    pub full_below: f32,
    /// Pre-exposure scene luminance `Y` at or above which zero tint applies (`> full_below`).
    pub none_above: f32,
}

impl Default for NightTint {
    fn default() -> Self {
        Self {
            strength: 0.42,
            hue: [0.68, 0.92, 1.48],
            full_below: 0.025,
            none_above: 0.30,
        }
    }
}

impl NightTint {
    /// Returns [`NightTint::hue`] normalized to unit Rec. 709 luminance
    /// (`0.2126 R + 0.7152 G + 0.0722 B == 1.0`).
    pub(crate) fn unit_hue(&self) -> [f32; 3] {
        let [r, g, b] = self.hue.map(|c| {
            if c.is_finite() {
                f64::from(c.max(0.0))
            } else {
                0.0
            }
        });
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if y <= 1e-12 {
            return [1.0, 1.0, 1.0];
        }
        [(r / y) as f32, (g / y) as f32, (b / y) as f32]
    }
}

/// Orientation of a [`SkyBody`]'s tail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TailAxis {
    /// Points strictly away from `sky.sun_dir`, projected tangent to the sky sphere at the body
    /// (comet ion/dust tail).
    AwayFromSun,
    /// Points along an explicit unit world direction (e.g. a meteor streak).
    Toward([f32; 3]),
}

/// Optional analytic tail attached to a [`SkyBody`] (comet tail or meteor streak).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tail {
    /// Direction the tail extends along on the sky sphere.
    pub axis: TailAxis,
    /// Angular length of the tail in radians (`> 0`).
    pub length: f32,
    /// Angular half-width at the head/coma in radians (`> 0`).
    pub width: f32,
    /// Peak linear radiance tint of the tail in frame units.
    pub color: [f32; 3],
}

/// One consumer-supplied celestial body (planet, comet, meteor) drawn analytically on night sky
/// miss pixels and water reflections (up to [`MAX_SKY_BODIES`], ADR-0032).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyBody {
    /// Unit direction toward the body in world axes (`+x` east, `+y` north, `+z` up).
    pub direction: [f32; 3],
    /// Angular radius of the disc in radians (`>= 0`).
    pub angular_radius: f32,
    /// Top-of-atmosphere illuminance per channel in frame radiance units.
    pub illuminance: [f32; 3],
    /// Disc shading mode (`BodyLook::Flat` or `BodyLook::Lit`).
    pub look: BodyLook,
    /// Optional comet or meteor tail.
    pub tail: Option<Tail>,
}

/// Error returned by [`crate::Frame::set_sky_bodies`] when more than [`MAX_SKY_BODIES`] bodies
/// are supplied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkyBodiesFull {
    /// Number of bodies supplied by the caller.
    pub count: usize,
    /// Maximum supported bodies ([`MAX_SKY_BODIES`]).
    pub max: usize,
}

impl std::fmt::Display for SkyBodiesFull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "too many sky bodies ({} supplied, max {})",
            self.count, self.max
        )
    }
}

impl std::error::Error for SkyBodiesFull {}

/// Column-major 3x3 orthonormal rotation from celestial equatorial coordinates to world axes
/// (`+x` east, `+y` north, `+z` up) for local sidereal time `lst` and observer `latitude` (both
/// in radians). For any star at right ascension `ra` and declination `dec` with equatorial vector
/// `v = [cos(dec) cos(ra), cos(dec) sin(ra), sin(dec)]`, multiplying `celestial_to_world * v`
/// equals [`crate::sky::body_direction`]`(lst - ra, dec, latitude)`.
pub fn celestial_to_world(lst: f32, latitude: f32) -> [[f32; 3]; 3] {
    let (sl, cl) = f64::from(lst).sin_cos();
    let (sphi, cphi) = f64::from(latitude).sin_cos();
    let col0 = [-sl, -cl * sphi, cl * cphi];
    let col1 = [cl, -sl * sphi, sl * cphi];
    let col2 = [0.0, cphi, sphi];
    [
        normalize_f64(col0),
        normalize_f64(col1),
        normalize_f64(col2),
    ]
}

/// Lunar phase angle `alpha` in `[0, PI]` radians: `0` at full moon (`moon_dir == -sun_dir`),
/// `PI / 2` at quarter moon (`moon_dir` perpendicular to `sun_dir`), and `PI` at new moon
/// (`moon_dir == sun_dir`).
pub fn phase_angle(sun_dir: [f32; 3], moon_dir: [f32; 3]) -> f32 {
    let a = sun_dir.map(f64::from);
    let b = moon_dir.map(f64::from);
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let sin_a = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    let cos_a = -(a[0] * b[0] + a[1] * b[1] + a[2] * b[2]);
    sin_a.atan2(cos_a) as f32
}

/// Lunar illuminance at phase angle `alpha` radians (`0` = full, `PI / 2` = quarter, `PI` = new)
/// relative to full-moon illuminance `full`, following Allen's empirical lunar phase law
/// (`delta_m = 0.026 * deg + 4e-9 * deg^4`; equals `full` at `0` and `0.0910 * full` at `90` deg).
pub fn moon_phase_illuminance(full: f32, alpha: f32) -> f32 {
    let deg = f64::from(alpha).abs().clamp(0.0, PI).to_degrees();
    let dm = 0.026 * deg + 4.0e-9 * deg.powi(4);
    (f64::from(full) * 10.0_f64.powf(-0.4 * dm)) as f32
}

/// Packs up to [`MAX_SKY_BODIES`] [`SkyBody`] entries into `NIGHT_OFFSETS_BASE` (`256`) words
/// (`16` words / `64 B` per body) for `night_data[0..256]`.
pub(crate) fn pack_sky_bodies(bodies: &[SkyBody]) -> Result<(u32, Vec<u32>), SkyBodiesFull> {
    if bodies.len() > MAX_SKY_BODIES {
        return Err(SkyBodiesFull {
            count: bodies.len(),
            max: MAX_SKY_BODIES,
        });
    }
    let mut words = vec![0u32; NIGHT_OFFSETS_BASE as usize];
    for (i, b) in bodies.iter().enumerate() {
        let dir = normalize_f64([
            f64::from(b.direction[0]),
            f64::from(b.direction[1]),
            f64::from(b.direction[2]),
        ]);
        let radius = if b.angular_radius.is_finite() {
            b.angular_radius.max(0.0)
        } else {
            0.0
        };
        let illum = b
            .illuminance
            .map(|c| if c.is_finite() { c.max(0.0) } else { 0.0 });
        let (mut flags, earthshine, maria) = match b.look {
            BodyLook::Flat => (0u32, 0.0_f32, 0.0_f32),
            BodyLook::Lit { earthshine, maria } => (
                BODY_LIT,
                if earthshine.is_finite() {
                    earthshine.clamp(0.0, 1.0)
                } else {
                    0.0
                },
                if maria.is_finite() {
                    maria.clamp(0.0, 1.0)
                } else {
                    0.0
                },
            ),
        };
        let (tail_axis, tail_length, tail_width, tail_color_packed) = match b.tail {
            Some(t) if t.length.is_finite() && t.length > 0.0 => {
                flags |= BODY_HAS_TAIL;
                let axis = match t.axis {
                    TailAxis::AwayFromSun => {
                        flags |= BODY_TAIL_AWAY_FROM_SUN;
                        [0.0; 3]
                    }
                    TailAxis::Toward(v) => {
                        normalize_f64([f64::from(v[0]), f64::from(v[1]), f64::from(v[2])])
                    }
                };
                let width = if t.width.is_finite() {
                    t.width.max(1e-5)
                } else {
                    1e-3
                };
                let color = t
                    .color
                    .map(|c| if c.is_finite() { c.max(0.0) } else { 0.0 });
                (
                    axis,
                    t.length,
                    width,
                    crate::bake::record::rgb9e5_pack(color),
                )
            }
            _ => ([0.0; 3], 0.0, 0.0, 0u32),
        };
        let base = i * 16;
        words[base] = dir[0].to_bits();
        words[base + 1] = dir[1].to_bits();
        words[base + 2] = dir[2].to_bits();
        words[base + 3] = radius.to_bits();
        words[base + 4] = illum[0].to_bits();
        words[base + 5] = illum[1].to_bits();
        words[base + 6] = illum[2].to_bits();
        words[base + 7] = flags;
        words[base + 8] = tail_axis[0].to_bits();
        words[base + 9] = tail_axis[1].to_bits();
        words[base + 10] = tail_axis[2].to_bits();
        words[base + 11] = tail_length.to_bits();
        words[base + 12] = tail_width.to_bits();
        words[base + 13] = tail_color_packed;
        words[base + 14] = earthshine.to_bits();
        words[base + 15] = maria.to_bits();
    }
    Ok((bodies.len() as u32, words))
}

/// GPU uniform block for night-sky parameters (`@group(0) @binding(25)` in `night.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct NightUniform {
    pub cel_col0: [f32; 3],
    pub time_s: f32,
    pub cel_col1: [f32; 3],
    pub zero_mag_illuminance: f32,
    pub cel_col2: [f32; 3],
    pub star_gain: f32,
    pub star_psf_px: f32,
    pub twinkle: f32,
    pub milky_way: f32,
    pub flags: u32,
    pub star_count: u32,
    pub body_count: u32,
    pub moon_earthshine: f32,
    pub moon_maria: f32,
    pub tint_hue: [f32; 3],
    pub tint_strength: f32,
    pub tint_log_lo: f32,
    pub tint_log_hi: f32,
    pub moon_map_offset: u32,
    pub moon_map_res: u32,
    pub moon_disc: [f32; 3],
    pub moon_relief: f32,
}

impl NightUniform {
    pub(crate) fn of(
        night: Option<&Night>,
        tint: Option<&NightTint>,
        star_count: u32,
        body_count: u32,
        moon_map_offset: u32,
        moon_map_res: u32,
    ) -> Self {
        let mut out = Self {
            moon_map_offset,
            moon_map_res,
            ..Self::default()
        };
        if let Some(n) = night {
            let time_s = if n.time_s.is_finite() { n.time_s } else { 0.0 };
            let zero_mag = if n.zero_mag_illuminance.is_finite() {
                n.zero_mag_illuminance.max(0.0)
            } else {
                0.0
            };
            let star_gain = if n.star_gain.is_finite() {
                n.star_gain.max(0.0)
            } else {
                0.0
            };
            let star_psf_px = if n.star_psf_px.is_finite() {
                n.star_psf_px.clamp(0.25, 4.0)
            } else {
                DEFAULT_STAR_PSF_PX
            };
            let twinkle = if n.twinkle.is_finite() {
                n.twinkle.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let milky_way = if n.milky_way.is_finite() {
                n.milky_way.max(0.0)
            } else {
                0.0
            };
            let (moon_lit_flag, moon_earthshine, moon_maria) = match n.moon_look {
                BodyLook::Flat => (0u32, 0.0, 0.0),
                BodyLook::Lit { earthshine, maria } => (
                    NIGHT_MOON_LIT,
                    if earthshine.is_finite() {
                        earthshine.clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                    if maria.is_finite() {
                        maria.clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                ),
            };
            out.cel_col0 = n.celestial_to_world[0];
            out.time_s = time_s;
            out.cel_col1 = n.celestial_to_world[1];
            out.zero_mag_illuminance = zero_mag;
            out.cel_col2 = n.celestial_to_world[2];
            out.star_gain = star_gain;
            out.star_psf_px = star_psf_px;
            out.twinkle = twinkle;
            out.milky_way = milky_way;
            out.flags |= NIGHT_ON | moon_lit_flag;
            out.star_count = star_count;
            out.body_count = body_count;
            out.moon_earthshine = moon_earthshine;
            out.moon_maria = moon_maria;
            out.moon_relief = if n.moon_relief.is_finite() {
                n.moon_relief.clamp(0.0, 4.0)
            } else {
                0.0
            };
            if let Some(disc) = n.moon_disc {
                out.flags |= NIGHT_MOON_DISC;
                out.moon_disc = disc.map(|c| if c.is_finite() { c.max(0.0) } else { 0.0 });
            }
        }
        if let Some(t) = tint {
            let strength = if t.strength.is_finite() {
                t.strength.clamp(0.0, 1.0)
            } else {
                0.0
            };
            if strength > 0.0 {
                let lo = if t.full_below.is_finite() {
                    f64::from(t.full_below).max(1e-12)
                } else {
                    1e-3
                };
                let hi = if t.none_above.is_finite() {
                    f64::from(t.none_above).max(lo * 1.001)
                } else {
                    lo * 10.0
                };
                out.flags |= NIGHT_TINT_ON;
                out.tint_hue = t.unit_hue();
                out.tint_strength = strength;
                out.tint_log_lo = lo.log10() as f32;
                out.tint_log_hi = hi.log10() as f32;
            }
        }
        out
    }
}

/// Maps unit celestial direction `d` to its cell index in `0 .. NIGHT_CELLS`, matching
/// `night.wgsl::night_cube_cell` identically.
pub(crate) fn cube_cell_of(d: [f32; 3]) -> u32 {
    let [x, y, z] = d;
    let ax = x.abs();
    let ay = y.abs();
    let az = z.abs();
    let (face, u, v) = if ax >= ay && ax >= az {
        if x >= 0.0 {
            (0u32, y / ax, z / ax)
        } else {
            (1u32, -y / ax, z / ax)
        }
    } else if ay >= az {
        if y >= 0.0 {
            (2u32, -x / ay, z / ay)
        } else {
            (3u32, x / ay, z / ay)
        }
    } else if z >= 0.0 {
        (4u32, x / az, y / az)
    } else {
        (5u32, x / az, -y / az)
    };
    let n = NIGHT_CUBE_RES as f32;
    let iu = ((u * 0.5 + 0.5) * n).floor().clamp(0.0, n - 1.0) as u32;
    let iv = ((v * 0.5 + 0.5) * n).floor().clamp(0.0, n - 1.0) as u32;
    face * (NIGHT_CUBE_RES * NIGHT_CUBE_RES) + iv * NIGHT_CUBE_RES + iu
}

pub(crate) fn normalize_f64(v: [f64; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n <= 1e-12 {
        return [0.0, 0.0, 1.0];
    }
    [(v[0] / n) as f32, (v[1] / n) as f32, (v[2] / n) as f32]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::body_direction;

    #[test]
    fn celestial_to_world_agrees_with_body_direction_within_1e_5() {
        let lats = [-60.0_f32, -23.5, 0.0, 35.0, 45.0, 72.0];
        let lsts = [0.0_f32, 0.7, 1.9, 3.25, 4.8, 6.0];
        let ras = [0.0_f32, 1.1, 2.7, 4.3, 5.9];
        let decs = [-80.0_f32, -30.0, 0.0, 23.4, 65.0, 89.0];

        for &lat_deg in &lats {
            let lat = lat_deg.to_radians();
            for &lst in &lsts {
                let m = celestial_to_world(lst, lat);
                for &ra in &ras {
                    for &dec_deg in &decs {
                        let dec = dec_deg.to_radians();
                        let cel = [dec.cos() * ra.cos(), dec.cos() * ra.sin(), dec.sin()];
                        let got = [
                            m[0][0] * cel[0] + m[1][0] * cel[1] + m[2][0] * cel[2],
                            m[0][1] * cel[0] + m[1][1] * cel[1] + m[2][1] * cel[2],
                            m[0][2] * cel[0] + m[1][2] * cel[1] + m[2][2] * cel[2],
                        ];
                        let want = body_direction(lst - ra, dec, lat);
                        for k in 0..3 {
                            assert!(
                                (got[k] - want[k]).abs() < 1e-5,
                                "lat={lat_deg} lst={lst} ra={ra} dec={dec_deg} axis={k}: got={got:?} want={want:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn allens_lunar_phase_law_matches_reference_points() {
        assert!((moon_phase_illuminance(1.0, 0.0) - 1.0).abs() < 1e-6);
        let q = moon_phase_illuminance(1.0, std::f32::consts::FRAC_PI_2);
        assert!(
            (q / 0.0910 - 1.0).abs() < 0.005,
            "quarter-moon ratio {q} vs 0.0910"
        );
        let full_a = phase_angle([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]);
        let quarter_a = phase_angle([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let new_a = phase_angle([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]);
        assert!(full_a.abs() < 1e-5);
        assert!((quarter_a - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((new_a - std::f32::consts::PI).abs() < 1e-5);
        assert!(moon_phase_illuminance(1.0, new_a) < 1e-3);
    }

    #[test]
    fn sky_bodies_cap_is_enforced_at_max_sky_bodies() {
        let body = SkyBody {
            direction: [0.0, 0.0, 1.0],
            angular_radius: 0.01,
            illuminance: [1.0e-3; 3],
            look: BodyLook::Flat,
            tail: None,
        };
        let ok = pack_sky_bodies(&vec![body; MAX_SKY_BODIES]).expect("16 bodies fit");
        assert_eq!(ok.0, MAX_SKY_BODIES as u32);
        assert_eq!(ok.1.len(), NIGHT_OFFSETS_BASE as usize);
        let err = pack_sky_bodies(&vec![body; MAX_SKY_BODIES + 1]).expect_err("17 bodies refused");
        assert_eq!(
            err,
            SkyBodiesFull {
                count: MAX_SKY_BODIES + 1,
                max: MAX_SKY_BODIES,
            }
        );
    }

    #[test]
    fn night_tint_unit_hue_and_f32_luminance_preservation_within_1e5() {
        let tint = NightTint::default();
        let h = tint.unit_hue();
        let yh = 0.2126 * h[0] + 0.7152 * h[1] + 0.0722 * h[2];
        assert!(
            (yh - 1.0).abs() < 1e-6,
            "unit_hue Rec. 709 luminance drifted: {yh}"
        );
        let log_lo = tint.full_below.log10();
        let log_hi = tint.none_above.log10();
        let ex = 2.0_f32;
        for i in 0..=40 {
            let scale = 10.0_f32.powf(-3.0 + (i as f32) * 0.1);
            let c = [scale * 1.3, scale * 0.9, scale * 0.5];
            let y_pre = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            let y_scene = y_pre / ex;
            let t = ((y_scene.log10() - log_lo) / (log_hi - log_lo)).clamp(0.0, 1.0);
            let s = t * t * (3.0 - 2.0 * t);
            let w = tint.strength * (1.0 - s);
            let out = [
                c[0] + (y_pre * h[0] - c[0]) * w,
                c[1] + (y_pre * h[1] - c[1]) * w,
                c[2] + (y_pre * h[2] - c[2]) * w,
            ];
            let y_out = 0.2126 * out[0] + 0.7152 * out[1] + 0.0722 * out[2];
            let rel = (y_out - y_pre).abs() / y_pre;
            assert!(rel < 1e-5, "f32 luminance drift {rel:.3e} at scale={scale}");
        }
    }

    #[test]
    fn j2000_galactic_basis_aligns_with_sagittarius_center_ngp_and_wgsl() {
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let rows = [J2000_GALACTIC_CENTER, J2000_GALACTIC_Y, J2000_GALACTIC_POLE];
        for (i, &r) in rows.iter().enumerate() {
            assert!((dot(r, r) - 1.0).abs() < 1e-5, "row {i} not unit");
            for (j, &s) in rows.iter().enumerate() {
                if i != j {
                    assert!(dot(r, s).abs() < 1e-5, "rows {i},{j} not orthogonal");
                }
            }
        }
        let ang_deg_f64 = |a: [f32; 3], b: [f32; 3]| -> f64 {
            let a = a.map(f64::from);
            let b = b.map(f64::from);
            let cx = a[1] * b[2] - a[2] * b[1];
            let cy = a[2] * b[0] - a[0] * b[2];
            let cz = a[0] * b[1] - a[1] * b[0];
            let sin_a = (cx * cx + cy * cy + cz * cz).sqrt();
            let cos_a = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            sin_a.atan2(cos_a).to_degrees()
        };
        // True J2000 Galactic Centre (Sgr A*: RA 17h 45m 40.04s, Dec -29.0078 deg) lies within
        // 0.1 deg of `J2000_GALACTIC_CENTER` (IAU l=0, b=0).
        let gc_ra = 266.4168_f64.to_radians();
        let gc_dec = (-29.0078_f64).to_radians();
        let sgr_a = [
            (gc_dec.cos() * gc_ra.cos()) as f32,
            (gc_dec.cos() * gc_ra.sin()) as f32,
            gc_dec.sin() as f32,
        ];
        let gc_ang = ang_deg_f64(sgr_a, J2000_GALACTIC_CENTER);
        assert!(
            gc_ang < 0.1,
            "MW_GX deviates {gc_ang:.3} deg from Sgr A* Galactic Centre"
        );

        // True J2000 North Galactic Pole (RA 192.85948 deg, Dec +27.12825 deg).
        let ngp_ra = 192.85948_f64.to_radians();
        let ngp_dec = 27.12825_f64.to_radians();
        let ngp = [
            (ngp_dec.cos() * ngp_ra.cos()) as f32,
            (ngp_dec.cos() * ngp_ra.sin()) as f32,
            ngp_dec.sin() as f32,
        ];
        let ngp_ang = ang_deg_f64(ngp, J2000_GALACTIC_POLE);
        assert!(
            ngp_ang < 0.01,
            "MW_GZ deviates {ngp_ang:.4} deg from J2000 NGP"
        );

        // Confirm `night.wgsl` carries the same IAU J2000 galactic basis vectors.
        let wgsl = include_str!("../shaders/night.wgsl");
        assert!(wgsl.contains("-0.05487556, -0.87343709, -0.48383502"));
        assert!(wgsl.contains("0.49410943, -0.44482963, 0.74698225"));
        assert!(wgsl.contains("-0.86766615, -0.19807637, 0.45598378"));
    }
}
