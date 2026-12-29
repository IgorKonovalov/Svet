//! Plan 0207 Phase 3: `Group::Water` (`water reflection`, `water foam`, `water caustics`)
//! live slider and cycle mutations via `tree`.

#[cfg(feature = "flythrough")]
use super::{Kind, Seen, words};

#[cfg(feature = "flythrough")]
#[test]
fn water_group_sliders_and_reflection_cycle_mutate_live_tree() {
    use svet_editor::link::Link;
    let mut link = Seen::new();
    let mut model = svet_editor::ui::Model::default();
    model.refresh(&mut link);

    let water_entries: Vec<(&str, Kind)> = model
        .tree
        .entries
        .iter()
        .filter(|e| e.group == "water")
        .map(|e| (e.label.as_str(), e.kind))
        .collect();
    assert_eq!(
        water_entries,
        [
            ("water reflection", Kind::Flip),
            ("water foam", Kind::Number),
            ("water caustics", Kind::Number),
        ]
    );

    assert_eq!(words(&model, "water reflection"), "water reflection coarse");
    let r = model
        .click("water reflection", &mut link)
        .expect("water reflection entry");
    assert_eq!(r, ["ok\twater reflection\twater reflection full"]);
    assert_eq!(words(&model, "water reflection"), "water reflection full");
    let _ = model.click("water reflection", &mut link);
    assert_eq!(words(&model, "water reflection"), "water reflection sky");

    assert_eq!(words(&model, "water foam"), "water foam 1.00");
    let r = model.send("step\twater foam\t+1", &mut link);
    assert_eq!(
        r,
        ["ok\twater foam\twater foam 1.10\t0.00..2.00, 0.10 a step"]
    );
    assert_eq!(words(&model, "water foam"), "water foam 1.10");
    let _ = model.type_number("water foam", "0.00", &mut link);
    assert_eq!(words(&model, "water foam"), "water foam 0.00");

    assert_eq!(words(&model, "water caustics"), "water caustics 1.00");
    let r = model.send("step\twater caustics\t-1", &mut link);
    assert_eq!(
        r,
        ["ok\twater caustics\twater caustics 0.90\t0.00..2.00, 0.10 a step"]
    );
    assert_eq!(words(&model, "water caustics"), "water caustics 0.90");
    let _ = model.type_number("water caustics", "2.00", &mut link);
    assert_eq!(words(&model, "water caustics"), "water caustics 2.00");
    assert_eq!(
        link.send("get\twater caustics"),
        ["value\twater caustics\twater caustics 2.00"]
    );
}
