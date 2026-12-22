//! Cube-binned star catalogues (real J2000 Earth Yale Bright Star Catalogue `V/50` and
//! deterministic seeded procedural catalogues) plus Planckian blackbody chromaticities
//! (ADR-0032, Plan 0037).

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::OnceLock;

use super::{J2000_GALACTIC_POLE, NIGHT_CELLS, STAR_FLUX_PACK, cube_cell_of, normalize_f64};

/// Embedded public-domain Yale Bright Star Catalogue 5th Revised Edition (`V/50`, Hoffleit &
/// Warren 1991): `9,096` naked-eye J2000 stars packed at `8` bytes little-endian each
/// (`u16` RA `[0, 2*PI)`, `i16` Dec `[-PI/2, PI/2]`, `i16` `round(Vmag * 1000)`,
/// `i16` `round((B-V) * 1000)` clamped to `[-0.40, 2.20]`, missing `B-V` defaulted to `0.65`).
const STARS_BSC5: &[u8] = include_bytes!("../stars_bsc5.bin");

/// Natural blackbody colour saturation applied to [`StarCatalog::earth`]'s `B-V` tints.
const EARTH_COLOR_SATURATION: f32 = 0.85;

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
    /// Decodes the embedded J2000 Earth naked-eye star sky from the public-domain Yale Bright
    /// Star Catalogue 5th Revised Edition (`V/50`, `9,096` stars with real constellations and
    /// Ballesteros `B-V` -> Planckian blackbody tints).
    pub fn earth() -> Self {
        let count = STARS_BSC5.len() / 8;
        let mut stars = Vec::with_capacity(count);
        let sat = EARTH_COLOR_SATURATION;
        for rec in STARS_BSC5.chunks_exact(8) {
            let ra_q = u16::from_le_bytes([rec[0], rec[1]]);
            let dec_q = i16::from_le_bytes([rec[2], rec[3]]);
            let vmag_q = i16::from_le_bytes([rec[4], rec[5]]);
            let bv_q = i16::from_le_bytes([rec[6], rec[7]]);

            let ra = f64::from(ra_q) * (TAU / 65_536.0);
            let dec = f64::from(dec_q) * (FRAC_PI_2 / 32_767.0);
            let (sd, cd) = dec.sin_cos();
            let (sr, cr) = ra.sin_cos();
            let direction = [(cd * cr) as f32, (cd * sr) as f32, sd as f32];

            let magnitude = f32::from(vmag_q) * 0.001;
            let bv = f32::from(bv_q) * 0.001;
            let bb = blackbody_rgb(bv_to_temperature_k(bv));
            let color = [
                1.0 + (bb[0] - 1.0) * sat,
                1.0 + (bb[1] - 1.0) * sat,
                1.0 + (bb[2] - 1.0) * sat,
            ];
            stars.push(Star {
                direction,
                color,
                magnitude,
            });
        }
        Self::from_stars(&stars)
    }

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

/// Ballesteros (2012) `B-V` colour index to effective blackbody temperature in Kelvin.
pub(crate) fn bv_to_temperature_k(bv: f32) -> f32 {
    let x = f64::from(bv.clamp(-0.40, 2.20));
    (4_600.0 * (1.0 / (0.92 * x + 1.7) + 1.0 / (0.92 * x + 0.62))) as f32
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

    fn equatorial_dir(ra_h: f64, ra_m: f64, ra_s: f64, dec_deg: f64) -> [f32; 3] {
        let ra = ((ra_h + ra_m / 60.0 + ra_s / 3600.0) * 15.0).to_radians();
        let dec = dec_deg.to_radians();
        [
            (dec.cos() * ra.cos()) as f32,
            (dec.cos() * ra.sin()) as f32,
            dec.sin() as f32,
        ]
    }

    fn ang_deg(a: [f32; 3], b: [f32; 3]) -> f32 {
        (a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees()
    }

    #[test]
    fn earth_catalog_loads_bsc5_real_stars_constellations_and_colors() {
        let cat = StarCatalog::earth();
        assert_eq!(cat.len(), 9_096, "expected 9,096 valid BSC5 V/50 stars");
        assert_eq!(
            cat.packed_words(),
            StarCatalog::earth().packed_words(),
            "earth() must be deterministic"
        );
        let cells = NIGHT_CELLS as usize;
        assert_eq!(cat.packed_words()[cells], 9_096);
        assert_eq!(cat.packed_words().len(), cells + 1 + 9_096 * 4);

        for s in cat.stars() {
            let y = 0.2126 * s.color[0] + 0.7152 * s.color[1] + 0.0722 * s.color[2];
            assert!((y - 1.0).abs() < 2e-3, "star lum {y} != 1");
        }

        let find = |name: &str, dir: [f32; 3], vmag_want: f32| -> Star {
            let mut best: Option<(f32, Star)> = None;
            for &s in cat.stars() {
                let d = ang_deg(s.direction, dir);
                if d < 0.05
                    && (s.magnitude - vmag_want).abs() < 0.15
                    && best.is_none_or(|(bd, _)| d < bd)
                {
                    best = Some((d, s));
                }
            }
            best.unwrap_or_else(|| panic!("missing landmark star {name} (V={vmag_want})"))
                .1
        };

        // Brightest star: Sirius (6h 45m 08.9s, -16 deg 42m 58s, V = -1.46).
        let sirius = find("Sirius", equatorial_dir(6.0, 45.0, 8.9, -16.7161), -1.46);
        let brightest = cat
            .stars()
            .iter()
            .min_by(|a, b| a.magnitude.total_cmp(&b.magnitude))
            .expect("non-empty");
        assert_eq!(brightest.magnitude, sirius.magnitude);
        assert!((sirius.magnitude - (-1.46)).abs() < 0.01);

        // Vega (18h 36m 56.3s, +38 deg 47m 01s, V = +0.03).
        let vega = find("Vega", equatorial_dir(18.0, 36.0, 56.3, 38.7836), 0.03);
        assert!(vega.color[2] > vega.color[0], "Vega should be blue-white");

        // Betelgeuse (cool M supergiant, R > B) vs Rigel (hot B supergiant, B > R).
        let betelgeuse = find("Betelgeuse", equatorial_dir(5.0, 55.0, 10.3, 7.4070), 0.50);
        assert!(
            betelgeuse.color[0] > betelgeuse.color[2] * 1.4,
            "Betelgeuse must be warm red: {:?}",
            betelgeuse.color
        );
        let rigel = find("Rigel", equatorial_dir(5.0, 14.0, 32.3, -8.2016), 0.12);
        assert!(
            rigel.color[2] > rigel.color[0] * 1.15,
            "Rigel must be hot blue: {:?}",
            rigel.color
        );

        // Polaris (Dec > +89 deg).
        let polaris = find("Polaris", equatorial_dir(2.0, 31.0, 48.7, 89.2642), 2.02);
        assert!(
            polaris.direction[2].asin().to_degrees() > 89.0,
            "Polaris Dec <= 89 deg"
        );

        // Orion's Belt: Alnitak, Alnilam, Mintaka form a tight ~2.7 deg triple line.
        let alnitak = find("Alnitak", equatorial_dir(5.0, 40.0, 45.5, -1.9428), 2.05);
        let alnilam = find("Alnilam", equatorial_dir(5.0, 36.0, 12.8, -1.2019), 1.70);
        let mintaka = find("Mintaka", equatorial_dir(5.0, 32.0, 0.4, -0.2992), 2.23);
        let sep_ae = ang_deg(alnitak.direction, alnilam.direction);
        let sep_em = ang_deg(alnilam.direction, mintaka.direction);
        let sep_am = ang_deg(alnitak.direction, mintaka.direction);
        assert!(
            (1.1..1.7).contains(&sep_ae)
                && (1.1..1.7).contains(&sep_em)
                && (2.4..3.1).contains(&sep_am),
            "Orion's Belt spacing drifted: ae={sep_ae:.2} em={sep_em:.2} am={sep_am:.2}"
        );
        for s in [alnitak, alnilam, mintaka] {
            assert!(s.color[2] > s.color[0], "Orion's Belt star should be blue");
        }

        // Big Dipper: Dubhe (orange K giant), Merak, Alioth, Alkaid (blue-white A/B stars).
        let dubhe = find("Dubhe", equatorial_dir(11.0, 3.0, 43.7, 61.7508), 1.79);
        let merak = find("Merak", equatorial_dir(11.0, 1.0, 50.5, 56.3825), 2.37);
        let alioth = find("Alioth", equatorial_dir(12.0, 54.0, 1.7, 55.9597), 1.77);
        let alkaid = find("Alkaid", equatorial_dir(13.0, 47.0, 32.4, 49.3133), 1.86);
        assert!(dubhe.color[0] > dubhe.color[2], "Dubhe should be warm K");
        for s in [merak, alioth, alkaid] {
            assert!(
                s.color[2] > s.color[0],
                "Big Dipper A/B star should be cool"
            );
        }
        assert!((5.0..6.0).contains(&ang_deg(dubhe.direction, merak.direction)));
    }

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

    mod reading {
        use super::*;
        use std::time::Instant;

        /// Startup reading (docs/nfr.md §7): build time of `StarCatalog::earth()` (9,096 real
        /// BSC5 stars) and `StarCatalog::generate(&StarParams::default())` (9,000 procedural).
        #[test]
        #[ignore = "reading"]
        #[allow(
            clippy::disallowed_methods,
            reason = "manual startup reading in mod reading"
        )]
        fn earth_catalog_build_time() {
            let _warm = blackbody_table();
            let mut best_earth_ms = f64::INFINITY;
            let mut earth_count = 0;
            for _ in 0..5 {
                let t0 = Instant::now();
                let cat = StarCatalog::earth();
                let ms = t0.elapsed().as_secs_f64() * 1_000.0;
                earth_count = cat.len();
                best_earth_ms = best_earth_ms.min(ms);
            }
            let params = StarParams::default();
            let mut best_gen_ms = f64::INFINITY;
            let mut gen_count = 0;
            for _ in 0..5 {
                let t0 = Instant::now();
                let cat = StarCatalog::generate(&params);
                let ms = t0.elapsed().as_secs_f64() * 1_000.0;
                gen_count = cat.len();
                best_gen_ms = best_gen_ms.min(ms);
            }
            println!(
                "StarCatalog::earth() ({earth_count} stars): best={best_earth_ms:.3} ms; \
                 StarCatalog::generate() ({gen_count} stars): best={best_gen_ms:.3} ms"
            );
        }
    }
}
