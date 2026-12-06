//! The queue modes' and the bake budget's cycles the menu's toggles step through.

/// The missing-light mode after `m` in [`svet_render::settings::MissingLight::ALL`].
pub(crate) fn next_missing_light(
    m: svet_render::settings::MissingLight,
) -> svet_render::settings::MissingLight {
    use svet_render::settings::MissingLight;
    let i = MissingLight::ALL.iter().position(|&x| x == m).unwrap_or(0);
    MissingLight::ALL[(i + 1) % MissingLight::ALL.len()]
}

/// The reach mode after `m` in [`svet_render::bake::ReachMode::ALL`].
pub(crate) fn next_reach(m: svet_render::bake::ReachMode) -> svet_render::bake::ReachMode {
    use svet_render::bake::ReachMode;
    let i = ReachMode::ALL.iter().position(|&x| x == m).unwrap_or(0);
    ReachMode::ALL[(i + 1) % ReachMode::ALL.len()]
}

/// The budgets the menu's `bake budget` steps through: the default slice, 150 ms a second and 300 ms a
/// second, each capped at a quarter of the frame.
pub(crate) const BUDGET_CYCLE: [svet_render::bake::Budget; 3] = [
    svet_render::bake::Budget::PerFrame {
        ms: svet_render::bake::Budget::DEFAULT_BAKE_SLICE_MS,
    },
    svet_render::bake::Budget::PerSecond {
        ms_per_s: 150.0,
        cap: 0.25,
    },
    svet_render::bake::Budget::PerSecond {
        ms_per_s: 300.0,
        cap: 0.25,
    },
];

/// The budget after `b` in [`BUDGET_CYCLE`]; one not in it goes to the first.
pub(crate) fn next_budget(b: svet_render::bake::Budget) -> svet_render::bake::Budget {
    let i = BUDGET_CYCLE.iter().position(|&x| x == b);
    BUDGET_CYCLE[i.map_or(0, |i| (i + 1) % BUDGET_CYCLE.len())]
}

/// The menu's `far filter` entry (Plan 0033 brief 11d): steps `LookSettings::far_filter`,
/// named on the look row while on and in the banner after a step.
pub(super) const FAR_FILTER: super::Toggle = super::Toggle {
    press: super::Press::Menu,
    name: "far filter",
    group: crate::hud::menu::Group::Look,
    needs: None,
    number: None,
    row: crate::hud::HudRow::Look,
    get: |m| format!("far filter {}", m.look.far_filter.name()),
    flip: |m, now| m.next_far_filter(now),
};
