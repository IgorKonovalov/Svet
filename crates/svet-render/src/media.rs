//! Local participating media volumes and temporal froxel grid sizing (ADR-0133).
//!
//! All distances, extents, wavelengths and velocities are in physical metres (`m` or `m/s`) and
//! extinction coefficients in inverse metres (`m^-1`), independent of [`svet_world::World::voxel_size`]
//! and independent of whether a [`crate::sky::Sky`] is set.

/// Maximum simultaneous local [`MediaVolume`] entries [`crate::Frame::set_media`] accepts per frame.
pub const MAX_MEDIA_VOLUMES: usize = 32;

/// Near plane of the camera-frustum 3D froxel scattering grid in physical metres (ADR-0133).
pub(crate) const FROXEL_NEAR_M: f32 = 0.5;

/// Far plane of the camera-frustum 3D froxel scattering grid in physical metres (ADR-0133).
pub(crate) const FROXEL_FAR_M: f32 = 96.0;

/// Natural logarithm `ln(FROXEL_FAR_M / FROXEL_NEAR_M)` of the exponential Z-slice ratio.
pub(crate) fn froxel_log_ratio() -> f32 {
    (FROXEL_FAR_M / FROXEL_NEAR_M).ln()
}

/// Radial distance in physical metres at continuous slice coordinate `slice` in `[0, depth_slices]`.
pub fn froxel_z_m(slice: f32, depth_slices: u32) -> f32 {
    let d = depth_slices.max(1) as f32;
    FROXEL_NEAR_M * ((slice / d) * froxel_log_ratio()).exp()
}

/// Continuous slice coordinate in `[0, depth_slices]` for radial distance `distance_m` in
/// `[FROXEL_NEAR_M, FROXEL_FAR_M]` (exact inverse of [`froxel_z_m`]).
pub fn froxel_slice(distance_m: f32, depth_slices: u32) -> f32 {
    let d = depth_slices.max(1) as f32;
    let clamped = distance_m.clamp(FROXEL_NEAR_M, FROXEL_FAR_M);
    (clamped / FROXEL_NEAR_M).ln() / froxel_log_ratio() * d
}

/// Quality tier of the 3D froxel participating-media pipeline (`RenderSettings::volumetrics`,
/// ADR-0133, ADR-0136).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VolumetricQuality {
    /// Disabled: `1 x 1 x 1` placeholder target and zero froxel compute passes.
    Off,
    /// `96 x 54 x 48` `Rgba16Float` froxel volume (`5.70 MiB`, `Profile::Portable`).
    Low,
    /// `128 x 72 x 64` `Rgba16Float` froxel volume (`13.50 MiB`, `Profile::Floor` / `High`).
    #[default]
    Medium,
    /// `192 x 108 x 64` `Rgba16Float` froxel volume (`30.38 MiB`, `Profile::Rich`).
    High,
}

crate::frame::named_enum!(VolumetricQuality {
    Off => "off",
    Low => "low",
    Medium => "medium",
    High => "high",
});

impl VolumetricQuality {
    /// Next tier in [`VolumetricQuality::ALL`] order, wrapping.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&q| q == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// 3D `(W, H, D)` froxel grid dimensions, or `None` for [`VolumetricQuality::Off`].
    pub const fn grid(self) -> Option<[u32; 3]> {
        match self {
            Self::Off => None,
            Self::Low => Some([96, 54, 48]),
            Self::Medium => Some([128, 72, 64]),
            Self::High => Some([192, 108, 64]),
        }
    }
}

/// One bounded game-writable participating-media emitter (`96 B`, `Pod`, ADR-0133).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MediaVolume {
    /// World-space centre in physical metres (`voxel * voxel_size`).
    pub center_m: [f32; 3],
    /// Peak extinction coefficient `sigma_t` in `m^-1` (`>= 0`).
    pub density: f32,
    /// Axis-aligned half-extents in metres for `SHAPE_BOX`, radius in `x` for `SHAPE_SPHERE`,
    /// or `(rx, ry, height / 2)` for `SHAPE_PLUME`.
    pub half_extents_m: [f32; 3],
    /// Henyey-Greenstein scattering asymmetry `g` in `[-0.9, 0.9]`.
    pub phase_g: f32,
    /// Single-scattering RGB albedo in `[0, 1]^3` (`sigma_s = albedo * density`).
    pub albedo: [f32; 3],
    /// Soft inward boundary fade distance in metres.
    pub falloff_m: f32,
    /// Volumetric RGB radiance emission per metre in frame radiance units.
    pub emission: [f32; 3],
    /// 3D turbulence modulation amplitude in `[0, 1]`.
    pub noise_amp: f32,
    /// World-space turbulence advection velocity in `m/s`.
    pub velocity_m_s: [f32; 3],
    /// 3D turbulence wavelength in metres.
    pub noise_scale_m: f32,
    /// Thermal curve parameters (`peak_temp_k`, `smoke_ratio`, `cooling`).
    pub params: [f32; 3],
    /// Shape and self-shadow bitmask (`SHAPE_BOX | SHAPE_SPHERE | SHAPE_PLUME | NO_SELF_SHADOW`).
    pub flags: u32,
}

const _: () = assert!(size_of::<MediaVolume>() == 96);
const _: () = assert!(align_of::<MediaVolume>() == 4);

impl MediaVolume {
    /// Bitmask extracting the volume shape from [`MediaVolume::flags`].
    pub const SHAPE_MASK: u32 = 3;
    /// Axis-aligned box spanning `center_m +- half_extents_m`.
    pub const SHAPE_BOX: u32 = 0;
    /// Sphere of radius `half_extents_m[0]` around `center_m`.
    pub const SHAPE_SPHERE: u32 = 1;
    /// Vertical cylindrical/ellipsoidal plume of radii `(half_extents_m[0], half_extents_m[1])`
    /// and half-height `half_extents_m[2]`.
    pub const SHAPE_PLUME: u32 = 2;
    /// Disables analytic volume self-extinction along incoming light directions.
    pub const NO_SELF_SHADOW: u32 = 1 << 2;

    /// An axis-aligned box medium centered at `center_m` with `half_extents_m` and peak
    /// extinction `density` (`m^-1`), neutral white scattering albedo and `0.20 m` edge fade.
    pub fn box_volume(center_m: [f32; 3], half_extents_m: [f32; 3], density: f32) -> Self {
        Self {
            center_m,
            density,
            half_extents_m,
            phase_g: 0.25,
            albedo: [0.85, 0.85, 0.85],
            falloff_m: 0.20,
            flags: Self::SHAPE_BOX,
            ..Self::default()
        }
    }

    /// A spherical medium centered at `center_m` of `radius_m` and peak extinction `density`
    /// (`m^-1`), neutral white scattering albedo and `0.25 m` edge fade.
    pub fn sphere(center_m: [f32; 3], radius_m: f32, density: f32) -> Self {
        Self {
            center_m,
            density,
            half_extents_m: [radius_m; 3],
            phase_g: 0.25,
            albedo: [0.85, 0.85, 0.85],
            falloff_m: 0.25,
            flags: Self::SHAPE_SPHERE,
            ..Self::default()
        }
    }
}

/// Sanitizes a consumer [`MediaVolume`] so non-finite or negative inputs cannot introduce `NaN`
/// or negative extinction into `scatter_hist` (ADR-0076).
pub(crate) fn sanitize_volume(mut v: MediaVolume) -> MediaVolume {
    let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
    v.center_m = v.center_m.map(finite);
    v.density = finite(v.density).max(0.0);
    v.half_extents_m = v.half_extents_m.map(|x| finite(x).max(0.0));
    v.phase_g = finite(v.phase_g).clamp(-0.9, 0.9);
    v.albedo = v.albedo.map(|x| finite(x).clamp(0.0, 1.0));
    v.falloff_m = finite(v.falloff_m).max(0.0);
    v.emission = v.emission.map(|x| finite(x).max(0.0));
    v.noise_amp = finite(v.noise_amp).clamp(0.0, 1.0);
    v.velocity_m_s = v.velocity_m_s.map(finite);
    v.noise_scale_m = finite(v.noise_scale_m).max(0.0);
    v.params = v.params.map(finite);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{ApplyClass, Profile, RenderSettings};

    #[test]
    fn media_volume_is_96_bytes_pod_and_aligned() {
        assert_eq!(size_of::<MediaVolume>(), 96);
        assert_eq!(align_of::<MediaVolume>(), 4);
        assert_eq!(MAX_MEDIA_VOLUMES, 32);
        let vol = MediaVolume::box_volume([1.0, 2.0, 3.0], [4.0, 5.0, 6.0], 0.75);
        let bytes = bytemuck::bytes_of(&vol);
        assert_eq!(bytes.len(), 96);
        let round: MediaVolume = *bytemuck::from_bytes(bytes);
        assert_eq!(round, vol);
    }

    #[test]
    fn exponential_z_slicing_is_invertible_over_froxel_range() {
        for depth in [48u32, 64u32] {
            assert!((froxel_z_m(0.0, depth) - FROXEL_NEAR_M).abs() < 1e-6);
            assert!((froxel_z_m(depth as f32, depth) - FROXEL_FAR_M).abs() < 1e-4);
            let mut prev_z = 0.0f32;
            for step in 0..=960 {
                let t = step as f32 / 960.0;
                let d = FROXEL_NEAR_M + (FROXEL_FAR_M - FROXEL_NEAR_M) * t;
                let s = froxel_slice(d, depth);
                let z = froxel_z_m(s, depth);
                let err = (z - d).abs();
                assert!(err < 1e-4, "depth={depth} d={d}: slice={s} z={z} err={err}");
                if step > 0 {
                    assert!(
                        z > prev_z,
                        "z must grow strictly monotonically: {z} <= {prev_z}"
                    );
                }
                prev_z = z;
            }
        }
    }

    #[test]
    fn volumetric_quality_and_set_media_are_covered_in_render_settings() {
        assert_eq!(
            RenderSettings::class_of("volumetrics"),
            Some(ApplyClass::Settle)
        );
        assert!(
            RenderSettings::SETTERS
                .iter()
                .any(|&(s, fields)| s == "set_volumetrics" && fields == ["volumetrics"])
        );
        assert!(
            RenderSettings::NOT_SETTINGS
                .iter()
                .any(|&(s, _)| s == "set_media")
        );
        assert_eq!(
            RenderSettings::profile(Profile::Portable).volumetrics,
            VolumetricQuality::Low
        );
        assert_eq!(
            RenderSettings::profile(Profile::Floor).volumetrics,
            VolumetricQuality::Medium
        );
        assert_eq!(
            RenderSettings::profile(Profile::Performance).volumetrics,
            VolumetricQuality::Medium
        );
        assert_eq!(
            RenderSettings::profile(Profile::High).volumetrics,
            VolumetricQuality::Medium
        );
        assert_eq!(
            RenderSettings::profile(Profile::Rich).volumetrics,
            VolumetricQuality::High
        );
        assert_eq!(VolumetricQuality::Low.grid(), Some([96, 54, 48]));
        assert_eq!(VolumetricQuality::Medium.grid(), Some([128, 72, 64]));
        assert_eq!(VolumetricQuality::High.grid(), Some([192, 108, 64]));
        assert_eq!(VolumetricQuality::Off.grid(), None);
    }
}
