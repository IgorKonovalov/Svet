//! `--colour-speckle off|on|A`: the voxels' colour layers (ADR-0090) over the scene's preset
//! rows (`crate::colour_preset`).

use super::flags::Parsing;
use super::table::Flag;

/// The colour layers' flags, after the look's.
pub(super) fn colour_flags() -> Vec<Flag<Parsing>> {
    vec![Flag::value(
        &["--colour-speckle"],
        "off|on|A",
        "the voxels' colour, layer 1: a fixed per-voxel speckle of four shades on the \
             scene's preset rows (the showcase's palette, the hills' grass and rock) at \
             amplitude A, 0 to 0.3 (`on` is 0.2); the menu's `voxel colour` row names the layers on [off]",
        |p: &mut Parsing, v| {
            p.args.look.colour_speckle = match v.text {
                "off" => None,
                "on" => Some(crate::DEFAULT_SPECKLE),
                t => {
                    let a: f32 = t.parse().map_err(|_| {
                        format!("--colour-speckle takes off, on or 0..0.3, not {t}")
                    })?;
                    if !(0.0..=0.3).contains(&a) {
                        return Err(format!("--colour-speckle {a} is outside 0..0.3"));
                    }
                    Some(a)
                }
            };
            Ok(())
        },
    )]
}
