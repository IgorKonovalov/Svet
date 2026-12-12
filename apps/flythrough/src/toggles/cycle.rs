//! The queue modes' cycles the menu's toggles step through, the look
//! preset's and the far field's, its footprint switch's and its sun step's.

use crate::hud::Modes;

/// The menu's `look`: the next preset and its normal mode in the look. The far normal stays,
/// so returning to face mode uses it again.
pub(super) fn next_look(m: &mut Modes, now: f64) {
    let next = m.preset.next();
    m.look.normal_mode = next.normal_mode;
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

/// The banner's far row in words, empty with no far field placed.
fn far_words(m: &Modes) -> String {
    let mut out = String::new();
    if let Some(far) = &m.far {
        far.write(&mut out);
    }
    out
}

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
