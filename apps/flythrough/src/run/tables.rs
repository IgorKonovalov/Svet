//! The frame's sky and its material style and colour tables, set by every frame from the
//! modes, the tables only when their inputs change.

/// What [`set_sky_and_styles`] last built the frame's style and colour tables from (kept in
/// [`crate::setup::Gfx::tables`]): the same inputs build the same tables, so a frame whose
/// inputs match builds neither.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TableKey {
    outdoor: bool,
    leaf_shadow: crate::LeafShadow,
    color: svet_render::settings::ColorLayers,
    rows: Vec<(svet_world::MaterialId, svet_render::settings::MaterialColor)>,
    speckle: Option<f32>,
    drift_amount: f32,
}

impl TableKey {
    fn of(modes: &crate::hud::Modes, outdoor: bool) -> Self {
        Self {
            outdoor,
            leaf_shadow: modes.leaf_shadow,
            color: modes.color,
            rows: modes.color_rows.clone(),
            speckle: modes.speckle,
            drift_amount: modes.drift_amount,
        }
    }

    /// Whether `modes` and `outdoor` are the inputs this key was made of, read in place.
    fn matches(&self, modes: &crate::hud::Modes, outdoor: bool) -> bool {
        self.outdoor == outdoor
            && self.leaf_shadow == modes.leaf_shadow
            && self.color == modes.color
            && self.rows == modes.color_rows
            && self.speckle == modes.speckle
            && self.drift_amount == modes.drift_amount
    }
}

/// The testbed's sky at `modes`' clock time (none with the sky off) and, on the outdoor source,
/// its canopy's style (`--leaf-shadow`; other sources style nothing) on `frame`: what the bake
/// reads, set by every frame and before the pre-roll's first bake. The style and colour tables
/// are built only when their inputs differ from `tables`, the key they were last built from.
pub(crate) fn set_sky_and_styles(
    modes: &crate::hud::Modes,
    outdoor: bool,
    frame: &mut svet_render::Frame,
    tables: &mut Option<TableKey>,
) {
    let sky = modes.sky.then(|| {
        modes
            .media
            .on(modes.clock.sky(crate::outdoor::BASE_Z as f32))
    });
    frame.set_sky(sky);
    if tables.as_ref().is_some_and(|k| k.matches(modes, outdoor)) {
        return;
    }
    *tables = Some(TableKey::of(modes, outdoor));
    let styles = if outdoor {
        crate::outdoor_styles(modes.leaf_shadow)
    } else {
        Vec::new()
    };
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
    /// row's pick, the speckle, the drift amount, the source; then the tables are built again.
    #[test]
    fn the_tables_rebuild_only_when_an_input_changes() {
        let args = crate::cli::parse_args_from(crate::test_support::argv(&[]));
        let mut m = args.expect("parses").start_modes(0.0);
        let key = TableKey::of(&m, true);
        assert!(key.matches(&m, true));
        assert!(!key.matches(&m, false), "the source");
        let changes: [&dyn Fn(&mut crate::hud::Modes); 4] = [
            &|m| m.leaf_shadow = crate::LeafShadow::Brick,
            &|m| m.speckle = Some(0.5),
            &|m| m.drift_amount *= 2.0,
            &|m| m.color_rows.push((7, Default::default())),
        ];
        for change in changes {
            let mut changed = m.clone();
            change(&mut changed);
            assert!(!key.matches(&changed, true), "{changed:?}");
            assert!(TableKey::of(&changed, true).matches(&changed, true));
        }
        m.sky = !m.sky;
        assert!(
            key.matches(&m, true),
            "the sky is set every frame, not keyed"
        );
    }
}
