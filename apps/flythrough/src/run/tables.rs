//! The frame's sky and its material style and colour tables, set by every frame from the
//! modes, the tables only when their inputs change.

/// What [`set_sky_and_styles`] last built the frame's style and colour tables from (kept in
/// [`crate::setup::Gfx::tables`]): the same inputs build the same tables, so a frame whose
/// inputs match builds neither.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TableKey {
    mode: crate::cli::RunMode,
    outdoor: bool,
    castle_stone: Option<svet_world::MaterialId>,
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
    fn of(
        modes: &crate::hud::Modes,
        mode: crate::cli::RunMode,
        outdoor: bool,
        castle_stone: Option<svet_world::MaterialId>,
        profile: svet_render::Profile,
    ) -> Self {
        Self {
            mode,
            outdoor,
            castle_stone,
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

    /// Whether `modes`, `mode`, `outdoor`, `castle_stone` and `profile` are the inputs this key
    /// was made of, read in place.
    fn matches(
        &self,
        modes: &crate::hud::Modes,
        mode: crate::cli::RunMode,
        outdoor: bool,
        castle_stone: Option<svet_world::MaterialId>,
        profile: svet_render::Profile,
    ) -> bool {
        self.mode == mode
            && self.outdoor == outdoor
            && self.castle_stone == castle_stone
            && self.leaf_shadow == modes.leaf_shadow
            && self.smooth_foliage == (profile == svet_render::Profile::Rich)
            && self.color == modes.color
            && self.rows == modes.color_rows
            && self.speckle == modes.speckle
            && self.drift_amount == modes.drift_amount
    }
}

/// Material style words for `mode` under `profile`: [`crate::outdoor_styles_for`] (extended with
/// castle foliage via [`crate::outdoor_castle_styles_for`] when `castle_stone` is present)
/// applies to the outdoor hills and alpine mountains (`RunMode::Outdoor` and
/// `RunMode::Mountains`), never `--source ruins` or other scenes whose material tables assign
/// different rows to the hills' leaf ids; `SMOOTH_NORMAL` is enabled on `Profile::Rich` only
/// (ADR-0090, Plan 0159).
pub(crate) fn styles_for(
    mode: crate::cli::RunMode,
    castle_stone: Option<svet_world::MaterialId>,
    leaf: crate::LeafShadow,
    profile: svet_render::Profile,
) -> Vec<u32> {
    let smooth = profile == svet_render::Profile::Rich;
    if mode.is_outdoor() || mode.is_mountains() {
        match castle_stone {
            Some(stone) => crate::outdoor_castle_styles_for(leaf, smooth, stone),
            None => crate::outdoor_styles_for(leaf, smooth),
        }
    } else {
        Vec::new()
    }
}

/// Host `MaterialId`s that sprout cosmetic sub-voxel grass on exposed top faces (`ADR-0129`,
/// `Plan 0127`): grass/dry-grass/flower rows on outdoor hills, alpine meadow on mountains, and
/// moss on `--source ruins`.
pub(crate) fn grass_materials_for(mode: crate::cli::RunMode) -> Vec<svet_world::MaterialId> {
    if mode.is_outdoor() {
        vec![crate::outdoor::GRASS, crate::outdoor::DRY_GRASS]
    } else if mode.is_mountains() {
        vec![
            crate::outdoor::GRASS,
            crate::outdoor::DRY_GRASS,
            crate::mountain_materials().1.meadow,
        ]
    } else if mode.is_ruins() {
        ruins::ROW_NAMES
            .iter()
            .position(|&n| n == "moss")
            .map(|i| (crate::materials::CAVE_ROWS.len() + 1 + i) as svet_world::MaterialId)
            .into_iter()
            .collect()
    } else {
        Vec::new()
    }
}

/// Host `MaterialId` slices `(broad, needle, willow, vine_hosts)` for cosmetic `2.5 cm`
/// canopy leaf fringes and hanging vine/moss strands (`ADR-0129`, `Plan 0174`).
pub(crate) fn foliage_materials_for(
    mode: crate::cli::RunMode,
    castle_stone: Option<svet_world::MaterialId>,
) -> (
    Vec<svet_world::MaterialId>,
    Vec<svet_world::MaterialId>,
    Vec<svet_world::MaterialId>,
    Vec<svet_world::MaterialId>,
) {
    if mode.is_outdoor() || mode.is_mountains() {
        let mut broad = crate::outdoor::BROAD_LEAF_ROWS.to_vec();
        let needle = crate::outdoor::NEEDLE_LEAF_ROWS.to_vec();
        let willow = crate::outdoor::WILLOW_LEAF_ROWS.to_vec();
        let mut vines = crate::outdoor::VINE_HOST_ROWS.to_vec();
        if let Some(stone) = castle_stone {
            for idx in crate::CASTLE_FOLIAGE_INDICES {
                broad.push(crate::castle::material_from(stone, idx));
            }
            vines.push(crate::castle::material_from(stone, crate::castle::STONE));
            vines.push(crate::castle::material_from(
                stone,
                crate::castle::LIMESTONE,
            ));
        }
        (broad, needle, willow, vines)
    } else if mode.is_ruins() {
        let resolve = |names: &[&str]| -> Vec<svet_world::MaterialId> {
            names
                .iter()
                .filter_map(|&want| {
                    ruins::ROW_NAMES.iter().position(|&n| n == want).map(|i| {
                        (crate::materials::CAVE_ROWS.len() + 1 + i) as svet_world::MaterialId
                    })
                })
                .collect()
        };
        (
            resolve(&ruins::FOLIAGE_BROAD_NAMES),
            resolve(&ruins::FOLIAGE_NEEDLE_NAMES),
            Vec::new(),
            resolve(&ruins::VINE_HOST_NAMES),
        )
    } else {
        (Vec::new(), Vec::new(), Vec::new(), Vec::new())
    }
}

/// The testbed's sky at `modes`' clock time (none with the sky off) and, on the outdoor hills
/// and alpine mountains (`RunMode::Outdoor` and `RunMode::Mountains`, never `--source ruins`),
/// its canopy's style (`--leaf-shadow`, castle foliage rows when `castle_stone` is present, plus
/// `SMOOTH_NORMAL` on `Profile::Rich`) on `frame`: what the bake reads, set by every frame and
/// before the pre-roll's first bake. The style and colour tables are built only when their inputs
/// differ from `tables`, the key they were last built from.
pub(crate) fn set_sky_and_styles(
    modes: &crate::hud::Modes,
    mode: crate::cli::RunMode,
    castle_stone: Option<svet_world::MaterialId>,
    profile: svet_render::Profile,
    cam_vox: [f32; 3],
    frame: &mut svet_render::Frame,
    tables: &mut Option<TableKey>,
) {
    let mut sky = modes.sky.then(|| {
        let mut s = modes.clock.sky(if mode.is_nepal() {
            0.0
        } else {
            crate::outdoor::BASE_Z as f32
        });
        if mode.is_nepal() {
            s.base_altitude_m = nepal::DATUM_ASL_M as f32;
        }
        modes.media.on_at(s, modes.voxel_size)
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
    let mut clouds =
        modes
            .cloud_modes
            .clouds_at(modes.sky, modes.clouds, modes.cloud_modes.elapsed_s as f32);
    if modes.weather_modes.couples_clouds(modes.weather)
        && let Some(ref mut c) = clouds
    {
        let ws = modes.weather_modes.sim.state();
        if ws.cloud_coverage > 0.0 {
            c.coverage = c.coverage.max(ws.cloud_coverage);
        }
        if let Some(s) = modes.weather_modes.sim.storm_sample() {
            c.wind_m_s = s.axis_xy;
            c.time_s = s.cloud_travel_m;
        } else if ws.wind_m_s[0] != 0.0 || ws.wind_m_s[1] != 0.0 {
            c.wind_m_s = ws.wind_m_s;
        }
    }
    frame.set_clouds(clouds);
    frame.set_weather(&modes.weather_modes.sim);
    let zones = modes
        .weather_modes
        .active_zones(mode, modes.weather, cam_vox, modes.voxel_size);
    frame.set_weather_zones(&zones);
    let (wave_dir, wave_speed) = if modes.weather_modes.couples_clouds(modes.weather) {
        let w = modes.weather_modes.sim.state().wind_m_s;
        let spd = (w[0] * w[0] + w[1] * w[1]).sqrt();
        if spd > 0.2 {
            ([w[0] / spd, w[1] / spd], spd.clamp(1.5, 14.0))
        } else {
            ([0.866, 0.5], 3.5)
        }
    } else {
        ([0.866, 0.5], 3.5)
    };
    frame.set_liquid(&svet_render::LiquidParams::wind_waves(
        modes.clock.elapsed_s as f32,
        wave_dir,
        wave_speed,
    ));
    let outdoor = mode.is_outdoor() || mode.is_mountains();
    if let Some(k) = tables.as_mut()
        && k.matches(modes, mode, outdoor, castle_stone, profile)
    {
        k.night_catalog = night_catalog;
        k.night_bodies = night_bodies;
        return;
    }
    let mut next = TableKey::of(modes, mode, outdoor, castle_stone, profile);
    next.night_catalog = night_catalog;
    next.night_bodies = night_bodies;
    *tables = Some(next);
    frame.set_grass_materials(&grass_materials_for(mode));
    let (broad, needle, willow, vines) = foliage_materials_for(mode, castle_stone);
    frame.set_foliage_materials(&broad, &needle, &willow, &vines);
    let styles = styles_for(mode, castle_stone, modes.leaf_shadow, profile);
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

/// Uploads the active local participating-media volumes for `mode`: cave ambient mist/smoke
/// (when `--mist` is active on a sky-off cave) plus scene/user `extra` volumes (castle
/// braziers, cave thermal vent, live editor volumes), capped at `MAX_MEDIA_VOLUMES`
/// (`ADR-0133`, `Plan 0181`).
pub(crate) fn set_media(
    modes: &crate::hud::Modes,
    mode: crate::cli::RunMode,
    cam_vox: [f32; 3],
    extra: &[svet_render::MediaVolume],
    frame: &mut svet_render::Frame,
) {
    let mut volumes = Vec::with_capacity(
        extra
            .len()
            .saturating_add(2)
            .min(svet_render::MAX_MEDIA_VOLUMES),
    );
    if mode == crate::cli::RunMode::Cave
        && let Some((_, mist)) = modes
            .media
            .mist
            .filter(|(_, m)| !modes.sky && modes.aerial && m.density_per_km > 0.0)
    {
        let vox = modes.voxel_size;
        let snapped_m = cam_vox.map(|c| ((c * vox) / 64.0).round() * 64.0);
        let spawn_m = crate::cave::UNBOUNDED_SPAWN.0.map(|c| c as f32 * vox);
        let fog_sigma = (mist.density_per_km * 0.0012).clamp(0.002, 0.25);
        volumes.push(svet_render::MediaVolume {
            center_m: snapped_m,
            density: fog_sigma,
            half_extents_m: [128.0, 0.0, 0.0],
            phase_g: mist.g,
            albedo: [0.86, 0.89, 0.95],
            falloff_m: mist.falloff_m.max(8.0),
            noise_amp: 0.35,
            velocity_m_s: [0.08, 0.05, 0.03],
            noise_scale_m: 2.8,
            flags: svet_render::MediaVolume::SHAPE_SPHERE
                | svet_render::MediaVolume::NO_SELF_SHADOW,
            ..svet_render::MediaVolume::default()
        });
        volumes.push(svet_render::MediaVolume {
            center_m: [spawn_m[0] + 2.2, spawn_m[1], spawn_m[2]],
            density: ((mist.density_per_km / 30.0) * 0.22).clamp(0.02, 0.80),
            half_extents_m: [1.1, 1.1, 1.3],
            phase_g: mist.g.clamp(-0.2, 0.85),
            albedo: [0.82, 0.84, 0.88],
            falloff_m: 0.45,
            noise_amp: 0.70,
            velocity_m_s: [0.04, 0.06, 0.18],
            noise_scale_m: 0.95,
            flags: svet_render::MediaVolume::SHAPE_BOX,
            ..svet_render::MediaVolume::default()
        });
    }
    let free = svet_render::MAX_MEDIA_VOLUMES.saturating_sub(volumes.len());
    volumes.extend(extra.iter().copied().take(free));
    frame.set_media(&volumes);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key made of the modes matches them until an input changes: the leaf shadow, a colour
    /// row's pick, the speckle, the drift amount, the source, the castle stone row, or switching
    /// into/out of `Profile::Rich`; then the tables are built again.
    #[test]
    fn the_tables_rebuild_only_when_an_input_changes() {
        use crate::cli::RunMode;
        use svet_render::Profile;
        let args = crate::cli::parse_args_from(crate::test_support::argv(&[]));
        let mut m = args.expect("parses").start_modes(0.0);
        let key = TableKey::of(&m, RunMode::Outdoor, true, None, Profile::Floor);
        assert!(key.matches(&m, RunMode::Outdoor, true, None, Profile::Floor));
        assert!(key.matches(&m, RunMode::Outdoor, true, None, Profile::High));
        assert!(
            !key.matches(&m, RunMode::Outdoor, true, None, Profile::Rich),
            "rich flips smooth"
        );
        assert!(
            !key.matches(&m, RunMode::Mountains, true, None, Profile::Floor),
            "run mode changes grass materials"
        );
        assert!(
            !key.matches(&m, RunMode::Cave, false, None, Profile::Floor),
            "the source"
        );
        assert!(
            !key.matches(&m, RunMode::Outdoor, true, Some(52), Profile::Floor),
            "castle foliage"
        );
        let changes: [&dyn Fn(&mut crate::hud::Modes); 4] = [
            &|m| m.leaf_shadow = crate::LeafShadow::Brick,
            &|m| m.speckle = Some(0.5),
            &|m| m.drift_amount *= 2.0,
            &|m| m.color_rows.push((7, Default::default())),
        ];
        for change in changes {
            let mut changed = m.clone();
            change(&mut changed);
            assert!(
                !key.matches(&changed, RunMode::Outdoor, true, None, Profile::Floor),
                "{changed:?}"
            );
            assert!(
                TableKey::of(&changed, RunMode::Outdoor, true, None, Profile::Floor).matches(
                    &changed,
                    RunMode::Outdoor,
                    true,
                    None,
                    Profile::Floor
                )
            );
        }
        m.sky = !m.sky;
        assert!(
            key.matches(&m, RunMode::Outdoor, true, None, Profile::Floor),
            "the sky is set every frame, not keyed"
        );
    }

    /// `styles_for` applies `outdoor_styles` to outdoor hills (`--source outdoor`) and alpine
    /// mountains (`--source mountains`), never to `--source ruins` or other scenes, enables
    /// `SMOOTH_NORMAL` strictly on `Profile::Rich` (Plan 0159 Phase 4), and adds `SHADOW_ABSORB`
    /// on the castle's foliage rows when `castle_stone` is present on `--source outdoor --castle`.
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
            let mountains = crate::cli::parse_args_from(crate::test_support::argv(&[
                "--source",
                "mountains",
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
                styles_for(
                    outdoor.mode,
                    None,
                    outdoor.outdoor.leaf_shadow(),
                    Profile::Floor
                ),
                expected,
                "{leaf} applies on outdoor hills"
            );
            assert_eq!(
                styles_for(
                    mountains.mode,
                    None,
                    mountains.outdoor.leaf_shadow(),
                    Profile::Floor
                ),
                expected,
                "{leaf} applies on alpine mountains"
            );
            assert!(
                styles_for(ruins.mode, None, ruins.outdoor.leaf_shadow(), Profile::Rich).is_empty(),
                "{leaf} must not apply on --source ruins"
            );
        }
        for mode in [crate::cli::RunMode::Outdoor, crate::cli::RunMode::Mountains] {
            for p in Profile::ALL {
                let s = styles_for(mode, None, crate::LeafShadow::Voxel, p);
                if p == Profile::Rich {
                    for m in crate::outdoor::ALL_LEAF_ROWS {
                        assert_eq!(s[usize::from(m)], svet_render::settings::SMOOTH_NORMAL);
                    }
                    assert_eq!(s[usize::from(crate::cave::ROCK)], 0);
                    assert_eq!(s[usize::from(crate::outdoor::BARK)], 0);
                    assert_eq!(s[usize::from(crate::outdoor::GRASS)], 0);
                } else {
                    assert!(s.is_empty(), "{mode:?} {p:?} must not set SMOOTH_NORMAL");
                }
            }
        }
        // Outdoor + castle sets SHADOW_ABSORB on castle foliage rows (palm frond, cypress, bloom)
        // even under the default `LeafShadow::Voxel`, leaving masonry and bark unstyled.
        let table = crate::outdoor_castle_materials();
        let stone = crate::castle::stone_row(&table).expect("castle stone row");
        let s = styles_for(
            crate::cli::RunMode::Outdoor,
            Some(stone),
            crate::LeafShadow::Voxel,
            Profile::Floor,
        );
        let absorb = svet_render::settings::shadow_absorb(crate::LEAF_SIGMA);
        for idx in crate::CASTLE_FOLIAGE_INDICES {
            let id = crate::castle::material_from(stone, idx);
            assert_eq!(s[usize::from(id)], absorb, "castle foliage palette {idx}");
        }
        let s_rich = styles_for(
            crate::cli::RunMode::Outdoor,
            Some(stone),
            crate::LeafShadow::Voxel,
            Profile::Rich,
        );
        for idx in crate::CASTLE_FOLIAGE_INDICES {
            let id = crate::castle::material_from(stone, idx);
            assert_eq!(
                s_rich[usize::from(id)],
                absorb | svet_render::settings::SMOOTH_NORMAL,
                "rich castle foliage palette {idx}"
            );
        }
        let s_brick = styles_for(
            crate::cli::RunMode::Outdoor,
            Some(stone),
            crate::LeafShadow::Brick,
            Profile::Floor,
        );
        for idx in crate::CASTLE_FOLIAGE_INDICES {
            let id = crate::castle::material_from(stone, idx);
            assert_eq!(
                s_brick[usize::from(id)],
                svet_render::settings::SHADOW_AS_BRICK,
                "brick castle foliage palette {idx}"
            );
        }
        for idx in [
            crate::castle::STONE,
            crate::castle::LIMESTONE,
            crate::castle::PALM_BARK,
            crate::castle::EARTH,
        ] {
            let id = crate::castle::material_from(stone, idx);
            assert_eq!(
                s.get(usize::from(id)).copied().unwrap_or(0),
                0,
                "castle non-foliage palette {idx} must stay unstyled"
            );
        }
        for other in [
            crate::cli::RunMode::Cave,
            crate::cli::RunMode::Level,
            crate::cli::RunMode::Showcase,
            crate::cli::RunMode::Ruins,
            crate::cli::RunMode::Beach,
        ] {
            assert!(
                styles_for(other, Some(stone), crate::LeafShadow::Brick, Profile::Rich).is_empty(),
                "{other:?} must not receive outdoor_styles"
            );
        }
    }
}
