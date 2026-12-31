//! `--source notre-dame` wiring for `apps/flythrough`: `0.05 m` voxel edge, `r_full = 32, r_lod = 34`
//! (`Floor`+) / `r_full = 16, r_lod = 24` (`Portable`) residency defaults (`ADR-0132`,
//! `Plan 0178 Phase 6`), material composition, camera shots and streamed world construction
//! (`Plan 0177`).

use crate::app::Pending;
use crate::cli::Args;
use crate::setup::{
    default_workers, eye_camera, eye_voxel, far_config, materials, start_streaming, world_table,
};
use std::sync::Arc;
use svet_render::{Camera, Light, NightTint, Profile};
use svet_world::{
    MaterialTable, StreamConfig, Streamer, VoxelCoord, World, persist::PersistConfig,
    stream::Residency,
};

/// Soft warm-ivory / parchment candlelight linear chromaticity shared by Notre-Dame's analytic
/// chandelier clusters, paired with Lutetian limestone's warm albedo (`~[0.72, 0.66, 0.54]`) so
/// `22:00` night auto-exposure renders natural warm sandstone/cream without yellow saturation.
const CHANDELIER_COLOR: [f32; 3] = [1.0, 0.76, 0.52];

/// Soft Lutetian-limestone-warmed bounced skylight chromaticity for Notre-Dame's `8` daytime
/// clerestory/vault fill lights (`Light::ON | Light::SHADOWS | Light::BOUNCE`).
const DAY_BOUNCE_COLOR: [f32; 3] = [1.0, 0.93, 0.80];

/// Default `5 cm` probe spacing on `--source notre-dame` (`32` voxels = `1.60 m`, matching the
/// `1.60 m` metric grid of `10 cm` scenes across the `32^3` = `51.2 m` `ProbeVolume`, `+0 B` VRAM).
pub const DEFAULT_PROBE_SPACING: u32 = 32;

/// Default `5 cm` `ProbeVolume` bounce reach on `--source notre-dame` (`480.0` voxels = `24.0 m`
/// inside the `25.6 m` half-extent of the `32^3` volume so floor, side-arcade and mid-height
/// bounce lights reach both the `z = 0` marble floor and `33 m` `z = 660` sexpartite vaults).
pub const DEFAULT_LAMP_REACH: f32 = 480.0;

/// Smoothstep helper over `[edge0, edge1]`.
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Fixed-order analytic chandelier and sanctuary cluster lights (`8` slots) distributed along
/// the `127.5 m` Nave, Crossing, Choir and High Altar (`Plan 0179 Phase 5`).
///
/// Positioned directly below the bronze chandelier pendants in open air (inside `lamp_reach`
/// from the floor so [`Light::BOUNCE`] probe indirect light warms the aisles and `33 m`
/// sexpartite vaults with zero wheel shadows on the floor) so frame 1 at `--time 22:00` is
/// immediately warm and legible before `bake::Store` settles while settled frames blend
/// smoothly with baked `nd-candle-flame` emitters without restarting probe bounce keys.
pub fn chandelier_lights() -> [Light; 8] {
    let candle = |pos: [f32; 3], reach_intensity: f32, gain: f32| Light {
        color: CHANDELIER_COLOR.map(|c| c * gain),
        flags: Light::ON | Light::SHADOWS | Light::BOUNCE,
        ..Light::point(pos, reach_intensity)
    };
    let nave_x = |bay: i32| {
        (::notre_dame::plan::NAVE_START_X
            + bay * ::notre_dame::plan::NAVE_BAY_LEN
            + ::notre_dame::plan::NAVE_BAY_LEN / 2) as f32
            + 0.5
    };
    let choir_pt = |bay: i32, side: f32| {
        let x = ::notre_dame::plan::CHOIR_START_X
            + bay * ::notre_dame::plan::CHOIR_BAY_LEN
            + ::notre_dame::plan::CHOIR_BAY_LEN / 2;
        let y = ::notre_dame::centerline_y(x) as f32 + side * 134.0;
        [x as f32 + 0.5, y + 0.5, 126.5]
    };
    [
        // 4 Nave side-arcade chandelier clusters (bays 0, 2, 4, 6 directly beneath Plan 0223's
        // z = 134 North/South side-arcade chandeliers at y = +-134; reach 20.0 m = 400 vox).
        candle([nave_x(0), 134.5, 126.5], 16_000.0, 0.064),
        candle([nave_x(2), -134.5, 126.5], 16_000.0, 0.064),
        candle([nave_x(4), 134.5, 126.5], 16_000.0, 0.064),
        candle([nave_x(6), -134.5, 126.5], 16_000.0, 0.064),
        // Crossing sanctuary cluster (reach 23.5 m = 470 vox).
        candle(
            [::notre_dame::plan::CROSSING_MID_X as f32 + 0.5, 0.5, 184.5],
            22_000.0,
            0.057,
        ),
        // 2 Choir side-arcade chandelier clusters (bays 1, 3 above z = 88 Choir Screen; reach 20.0 m).
        candle(choir_pt(1, 1.0), 16_000.0, 0.053),
        candle(choir_pt(3, -1.0), 16_000.0, 0.053),
        // High Altar & Carrara marble Pieta sanctuary accent (reach 15.8 m).
        candle(
            [2096.5, ::notre_dame::APSE_CY as f32 + 0.5, 108.5],
            10_000.0,
            0.030,
        ),
    ]
}

/// Purkinje [`NightTint`] threshold tuned for Notre-Dame at night (`sun_z <= 0`): moonlit
/// exterior stone (`y_scene ~0.005..0.012`) keeps its cool silver-blue scotopic shift while
/// candlelit interior masonry (`y_scene >= 0.03`) stays pure warm `~1850 K` beeswax amber.
pub fn night_tint(sun_z: f32) -> Option<NightTint> {
    if sun_z > 0.0 {
        return None;
    }
    let night_w = smoothstep(0.0, -0.10, sun_z);
    let base = NightTint::default();
    Some(NightTint {
        strength: base.strength * night_w,
        full_below: 0.006,
        none_above: 0.025,
        ..base
    })
}

/// Complete `16`-slot (`<= MAX_LIGHTS`) Notre-Dame interior light rig: `8` `~1850 K` beeswax
/// chandelier clusters plus `8` daytime interior bounced-skylight fill lights
/// (`Light::ON | Light::BOUNCE`, `SHADOWS` off) scaled smoothly by `smoothstep(-0.02, 0.25,
/// sun_z)` so daytime limestone vaults, arcade piers and side-aisle arches read clearly while
/// fading cleanly to `0.0` at `22:00` night (`Plan 0179 Phase 5`).
pub fn interior_lights(sun_z: f32) -> [Light; 16] {
    let day_w = smoothstep(-0.02, 0.25, sun_z);
    let bounce_flags = if day_w > 0.0 {
        Light::ON | Light::SHADOWS | Light::BOUNCE
    } else {
        0
    };
    let vault_fill = |pos: [f32; 3], reach_intensity: f32, gain: f32| Light {
        color: DAY_BOUNCE_COLOR.map(|c| c * gain * day_w),
        flags: bounce_flags,
        ..Light::point(pos, reach_intensity)
    };
    let nave_x = |bay: i32| {
        (::notre_dame::plan::NAVE_START_X
            + bay * ::notre_dame::plan::NAVE_BAY_LEN
            + ::notre_dame::plan::NAVE_BAY_LEN / 2) as f32
            + 0.5
    };
    let choir_pt = |bay: i32, side: f32| {
        let x = ::notre_dame::plan::CHOIR_START_X
            + bay * ::notre_dame::plan::CHOIR_BAY_LEN
            + ::notre_dame::plan::CHOIR_BAY_LEN / 2;
        let y = ::notre_dame::centerline_y(x) as f32 + side * 36.0;
        [x as f32 + 0.5, y + 0.5, 330.5]
    };
    let crossing_x = ::notre_dame::plan::CROSSING_MID_X as f32 + 0.5;
    let c = chandelier_lights();
    let b = [
        // 3 Nave mid-elevation shadowed bounce fills (`z = 330.5` = `16.5 m` exact midpoint of
        // the `33 m` vessel, within `480`-voxel `lamp_reach` of both `z = 0` floor and `z = 660`
        // sexpartite vault crowns across Bays 0..7).
        vault_fill([nave_x(1), 36.5, 330.5], 64_000.0, 14.5),
        vault_fill([nave_x(4), -36.5, 330.5], 64_000.0, 14.5),
        vault_fill([nave_x(6), 36.5, 330.5], 64_000.0, 14.5),
        // Crossing high-vault fill (offset off central chandelier chain).
        vault_fill([crossing_x, -36.5, 340.5], 64_000.0, 16.0),
        // South & North Transept rose-window bounce fills.
        vault_fill([crossing_x, -320.5, 330.5], 64_000.0, 13.5),
        vault_fill([crossing_x, 320.5, 330.5], 64_000.0, 13.5),
        // 2 Choir bounce fills (bays 0, 2, clear of side-arcade chandeliers).
        vault_fill(choir_pt(0, 1.0), 64_000.0, 13.5),
        vault_fill(choir_pt(2, -1.0), 64_000.0, 13.5),
    ];
    [
        c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], b[0], b[1], b[2], b[3], b[4], b[5], b[6],
        b[7],
    ]
}

/// Metric edge of one voxel on `--source notre-dame` (`5 cm`).
pub const VOXEL_SIZE_M: f32 = 0.05;

/// Default `5 cm` near residency on `Floor`, `Performance`, `High` and `Rich` (`102.4 m` full
/// radius, `switch_t[0] ~97.6 m` clearing the West Facade from `parvis`; `ADR-0132`,
/// `Plan 0178 Phase 6`).
pub const RESIDENCY_FULL: Residency = Residency {
    r_full: 32,
    r_lod: 34,
    hysteresis: 1,
    clip: None,
};

/// Default `5 cm` near residency on `Profile::Portable` (`51.2 m` full radius, `r_lod = 24`).
pub const RESIDENCY_PORTABLE: Residency = Residency {
    r_full: 16,
    r_lod: 24,
    hysteresis: 1,
    clip: None,
};

/// Profile-aware default residency for `--source notre-dame` when `--residency` is unset.
pub const fn default_residency(profile: Profile) -> Residency {
    match profile {
        Profile::Portable => RESIDENCY_PORTABLE,
        Profile::Floor | Profile::Performance | Profile::High | Profile::Rich => RESIDENCY_FULL,
    }
}

/// Appends all rows of the `notre_dame` crate's material file (masonry, timber, lead,
/// lead cames and `192` contiguous `TRANSLUCENT` stained-glass rows) to `table`.
pub(crate) fn append_materials(table: &mut MaterialTable) {
    let file = ::notre_dame::material_file();
    let names: Vec<&str> = file.rows.iter().map(|m| m.name.as_str()).collect();
    crate::materials::append_named(table, &file, names);
}

/// Start camera for `--source notre-dame` (`--eye` when set, else `--shot`).
pub(crate) fn camera(args: &Args) -> Camera {
    if let Some(eye) = args.eye {
        return eye_camera(eye);
    }
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    match ::notre_dame::shot(args.notre_dame_shot) {
        Some(s) => crate::camera_looking_at(center(s.eye), center(s.target)),
        None => crate::camera_looking_at(center([-1240, -480, 124]), center([60, -140, 440])),
    }
}

/// Builds the `0.05 m` streamed world and `Streamer` for `--source notre-dame`.
pub(crate) fn world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let table = world_table(args, &materials(args)?);
    let rows = ::notre_dame::Rows::from_table(&table)?;
    let source = ::notre_dame::NotreDameSource::new(args.seed, rows);
    let cam = camera(args);
    let spawn = eye_voxel(args).unwrap_or_else(|| {
        let p = cam.position;
        VoxelCoord([p.x, p.y, p.z].map(|v| v.floor() as i32))
    });
    let workers = args.workers.unwrap_or_else(default_workers);
    let world = World::new(&table).with_voxel_size(args.voxel_size());
    let cfg = StreamConfig {
        residency: args.residency,
        workers,
        persist: PersistConfig::default(),
    };
    println!(
        "streaming notre-dame (0.05 m), seed {}, shot {}: spawn at {:?}, r_full {}, r_lod {}, {workers} workers",
        args.seed, args.notre_dame_shot, spawn.0, args.residency.r_full, args.residency.r_lod,
    );
    println!("{}", crate::hud::mirror_sync_row(args.sync_time));
    let mut streamer = Streamer::new(Arc::new(source), far_config(args, cfg));
    if args.far_draw {
        let view = crate::run::far::stream_view(&cam, args.surface_size(), 0.0);
        streamer.set_view(Some(view));
    }
    Ok((
        spawn,
        Pending::Stream(Box::new(start_streaming(
            world,
            streamer,
            workers,
            spawn,
            (args.mirror_pack, args.footprint()),
        ))),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chandelier_lights_sit_in_air_with_bounce_within_max_lights() {
        let day = interior_lights(0.85);
        assert_eq!(day.len(), 16);
        assert!(day.len() <= svet_render::MAX_LIGHTS);
        let src = ::notre_dame::NotreDameSource::standalone(1);
        for (i, l) in day.iter().enumerate() {
            assert_eq!(
                l.flags,
                Light::ON | Light::SHADOWS | Light::BOUNCE,
                "interior light {i} flags"
            );
            let v = l.pos.map(|c| c.floor() as i32);
            assert_eq!(
                src.material(v),
                svet_world::AIR,
                "interior light {i} at {v:?} is obstructed"
            );
        }
        let night = interior_lights(-0.35);
        for (i, l) in night[8..].iter().enumerate() {
            assert_eq!(l.flags, 0, "night daytime-bounce light {i} must be off");
            assert_eq!(l.color, [0.0; 3], "night daytime-bounce light {i} color");
        }
    }
}
