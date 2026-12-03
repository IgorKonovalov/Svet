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
            .starts_with("source cave, ore three, lighting")
    );
    let one = parse(&["--ore-kinds", "one"]).unwrap();
    assert_eq!(one.light.ore_kinds, OreChoice::One);
    assert!(
        one.start_modes(0.0)
            .line()
            .starts_with("source cave, ore one, lighting")
    );
    let level = parse(&["--level", "--ore-kinds", "three"]).unwrap();
    assert!(
        level
            .start_modes(0.0)
            .line()
            .starts_with("source level, ore three, lighting")
    );
    assert!(parse(&["--ore-kinds", "two"]).is_err());
    let showcase = parse(&["--source", "showcase"]).unwrap();
    let line = showcase.start_modes(0.0).line();
    assert!(
        !line.contains("ore three") && !line.contains("ore one"),
        "{line}"
    );
}
