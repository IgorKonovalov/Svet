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
            .starts_with("source cave, ore three, 5 % beacons, beacon lights 0, lamp")
    );
    let one = parse(&["--ore-kinds", "one"]).unwrap();
    assert_eq!(one.light.ore_kinds, OreChoice::One);
    assert!(
        one.start_modes(0.0)
            .line()
            .starts_with("source cave, ore one, beacon lights 0, lamp")
    );
    let level = parse(&["--level", "--ore-kinds", "three"]).unwrap();
    assert!(
        level
            .start_modes(0.0)
            .line()
            .starts_with("source level, ore three, 5 % beacons, beacon lights 0, lamp")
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
            .starts_with("source level, ore three, 5 % beacons, beacon lights 2 at 18, lamp")
    );
    assert!(parse(&["--beacon-lights", "3"]).is_err());
    let showcase = parse(&["--source", "showcase", "--beacon-lights", "1"]).unwrap();
    let line = showcase.start_modes(0.0).line();
    assert!(!line.contains("beacon lights"), "{line}");
}

/// Beacon light intensity defaults to 18 and is named after a non-zero beacon light count only;
/// beacon share defaults to 5 % (`OreKinds::THREE_SHARES`) and `beacon_share_draw` scales shares.
#[test]
fn beacon_light_defaults_and_share_draw_reach_the_modes() {
    use crate::cave::{ORE, OreKinds};
    let parse = |a: &[&str]| parse_args_from(argv(a));
    let d = parse(&[]).unwrap();
    assert_eq!(d.light.beacon_intensity, 18.0);
    assert_eq!(d.light.beacon_share, 5.0);
    assert!(!d.start_modes(0.0).line().contains("beacon lights 0 at"));
    let lit = parse(&["--level", "--beacon-lights", "1"]).unwrap();
    assert!(
        lit.start_modes(0.0)
            .line()
            .contains("beacon lights 1 at 18, lamp")
    );
    let mut half = parse(&[]).unwrap();
    half.light.beacon_share = 2.5;
    assert!(
        half.start_modes(0.0)
            .line()
            .starts_with("source cave, ore three, 2.5 % beacons, beacon lights 0, lamp")
    );
    let table = crate::setup::materials(&half).expect("materials");
    let kinds = crate::setup::ore_kinds(&half, &table);
    assert_eq!(kinds.shares, [26214, 1638]);
    assert_eq!(kinds.ids[1], ORE);
    assert_eq!(
        crate::setup::ore_kinds(&d, &table).shares,
        OreKinds::THREE_SHARES
    );
    let one = parse(&["--ore-kinds", "one"]).unwrap();
    assert!(!one.start_modes(0.0).line().contains("% beacons"));
}
