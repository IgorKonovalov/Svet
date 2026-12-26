//! `--source beach` helpers: camera framing and streamed world setup for the [`atoll`] demo
//! crate (Plan 0183).

use std::sync::Arc;

use svet_render::Camera;
use svet_world::{
    MaterialId, MaterialTable, StreamConfig, Streamer, VoxelCoord, World, persist::PersistConfig,
};

use crate::app::Pending;
use crate::cli::Args;
use crate::setup::default_workers;

/// Builds [`atoll::AtollSource`] for `args.seed` against `table`'s named rows.
pub(crate) fn atoll_source(
    args: &Args,
    table: &MaterialTable,
) -> Result<atoll::AtollSource, String> {
    let rows = atoll::Rows::from_table(table)?;
    Ok(atoll::AtollSource::new(args.seed, rows))
}

/// Resolves the tropical `water` material row id in `table` for hydrostatic beach dig flooding.
pub(crate) fn beach_water_id(table: &MaterialTable) -> Option<MaterialId> {
    atoll::Rows::from_table(table).ok().map(|r| r.water)
}

/// Sends the initial [`crate::logic::DigInput::SeaLevel`] configuration on `--source beach`.
pub(crate) fn init_beach_net(args: &Args, net: &crate::edits::Net, world: &World) {
    if args.mode.is_beach()
        && let Some(water) = beach_water_id(&world.materials())
    {
        net.client.send_input(
            crate::logic::DigInput::SeaLevel {
                z: atoll::SEA_LEVEL_Z,
                water,
            }
            .encode(),
        );
    }
}

/// Start camera for `--source beach`: `--eye` when given, else `--shot`'s resolved [`atoll::Shot`].
pub(crate) fn beach_camera(args: &Args) -> Camera {
    if let Some(eye) = args.eye {
        return crate::setup::eye_camera(eye);
    }
    let source = atoll::AtollSource::standalone(args.seed);
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    match source.shot(args.beach_shot) {
        Some(s) => crate::camera_looking_at(center(s.eye), center(s.target)),
        None => {
            let z = source.atoll.column(0, 0).surface();
            crate::camera_looking_at(center([0, 0, z + 30]), center([120, 0, z]))
        }
    }
}

/// Builds the streamed tropical atoll world for `--source beach`.
pub(crate) fn beach_world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let table = crate::setup::world_table(args, &crate::setup::materials(args)?);
    let source = atoll_source(args, &table)?;
    let path_start = args
        .path
        .map(|p| VoxelCoord(p.sample(0.0).eye.map(|v| v.floor() as i32)));
    let spawn = args
        .eye
        .map(|[x, y, z, ..]| VoxelCoord([x, y, z].map(|v| v.floor() as i32)))
        .or(path_start)
        .unwrap_or_else(|| {
            let p = beach_camera(args).position;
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
        "streaming the atoll beach, seed {}, shot {}: spawn at {:?}, sea level {}, r_full {}, r_lod {}, {workers} workers",
        args.seed,
        args.beach_shot,
        spawn.0,
        atoll::SEA_LEVEL_Z,
        args.residency.r_full,
        args.residency.r_lod,
    );
    println!("{}", crate::hud::mirror_sync_row(args.sync_time));
    let streamer = Streamer::new(
        Arc::new(atoll::planted(source)),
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
