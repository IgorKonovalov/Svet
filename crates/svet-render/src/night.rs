//! Night sky data structures, celestial coordinate frame, Planckian blackbody colours and
//! cube-binned star catalogue (ADR-0032, Plan 0037).
//!
//! All world directions use `+x` east, `+y` north, `+z` up; celestial equatorial directions use
//! `+x` = (RA 0h, Dec 0), `+y` = (RA 6h, Dec 0), `+z` = north celestial pole.

use bytemuck::{Pod, Zeroable};
use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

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

/// Packed `GpuBody` flag: disc uses Lommel-Seeliger phase shading (`BodyLook::Lit`).
pub(crate) const BODY_LIT: u32 = 1;
/// Packed `GpuBody` flag: body has an analytic tail.
pub(crate) const BODY_HAS_TAIL: u32 = 2;
/// Packed `GpuBody` flag: tail points away from `sky.sun_dir` rather than along `tail_axis`.
pub(crate) const BODY_TAIL_AWAY_FROM_SUN: u32 = 4;

/// J2000 North Galactic Pole in celestial equatorial coordinates
/// (`RA = 192.8595 deg`, `Dec = +27.1283 deg`), matching `night.wgsl`'s `G_Z`.
const J2000_GALACTIC_POLE: [f32; 3] = [-0.867_666_1, -0.198_076_37, 0.455_983_8];

/// How a celestial disc (the moon or a sky body) is shaded.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum BodyLook {
    /// Uniform disc radiance `E * T / Omega` (matches flat untextured disc shading).
    #[default]
    Flat,
    /// Lommel-Seeliger phase-shaded sphere lit by `sky.sun_dir`, with optional earthshine on the
    /// dark limb and procedural lunar maria modulation (`0` = smooth sphere).
    Lit {
        /// Dark-limb radiance as a fraction of the lit side's mean radiance (`0..1`).
        earthshine: f32,
        /// Procedural lunar maria contrast (`0..1`, `0` = uniform albedo).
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

impl Default for Night {
    fn default() -> Self {
        Self {
            celestial_to_world: celestial_to_world(0.0, 45.0_f32.to_radians()),
            time_s: 0.0,
            zero_mag_illuminance: 2.0e-6,
            star_gain: 1.0,
            star_psf_px: 0.60,
            twinkle: 0.65,
            milky_way: 1.0,
            background: [0.0; 3],
            moon_look: BodyLook::Lit {
                earthshine: 0.025,
                maria: 0.35,
            },
        }
    }
}

/// Galactic-plane star concentration for [`StarParams::band`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StarBand {
    /// Unit normal to the galactic plane in celestial equatorial coordinates.
    pub pole: [f32; 3],
    /// Fraction of generated stars concentrated in the band (`0..=1`).
    pub fraction: f32,
    /// Gaussian angular half-width (sigma in radians) of the galactic plane concentration.
    pub width_rad: f32,
}

impl Default for StarBand {
    fn default() -> Self {
        Self {
            pole: J2000_GALACTIC_POLE,
            fraction: 0.40,
            width_rad: 14.0_f32.to_radians(),
        }
    }
}

/// Parameters for [`StarCatalog::generate`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StarParams {
    /// Deterministic seed for positions, colours and band stratification.
    pub seed: u32,
    /// Total number of stars in the catalogue (default `9,000`).
    pub count: u32,
    /// Faintest visual magnitude included (default `6.5`).
    pub limit: f32,
    /// Log10-count slope per magnitude `d(log10 N)/dm` (default `0.50`).
    pub slope: f32,
    /// Brightest visual magnitude included (default `-1.0`).
    pub brightest: f32,
    /// `[min_k, max_k]` blackbody temperature bounds in Kelvin (default `[2800, 18000]`).
    pub temperature_k: [f32; 2],
    /// Saturation applied to blackbody chromaticity (`0` = white, `1` = full Planckian).
    pub color_saturation: f32,
    /// Optional galactic-plane star concentration.
    pub band: Option<StarBand>,
}

impl Default for StarParams {
    fn default() -> Self {
        Self {
            seed: 0x5EED_0037,
            count: 9_000,
            limit: 6.5,
            slope: 0.50,
            brightest: -1.0,
            temperature_k: [2_800.0, 18_000.0],
            color_saturation: 0.85,
            band: Some(StarBand::default()),
        }
    }
}

/// One star in celestial equatorial coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    /// Unit direction in celestial equatorial coordinates.
    pub direction: [f32; 3],
    /// Linear unit-luminance RGB colour tint.
    pub color: [f32; 3],
    /// Apparent visual magnitude (`flux_ratio = 10^(-0.4 * magnitude)`).
    pub magnitude: f32,
}

/// Deterministic, cube-binned star catalogue ready for upload to [`crate::Frame::set_star_catalog`].
#[derive(Clone, Debug, PartialEq)]
pub struct StarCatalog {
    stars: Vec<Star>,
    /// Cell offsets (`NIGHT_CELLS + 1` words) followed by `stars.len() * 4` packed `GpuStar` words.
    packed: Vec<u32>,
}

impl StarCatalog {
    /// Generates a deterministic seeded star catalogue matching `params`: stratified magnitude
    /// counts, optional galactic-plane [`StarBand`], and 64-entry Planckian blackbody tints.
    pub fn generate(params: &StarParams) -> Self {
        let count = params.count as usize;
        if count == 0 {
            return Self::from_stars(&[]);
        }
        let mut rng = SplitMix64::new(u64::from(params.seed) ^ 0x9E37_79B9_7F4A_7C15);
        let m_min = f64::from(params.brightest.min(params.limit));
        let m_max = f64::from(params.limit.max(params.brightest));
        let span = m_max - m_min;
        let slope = f64::from(params.slope);
        let a = slope * 10.0_f64.ln();

        // Assign exact `n_band` stars to the galactic band, shuffled uniformly across magnitudes
        // so bright and faint stars share the same galactic-plane concentration.
        let (band_basis, n_band, width_rad) = match params.band {
            Some(b) if b.fraction > 0.0 && b.width_rad > 0.0 => {
                let n_b = ((count as f64) * f64::from(b.fraction.clamp(0.0, 1.0))).round() as usize;
                (
                    Some(orthonormal_basis(b.pole)),
                    n_b.min(count),
                    f64::from(b.width_rad),
                )
            }
            _ => (None, 0, 0.0),
        };
        let mut is_band = vec![false; count];
        for slot in is_band.iter_mut().take(n_band) {
            *slot = true;
        }
        // Fisher-Yates shuffle so band membership is independent of magnitude stratum.
        for i in (1..count).rev() {
            let j = (rng.next_u64() as usize) % (i + 1);
            is_band.swap(i, j);
        }

        let t_lo = params.temperature_k[0]
            .min(params.temperature_k[1])
            .max(1_500.0);
        let t_hi = params.temperature_k[0]
            .max(params.temperature_k[1])
            .max(t_lo);
        let sat = params.color_saturation.clamp(0.0, 1.0);

        let mut stars = Vec::with_capacity(count);
        for (i, &in_band) in is_band.iter().enumerate() {
            // Midpoint-stratified CDF inversion: guarantees every magnitude interval's star count
            // stays within 1 of the exact analytical `10^(slope * m)` expectation.
            let u = (i as f64 + 0.5) / (count as f64);
            let mag = if span <= 1e-9 {
                m_min
            } else if a.abs() <= 1e-6 {
                m_min + u * span
            } else {
                let e = (a * span).exp() - 1.0;
                m_min + (1.0 + u * e).ln() / a
            };

            let direction = if let (true, Some((gx, gy, gz))) = (in_band, band_basis) {
                let lon = TAU * rng.next_f64();
                let z0 = rng.next_gaussian();
                let lat = (z0 * width_rad).clamp(-0.5 * PI, 0.5 * PI);
                let (sl, cl) = lon.sin_cos();
                let (sb, cb) = lat.sin_cos();
                normalize_f64([
                    cb * (cl * gx[0] + sl * gy[0]) + sb * gz[0],
                    cb * (cl * gx[1] + sl * gy[1]) + sb * gz[1],
                    cb * (cl * gx[2] + sl * gy[2]) + sb * gz[2],
                ])
            } else {
                let z = 2.0 * rng.next_f64() - 1.0;
                let phi = TAU * rng.next_f64();
                let r = (1.0 - z * z).max(0.0).sqrt();
                let (sp, cp) = phi.sin_cos();
                [(r * cp) as f32, (r * sp) as f32, z as f32]
            };

            // Log-uniform temperature draw biased slightly toward realistic A/F/G/K populations
            // (median around ~5800 K when spanning 2800..18000 K).
            let tu = rng.next_f64().powf(1.35);
            let temp_k = (f64::from(t_lo) * (f64::from(t_hi) / f64::from(t_lo)).powf(tu)) as f32;
            let bb = blackbody_rgb(temp_k);
            let color = [
                1.0 + (bb[0] - 1.0) * sat,
                1.0 + (bb[1] - 1.0) * sat,
                1.0 + (bb[2] - 1.0) * sat,
            ];

            stars.push(Star {
                direction,
                color,
                magnitude: mag as f32,
            });
        }
        Self::from_stars(&stars)
    }

    /// Builds a cube-binned catalogue from a consumer-supplied star list.
    pub fn from_stars(input: &[Star]) -> Self {
        let cells = NIGHT_CELLS as usize;
        let mut counts = vec![0u32; cells];
        let mut normalized = Vec::with_capacity(input.len());
        let mut star_cells = Vec::with_capacity(input.len());

        for &s in input {
            let len2 = f64::from(s.direction[0]).powi(2)
                + f64::from(s.direction[1]).powi(2)
                + f64::from(s.direction[2]).powi(2);
            if !len2.is_finite() || len2 <= 1e-12 || !s.magnitude.is_finite() {
                continue;
            }
            let inv = len2.sqrt().recip();
            let dir = [
                (f64::from(s.direction[0]) * inv) as f32,
                (f64::from(s.direction[1]) * inv) as f32,
                (f64::from(s.direction[2]) * inv) as f32,
            ];
            let color = s
                .color
                .map(|c| if c.is_finite() { c.max(0.0) } else { 0.0 });
            let cell = cube_cell_of(dir);
            counts[cell as usize] += 1;
            star_cells.push(cell);
            normalized.push(Star {
                direction: dir,
                color,
                magnitude: s.magnitude,
            });
        }

        let mut offsets = vec![0u32; cells + 1];
        let mut acc = 0u32;
        for c in 0..cells {
            offsets[c] = acc;
            acc += counts[c];
        }
        offsets[cells] = acc;

        let n = normalized.len();
        let mut packed = vec![0u32; (cells + 1) + n * 4];
        packed[..=cells].copy_from_slice(&offsets);
        let mut write_pos = offsets;

        for (s, cell) in normalized.iter().zip(star_cells) {
            let slot = write_pos[cell as usize] as usize;
            write_pos[cell as usize] += 1;
            let flux = 10.0_f64.powf(-0.4 * f64::from(s.magnitude)) as f32;
            let rgb = s.color.map(|c| c * flux * STAR_FLUX_PACK);
            let base = (cells + 1) + slot * 4;
            packed[base] = s.direction[0].to_bits();
            packed[base + 1] = s.direction[1].to_bits();
            packed[base + 2] = s.direction[2].to_bits();
            packed[base + 3] = crate::bake::record::rgb9e5_pack(rgb);
        }

        Self {
            stars: normalized,
            packed,
        }
    }

    /// Number of valid stars stored in this catalogue.
    pub fn len(&self) -> usize {
        self.stars.len()
    }

    /// Whether the catalogue holds no stars.
    pub fn is_empty(&self) -> bool {
        self.stars.is_empty()
    }

    /// The normalized stars in this catalogue.
    pub fn stars(&self) -> &[Star] {
        &self.stars
    }

    /// Packed cell offsets (`NIGHT_CELLS + 1` words) followed by `len() * 4` `GpuStar` words.
    pub(crate) fn packed_words(&self) -> &[u32] {
        &self.packed
    }
}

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
    pub _pad_tint0: u32,
    pub _pad_tint1: u32,
}

impl NightUniform {
    pub(crate) fn of(
        night: Option<&Night>,
        tint: Option<&NightTint>,
        star_count: u32,
        body_count: u32,
    ) -> Self {
        let mut out = Self::default();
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
                0.60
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

/// Blackbody table bounds in Kelvin (64 entries spaced uniformly in reciprocal temperature
/// `1 / T` so warm M/K/G/F stars receive dense chromaticity sampling).
const BB_TABLE_LEN: usize = 64;
const BB_MIN_K: f64 = 1_800.0;
const BB_MAX_K: f64 = 35_000.0;

/// 64-entry Planckian blackbody chromaticity table in linear Rec. 709 RGB, each entry normalized
/// to unit Rec. 709 luminance (`0.2126 R + 0.7152 G + 0.0722 B == 1.0`).
pub(crate) fn blackbody_table() -> &'static [[f32; 3]; BB_TABLE_LEN] {
    static TABLE: OnceLock<[[f32; 3]; BB_TABLE_LEN]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut out = [[1.0_f32; 3]; BB_TABLE_LEN];
        let inv_min = 1.0 / BB_MIN_K;
        let inv_max = 1.0 / BB_MAX_K;
        for (i, slot) in out.iter_mut().enumerate() {
            let f = i as f64 / (BB_TABLE_LEN - 1) as f64;
            let inv_t = inv_min + f * (inv_max - inv_min);
            *slot = planck_rec709_unit_lum(1.0 / inv_t);
        }
        out
    })
}

/// Linear Rec. 709 unit-luminance blackbody colour at temperature `temp_k` Kelvin, linearly
/// interpolated from the 64-entry table (preserving unit Rec. 709 luminance).
pub(crate) fn blackbody_rgb(temp_k: f32) -> [f32; 3] {
    let table = blackbody_table();
    let t = f64::from(temp_k).clamp(BB_MIN_K, BB_MAX_K);
    let inv_min = 1.0 / BB_MIN_K;
    let inv_max = 1.0 / BB_MAX_K;
    let f = ((1.0 / t) - inv_min) / (inv_max - inv_min);
    let pos = (f * (BB_TABLE_LEN - 1) as f64).clamp(0.0, (BB_TABLE_LEN - 1) as f64);
    let i0 = (pos.floor() as usize).min(BB_TABLE_LEN - 1);
    let i1 = (i0 + 1).min(BB_TABLE_LEN - 1);
    let frac = (pos - i0 as f64) as f32;
    let a = table[i0];
    let b = table[i1];
    [
        a[0] + (b[0] - a[0]) * frac,
        a[1] + (b[1] - a[1]) * frac,
        a[2] + (b[2] - a[2]) * frac,
    ]
}

/// Wyman-Sloan-Shirley (2013) multi-lobe piecewise Gaussian fit to the CIE 1931 2-degree colour
/// matching functions `(x_bar, y_bar, z_bar)` at wavelength `lambda_nm` in nanometres.
fn cie_1931_wss(lambda_nm: f64) -> [f64; 3] {
    let t1 = (lambda_nm - 442.0) * if lambda_nm < 442.0 { 0.0624 } else { 0.0374 };
    let t2 = (lambda_nm - 599.8) * if lambda_nm < 599.8 { 0.0264 } else { 0.0323 };
    let t3 = (lambda_nm - 501.1) * if lambda_nm < 501.1 { 0.0490 } else { 0.0382 };
    let x = 0.362 * (-0.5 * t1 * t1).exp() + 1.056 * (-0.5 * t2 * t2).exp()
        - 0.065 * (-0.5 * t3 * t3).exp();

    let u1 = (lambda_nm - 568.8) * if lambda_nm < 568.8 { 0.0213 } else { 0.0247 };
    let u2 = (lambda_nm - 530.9) * if lambda_nm < 530.9 { 0.0613 } else { 0.0322 };
    let y = 0.821 * (-0.5 * u1 * u1).exp() + 0.286 * (-0.5 * u2 * u2).exp();

    let v1 = (lambda_nm - 437.0) * if lambda_nm < 437.0 { 0.0845 } else { 0.0278 };
    let v2 = (lambda_nm - 459.0) * if lambda_nm < 459.0 { 0.0385 } else { 0.0725 };
    let z = 1.217 * (-0.5 * v1 * v1).exp() + 0.681 * (-0.5 * v2 * v2).exp();

    [x, y, z]
}

/// Integrates Planck's spectral radiance law against [`cie_1931_wss`] over `380..=780 nm`,
/// converts XYZ to linear Rec. 709 RGB, clamps non-negative, and normalizes to unit Rec. 709
/// luminance (`0.2126 R + 0.7152 G + 0.0722 B == 1.0`).
fn planck_rec709_unit_lum(temp_k: f64) -> [f32; 3] {
    // Second radiation constant c2 = h * c / k_B in nm * K.
    const C2_NM_K: f64 = 1.438_776_877e7;
    let mut xyz = [0.0_f64; 3];
    // Peak wavelength normalization avoids overflow/underflow at extreme temperatures.
    let mut max_b = 0.0_f64;
    let mut samples = [(0.0_f64, [0.0_f64; 3]); 81];
    for (i, slot) in samples.iter_mut().enumerate() {
        let lam = 380.0 + (i as f64) * 5.0;
        let x = C2_NM_K / (lam * temp_k);
        let b = (lam * 1e-3).powi(-5) / x.exp_m1();
        max_b = max_b.max(b);
        *slot = (b, cie_1931_wss(lam));
    }
    let inv_max = if max_b > 0.0 { 1.0 / max_b } else { 1.0 };
    for (b, cmf) in samples {
        let w = b * inv_max;
        xyz[0] += w * cmf[0];
        xyz[1] += w * cmf[1];
        xyz[2] += w * cmf[2];
    }
    let r = (3.240_454_2 * xyz[0] - 1.537_138_5 * xyz[1] - 0.498_531_4 * xyz[2]).max(0.0);
    let g = (-0.969_266_0 * xyz[0] + 1.876_010_8 * xyz[1] + 0.041_556_0 * xyz[2]).max(0.0);
    let b = (0.055_643_4 * xyz[0] - 0.204_025_9 * xyz[1] + 1.057_225_2 * xyz[2]).max(0.0);
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if lum <= 1e-12 {
        return [1.0, 1.0, 1.0];
    }
    [(r / lum) as f32, (g / lum) as f32, (b / lum) as f32]
}

fn normalize_f64(v: [f64; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n <= 1e-12 {
        return [0.0, 0.0, 1.0];
    }
    [(v[0] / n) as f32, (v[1] / n) as f32, (v[2] / n) as f32]
}

fn orthonormal_basis(pole: [f32; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let p = [f64::from(pole[0]), f64::from(pole[1]), f64::from(pole[2])];
    let pn = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    let gz = if pn > 1e-12 {
        [p[0] / pn, p[1] / pn, p[2] / pn]
    } else {
        [0.0, 0.0, 1.0]
    };
    let ref_v = if gz[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let cx = [
        ref_v[1] * gz[2] - ref_v[2] * gz[1],
        ref_v[2] * gz[0] - ref_v[0] * gz[2],
        ref_v[0] * gz[1] - ref_v[1] * gz[0],
    ];
    let cn = (cx[0] * cx[0] + cx[1] * cx[1] + cx[2] * cx[2]).sqrt();
    let gx = [cx[0] / cn, cx[1] / cn, cx[2] / cn];
    let gy = [
        gz[1] * gx[2] - gz[2] * gx[1],
        gz[2] * gx[0] - gz[0] * gx[2],
        gz[0] * gx[1] - gz[1] * gx[0],
    ];
    (gx, gy, gz)
}

/// Deterministic SplitMix64 PRNG for star catalogue generation.
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `(0, 1)` (53-bit mantissa precision, never exactly 0).
    fn next_f64(&mut self) -> f64 {
        let v = (self.next_u64() >> 11) as f64;
        (v + 0.5) * (1.0 / ((1u64 << 53) as f64))
    }

    /// Standard normal `N(0, 1)` via Box-Muller transform.
    fn next_gaussian(&mut self) -> f64 {
        let u1 = self.next_f64();
        let u2 = self.next_f64();
        (-2.0 * u1.ln()).sqrt() * (TAU * u2).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::body_direction;

    #[test]
    fn stratified_magnitude_counts_match_law_within_one() {
        let params = StarParams::default();
        let cat = StarCatalog::generate(&params);
        assert_eq!(cat.len(), params.count as usize);

        let m_min = f64::from(params.brightest);
        let m_max = f64::from(params.limit);
        let a = f64::from(params.slope) * 10.0_f64.ln();
        let denom = (a * (m_max - m_min)).exp() - 1.0;
        let cdf = |m: f64| ((a * (m - m_min)).exp() - 1.0) / denom;

        // Check every 1-magnitude bin from brightest to limit and every cumulative prefix.
        let edges = [-1.0_f64, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 6.5];
        for w in edges.windows(2) {
            let [lo, hi] = [w[0], w[1]];
            let actual = cat
                .stars()
                .iter()
                .filter(|s| f64::from(s.magnitude) >= lo && f64::from(s.magnitude) < hi)
                .count() as f64;
            let expected = (params.count as f64) * (cdf(hi) - cdf(lo));
            assert!(
                (actual - expected).abs() <= 1.0,
                "bin [{lo}, {hi}): actual={actual}, expected={expected:.2}"
            );
        }
        for &hi in &edges[1..] {
            let actual = cat
                .stars()
                .iter()
                .filter(|s| f64::from(s.magnitude) <= hi)
                .count() as f64;
            let expected = (params.count as f64) * cdf(hi);
            assert!(
                (actual - expected).abs() <= 1.0,
                "cumulative <= {hi}: actual={actual}, expected={expected:.2}"
            );
        }
    }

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
    fn blackbody_table_has_unit_rec709_luminance_within_1e_3() {
        let table = blackbody_table();
        assert_eq!(table.len(), 64);
        for (i, &rgb) in table.iter().enumerate() {
            let [r, g, b] = rgb;
            assert!(
                r >= 0.0 && g >= 0.0 && b >= 0.0,
                "entry {i} negative: {rgb:?}"
            );
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            assert!(
                (y - 1.0).abs() < 1e-3,
                "entry {i} Rec. 709 luminance {y} != 1.0 (rgb={rgb:?})"
            );
        }
        // Cool stars are red-heavy, hot stars are blue-heavy, solar ~5800 K is near-neutral.
        let cool = blackbody_rgb(2_800.0);
        let solar = blackbody_rgb(5_800.0);
        let hot = blackbody_rgb(18_000.0);
        assert!(cool[0] > cool[2] * 2.0, "cool={cool:?}");
        assert!(hot[2] > hot[0] * 1.5, "hot={hot:?}");
        for k in 0..3 {
            assert!((solar[k] - 1.0).abs() < 0.25, "solar={solar:?}");
        }
        for temp in [2_200.0_f32, 3_500.0, 5_778.0, 9_500.0, 25_000.0] {
            let [r, g, b] = blackbody_rgb(temp);
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            assert!((y - 1.0).abs() < 1e-3, "temp={temp}: y={y}");
        }
    }

    #[test]
    fn star_band_concentrates_the_requested_fraction() {
        let width = 12.0_f32.to_radians();
        let sin_w = width.sin();
        let pole = J2000_GALACTIC_POLE;
        let in_band_share = |cat: &StarCatalog| {
            let hits = cat
                .stars()
                .iter()
                .filter(|s| {
                    let dot = (s.direction[0] * pole[0]
                        + s.direction[1] * pole[1]
                        + s.direction[2] * pole[2])
                        .abs();
                    dot <= sin_w
                })
                .count();
            hits as f64 / cat.len() as f64
        };

        let iso = StarCatalog::generate(&StarParams {
            band: None,
            ..StarParams::default()
        });
        let half = StarCatalog::generate(&StarParams {
            band: Some(StarBand {
                pole,
                fraction: 0.50,
                width_rad: width,
            }),
            ..StarParams::default()
        });
        let full = StarCatalog::generate(&StarParams {
            band: Some(StarBand {
                pole,
                fraction: 1.0,
                width_rad: width,
            }),
            ..StarParams::default()
        });

        let p_iso = f64::from(sin_w);
        let p_gauss = 0.682_689_5; // erf(1 / sqrt(2))
        assert!(
            (in_band_share(&iso) - p_iso).abs() < 0.02,
            "iso={:.4} want={:.4}",
            in_band_share(&iso),
            p_iso
        );
        let p_half = 0.50 * p_gauss + 0.50 * p_iso;
        assert!(
            (in_band_share(&half) - p_half).abs() < 0.02,
            "half={:.4} want={:.4}",
            in_band_share(&half),
            p_half
        );
        assert!(
            (in_band_share(&full) - p_gauss).abs() < 0.02,
            "full={:.4} want={:.4}",
            in_band_share(&full),
            p_gauss
        );
    }

    #[test]
    fn catalog_generation_is_deterministic_and_bins_every_star() {
        let p = StarParams::default();
        let a = StarCatalog::generate(&p);
        let b = StarCatalog::generate(&p);
        assert_eq!(a.packed_words(), b.packed_words());
        let cells = NIGHT_CELLS as usize;
        assert_eq!(a.packed_words()[cells], p.count);
        assert_eq!(a.packed_words().len(), cells + 1 + p.count as usize * 4);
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
}
