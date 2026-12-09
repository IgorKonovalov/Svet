//! The queue modes' and the bake budget's cycles the menu's toggles step through, the look
//! preset's and the far field's, its footprint switch's and its sun step's.

use crate::hud::Modes;

/// The menu's `look`: the next preset, its normal mode and tuning in the look. The far normal
/// stays, so returning to face mode uses it again.
pub(super) fn next_look(m: &mut Modes, now: f64) {
    let next = m.preset.next(m.field_surface);
    m.look.normal_mode = next.normal_mode;
    m.look.tuning = next.tuning;
    m.preset = next;
    m.show_look(&next, m.look.far_normal, now);
}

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

/// The menu's `far field` entry: steps the placed far field on, the `levels` view and off
/// with no rebuild, its words the banner's far row ([`crate::hud::FarRow`]), shown from the
/// step.
pub(super) const FAR_FIELD: super::Toggle = super::Toggle {
    press: super::Press::Menu,
    name: "far field",
    group: crate::hud::menu::Group::Look,
    needs: Some(super::Needs::FarField),
    number: None,
    row: crate::hud::HudRow::Look,
    get: far_words,
    flip: |m, now| {
        if let Some(far) = m.far.as_mut() {
            far.mode = far.mode.next();
        }
        m.banner_at = now;
    },
};

/// The menu's `far field normals` entry: the clip normal the gradient's or the face's, stepped
/// with no restart, its words the banner's far row.
pub(super) const FAR_NORMALS: super::Toggle = super::Toggle {
    press: super::Press::Menu,
    name: "far field normals",
    group: crate::hud::menu::Group::Look,
    needs: Some(super::Needs::FarField),
    number: None,
    row: crate::hud::HudRow::Look,
    get: far_words,
    flip: |m, now| {
        if let Some(far) = m.far.as_mut() {
            far.face = !far.face;
        }
        m.banner_at = now;
    },
};

/// The banner's far row in words, empty with no far field placed.
fn far_words(m: &Modes) -> String {
    let mut out = String::new();
    if let Some(far) = &m.far {
        far.write(&mut out, m.field_look());
    }
    out
}

/// The menu's `far footprint` entry (Plan 0033 brief 7b's temporary arm): off, 1 px, 2 px,
/// stepped with no restart. The run applies the switch it gives the next frame
/// (`Run::far_live_step`); the look row names it.
pub(super) const FAR_FOOTPRINT: super::Toggle = super::Toggle {
    press: super::Press::Menu,
    name: "far footprint",
    group: crate::hud::menu::Group::Look,
    needs: Some(super::Needs::FarField),
    number: None,
    row: crate::hud::HudRow::Look,
    get: |m| {
        let mut out = String::new();
        crate::hud::write_far_footprint(&mut out, m.look.far_footprint);
        out
    },
    flip: |m, now| {
        use svet_render::settings::FarFootprint;
        let all = FarFootprint::ALL;
        let i = all.iter().position(|&f| f == m.look.far_footprint);
        m.look.far_footprint = all[i.map_or(0, |i| (i + 1) % all.len())];
        m.banner_at = now;
    },
};

/// The menu's `far sun step` entry (Plan 0033 brief 7b's temporary arm): the key's step or the
/// sun's disc for the far sun term's staleness, stepped with no restart; the look row names it.
pub(super) const FAR_SUN_STEP: super::Toggle = super::Toggle {
    press: super::Press::Menu,
    name: "far sun step",
    group: crate::hud::menu::Group::Look,
    needs: None,
    number: None,
    row: crate::hud::HudRow::Look,
    get: |m| format!("far sun step {}", m.look.far_sun_step.name()),
    flip: |m, now| {
        use svet_render::settings::FarSunStep;
        m.look.far_sun_step = match m.look.far_sun_step {
            FarSunStep::Key => FarSunStep::Disc,
            FarSunStep::Disc => FarSunStep::Key,
        };
        m.banner_at = now;
    },
};
