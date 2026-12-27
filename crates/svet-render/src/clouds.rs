//! Volumetric cloud shell, cirrus sheet and Beer Shadow Map configuration (ADR-0030).
//!
//! All altitudes, extents and velocities are in physical metres (`m` or `m/s`) and extinction
//! coefficients in inverse metres (`m^-1`), independent of [`svet_world::World::voxel_size`].
//! Simulation time is caller-driven (`Clouds::time_s`); the renderer holds no wall clock.

/// Base 3D Perlin-Worley / Worley noise volume edge length (`128^3`, mipped).
pub(crate) const CLOUD_BASE_RES: u32 = 128;

/// Base 3D noise volume mip levels (`128 -> 1`).
pub(crate) const CLOUD_BASE_MIPS: u32 = 8;

/// Detail 3D Worley erosion noise volume edge length (`32^3`, mipped).
pub(crate) const CLOUD_DETAIL_RES: u32 = 32;

/// Detail 3D noise volume mip levels (`32 -> 1`).
pub(crate) const CLOUD_DETAIL_MIPS: u32 = 6;

/// Low-res hemisphere cloud sky LUT dimensions (`192 x 64`, `Rgba16Float`).
pub(crate) const CLOUD_SKY_SIZE: [u32; 2] = [192, 64];

/// World-snapped Beer Shadow Map resolution (`512 x 512`, `Rgba16Float`, `ADR-0030`).
pub(crate) const CLOUD_BSM_RES: u32 = 512;

/// Beer Shadow Map orthographic light-plane extent in metres (`8 km` centred on camera).
pub(crate) const CLOUD_BSM_EXTENT_M: f32 = 8000.0;

/// `CloudUniform::info[0]` bit: cloud system active this frame.
pub(crate) const CLOUD_FLAG_ACTIVE: u32 = 1 << 0;
/// `CloudUniform::info[0]` bit: quarter-res cumulus shell active this frame.
pub(crate) const CLOUD_FLAG_CUMULUS: u32 = 1 << 1;
/// `CloudUniform::info[0]` bit: analytic upper cirrus layer active this frame.
pub(crate) const CLOUD_FLAG_CIRRUS: u32 = 1 << 2;
/// `CloudUniform::info[0]` bit: Beer Shadow Map active this frame.
pub(crate) const CLOUD_FLAG_BSM: u32 = 1 << 3;
/// `CloudUniform::info[0]` bit: `192 x 64` `cloud_sky` hemisphere LUT active this frame.
pub(crate) const CLOUD_FLAG_SKY_LUT: u32 = 1 << 4;
/// `CloudUniform::info[0]` bit: force `1x1` primary cloud march (inside shell or test mode).
pub(crate) const CLOUD_FLAG_EVERY_PIXEL: u32 = 1 << 5;

/// Quality tier of the volumetric cloud pipeline (`RenderSettings::clouds`, `ApplyClass::Live`,
/// ADR-0030, ADR-0136).
///
/// All active tiers use uniform quarter-res `2x2` amortised reconstruction with zero `Portable`
/// `4x4` shader branch (`ADR-0136`), varying only primary march step count and detail erosion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CloudQuality {
    /// Disabled: `0 B` cloud texture VRAM and zero cloud compute dispatches.
    Off,
    /// `2x2` quarter-res amortised, 32 primary steps (`Profile::Portable`).
    Low,
    /// `2x2` quarter-res amortised, 48 primary steps (`Profile::Floor` / `Performance` / `High`).
    #[default]
    Medium,
    /// `2x2` quarter-res amortised, 64 primary steps with finer detail erosion (`Profile::Rich`).
    High,
}

crate::frame::named_enum!(CloudQuality {
    Off => "off",
    Low => "low",
    Medium => "medium",
    High => "high",
});

impl CloudQuality {
    /// Next tier in [`CloudQuality::ALL`] order, wrapping.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&q| q == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// Primary raymarch step budget for this quality tier (`0` when [`CloudQuality::Off`]).
    pub const fn march_steps(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Low => 32,
            Self::Medium => 48,
            Self::High => 64,
        }
    }

    /// High-frequency detail erosion weight for this quality tier.
    pub const fn detail_weight(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Low => 0.18,
            Self::Medium => 0.26,
            Self::High => 0.34,
        }
    }
}

/// Cumulus geometry sampling style (trialled in Plan 0187 Phase 4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CloudStyle {
    /// Smooth continuous 3D Perlin-Worley cumulus forms.
    #[default]
    Smooth,
    /// Macro-voxel quantized cumulus forms matching voxel world geometry.
    Voxel,
}

crate::frame::named_enum!(CloudStyle {
    Smooth => "smooth",
    Voxel => "voxel",
});

impl CloudStyle {
    /// Next style in [`CloudStyle::ALL`] order, wrapping.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&s| s == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Per-frame volumetric cloud and cirrus parameters handed to [`crate::Frame::set_clouds`]
/// (Z-up, physical metres, no GPU types; ADR-0030).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clouds {
    /// Deterministic noise seed (changing `seed` re-bakes the 3D noise volumes once).
    pub seed: u32,
    /// Cumulus sky coverage in `[0, 1]` (outdoor partly-cloudy default `0.45`).
    pub coverage: f32,
    /// Peak cumulus extinction scale in `m^-1` (default `0.04`).
    pub density: f32,
    /// Cumulus cloud base altitude above sea level in metres (default `1500.0`).
    pub base_m: f32,
    /// Fair-weather cumulus slab thickness in metres (default `2500.0`).
    pub thickness_m: f32,
    /// Storm-cell anvil ceiling altitude in metres (default `8500.0`).
    pub anvil_top_m: f32,
    /// Z-up horizontal wind velocity in `m/s`.
    pub wind_m_s: [f32; 2],
    /// Caller-driven simulation time in seconds (no engine wall clock).
    pub time_s: f32,
    /// High-altitude cirrus sheet coverage in `[0, 1]` (`9-11 km`, default `0.30`).
    pub cirrus_coverage: f32,
    /// High-altitude cirrus optical thickness (default `0.35`).
    pub cirrus_optical_depth: f32,
    /// Cumulus sampling style (`Smooth` or `Voxel`).
    pub style: CloudStyle,
}

impl Default for Clouds {
    fn default() -> Self {
        Self {
            seed: 1,
            coverage: 0.45,
            density: 0.04,
            base_m: 1500.0,
            thickness_m: 2500.0,
            anvil_top_m: 8500.0,
            wind_m_s: [8.0, 3.0],
            time_s: 0.0,
            cirrus_coverage: 0.30,
            cirrus_optical_depth: 0.35,
            style: CloudStyle::Smooth,
        }
    }
}

impl Clouds {
    /// Clear sky configuration with zero cumulus and zero cirrus coverage.
    pub fn clear() -> Self {
        Self {
            coverage: 0.0,
            cirrus_coverage: 0.0,
            ..Self::default()
        }
    }

    /// Clamps non-finite or out-of-range fields so shaders never observe `NaN`, `Inf` or
    /// inverted shell altitudes.
    pub(crate) fn sanitize(mut self) -> Self {
        let fin = |x: f32, fallback: f32| if x.is_finite() { x } else { fallback };
        self.coverage = fin(self.coverage, 0.0).clamp(0.0, 1.0);
        self.density = fin(self.density, 0.0).clamp(0.0, 1.0);
        self.base_m = fin(self.base_m, 1500.0).clamp(100.0, 8000.0);
        self.thickness_m = fin(self.thickness_m, 2500.0).clamp(100.0, 8000.0);
        let fair_top = self.base_m + self.thickness_m;
        self.anvil_top_m = fin(self.anvil_top_m, 8500.0).clamp(fair_top, 12000.0);
        self.wind_m_s = [
            fin(self.wind_m_s[0], 0.0).clamp(-200.0, 200.0),
            fin(self.wind_m_s[1], 0.0).clamp(-200.0, 200.0),
        ];
        self.time_s = fin(self.time_s, 0.0);
        self.cirrus_coverage = fin(self.cirrus_coverage, 0.0).clamp(0.0, 1.0);
        self.cirrus_optical_depth = fin(self.cirrus_optical_depth, 0.0).clamp(0.0, 4.0);
        self
    }
}

/// GPU uniform block bound at `@group(1) @binding(0)` by all cloud producer and consumer passes
/// (`192 B <= 256 B`, `Pod`, `Zeroable`; ADR-0030).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct CloudUniform {
    /// `[flags, quality (0..3), style (0=Smooth, 1=Voxel), seed]`.
    pub(crate) info: [u32; 4],
    /// `[coverage, density, base_m, thickness_m]`.
    pub(crate) shell: [f32; 4],
    /// `[anvil_top_m, cirrus_coverage, cirrus_optical_depth, time_s]`.
    pub(crate) upper: [f32; 4],
    /// `[wind_x_m_s, wind_y_m_s, detail_weight, march_steps]`.
    pub(crate) wind: [f32; 4],
    /// `[quarter_w, quarter_h, frame_idx, history_valid (bit 0)]`.
    pub(crate) grid: [u32; 4],
    /// Current Beer Shadow Map frame: `[origin_x_m, origin_y_m, extent_m, bsm_res]`.
    pub(crate) bsm_origin: [f32; 4],
    /// Current BSM horizontal basis: `[right.x, right.y, right.z, altitude_ref_m]`.
    pub(crate) bsm_right: [f32; 4],
    /// Current BSM vertical basis: `[up.x, up.y, up.z, key_z]`.
    pub(crate) bsm_up: [f32; 4],
    /// Current BSM light direction: `[dir.x, dir.y, dir.z, top_m]`.
    pub(crate) bsm_dir: [f32; 4],
    /// Previous Beer Shadow Map frame: `[origin_x_m, origin_y_m, extent_m, prev_valid]`.
    pub(crate) bsm_prev_origin: [f32; 4],
    /// Previous BSM horizontal basis: `[right.x, right.y, right.z, altitude_ref_m]`.
    pub(crate) bsm_prev_right: [f32; 4],
    /// Previous BSM vertical basis: `[up.x, up.y, up.z, 0.0]`.
    pub(crate) bsm_prev_up: [f32; 4],
}

const _: () = assert!(size_of::<CloudUniform>() == 192);
const _: () = assert!(size_of::<CloudUniform>() <= 256);
const _: () = assert!(size_of::<CloudUniform>().is_multiple_of(16));
const _: () = assert!(align_of::<CloudUniform>() == 4);

/// World-snapped orthographic light-space frame for one Beer Shadow Map (`ADR-0030`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct BsmFrame {
    pub origin: [f32; 4],
    pub right: [f32; 4],
    pub up: [f32; 4],
    pub dir: [f32; 4],
}

/// Computes the world-snapped orthographic light-space BSM frame centred on `cam_m` (metres)
/// along key light direction `key_dir` (toward sun). Returns `None` when `key_dir.z <= 0.02`.
pub(crate) fn compute_bsm_frame(
    cam_m: [f32; 3],
    key_dir: [f32; 3],
    alt_offset_m: f32,
    top_m: f32,
) -> Option<BsmFrame> {
    let d = glam::Vec3::from_array(key_dir).normalize_or_zero();
    if d.z <= 0.02 || !d.is_finite() {
        return None;
    }
    let ref_axis = if d.z.abs() > 0.92 {
        glam::Vec3::X
    } else {
        glam::Vec3::Z
    };
    let right = ref_axis.cross(d).normalize();
    let up = d.cross(right).normalize();
    let cam = glam::Vec3::from_array(cam_m);
    let texel_m = CLOUD_BSM_EXTENT_M / (CLOUD_BSM_RES as f32);
    let ox = (cam.dot(right) / texel_m).round() * texel_m;
    let oy = (cam.dot(up) / texel_m).round() * texel_m;
    Some(BsmFrame {
        origin: [ox, oy, CLOUD_BSM_EXTENT_M, CLOUD_BSM_RES as f32],
        right: [right.x, right.y, right.z, alt_offset_m],
        up: [up.x, up.y, up.z, d.z],
        dir: [d.x, d.y, d.z, top_m],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{ApplyClass, Profile, RenderSettings};

    #[test]
    fn cloud_uniform_is_pod_aligned_and_within_256_bytes() {
        assert_eq!(size_of::<CloudUniform>(), 192);
        assert!(size_of::<CloudUniform>() <= 256);
        assert_eq!(align_of::<CloudUniform>(), 4);
        let u = CloudUniform {
            info: [CLOUD_FLAG_ACTIVE | CLOUD_FLAG_CIRRUS, 2, 1, 42],
            shell: [0.45, 0.04, 1500.0, 2500.0],
            upper: [8500.0, 0.6, 0.35, 12.5],
            wind: [8.0, 3.0, 0.26, 48.0],
            grid: [640, 360, 7, 1],
            ..CloudUniform::default()
        };
        let bytes = bytemuck::bytes_of(&u);
        assert_eq!(bytes.len(), 192);
        let round: CloudUniform = *bytemuck::from_bytes(bytes);
        assert_eq!(round, u);
    }

    #[test]
    fn cloud_quality_and_set_clouds_are_covered_in_render_settings() {
        assert_eq!(RenderSettings::class_of("clouds"), Some(ApplyClass::Live));
        assert!(
            RenderSettings::SETTERS
                .iter()
                .any(|&(s, fields)| s == "set_clouds_quality" && fields == ["clouds"])
        );
        assert!(
            RenderSettings::NOT_SETTINGS
                .iter()
                .any(|&(s, _)| s == "set_clouds")
        );
        assert_eq!(
            RenderSettings::profile(Profile::Portable).clouds,
            CloudQuality::Low
        );
        assert_eq!(
            RenderSettings::profile(Profile::Floor).clouds,
            CloudQuality::Medium
        );
        assert_eq!(
            RenderSettings::profile(Profile::Performance).clouds,
            CloudQuality::Medium
        );
        assert_eq!(
            RenderSettings::profile(Profile::High).clouds,
            CloudQuality::Medium
        );
        assert_eq!(
            RenderSettings::profile(Profile::Rich).clouds,
            CloudQuality::High
        );
        assert_eq!(CloudQuality::Off.march_steps(), 0);
        assert_eq!(CloudQuality::Low.march_steps(), 32);
        assert_eq!(CloudQuality::Medium.march_steps(), 48);
        assert_eq!(CloudQuality::High.march_steps(), 64);
    }

    #[test]
    fn sanitize_clamps_non_finite_and_inverted_altitudes() {
        let dirty = Clouds {
            seed: 9,
            coverage: f32::NAN,
            density: -1.0,
            base_m: 50.0,
            thickness_m: f32::INFINITY,
            anvil_top_m: 100.0,
            wind_m_s: [f32::NEG_INFINITY, 999.0],
            time_s: f32::NAN,
            cirrus_coverage: 2.5,
            cirrus_optical_depth: -0.5,
            style: CloudStyle::Voxel,
        };
        let c = dirty.sanitize();
        assert_eq!(c.coverage, 0.0);
        assert_eq!(c.density, 0.0);
        assert_eq!(c.base_m, 100.0);
        assert_eq!(c.thickness_m, 2500.0);
        assert!(c.anvil_top_m >= c.base_m + c.thickness_m);
        assert_eq!(c.wind_m_s, [0.0, 200.0]);
        assert_eq!(c.time_s, 0.0);
        assert_eq!(c.cirrus_coverage, 1.0);
        assert_eq!(c.cirrus_optical_depth, 0.0);
    }
}
