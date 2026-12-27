//! `--source specimens` wiring for `apps/flythrough`: palette resolution, `--shot
//! trees|conifers|palms|stage` cameras and streamed studio world construction (ADR-0141, Plan 0199).

use std::sync::Arc;

use flora::{FloraPalette, SpecimensSource};
use svet_render::Camera;
use svet_world::{
    MaterialId, MaterialTable, StreamConfig, Streamer, VoxelCoord, World, persist::PersistConfig,
    stream::Residency,
};

/// Compact studio residency for `--source specimens` when `--residency` is unset (`~512 m`
/// full-detail gallery radius without 10 km far-field overhead).
pub const STUDIO_RESIDENCY: Residency = Residency {
    r_full: 8,
    r_lod: 10,
    hysteresis: 1,
    clip: None,
};

use crate::app::Pending;
use crate::cli::Args;
use crate::outdoor::{
    BARK, BARK_DARK, BARK_GRAY, BARK_PALE, BARK_RED, BIRCH_LEAVES, BLUE_SPRUCE_LEAVES,
    COLUMNAR_LEAVES, CONIFER_HEARTWOOD, CONIFER_SAPWOOD, DRY_GRASS, GIANT_BROAD_LEAVES,
    GIANT_CONIFER_LEAVES, GRASS, HEARTWOOD, OAK_LEAVES, PINE_LEAVES, SAPWOOD, SCRUB_PINE_LEAVES,
    SLIM_PINE_LEAVES, TALL_BROAD_LEAVES, TALL_CONIFER_LEAVES, WILLOW_LEAVES,
};
use crate::setup::{
    default_workers, eye_camera, eye_voxel, far_config, materials, start_streaming, world_table,
};

fn find_row(table: &MaterialTable, name: &str, fallback: MaterialId) -> MaterialId {
    (1..table.len())
        .find(|&i| table.get(i as MaterialId).is_some_and(|m| m.name == name))
        .map_or(fallback, |i| i as MaterialId)
}

/// Resolves a [`FloraPalette`] from `--source specimens`'s composed material table.
pub fn palette_from_table(table: &MaterialTable) -> FloraPalette {
    let limestone = find_row(table, "karst-rock", crate::cave::ROCK);
    FloraPalette {
        studio_ground: GRASS,
        plinth_stone: find_row(table, "dry-sand", limestone),
        label_ink: BARK_DARK,
        bark: BARK,
        bark_dark: BARK_DARK,
        bark_pale: BARK_PALE,
        bark_gray: BARK_GRAY,
        bark_red: BARK_RED,
        sapwood: SAPWOOD,
        heartwood: HEARTWOOD,
        conifer_sapwood: CONIFER_SAPWOOD,
        conifer_heartwood: CONIFER_HEARTWOOD,
        oak_leaves: OAK_LEAVES,
        beech_leaves: TALL_BROAD_LEAVES,
        birch_leaves: BIRCH_LEAVES,
        willow_leaves: WILLOW_LEAVES,
        columnar_leaves: COLUMNAR_LEAVES,
        giant_broad_leaves: GIANT_BROAD_LEAVES,
        spruce_leaves: TALL_CONIFER_LEAVES,
        blue_spruce_leaves: BLUE_SPRUCE_LEAVES,
        pine_leaves: PINE_LEAVES,
        slim_pine_leaves: SLIM_PINE_LEAVES,
        scrub_pine_leaves: SCRUB_PINE_LEAVES,
        giant_conifer_leaves: GIANT_CONIFER_LEAVES,
        palm_bark: find_row(table, "palm-bark", BARK),
        frond_sun: find_row(table, "frond-sun", OAK_LEAVES[1]),
        frond_shade: find_row(table, "frond-shade", OAK_LEAVES[2]),
        dry_frond: DRY_GRASS,
        coastal_scrub: find_row(table, "coastal-scrub", OAK_LEAVES[0]),
        limestone,
        coral: [
            find_row(table, "coral-ochre", DRY_GRASS),
            find_row(table, "coral-rose", BARK_RED),
            find_row(table, "coral-lavender", BARK_PALE),
            find_row(table, "coral-olive", OAK_LEAVES[0]),
            find_row(table, "sponge-amber", SAPWOOD),
        ],
    }
}

/// Start camera for `--source specimens` (`--eye` when set, else `--shot`).
pub(crate) fn camera(args: &Args) -> Camera {
    if let Some(eye) = args.eye {
        return eye_camera(eye);
    }
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    match flora::shot(args.specimens_shot) {
        Some(s) => crate::camera_looking_at(center(s.eye), center(s.target)),
        None => crate::camera_looking_at(center([0, -105, 82]), center([0, 30, 56])),
    }
}

/// Builds the streamed plinth-studio world and `Streamer` for `--source specimens`.
pub(crate) fn world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let table = world_table(args, &materials(args)?);
    let palette = palette_from_table(&table);
    let source = SpecimensSource::new(args.seed, palette);
    let cam = camera(args);
    let spawn = eye_voxel(args).unwrap_or_else(|| {
        let p = cam.position;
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
        "streaming specimens studio, seed {}, shot {} ({} plinths): spawn at {:?}, r_full {}, r_lod {}, {workers} workers",
        args.seed,
        args.specimens_shot,
        source.specimen_count(),
        spawn.0,
        args.residency.r_full,
        args.residency.r_lod,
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
