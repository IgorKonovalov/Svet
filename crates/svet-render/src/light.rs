//! The spot lamp the marcher shades with: placed relative to the camera, cone falloff,
//! inverse-square attenuation, and optionally one shadow ray per pixel.

/// The voxel edge, in metres, that [`LightSettings::headlamp`] and [`LightSettings::at_eye`]'s
/// numbers are given at: [`svet_world::World`]'s default.
const DEFAULT_VOXEL_SIZE: f32 = 0.1;

/// The spot lamp's placement, strength, cone and shadows, in voxels and radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSettings {
    /// Lamp offset from the eye along the camera's right and down vectors, in voxels.
    pub offset_right: f32,
    /// Lamp offset from the eye along the camera's down vector, in voxels.
    pub offset_down: f32,
    /// Radiance on the cone axis at one voxel of distance.
    pub intensity: f32,
    /// Cone half-angles in radians: full intensity inside `inner`, none outside `outer`.
    pub inner: f32,
    /// The cone's outer half-angle, in radians: no light outside it.
    pub outer: f32,
    /// Trace one shadow ray from each lit hit toward the lamp. Off only for tests and the
    /// fly-through's debug toggle.
    pub shadows: bool,
    /// Skip the empty 4 × 4 × 4 and 2 × 2 × 2 blocks and the empty voxels of a full brick
    /// through its opaque mask. Off only for tests and debugging: the walk then reads every
    /// voxel of a full brick through the pool.
    pub masks: bool,
    /// Skip every empty cell larger than a voxel: absent and empty chunks, clear brick groups,
    /// uniform-air bricks and the masked blocks. Off only for tests: the walk then steps one
    /// voxel (one mip cell of a LOD-only chunk) at a time, the comparison the hierarchy is
    /// held byte-identical to.
    pub skips: bool,
    /// The lamp's cone turned from the camera's forward toward its right, in radians.
    pub turn: f32,
    /// Linear rgb (Rec. 709 primaries) the lamp's light is multiplied by, at unit luminance
    /// (`0.2126 r + 0.7152 g + 0.0722 b = 1`) so `intensity` keeps its meaning and a
    /// luminance sum reads the same; white (`[1; 3]`) by default,
    /// [`LightSettings::kelvin_colour`] for a filament's.
    pub colour: [f32; 3],
}

impl LightSettings {
    /// A lamp at the eye with no shadow ray: from the eye, every lit point is visible from the
    /// lamp, so a shadow ray would change nothing.
    pub fn at_eye() -> Self {
        Self {
            offset_right: 0.0,
            offset_down: 0.0,
            intensity: 1200.0,
            inner: 0.35,
            outer: 0.70,
            shadows: false,
            masks: true,
            skips: true,
            turn: 0.0,
            colour: [1.0; 3],
        }
    }

    /// The coldest and hottest temperatures [`LightSettings::kelvin_colour`] takes, in kelvin:
    /// the span its fits of the Planckian locus hold.
    pub const KELVIN_RANGE: std::ops::RangeInclusive<f32> = 1667.0..=25000.0;

    /// The linear rgb (Rec. 709 primaries, D65 white) of a black body at `kelvin`, clamped to
    /// [`LightSettings::KELVIN_RANGE`], scaled to unit luminance (`0.2126 r + 0.7152 g + 0.0722 b
    /// = 1`): Kim et al.'s cubic fits of the Planckian locus give its CIE 1931 `xy`, at `Y = 1`
    /// that is `XYZ`, and the sRGB matrix takes it to linear rgb (a channel below 0 is clamped
    /// to 0 before the scale). A vacuum tungsten bulb is about 2400 K; 6500 K is about white.
    pub fn kelvin_colour(kelvin: f32) -> [f32; 3] {
        let t = kelvin.clamp(*Self::KELVIN_RANGE.start(), *Self::KELVIN_RANGE.end()) as f64;
        let (t2, t3) = (t * t, t * t * t);
        let x = if t <= 4000.0 {
            -0.266_123_9e9 / t3 - 0.234_358_9e6 / t2 + 0.877_695_6e3 / t + 0.179_910
        } else {
            -3.025_846_9e9 / t3 + 2.107_037_9e6 / t2 + 0.222_634_7e3 / t + 0.240_390
        };
        let (x2, x3) = (x * x, x * x * x);
        let y = if t <= 2222.0 {
            -1.106_381_4 * x3 - 1.348_110_20 * x2 + 2.185_558_32 * x - 0.202_196_83
        } else if t <= 4000.0 {
            -0.954_947_6 * x3 - 1.374_185_93 * x2 + 2.091_370_15 * x - 0.167_488_67
        } else {
            3.081_758_0 * x3 - 5.873_386_70 * x2 + 3.751_129_97 * x - 0.370_014_83
        };
        let (cx, cy, cz) = (x / y, 1.0, (1.0 - x - y) / y);
        let rgb = [
            3.240_454_2 * cx - 1.537_138_5 * cy - 0.498_531_4 * cz,
            -0.969_266_0 * cx + 1.876_010_8 * cy + 0.041_556_0 * cz,
            0.055_643_4 * cx - 0.204_025_9 * cy + 1.057_225_2 * cz,
        ]
        .map(|c: f64| c.max(0.0));
        let lum = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        rgb.map(|c| (c / lum) as f32)
    }

    /// A headlamp 0.25 m right of and 0.15 m below the eye, casting shadows, in a world of
    /// 10 cm voxels: [`LightSettings::headlamp_for`] at the default
    /// [`World::voxel_size`](svet_world::World::voxel_size).
    pub fn headlamp() -> Self {
        Self::headlamp_at(DEFAULT_VOXEL_SIZE)
    }

    /// [`LightSettings::headlamp`] in `world`, at its
    /// [`World::voxel_size`](svet_world::World::voxel_size): the offsets are the same metres,
    /// so more voxels at a finer scale, and the intensity
    /// (radiance at one voxel of distance) scales by the square of the voxels per metre, so the
    /// lamp lights the same metres. At 0.05 m its reach in voxels doubles. At the default
    /// 0.1 m it is [`LightSettings::headlamp`], bit for bit.
    pub fn headlamp_for(world: &svet_world::World) -> Self {
        Self::headlamp_at(world.voxel_size())
    }

    fn headlamp_at(voxel_size: f32) -> Self {
        let voxels_per_metre = 1.0 / voxel_size;
        let at_eye = Self::at_eye();
        // At the default the factor is exactly 1.0 (0.1 / 0.1), so the default lamp's numbers
        // and every golden lit by it are unchanged.
        let scale = DEFAULT_VOXEL_SIZE / voxel_size;
        Self {
            offset_right: 0.25 * voxels_per_metre,
            offset_down: 0.15 * voxels_per_metre,
            shadows: true,
            intensity: at_eye.intensity * scale * scale,
            ..at_eye
        }
    }
}

impl Default for LightSettings {
    fn default() -> Self {
        Self::headlamp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: [f32; 3]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// Every temperature's colour is at unit luminance, so the lamp's `intensity` and the
    /// exposure read the same whatever its colour; a warmer bulb is redder: its blue over its
    /// red falls with the temperature, and 2400 K (a vacuum tungsten bulb) is red over green
    /// over blue. Near 6500 K the colour is within 5 % of white.
    #[test]
    fn a_kelvin_colour_is_unit_luminance_and_warmer_is_redder() {
        let ks = [
            1667.0, 2000.0, 2400.0, 2700.0, 3000.0, 4000.0, 6500.0, 10000.0, 25000.0,
        ];
        for k in ks {
            let c = LightSettings::kelvin_colour(k);
            assert!((luminance(c) - 1.0).abs() < 1e-5, "{k} K: {c:?}");
            assert!(c.iter().all(|v| v.is_finite() && *v >= 0.0), "{k} K: {c:?}");
        }
        let ratio = |k: f32| {
            let c = LightSettings::kelvin_colour(k);
            c[2] / c[0]
        };
        for w in ks.windows(2) {
            assert!(ratio(w[0]) < ratio(w[1]), "{} K vs {} K", w[0], w[1]);
        }
        let bulb = LightSettings::kelvin_colour(2400.0);
        assert!(bulb[0] > bulb[1] && bulb[1] > bulb[2], "{bulb:?}");
        let white = LightSettings::kelvin_colour(6500.0);
        assert!(white.iter().all(|v| (v - 1.0).abs() < 0.05), "{white:?}");
        assert_eq!(
            LightSettings::kelvin_colour(100.0),
            LightSettings::kelvin_colour(1667.0)
        );
        assert_eq!(LightSettings::headlamp().colour, [1.0; 3]);
    }
}
