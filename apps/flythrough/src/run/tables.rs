//! The frame's sky and its material style and colour tables, set by every frame from the
//! modes, the tables only when their inputs change.

/// What [`set_sky_and_styles`] last built the frame's style and colour tables from (kept in
/// [`crate::setup::Gfx::tables`]): the same inputs build the same tables, so a frame whose
/// inputs match builds neither.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TableKey {
    outdoor: bool,
    leaf_shadow: crate::LeafShadow,
    smooth_foliage: bool,
    color: svet_render::settings::ColorLayers,
    rows: Vec<(svet_world::MaterialId, svet_render::settings::MaterialColor)>,
    speckle: Option<f32>,
    drift_amount: f32,
    night_catalog: bool,
    night_bodies: crate::night::SkyBodiesPreset,
}

impl TableKey {
    fn of(modes: &crate::hud::Modes, outdoor: bool, profile: svet_render::Profile) -> Self {
        Self {
            outdoor,
            leaf_shadow: modes.leaf_shadow,
            smooth_foliage: profile == svet_render::Profile::Rich,
            color: modes.color,
            rows: modes.color_rows.clone(),
            speckle: modes.speckle,
            drift_amount: modes.drift_amount,
            night_catalog: false,
            night_bodies: crate::night::SkyBodiesPreset::Off,
        }
    }

    /// Whether `modes`, `outdoor` and `profile` are the inputs this key was made of, read in
    /// place.
    fn matches(
        &self,
        modes: &crate::hud::Modes,
        outdoor: bool,
        profile: svet_render::Profile,
    ) -> bool {
        self.outdoor == outdoor
            && self.leaf_shadow == modes.leaf_shadow
            && self.smooth_foliage == (profile == svet_render::Profile::Rich)
            && self.color == modes.color
            && self.rows == modes.color_rows
            && self.speckle == modes.speckle
            && self.drift_amount == modes.drift_amount
    }
}

/// Material style words for `mode` under `profile`: [`crate::outdoor_styles_for`] applies to
/// the outdoor hills alone (`RunMode::Outdoor`), never `--source ruins` or other scenes whose
/// material tables assign different rows to the hills' leaf ids; `SMOOTH_NORMAL` is enabled on
/// `Profile::Rich` only (ADR-0090, Plan 0159).
pub(crate) fn styles_for(
    mode: crate::cli::RunMode,
    leaf: crate::LeafShadow,
    profile: svet_render::Profile,
) -> Vec<u32> {
    if mode.is_outdoor() {
        crate::outdoor_styles_for(leaf, profile == svet_render::Profile::Rich)
    } else {
        Vec::new()
    }
}

/// The testbed's sky at `modes`' clock time (none with the sky off) and, on the outdoor hills
/// alone (`RunMode::Outdoor`, never `--source ruins`), its canopy's style (`--leaf-shadow`,
/// plus `SMOOTH_NORMAL` on `Profile::Rich`) on `frame`: what the bake reads, set by every
/// frame and before the pre-roll's first bake. The style and colour tables are built only when
/// their inputs differ from `tables`, the key they were last built from.
pub(crate) fn set_sky_and_styles(
    modes: &crate::hud::Modes,
    mode: crate::cli::RunMode,
    profile: svet_render::Profile,
    frame: &mut svet_render::Frame,
    tables: &mut Option<TableKey>,
) {
    let mut sky = modes.sky.then(|| {
        modes.media.on_at(
            modes.clock.sky(crate::outdoor::BASE_Z as f32),
            modes.voxel_size,
        )
    });
    let mut night_catalog = tables.as_ref().is_some_and(|k| k.night_catalog);
    let mut night_bodies = tables
        .as_ref()
        .map_or(crate::night::SkyBodiesPreset::Off, |k| k.night_bodies);
    crate::night::apply_night(
        modes,
        &mut sky,
        frame,
        &mut night_catalog,
        &mut night_bodies,
    );
    frame.set_sky(sky);
    frame.set_liquid(&svet_render::LiquidParams::wind_waves(
        modes.clock.elapsed_s as f32,
        [0.866, 0.5],
        3.5,
    ));
    let outdoor = mode.is_outdoor();
    if let Some(k) = tables.as_mut()
        && k.matches(modes, outdoor, profile)
    {
        k.night_catalog = night_catalog;
        k.night_bodies = night_bodies;
        return;
    }
    let mut next = TableKey::of(modes, outdoor, profile);
    next.night_catalog = night_catalog;
    next.night_bodies = night_bodies;
    *tables = Some(next);
    let styles = styles_for(mode, modes.leaf_shadow, profile);
    frame.set_material_styles(&styles);
    // The scene's colour rows while a layer is on, with the menu's amounts; none (the albedo
    // as it is) while all are off.
    let rows = if modes.color.any() {
        crate::hud::drawn_rows(modes)
    } else {
        Vec::new()
    };
    frame.set_material_colors(&rows);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key made of the modes matches them until an input changes: the leaf shadow, a colour
    /// row's pick, the speckle, the drift amount, the source, or switching into/out of
    /// `Profile::Rich`; then the tables are built again.
    #[test]
    fn the_tables_rebuild_only_when_an_input_changes() {
        use svet_render::Profile;
        let args = crate::cli::parse_args_from(crate::test_support::argv(&[]));
        let mut m = args.expect("parses").start_modes(0.0);
        let key = TableKey::of(&m, true, Profile::Floor);
        assert!(key.matches(&m, true, Profile::Floor));
        assert!(key.matches(&m, true, Profile::High));
        assert!(!key.matches(&m, true, Profile::Rich), "rich flips smooth");
        assert!(!key.matches(&m, false, Profile::Floor), "the source");
        let changes: [&dyn Fn(&mut crate::hud::Modes); 4] = [
            &|m| m.leaf_shadow = crate::LeafShadow::Brick,
            &|m| m.speckle = Some(0.5),
            &|m| m.drift_amount *= 2.0,
            &|m| m.color_rows.push((7, Default::default())),
        ];
        for change in changes {
            let mut changed = m.clone();
            change(&mut changed);
            assert!(!key.matches(&changed, true, Profile::Floor), "{changed:?}");
            assert!(TableKey::of(&changed, true, Profile::Floor).matches(
                &changed,
                true,
                Profile::Floor
            ));
        }
        m.sky = !m.sky;
        assert!(
            key.matches(&m, true, Profile::Floor),
            "the sky is set every frame, not keyed"
        );
    }

    /// `styles_for` applies `outdoor_styles` only to outdoor hills (`--source outdoor`), never
    /// to `--source ruins` or other scenes, and enables `SMOOTH_NORMAL` strictly on
    /// `Profile::Rich` (Plan 0159 Phase 4).
    #[test]
    fn outdoor_styles_applies_to_outdoor_hills_and_not_ruins() {
        use svet_render::Profile;
        for leaf in ["brick", "absorb"] {
            let outdoor = crate::cli::parse_args_from(crate::test_support::argv(&[
                "--source",
                "outdoor",
                "--leaf-shadow",
                leaf,
            ]))
            .expect("parses");
            let ruins = crate::cli::parse_args_from(crate::test_support::argv(&[
                "--source",
                "ruins",
                "--leaf-shadow",
                leaf,
            ]))
            .expect("parses");
            let expected = crate::outdoor_styles(outdoor.outdoor.leaf_shadow());
            assert!(!expected.is_empty(), "{leaf} outdoor styles non-empty");
            assert_eq!(
                styles_for(outdoor.mode, outdoor.outdoor.leaf_shadow(), Profile::Floor),
                expected,
                "{leaf} applies on outdoor hills"
            );
            assert!(
                styles_for(ruins.mode, ruins.outdoor.leaf_shadow(), Profile::Rich).is_empty(),
                "{leaf} must not apply on --source ruins"
            );
        }
        for p in Profile::ALL {
            let s = styles_for(crate::cli::RunMode::Outdoor, crate::LeafShadow::Voxel, p);
            if p == Profile::Rich {
                for m in crate::outdoor::ALL_LEAF_ROWS {
                    assert_eq!(s[usize::from(m)], svet_render::settings::SMOOTH_NORMAL);
                }
                assert_eq!(s[usize::from(crate::cave::ROCK)], 0);
                assert_eq!(s[usize::from(crate::outdoor::BARK)], 0);
                assert_eq!(s[usize::from(crate::outdoor::GRASS)], 0);
            } else {
                assert!(s.is_empty(), "{p:?} must not set SMOOTH_NORMAL");
            }
        }
        for other in [
            crate::cli::RunMode::Cave,
            crate::cli::RunMode::Level,
            crate::cli::RunMode::Showcase,
            crate::cli::RunMode::Ruins,
        ] {
            assert!(
                styles_for(other, crate::LeafShadow::Brick, Profile::Rich).is_empty(),
                "{other:?} must not receive outdoor_styles"
            );
        }
    }
}
