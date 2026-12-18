//! `--ore-kinds`: the cave's ore kinds, three by default, named on the start's line.

use crate::cave::OreChoice;
use crate::cli::parse_args_from;
use crate::test_support::argv;

/// Three by default, `one` and `three` parse and any other word is refused; the line names
/// the kinds after the source on the cave and the level, and not on another source.
#[test]
fn ore_kinds_are_three_by_default_and_named_on_the_cave() {
    let parse = |a: &[&str]| parse_args_from(argv(a));
    let d = parse(&[]).unwrap();
    assert_eq!(d.light.ore_kinds, OreChoice::Three);
    assert!(
        d.start_modes(0.0)
            .line()
            .starts_with("source cave, ore three, 5 % beacons, beacon lights 0, store read")
    );
    let one = parse(&["--ore-kinds", "one"]).unwrap();
    assert_eq!(one.light.ore_kinds, OreChoice::One);
    assert!(
        one.start_modes(0.0)
            .line()
            .starts_with("source cave, ore one, beacon lights 0, store read")
    );
    let level = parse(&["--level", "--ore-kinds", "three"]).unwrap();
    assert!(
        level
            .start_modes(0.0)
            .line()
            .starts_with("source level, ore three, 5 % beacons, beacon lights 0, store read")
    );
    assert!(parse(&["--ore-kinds", "two"]).is_err());
    let showcase = parse(&["--source", "showcase"]).unwrap();
    let line = showcase.start_modes(0.0).line();
    assert!(
        !line.contains("ore three") && !line.contains("ore one"),
        "{line}"
    );
}

/// `--beacon-lights` is 0 by default, takes 0 to 2 and refuses 3; the line names it after the
/// ore on the cave and the level, and not on another source.
#[test]
fn beacon_lights_are_zero_by_default_and_named_after_the_ore() {
    let parse = |a: &[&str]| parse_args_from(argv(a));
    assert_eq!(parse(&[]).unwrap().light.beacon_lights, 0);
    let two = parse(&["--level", "--beacon-lights", "2"]).unwrap();
    assert_eq!(two.light.beacon_lights, 2);
    assert!(
        two.start_modes(0.0)
            .line()
            .starts_with("source level, ore three, 5 % beacons, beacon lights 2 at 18, store read")
    );
    assert!(parse(&["--beacon-lights", "3"]).is_err());
    let showcase = parse(&["--source", "showcase", "--beacon-lights", "1"]).unwrap();
    let line = showcase.start_modes(0.0).line();
    assert!(!line.contains("beacon lights"), "{line}");
}

/// `--beacon-light-intensity` is 18 by default and takes any number above 0; the line names
/// it after a non-zero beacon light count only, and the scan's lights take it.
#[test]
fn beacon_light_intensity_parses_and_is_named_after_the_lights() {
    let parse = |a: &[&str]| parse_args_from(argv(a));
    let d = parse(&[]).unwrap();
    assert_eq!(d.light.beacon_intensity, 18.0);
    assert!(!d.start_modes(0.0).line().contains("beacon lights 0 at"));
    let lit = parse(&["--level", "--beacon-lights", "1"]).unwrap();
    assert!(
        lit.start_modes(0.0)
            .line()
            .contains("beacon lights 1 at 18, store read")
    );
    let bright = parse(&["--beacon-lights", "2", "--beacon-light-intensity", "600"]).unwrap();
    assert_eq!(bright.light.beacon_intensity, 600.0);
    assert!(
        bright
            .start_modes(0.0)
            .line()
            .contains("beacon lights 2 at 600, store read")
    );
    for bad in ["0", "-1", "inf", "NaN", "bright"] {
        assert!(parse(&["--beacon-light-intensity", bad]).is_err(), "{bad}");
    }
}

/// `--beacon-share` is 5 by default and takes 0 to 60; the line names it after the ore under
/// three kinds only, and the world's kinds take it: 2.5 is shares `[26214, 1638]`.
#[test]
fn beacon_share_parses_and_is_named_after_three_kinds() {
    use crate::cave::{ORE, OreKinds};
    let parse = |a: &[&str]| parse_args_from(argv(a));
    let d = parse(&[]).unwrap();
    assert_eq!(d.light.beacon_share, 5.0);
    let half = parse(&["--beacon-share", "2.5"]).unwrap();
    assert_eq!(half.light.beacon_share, 2.5);
    assert!(
        half.start_modes(0.0)
            .line()
            .starts_with("source cave, ore three, 2.5 % beacons, beacon lights 0, store read")
    );
    let table = crate::setup::materials(&half).expect("materials");
    let kinds = crate::setup::ore_kinds(&half, &table);
    assert_eq!(kinds.shares, [26214, 1638]);
    assert_eq!(kinds.ids[1], ORE);
    assert_eq!(
        crate::setup::ore_kinds(&d, &table).shares,
        OreKinds::THREE_SHARES
    );
    let one = parse(&["--ore-kinds", "one", "--beacon-share", "2.5"]).unwrap();
    assert!(!one.start_modes(0.0).line().contains("% beacons"));
    for bad in ["-1", "61", "five"] {
        assert!(parse(&["--beacon-share", bad]).is_err(), "{bad}");
    }
}
