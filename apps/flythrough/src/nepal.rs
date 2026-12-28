//! `--source nepal` helpers: camera framing and streamed world setup for the [`nepal`] Upper
//! Khumbu Himalayan DEM crate (`Plan 0203`, `ADR-0142`).

use std::sync::Arc;

use svet_render::Camera;
use svet_world::{
    MaterialId, MaterialTable, StreamConfig, Streamer, VoxelCoord, World, persist::PersistConfig,
};

use crate::app::Pending;
use crate::cli::Args;
use crate::setup::default_workers;

/// Material rows receiving per-material colour speckle/drift/ramp variation in `--source nepal`.
pub(crate) fn color_ids(table: &MaterialTable) -> Vec<MaterialId> {
    match nepal::Rows::from_table(table) {
        Ok(r) => vec![
            r.gneiss,
            r.granite,
            r.moraine,
            r.scree,
            r.snow,
            r.firn,
            r.ice,
            r.turf,
            r.juniper_leaf,
            r.juniper_sun,
            r.rhodo_leaf,
            r.cushion,
        ],
        Err(_) => Vec::new(),
    }
}

/// Whether `m` uses fine snow/foliage speckle instead of stone speckle in `--source nepal`.
pub(crate) fn is_fine_material(table: &MaterialTable, m: MaterialId) -> bool {
    nepal::Rows::from_table(table).is_ok_and(|r| {
        [
            r.snow,
            r.firn,
            r.ice,
            r.turf,
            r.juniper_leaf,
            r.juniper_sun,
            r.rhodo_leaf,
            r.cushion,
        ]
        .contains(&m)
    })
}

/// Builds [`nepal::NepalSource`] for `args.seed` against `table`'s named rows.
pub(crate) fn nepal_source(
    args: &Args,
    table: &MaterialTable,
) -> Result<nepal::NepalSource, String> {
    let rows = nepal::Rows::from_table(table)?;
    Ok(nepal::NepalSource::new(args.seed, rows))
}

/// Start camera for `--source nepal`: `--eye` when given, else `--shot`'s resolved [`nepal::Shot`].
pub(crate) fn nepal_camera(args: &Args) -> Camera {
    if let Some(eye) = args.eye {
        return crate::setup::eye_camera(eye);
    }
    let source = nepal::NepalSource::standalone(args.seed);
    let s = source
        .shot(args.nepal_shot)
        .unwrap_or_else(|| source.default_shot());
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    crate::camera_looking_at(center(s.eye), center(s.target))
}

/// Builds the streamed Upper Khumbu Himalayan world for `--source nepal`.
pub(crate) fn nepal_world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let table = crate::setup::world_table(args, &crate::setup::materials(args)?);
    let source = nepal_source(args, &table)?;
    let path_start = args
        .path
        .map(|p| VoxelCoord(p.sample(0.0).eye.map(|v| v.floor() as i32)));
    let spawn = args
        .eye
        .map(|[x, y, z, ..]| VoxelCoord([x, y, z].map(|v| v.floor() as i32)))
        .or(path_start)
        .unwrap_or_else(|| {
            let p = nepal_camera(args).position;
            VoxelCoord([p.x, p.y, p.z].map(|v| v.floor() as i32))
        });
    let workers = args.workers.unwrap_or_else(default_workers);
    let world = World::new(&table);
    let cfg = StreamConfig {
        residency: args.residency,
        workers,
        persist: PersistConfig::default(),
    };
    println!(
        "streaming the Nepal Himalayas (Upper Khumbu), seed {}, shot {}: spawn at {:?}, datum {} m ASL, r_full {}, r_lod {}, {workers} workers",
        args.seed,
        args.nepal_shot,
        spawn.0,
        nepal::DATUM_ASL_M,
        args.residency.r_full,
        args.residency.r_lod,
    );
    println!("{}", crate::hud::mirror_sync_row(args.sync_time));
    let streamer = Streamer::new(
        Arc::new(nepal::planted(source)),
        crate::setup::far_config(args, cfg),
    );
    Ok((
        spawn,
        Pending::Stream(Box::new(crate::setup::start_streaming(
            world,
            streamer,
            workers,
            spawn,
            (args.mirror_pack, args.footprint()),
        ))),
    ))
}
