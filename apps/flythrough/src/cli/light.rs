//! The lighting rows' defaults and the headlamp's colour: [`LightingArgs`] over a base
//! `Lighting`, and `--lamp-kelvin`, the colour [`Args::headlamp`] gives the lamp.

use super::flags::Parsing;
use super::table::Flag;
use super::{Args, LightingArgs};
use crate::hud;
use svet_render::settings::{Lighting, LightingResolution};

/// The headlamp's colour temperature without `--lamp-kelvin`: 3500 K, a warm white (the
/// owner's pick of 2026-12-03 in a window over 2000 to 3500 K).
pub const DEFAULT_LAMP_KELVIN: u32 = 3500;

/// The temperatures `--lamp-kelvin` takes, in kelvin (within
/// `svet_render::LightSettings::KELVIN_RANGE`).
const LAMP_KELVINS: std::ops::RangeInclusive<u32> = 1700..=12000;

/// The headlamp's colour: a black body's at a temperature
/// (`svet_render::LightSettings::kelvin_color`, unit luminance), or white.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LampColor {
    Kelvin(u32),
    White,
}

impl Default for LampColor {
    fn default() -> Self {
        Self::Kelvin(DEFAULT_LAMP_KELVIN)
    }
}

impl LampColor {
    /// Its linear rgb at unit luminance.
    pub fn rgb(self) -> [f32; 3] {
        match self {
            Self::Kelvin(k) => svet_render::LightSettings::kelvin_color(k as f32),
            Self::White => [1.0; 3],
        }
    }
}

/// Its words in the mode line: `3500 K` or `white`.
impl std::fmt::Display for LampColor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Kelvin(k) => write!(f, "{k} K"),
            Self::White => f.write_str("white"),
        }
    }
}

/// `--ore-kinds one|three`, the cave's ore kinds (`crate::cave::OreChoice`).
pub(super) fn ore_kinds_flag() -> Flag<Parsing> {
    use crate::cave::OreChoice;
    Flag::value(
        &["--ore-kinds"],
        "one|three",
        "the cave's ore veins in one brightness, or dim, ore and rare beacons (default three)",
        |p: &mut Parsing, v| {
            let words = [("one", OreChoice::One), ("three", OreChoice::Three)];
            p.args.light.ore_kinds = v.word(&words, "one or three")?;
            Ok(())
        },
    )
}

/// `--beacon-lights 0|1|2`, the beacon veins lit as list lights (`crate::beacons`).
fn beacon_lights_flag() -> Flag<Parsing> {
    Flag::value(
        &["--beacon-lights"],
        "0|1|2",
        "the nearest beacon veins that also light the cave as list lights, after the headlamp's slot (0)",
        |p: &mut Parsing, v| {
            p.args.light.beacon_lights = v.parse_if(|n: &u8| *n <= 2, "0, 1 or 2")?;
            Ok(())
        },
    )
}

/// `--beacon-light-intensity F` and `--beacon-share P`, the beacons' arms
/// (`crate::beacons::INTENSITY`, [`beacon_share_draw`]).
fn beacon_arm_flags() -> [Flag<Parsing>; 2] {
    [
        Flag::value(
            &["--beacon-light-intensity"],
            "F",
            "each beacon list light's intensity, above 0 (18: the vein's baked term at 1 m)",
            |p: &mut Parsing, v| {
                p.args.light.beacon_intensity =
                    v.parse_if(|f: &f32| f.is_finite() && *f > 0.0, "a number above 0")?;
                Ok(())
            },
        ),
        Flag::value(
            &["--beacon-share"],
            "P",
            "the percent of veins drawing the beacon kind under three kinds, 0 to 60 (5)",
            |p: &mut Parsing, v| {
                p.args.light.beacon_share =
                    v.parse_if(|f: &f32| (0.0..=60.0).contains(f), "0 to 60")?;
                Ok(())
            },
        ),
    ]
}

/// `--beacon-share`'s percent as a share of the kind draw's 65536, rounded: 5 is 3277
/// (`crate::cave::OreKinds::THREE_SHARES`), 2.5 is 1638.
pub(crate) fn beacon_share_draw(percent: f32) -> u16 {
    (f64::from(percent) / 100.0 * 65536.0).round() as u16
}

/// The headlamp's colour row, and the beacons' flags.
pub(super) fn lamp_flags() -> Vec<Flag<Parsing>> {
    let [intensity, share] = beacon_arm_flags();
    vec![
        beacon_lights_flag(),
        intensity,
        share,
        Flag::value(
            &["--lamp-kelvin"],
            "K|white",
            "the headlamp's colour temperature, 1700 to 12000 K, or white (3500)",
            |p: &mut Parsing, v| {
                p.args.light.lamp_color = if v.text == "white" {
                    LampColor::White
                } else {
                    LampColor::Kelvin(
                        v.parse_if(|k: &u32| LAMP_KELVINS.contains(k), "1700 to 12000 or white")?,
                    )
                };
                Ok(())
            },
        ),
    ]
}

impl Args {
    /// The headlamp the run lights `world` with: `svet_render::LightSettings::headlamp_for`
    /// in `--lamp-kelvin`'s colour.
    pub(crate) fn headlamp(&self, world: &svet_world::World) -> svet_render::LightSettings {
        svet_render::LightSettings {
            color: self.light.lamp_color.rgb(),
            ..svet_render::LightSettings::headlamp_for(world)
        }
    }
}

impl LightingArgs {
    /// The flags' defaults over `base`'s switches and walks: the fly-through's start from its
    /// own defaults, an example's from the `Lighting` it starts with.
    pub fn from_lighting(base: &Lighting, probe_spacing: u32) -> Self {
        LightingArgs {
            lamp: None,
            lamp_bounce: base.lamp_bounce,
            shadow_walk: base.shadow_walk,
            store_read: base.store_read,
            light_weights: base.light_weights,
            young_filter: base.young_filter,
            entity_light: base.entity_light,
            filter: base.filter,
            atrous_iterations: base.atrous_iterations,
            light_floor: base.light_floor,
            radius: None,
            history: base.history,
            resolution: LightingResolution::default(),
            probe_spacing,
            probe_rays: base.probe_rays,
            probe_slices: base.probe_slices,
            emissive_ore: true,
            ore_kinds: crate::cave::OreChoice::default(),
            beacon_lights: 0,
            beacon_intensity: crate::beacons::INTENSITY,
            beacon_share: 5.0,
            lamp_toggle: None,
            lights: 0,
            lights_bounce: false,
            fade_reading: false,
            exposure: None,
            adaptation: hud::Adaptation::Eye,
            adapt: None,
            metering: svet_render::exposure::Metering::default(),
            exposure_comp: None,
            lamp_color: LampColor::default(),
        }
    }

    /// The lamp: `--lamp`, else off.
    pub fn lamp(&self) -> bool {
        self.lamp.unwrap_or(false)
    }

    /// The light radius: `--light-radius`, else `svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS`.
    pub fn radius(&self) -> i32 {
        self.radius
            .unwrap_or(svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS)
    }

    /// `base` with the shared rows' switches, walks and probe counts applied.
    pub fn apply(&self, base: Lighting) -> Lighting {
        Lighting {
            lamp: self.lamp(),
            shadow_walk: self.shadow_walk,
            store_read: self.store_read,
            light_weights: self.light_weights,
            young_filter: self.young_filter,
            entity_light: self.entity_light,
            filter: self.filter,
            atrous_iterations: self.atrous_iterations,
            light_floor: self.light_floor,
            history: self.history,
            lamp_bounce: self.lamp_bounce,
            probe_rays: self.probe_rays,
            probe_slices: self.probe_slices,
            ..base
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_args_from;
    use crate::test_support::argv;

    /// The lamp is at 3500 K by default, `--lamp-kelvin K` picks another temperature and
    /// `white` the library's white; the run's headlamp takes the colour, and the mode line
    /// names it while the lamp is on. Outside 1700 to 12000 the flag is refused.
    #[test]
    fn the_lamp_kelvin_flag_colors_the_headlamp() {
        let world = svet_world::World::generate(
            svet_world::ChunkExtent::new([0; 3], [1; 3]),
            &svet_world::FnSource(|_| svet_world::AIR),
            &svet_world::MaterialTable::new(),
        );
        let d = parse_args_from(argv(&[])).unwrap();
        assert_eq!(d.light.lamp_color, LampColor::Kelvin(3500));
        assert_eq!(
            d.headlamp(&world).color,
            svet_render::LightSettings::kelvin_color(3500.0)
        );
        let k = parse_args_from(argv(&["--lamp-kelvin", "2000", "--lamp", "on"])).unwrap();
        assert_eq!(
            k.headlamp(&world).color,
            svet_render::LightSettings::kelvin_color(2000.0)
        );
        let line = k.start_modes(0.0).line();
        assert!(line.contains("lamp on 2000 K,"), "{line}");
        let w = parse_args_from(argv(&["--lamp-kelvin", "white"])).unwrap();
        assert_eq!(w.headlamp(&world), svet_render::LightSettings::default());
        for bad in ["1000", "13000", "warm"] {
            assert_eq!(
                parse_args_from(argv(&["--lamp-kelvin", bad])).err(),
                Some(format!(
                    "--lamp-kelvin takes 1700 to 12000 or white, not {bad}"
                ))
            );
        }
    }
}
