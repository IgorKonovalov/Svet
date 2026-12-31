//! What the fly-through builds before its first frame: the material table, the start
//! camera, the shell's configuration and the GPU objects of a run ([`Gfx`]).

use crate::LogicChoice;
use crate::app::{Flythrough, Pending, ms_since};
use crate::audio::{Audio, RoomProbe};
use crate::castle;
use crate::cave::{CaveSource, LEVEL_CHUNKS, OreChoice, OreKinds, RoomSource, VAULT_EDGE};
use crate::cli::Args;
use crate::edits::Failure;
use crate::hud::{self};
use crate::now;
use crate::outdoor::OutdoorSource;
use crate::outdoor::vines::vined;
use crate::pad::Pad;
use crate::run::hud_lines::look_line;
use crate::showcase::{SHOWCASE_CHUNKS, Shot, ShowcaseSource};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use svet_app::ShellConfig;
use svet_net::Logic;
use svet_render::{Camera, Frame, GpuWorld, HudOverlay, PassTimer, Presenter};
use svet_world::{
    ChunkExtent, MaterialTable, StreamConfig, Streamer, VoxelCoord, World, persist::PersistConfig,
};

pub(crate) struct Gfx {
    pub(crate) mirror: GpuWorld,
    pub(crate) frame: Frame,
    pub(crate) presenter: Presenter,
    /// Times the frame's passes, `FRAME_PASSES` in order.
    pub(crate) timer: Option<PassTimer>,
    pub(crate) hud: HudOverlay,
    /// Times the HUD pass, with `TIMESTAMP_QUERY`.
    pub(crate) hud_timer: Option<PassTimer>,
    /// The corner frame meter's overlay (`hud::fps_meter`), made on the first windowed frame
    /// that has words for it; never in a headless run.
    pub(crate) meter: Option<HudOverlay>,
    /// What the frame's style and colour tables were last built from; `None` before the first.
    pub(crate) tables: Option<crate::run::tables::TableKey>,
    /// Lazy non-blocking `320x180` thumbnail downsample + triple-buffered staging tap
    /// (`None` while idle, allocated on first `Record`/`Arm`, Plan 0193 Phase 2).
    pub(crate) thumb_tap: Option<svet_render::debug::ThumbnailTap>,
}

/// The GPU side's values the HUD's rows read: the mirror's sizes, slots and pressure, its light
/// samples, and the frame's sizes while the upscaler runs or in a window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GfxSample {
    pub(crate) mirror_bytes: u64,
    pub(crate) pool_live: u32,
    pub(crate) pool_free: u32,
    pub(crate) pressure: f32,
    /// The pressure's pool-unit and record terms.
    pub(crate) terms: [f32; 2],
    pub(crate) budget_bytes: u64,
    pub(crate) light_samples: u64,
    pub(crate) sizes: Option<crate::hud::FrameSizes>,
}

impl GfxSample {
    /// `window` is the window's size, none headless.
    pub(crate) fn of(g: &Gfx, window: Option<[u32; 2]>) -> Self {
        let upscaling = g.frame.upscaling();
        Self {
            mirror_bytes: g.mirror.mirror_bytes(),
            pool_live: g.mirror.live_bricks(),
            pool_free: g.mirror.spare_slots().min(u64::from(u32::MAX)) as u32,
            pressure: g.mirror.pressure(),
            terms: {
                let t = svet_runtime::streaming::PressureTerms::of(&g.mirror);
                [t.pool as f32, t.record as f32]
            },
            budget_bytes: g.mirror.allocated_bytes(),
            light_samples: g.mirror.light_samples(),
            sizes: (upscaling || window.is_some()).then(|| crate::hud::FrameSizes {
                internal: g.frame.internal_size(),
                output: g.frame.output_size(),
                window,
                upscaling,
            }),
        }
    }
}

impl Gfx {
    /// Edits the frame's settings with `edit` and applies them ([`apply_to`]).
    pub(crate) fn apply(&mut self, edit: impl FnOnce(&mut svet_render::RenderSettings)) {
        apply_to(&mut self.frame, edit);
    }

    /// Reads that waited on the GPU so far: the three pass timers' and the store's counters'
    /// (the field pass's own timing at the initial fill and the bench is among them).
    pub(crate) fn blocking_reads(&self) -> u64 {
        [&self.timer, &self.hud_timer]
            .into_iter()
            .flatten()
            .map(PassTimer::blocking_reads)
            .sum::<u64>()
            + self.frame.light().store_blocking_reads()
            + self
                .thumb_tap
                .as_ref()
                .map_or(0, svet_render::debug::ThumbnailTap::blocking_reads)
    }
}

/// The window's shell: `size`, the cursor locked, `pace`, and `--adapter`'s substring.
pub(crate) fn shell_config(args: &Args, size: [u32; 2], pace: svet_app::Pacing) -> ShellConfig {
    ShellConfig {
        title: "flythrough".to_owned(),
        size,
        lock_cursor: true,
        pacing: pace,
        adapter: args.adapter.clone(),
        ..ShellConfig::default()
    }
}

/// The scene's material table from the material file (`--materials`, or
/// `assets/materials.txt`; `crate::materials`): the cave's rows with the ore emissive unless
/// `--emissive-ore off`, the castle's under `--castle`, the outdoor hills' under
/// `--source outdoor`, the showcase's under the showcase.
pub(crate) fn materials(args: &Args) -> Result<MaterialTable, String> {
    if args.mode.is_mountains() {
        return Ok(crate::mountain_materials().0);
    }
    if args.mode.is_crystals() {
        return Ok(crate::crystals_materials());
    }
    let (file, _) = crate::materials::load(args.materials.as_deref())?;
    let mut t = crate::materials::selection(args).compose(&file)?;
    if args.mode.is_ruins() {
        crate::materials::append_named(&mut t, &ruins::material_file(), ruins::ROW_NAMES);
    } else if args.mode.is_beach() || args.mode.is_specimens() {
        crate::materials::append_named(&mut t, &atoll::material_file(), atoll::ROW_NAMES);
    }
    if args.mode.is_notre_dame() {
        crate::notre_dame::append_materials(&mut t);
    }
    if args.mode.is_nepal() {
        crate::materials::append_named(&mut t, &nepal::material_file(), nepal::ROW_NAMES);
    }
    Ok(t)
}

/// The ore's kinds `args`' world generates with: three, their ids `table`'s rows, when
/// `crate::materials::ore_kinds_apply` (the selection then composed the rows, so a scene's
/// `table` holds them), else one; one too for a table without the rows (a world built by
/// hand, as the tests' runs are). The beacon's share is `--beacon-share`'s.
pub(crate) fn ore_kinds(args: &Args, table: &MaterialTable) -> OreKinds {
    crate::materials::ore_kinds_apply(args)
        .then(|| OreKinds::three(table))
        .flatten()
        .map_or(OreKinds::ONE, |k| {
            k.with_beacon_share(crate::cli::beacon_share_draw(args.light.beacon_share))
        })
}

/// `table` with a row for each palette entry of `--model`'s and
/// `--vox`'s `.vox` (ADR-0065), then the structures library's rows
/// (`structures::add_library_rows`), then each row the entities library's rigs name in their
/// `material` lines that the table lacks, from the material file by name
/// (`entities::library::rig_material_names`; a name the file lacks stays an error on its
/// entry): the world's table, fixed once the world is generated. The rigs' rows come last, so
/// every row before them keeps its id.
pub(crate) fn world_table(args: &Args, table: &MaterialTable) -> MaterialTable {
    let mut t = table_before_entities(args, table);
    if let Ok((file, _)) = crate::materials::load(args.materials.as_deref()) {
        // A rig's name resolves as `viewer::material` reads it: as written, or each `_` a space.
        let wanted: Vec<String> = crate::entities::library::rig_material_names(args)
            .into_iter()
            .filter(|n| crate::viewer::material(&t, n).is_none())
            .filter_map(|n| {
                let spaced = n.replace('_', " ");
                [n, spaced].into_iter().find(|f| file.row(f).is_some())
            })
            .collect();
        crate::materials::append_named(&mut t, &file, wanted.iter().map(String::as_str));
    }
    t
}

/// [`world_table`] before the rows the entities library's rigs name: [`base_table`] and the
/// structures library's rows.
pub(crate) fn table_before_entities(args: &Args, table: &MaterialTable) -> MaterialTable {
    let mut t = base_table(args, table);
    let dir = crate::structures::dir_of(args);
    crate::structures::add_library_rows(&dir, args.materials.as_deref(), &mut t);
    t
}

/// [`world_table`] before the structures library's rows.
pub(crate) fn base_table(args: &Args, table: &MaterialTable) -> MaterialTable {
    let mut t = table.clone();
    if let Some(path) = &args.model {
        crate::viewer::palette_rows(path, &mut t, svet_assets::DEFAULT_EMISSION_FACTOR);
    }
    if let Some(v) = &args.vox
        && let Ok(file) = crate::structures::read(&v.path)
    {
        crate::structures::add_rows(&file, &mut t);
    }
    t
}

/// `--vox-op`'s ops for the world whose table is `table` (`crate::structures::ops`), placed
/// as `--vox` places them through the source; `Ok(None)` without `--vox-op`.
pub(crate) fn vox_ops(
    args: &Args,
    table: &MaterialTable,
) -> Result<Option<crate::structures::VoxOps>, String> {
    use crate::structures as st;
    let Some(v) = args.vox.as_ref().filter(|_| args.vox_op) else {
        return Ok(None);
    };
    let scene = st::read(&v.path)
        .and_then(|f| st::scene(&f, table, v.scale))
        .map_err(|e| format!("--vox {e}"))?;
    let spawn = vox_anchor(args);
    let ops = st::ops(&scene, st::offset(&scene, spawn, v.at), 0, args.vox_clear);
    println!("vox op: {} ops, submitted on the first tick", ops.ops.len());
    Ok(Some(ops))
}

/// The voxel `--vox` places its scene ahead of when `--vox-at` is not given: the outdoor
/// hills' `--spawn` under `--source outdoor`, else the cave's spawn.
pub(crate) fn vox_anchor(args: &Args) -> VoxelCoord {
    if args.mode.is_outdoor() {
        OutdoorSource::new(args.seed).spawn(args.outdoor.spawn).0
    } else {
        CaveSource::unbounded(args.seed).spawn()
    }
}

/// `--vox`'s scene over `base` (`crate::structures`), its rows in `table`: the source, its
/// line printed ([`vox_placed`]).
fn vox_source<S: svet_world::WorldSource>(
    args: &Args,
    table: &MaterialTable,
    spawn: VoxelCoord,
    base: S,
) -> Result<svet_world::StampedSource<crate::structures::ClearedSource<S>>, String> {
    let (scene, offset, line) = vox_placed(args, table, spawn).map_err(|e| format!("--vox {e}"))?;
    println!("{line}");
    Ok(crate::structures::source(
        base,
        &scene,
        offset,
        args.vox_clear,
    ))
}

/// `--vox`'s scene loaded against `table` and the offset that places it ahead of `spawn` (or
/// at `--vox-at`), with its start-up line: the placements, the prefabs, the size, the placed
/// box, the scale, the clear and the load's time.
pub(crate) fn vox_placed(
    args: &Args,
    table: &MaterialTable,
    spawn: VoxelCoord,
) -> Result<(svet_assets::VoxScene, [i32; 3], String), String> {
    use crate::structures as st;
    let v = args.vox.as_ref().ok_or("not given")?;
    let t = now();
    let scene = st::read(&v.path).and_then(|f| st::scene(&f, table, v.scale))?;
    let offset = st::offset(&scene, spawn, v.at);
    let (lo, hi) = scene.bounds;
    let size = scene.size();
    let line = format!(
        "vox {}: {} placements of {} prefabs, {} x {} x {} voxels at {:?}..{:?}, scale {}, \
         clear {}, loaded in {:.0} ms",
        v.path.display(),
        scene.placements.len(),
        scene.prefabs.len(),
        size[0],
        size[1],
        size[2],
        [0, 1, 2].map(|k| lo[k] + offset[k]),
        [0, 1, 2].map(|k| hi[k] + offset[k]),
        v.scale,
        if args.vox_clear { "on" } else { "off" },
        ms_since(t)
    );
    Ok((scene, offset, line))
}

/// The palette rows [`world_table`] adds for `--model`'s `.vox`: the viewer's `rows +N`.
pub(crate) fn model_rows_added(args: &Args) -> usize {
    let (Some(path), Ok(base)) = (&args.model, materials(args)) else {
        return 0;
    };
    let mut t = base.clone();
    crate::viewer::palette_rows(path, &mut t, svet_assets::DEFAULT_EMISSION_FACTOR)
}

/// Where `--castle` stands for `args`: on the hills of `args.seed` under `--source outdoor`,
/// else in the cave's hall.
pub(crate) fn castle_site(args: &Args) -> castle::Site {
    if args.mode.is_outdoor() {
        let hills = OutdoorSource::new(args.seed);
        castle::Site::hills(|x, y| hills.height(x, y))
    } else {
        castle::Site::HALL
    }
}

/// The camera at castle shot `shot` at `args`' site ([`castle_site`]): the eye voxel's centre,
/// its yaw and pitch.
pub(crate) fn castle_camera(args: &Args, shot: castle::CastleShot) -> Camera {
    let (eye, yaw, pitch) = shot.pose_on(&castle_site(args));
    Camera {
        position: eye.map(|v| v as f32 + 0.5).into(),
        yaw: (yaw as f32).to_radians(),
        pitch: (pitch as f32).to_radians(),
        vfov: 70f32.to_radians(),
    }
}

/// The camera at showcase shot `shot`: the eye voxel's centre, its yaw and pitch.
pub(crate) fn shot_camera(shot: &Shot) -> Camera {
    Camera {
        position: shot.eye.0.map(|v| v as f32 + 0.5).into(),
        yaw: (shot.yaw_deg as f32).to_radians(),
        pitch: (shot.pitch_deg as f32).to_radians(),
        vfov: 70f32.to_radians(),
    }
}

pub(crate) fn start_camera(args: &Args, spawn: VoxelCoord) -> Camera {
    if let Some(path) = args.path {
        let pose = path.sample(0.0);
        Camera {
            position: pose.eye.into(),
            yaw: pose.yaw_deg.to_radians(),
            pitch: pose.pitch_deg.to_radians(),
            vfov: 70f32.to_radians(),
        }
    } else if let Some(eye) = args.eye {
        eye_camera(eye)
    } else if args.castle {
        castle_camera(args, args.castle_shot)
    } else if args.mode.is_showcase() {
        shot_camera(&args.shot)
    } else if let Some(pose) = args.pose {
        pose.camera()
    } else if args.mode.is_outdoor() {
        outdoor_camera(args)
    } else if args.mode.is_ruins() {
        ruins_camera(args)
    } else if args.mode.is_beach() {
        crate::atoll::beach_camera(args)
    } else if args.mode.is_mountains() {
        mountains_camera(args)
    } else if args.mode.is_notre_dame() {
        crate::notre_dame::camera(args)
    } else if args.mode.is_specimens() {
        crate::specimens::camera(args)
    } else if args.mode.is_nepal() {
        crate::nepal::nepal_camera(args)
    } else {
        Camera {
            position: spawn.0.map(|v| v as f32 + 0.5).into(),
            yaw: 0.0,
            pitch: 0.0,
            vfov: 70f32.to_radians(),
        }
    }
}

/// `--eye`'s camera: the point in voxels, the yaw and pitch in degrees.
pub(crate) fn eye_camera([x, y, z, yaw, pitch]: [f32; 5]) -> Camera {
    Camera {
        position: [x, y, z].into(),
        yaw: yaw.to_radians(),
        pitch: pitch.to_radians(),
        vfov: 70f32.to_radians(),
    }
}

/// The voxel `--eye` stands in, if given: the streamer's and the mirror's centre in place of
/// the source's spawn.
pub(crate) fn eye_voxel(args: &Args) -> Option<VoxelCoord> {
    args.eye
        .map(|[x, y, z, ..]| VoxelCoord([x, y, z].map(|v| v.floor() as i32)))
}

/// `--spawn`'s camera on the outdoor source of `args.seed`: the eye voxel's centre, facing
/// the spawn's direction; `--eye`'s point and view in its place when given.
pub(crate) fn outdoor_camera(args: &Args) -> Camera {
    if let Some(eye) = args.eye {
        return eye_camera(eye);
    }
    let (eye, d) = OutdoorSource::new(args.seed).spawn(args.outdoor.spawn);
    let [x, y, z] = d.map(|v| v as f32);
    Camera {
        position: eye.0.map(|v| v as f32 + 0.5).into(),
        yaw: y.atan2(x),
        pitch: z.atan2((x * x + y * y).sqrt()),
        vfov: 70f32.to_radians(),
    }
}

/// The ruins source of `args.seed` over `table`'s rows (`ruins::Rows`, found by name).
fn ruins_source(
    args: &Args,
    table: &svet_world::MaterialTable,
) -> Result<ruins::RuinsSource, String> {
    let rows = ruins::Rows::from_table(table)?;
    Ok(ruins::RuinsSource::new(args.seed, rows))
}

/// `--shot`'s ruins shot on the ruins of `args.seed`: its eye voxel's centre looking at its
/// target, or `--eye`'s point and view when given; a seed without a lake near the origin
/// starts over the origin's ground.
pub(crate) fn ruins_camera(args: &Args) -> Camera {
    if let Some(eye) = args.eye {
        return eye_camera(eye);
    }
    let source = ruins::RuinsSource::standalone(args.seed);
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    match source.shot(args.ruins_shot) {
        Some(s) => crate::camera_looking_at(center(s.eye), center(s.target)),
        None => {
            let g = source.canyon.column(0, 0).surface();
            crate::camera_looking_at(center([0, 0, g + 40]), center([100, 0, g]))
        }
    }
}

/// `--shot`'s alpine mountain shot on the mountains of `args.seed`: its eye voxel's centre
/// looking at its target, or `--eye`'s point and view when given.
pub(crate) fn mountains_camera(args: &Args) -> Camera {
    if let Some(eye) = args.eye {
        return eye_camera(eye);
    }
    let (_, mats) = crate::mountain_materials();
    let source = terrain::MountainSource::new(args.seed, mats);
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    match source.shot(args.mountain_shot) {
        Some(s) => crate::camera_looking_at(center(s.eye), center(s.target)),
        None => {
            let g = source.height(0, 0).max(terrain::MOUNTAIN_LAKE_LEVEL);
            crate::camera_looking_at(center([0, 0, g + 25]), center([0, 6_000, g + 800]))
        }
    }
}

/// The alpine mountains' streamed world (`--source mountains`, Plan 0166): `MountainSource`
/// wrapped in Plan 0188's grown whorled conifers (`MountainForest`) unless `--trees none`.
fn mountains_world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let (base_table, mats) = crate::mountain_materials();
    let table = world_table(args, &base_table);
    let source = terrain::MountainSource::new(args.seed, mats);
    let spawn = eye_voxel(args).unwrap_or_else(|| {
        let p = mountains_camera(args).position;
        VoxelCoord([p.x, p.y, p.z].map(|v| v.floor() as i32))
    });
    let workers = args.workers.unwrap_or_else(default_workers);
    let trees = args.outdoor.trees();
    let world = World::new(&table);
    let cfg = far_config(
        args,
        StreamConfig {
            residency: args.residency,
            workers,
            persist: PersistConfig::default(),
        },
    );
    println!(
        "streaming the alpine mountains, seed {}, shot {}, trees {}: spawn at {:?}, r_full {}, r_lod {}, {workers} workers",
        args.seed,
        args.mountain_shot,
        trees.name(),
        spawn.0,
        args.residency.r_full,
        args.residency.r_lod,
    );
    println!("{}", crate::hud::mirror_sync_row(args.sync_time));
    let streamer = if trees == crate::trees::TreeDensity::None {
        Streamer::new(Arc::new(source), cfg)
    } else {
        Streamer::new(Arc::new(crate::MountainForest::new(source, trees)), cfg)
    };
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

/// The ruins' streamed world, planted and overgrown (`ruins::vegetated`): `--shot`'s eye (or
/// `--eye`'s, or under `--path` its first key) as the spawn.
fn ruins_world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let table = world_table(args, &materials(args)?);
    let source = ruins_source(args, &table)?;
    let path_start = args
        .path
        .map(|p| VoxelCoord(p.sample(0.0).eye.map(|v| v.floor() as i32)));
    let spawn = eye_voxel(args).or(path_start).unwrap_or_else(|| {
        let p = ruins_camera(args).position;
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
        "streaming the ruins, seed {}, shot {}: spawn at {:?}, first lake {:?}, r_full {}, r_lod {}, {workers} workers",
        args.seed,
        args.ruins_shot,
        spawn.0,
        source.canyon.first_lake(),
        args.residency.r_full,
        args.residency.r_lod,
    );
    println!("{}", crate::hud::mirror_sync_row(args.sync_time));
    // The demo world as designed: the canyon and its ruins, planted, under the overgrowth.
    let streamer = Streamer::new(Arc::new(ruins::vegetated(source)), far_config(args, cfg));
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

/// The streamer's default generation workers: [`svet_render::ThreadPlan`]'s on this machine,
/// half the logical cores and at least 1.
pub(crate) fn default_workers() -> usize {
    svet_render::ThreadPlan::here(None).workers
}

/// The castle's banner row for `shot`: `castle gate`.
pub(crate) fn castle_banner(shot: castle::CastleShot) -> String {
    format!("castle {}", shot.name())
}

/// The id of `table`'s castle stone row ([`castle::stone_row`]).
fn castle_stone(table: &MaterialTable) -> Result<svet_world::MaterialId, String> {
    castle::stone_row(table)
        .ok_or_else(|| "--castle: the world's table has no castle rows".to_owned())
}

/// `--castle`'s source over `base` at `site`: the castle generated, encoded and written when
/// `--castle-out` is set (and parsed back so the written file is verified), mapped directly
/// from `&VoxFile` otherwise, and placed ([`crate::castle_stamped`]), each stage's time
/// printed, then the prefabs' bytes.
pub(crate) fn castle_source<S: svet_world::WorldSource>(
    base: S,
    site: &castle::Site,
    stone: svet_world::MaterialId,
    out: Option<&std::path::Path>,
) -> Result<svet_world::StampedSource<crate::structures::ClearedSource<S>>, String> {
    let t = now();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let file = castle::fortress_vox_where(site.fortress, threads, |_| true);
    let listed: usize = file.models.iter().map(|m| m.voxels.len()).sum();
    println!(
        "castle: generated {} models, {listed} voxels listed, in {:.0} ms",
        file.models.len(),
        ms_since(t)
    );
    let file = if let Some(path) = out {
        let t = now();
        let bytes = svet_assets::encode(&file);
        drop(file);
        println!(
            "castle: encoded {} bytes of .vox in {:.0} ms",
            bytes.len(),
            ms_since(t)
        );
        match std::fs::write(path, &bytes) {
            Ok(()) => println!("castle: wrote {}", path.display()),
            Err(e) => eprintln!("flythrough: --castle-out {}: {e}", path.display()),
        }
        let t = now();
        let parsed = svet_assets::VoxFile::parse(&bytes)
            .map_err(|e| format!("the generated castle does not parse: {e}"))?;
        drop(bytes);
        println!("castle: parsed in {:.0} ms", ms_since(t));
        parsed
    } else {
        file
    };
    let t = now();
    let placements = castle::castle_prefabs_on(&file, site, stone)
        .map_err(|e| format!("the castle's palette map: {e}"))?;
    drop(file);
    let bytes = castle::prefab_bytes(placements.iter().map(|(p, _, _)| &**p));
    let dense = castle::dense_prefab_bytes(placements.iter().map(|(p, _, _)| &**p));
    println!(
        "castle: mapped {} prefabs, {bytes} bytes ({dense} dense), in {:.0} ms",
        placements.len(),
        ms_since(t)
    );
    let t = now();
    let source = crate::castle_stamped(base, site, stone, placements);
    println!(
        "castle: placed at {:?} in {:.0} ms",
        site.origin,
        ms_since(t)
    );
    Ok(source)
}

/// `choice`'s logic, or why it cannot load.
pub(crate) fn load_logic(choice: &LogicChoice) -> Result<Box<dyn Logic>, String> {
    choice.load().map_err(|e| format!("--logic {choice}: {e}"))
}

/// The world `args` name, generating on its own threads or streaming: the spawn and what the
/// app builds its run from. A replay continues under the save's seed (`args.seed` takes it); one
/// whose file cannot be read sets `failure` and builds nothing, so the session tears down as
/// usual and the failure prints at the end.
pub(crate) fn build_world(
    args: &mut Args,
    failure: &Failure,
) -> Result<(VoxelCoord, Pending), String> {
    let (spawn, pending) = source_world(args, failure)?;
    Ok((eye_voxel(args).unwrap_or(spawn), pending))
}

/// [`build_world`]'s world before `--eye` moves the spawn: the source's own spawn.
fn source_world(args: &mut Args, failure: &Failure) -> Result<(VoxelCoord, Pending), String> {
    let seed = args.seed;
    if let Some(path) = args.replay.clone() {
        replay_world(args, &path, failure)
    } else if let Some(edge) = args.mode.room() {
        let source = RoomSource::new(edge);
        let table = world_table(args, &materials(args)?);
        let voxel_size = args.voxel_size();
        println!(
            "room: a closed {:.1} m cube of air in {:.0} m of rock, {:?} chunks",
            edge as f32 * voxel_size,
            20.0 * voxel_size,
            source.extent.max.0
        );
        let generation = spawn_gen(move || {
            Ok(World::generate(source.extent, &source, &table).with_voxel_size(voxel_size))
        });
        Ok((source.spawn(), Pending::Level(generation)))
    } else if args.mode.is_showcase() {
        let source = ShowcaseSource::new(seed);
        let table = world_table(args, &materials(args)?);
        let generation = spawn_gen(move || {
            let t = now();
            let extent = source.extent();
            let world = World::generate(extent, &source, &table);
            println!(
                "generated the showcase, seed {seed}, over {SHOWCASE_CHUNKS:?} chunks in {:.0} ms: {} full bricks",
                ms_since(t),
                world.stats().full_bricks
            );
            Ok(world)
        });
        Ok((args.shot.eye, Pending::Level(generation)))
    } else if args.mode.is_crystals() {
        crystals_world(args)
    } else if args.mode.is_level() {
        level_world(args)
    } else if args.mode.is_outdoor() {
        outdoor_world(args)
    } else if args.mode.is_ruins() {
        ruins_world(args)
    } else if args.mode.is_beach() {
        crate::atoll::beach_world(args)
    } else if args.mode.is_mountains() {
        mountains_world(args)
    } else if args.mode.is_notre_dame() {
        crate::notre_dame::world(args)
    } else if args.mode.is_specimens() {
        crate::specimens::world(args)
    } else if args.mode.is_nepal() {
        crate::nepal::nepal_world(args)
    } else {
        streamed_world(args)
    }
}

/// `--replay`'s world: the save read, then its inputs re-simulated through `args.logic` on a
/// thread of its own.
fn replay_world(
    args: &mut Args,
    path: &Path,
    failure: &Failure,
) -> Result<(VoxelCoord, Pending), String> {
    let replay_logic = load_logic(&args.logic)?;
    match crate::read_log_file(path) {
        Err(e) => {
            // The session tears down as usual and `main` prints this at the end.
            failure.set(format!("--replay {}: {e}", path.display()));
            Ok((VoxelCoord([0; 3]), Pending::Failed))
        }
        Ok(file) => {
            // The session continues under the save's seed, and its ore in the save's kinds
            // whatever `--ore-kinds` says: a version-1 save without the kinds' rows. Another
            // version is refused by the replay.
            args.seed = file.seed;
            args.light.ore_kinds = if file.source_version == 1 {
                OreChoice::One
            } else {
                OreChoice::Three
            };
            let table = world_table(args, &materials(args)?);
            let source = CaveSource::new(file.seed, file.extent);
            let with_vault = args.vault;
            if with_vault {
                println!(
                    "vault: {VAULT_EDGE}^3 shell room at {:?}",
                    source.vault_origin().0
                );
            }
            let path = path.to_path_buf();
            let generation = spawn_gen(move || {
                let (world, ops) = crate::replay_log_on(
                    &file,
                    crate::Mode::Inputs,
                    ChunkExtent::new([0, 0, 0], LEVEL_CHUNKS),
                    &table,
                    replay_logic,
                    with_vault,
                )
                .map_err(|e| format!("--replay {}: {e}", path.display()))?;
                println!(
                    "replayed {} inputs, {} ops, hash 0x{:016x}",
                    file.inputs.len(),
                    ops.len(),
                    world.voxel_hash()
                );
                if ops != file.ops {
                    println!("replay: the re-simulated op log differs from the saved one");
                }
                Ok(world)
            });
            Ok((source.spawn(), Pending::Level(generation)))
        }
    }
}

/// `--level`'s world: the bounded cave of `args.seed`, with the vault when `--vault` asks.
fn level_world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let seed = args.seed;
    let scene = materials(args)?;
    let source = CaveSource::new(seed, ChunkExtent::new([0, 0, 0], LEVEL_CHUNKS))
        .with_ore_kinds(ore_kinds(args, &scene));
    if args.vault {
        println!(
            "vault: {VAULT_EDGE}^3 shell room at {:?}",
            source.vault_origin().0
        );
    }
    let table = world_table(args, &scene);
    let with_vault = args.vault;
    let generation = spawn_gen(move || {
        let t = now();
        let world = if with_vault {
            World::generate(source.extent, &source.with_vault(), &table)
        } else {
            World::generate(source.extent, &source, &table)
        };
        println!(
            "generated seed {seed} over {LEVEL_CHUNKS:?} chunks in {:.0} ms: {} full bricks",
            ms_since(t),
            world.stats().full_bricks
        );
        Ok(world)
    });
    Ok((source.spawn(), Pending::Level(generation)))
}

/// The endless seven-hue crystal cavern (`--source crystals`, Plan 0167), streamed around the
/// camera as the unbounded cave is.
fn crystals_world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let seed = args.seed;
    let scene = materials(args)?;
    let source = crate::crystals::CrystalCaveSource::new(seed);
    let placed_at = source.spawn();
    let spawn = eye_voxel(args).unwrap_or(placed_at);
    let workers = args.workers.unwrap_or_else(default_workers);
    let pack = (args.mirror_pack, args.footprint());
    let table = world_table(args, &scene);
    let world = World::new(&table);
    let cfg = StreamConfig {
        residency: args.residency,
        workers,
        persist: PersistConfig::default(),
    };
    println!(
        "streaming the crystal cave, seed {seed}: spawn at {:?}, r_full {}, r_lod {}, h {}, {workers} workers, window {}",
        spawn.0,
        args.residency.r_full,
        args.residency.r_lod,
        args.residency.hysteresis,
        crate::window_side(args.residency)
    );
    println!("{}", crate::hud::mirror_sync_row(args.sync_time));
    let streamer = if args.vox.is_some() && !args.vox_op {
        Streamer::new(Arc::new(vox_source(args, &table, placed_at, source)?), cfg)
    } else {
        Streamer::new(Arc::new(source), cfg)
    };
    Ok((
        spawn,
        Pending::Stream(Box::new(start_streaming(
            world, streamer, workers, spawn, pack,
        ))),
    ))
}

/// The unbounded cave, streamed around the camera: an empty world and a streamer whose workers
/// start on the spawn's chunks while the shell opens the window.
fn streamed_world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let seed = args.seed;
    let scene = materials(args)?;
    let kinds = ore_kinds(args, &scene);
    let source = CaveSource::unbounded(seed).with_ore_kinds(kinds);
    // `--vox` places at the source's spawn; the workers start around `--eye` when given.
    let placed_at = source.spawn();
    let spawn = eye_voxel(args).unwrap_or(placed_at);
    let workers = args.workers.unwrap_or_else(default_workers);
    let pack = (args.mirror_pack, args.footprint());
    let table = world_table(args, &scene);
    let world = World::new(&table);
    let cfg = StreamConfig {
        residency: args.residency,
        workers,
        persist: PersistConfig::default(),
    };
    println!(
        "streaming seed {seed}: r_full {}, r_lod {}, h {}, {workers} workers, window {}",
        args.residency.r_full,
        args.residency.r_lod,
        args.residency.hysteresis,
        crate::window_side(args.residency)
    );
    println!("{}", crate::hud::mirror_sync_row(args.sync_time));
    if args.castle {
        // The castle's prefabs build on a thread of their own, so the window, the device and
        // the first loading frame do not wait for them; the run joins it after the device.
        let out = args.castle_out.clone();
        let stone = castle_stone(&table)?;
        let build = spawn_gen(move || {
            // The hall in the cave, its ore in the session's kinds.
            let hall = crate::cave::HallSource {
                cave: CaveSource::unbounded(seed).with_ore_kinds(kinds),
            };
            let source = castle_source(hall, &castle::Site::HALL, stone, out.as_deref())?;
            let streamer = Streamer::new(Arc::new(source), cfg);
            Ok(Box::new(start_streaming(
                world, streamer, workers, spawn, pack,
            )))
        });
        return Ok((spawn, Pending::StreamBuilding(build)));
    }
    let streamer = if args.vox.is_some() && !args.vox_op {
        Streamer::new(Arc::new(vox_source(args, &table, placed_at, source)?), cfg)
    } else if args.vault {
        println!(
            "vault: {VAULT_EDGE}^3 shell room at {:?}",
            source.vault_origin().0
        );
        Streamer::new(Arc::new(source.with_vault()), cfg)
    } else {
        Streamer::new(Arc::new(source), cfg)
    };
    Ok((
        spawn,
        Pending::Stream(Box::new(start_streaming(
            world, streamer, workers, spawn, pack,
        ))),
    ))
}

/// The outdoor hills of `args.seed`, with `--trees` stood on them and vines under their lips
/// (`outdoor::vines`), streamed around the camera as the cave is, over the same
/// [`world_table`] as every other source; `--castle` stamped on them at [`castle_site`] and
/// `--vox` placed on them as on the cave ([`stream_over`]).
fn outdoor_world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let hills = OutdoorSource::new(args.seed);
    let placed_at = vox_anchor(args);
    let castle_eye = args
        .castle
        .then(|| VoxelCoord(args.castle_shot.pose_on(&castle_site(args)).0));
    let spawn = eye_voxel(args).or(castle_eye).unwrap_or(placed_at);
    let trees = args.outdoor.trees();
    let workers = args.workers.unwrap_or_else(default_workers);
    let table = world_table(args, &materials(args)?);
    let start = StreamStart {
        world: World::new(&table),
        table,
        cfg: far_config(
            args,
            StreamConfig {
                residency: args.residency,
                workers,
                persist: PersistConfig::default(),
            },
        ),
        spawn,
        placed_at,
        workers,
        pack: (args.mirror_pack, args.footprint()),
    };
    println!(
        "streaming the outdoor hills, seed {}, trees {} by scatter (woods {}), vines {}: spawn {} at {:?}, r_full {}, r_lod {}, {workers} workers",
        args.seed,
        trees.name(),
        args.outdoor.woods().name(),
        if args.outdoor.vines() { "on" } else { "off" },
        args.outdoor.spawn.name(),
        spawn.0,
        args.residency.r_full,
        args.residency.r_lod,
    );
    println!("{}", crate::hud::mirror_sync_row(args.sync_time));
    let vines = args.outdoor.vines();
    let pending = if trees == crate::trees::TreeDensity::None {
        if vines {
            stream_over(args, vined(hills, args.seed), start)?
        } else {
            stream_over(args, hills, start)?
        }
    } else {
        let exclude_xy = args.castle.then(|| {
            let (lo, hi) = castle_site(args).clear_box();
            ([lo[0], lo[1]], [hi[0], hi[1]])
        });
        let forest = crate::trees::ForestSource::woods_excluding(
            hills,
            trees,
            args.outdoor.woods(),
            workers,
            Vec::new(),
            exclude_xy,
        );
        if vines {
            stream_over(args, vined(forest, args.seed), start)?
        } else {
            stream_over(args, forest, start)?
        }
    };
    Ok((spawn, pending))
}

/// What [`stream_over`] starts a streamed world with: the empty world and its table, the
/// streamer's config, the spawn the workers start at, the voxel `--vox` places ahead of, the
/// workers and the mirror's packing.
struct StreamStart {
    world: World,
    table: MaterialTable,
    cfg: StreamConfig,
    spawn: VoxelCoord,
    placed_at: VoxelCoord,
    workers: usize,
    pack: (svet_render::Packing, svet_world::stream::Footprint),
}

/// `base` streamed from `start`: under `--castle` with the castle stamped on it at
/// [`castle_site`], built on a thread of its own as the cave's castle is; under `--vox` (not
/// `--vox-op`) with the scene placed over it ([`vox_source`]); else as it is.
fn stream_over<S: svet_world::WorldSource + Send + Sync + 'static>(
    args: &Args,
    base: S,
    start: StreamStart,
) -> Result<Pending, String> {
    let StreamStart {
        world,
        table,
        cfg,
        spawn,
        placed_at,
        workers,
        pack,
    } = start;
    if args.castle {
        let site = castle_site(args);
        let stone = castle_stone(&table)?;
        let out = args.castle_out.clone();
        let build = spawn_gen(move || {
            let source = castle_source(base, &site, stone, out.as_deref())?;
            let streamer = Streamer::new(Arc::new(source), cfg);
            Ok(Box::new(start_streaming(
                world, streamer, workers, spawn, pack,
            )))
        });
        return Ok(Pending::StreamBuilding(build));
    }
    let streamer = if args.vox.is_some() && !args.vox_op {
        Streamer::new(Arc::new(vox_source(args, &table, placed_at, base)?), cfg)
    } else {
        Streamer::new(Arc::new(base), cfg)
    };
    Ok(Pending::Stream(Box::new(start_streaming(
        world, streamer, workers, spawn, pack,
    ))))
}

/// `cfg` with the far field's clip levels streamed around the eye under `--far-field`
/// (`run::far::clip_residency`).
pub(crate) fn far_config(args: &Args, mut cfg: StreamConfig) -> StreamConfig {
    if args.far_draw {
        cfg.residency.clip = Some(crate::run::far::clip_residency(args.profile));
    }
    cfg
}

/// A streamed world as the app takes it: the world, its streamer, the workers and the
/// workers' slot images ([`svet_render::ImageHook`]).
pub(crate) type Streamed = (World, Streamer, usize, svet_render::ImageHook);

/// `streamer` with the live queue's listing and the mirror's slot images (`pack`, ADR-0056,
/// under the default cap) on its workers (ADR-0017), from the first chunk on, and the
/// workers started on the `spawn`'s chunks. Prints the packing's row.
pub(crate) fn start_streaming(
    world: World,
    mut streamer: Streamer,
    workers: usize,
    spawn: VoxelCoord,
    (pack, footprint): (svet_render::Packing, svet_world::stream::Footprint),
) -> Streamed {
    let work = svet_render::bake::ChunkWork::new(&world.materials());
    work.images().set_packing(pack);
    work.images().set_focus(spawn.chunk());
    let images = work.images().clone();
    streamer.set_prep(Some(Arc::new(ScopedPrep(work))));
    println!("{}", crate::hud::mirror_pack_row(pack));
    streamer.set_priority(Some(footprint));
    println!(
        "streamer: reach first (the near chunks within {} dilated by a light reach of {})",
        footprint.half, footprint.reach
    );
    streamer.update(&[spawn]);
    (world, streamer, workers, images)
}

/// The app `args` ask for, from the session's `start`: the look line printed, the logic loaded,
/// the world started ([`build_world`]), then the start camera at the spawn (or `--pose`'s,
/// printed), the audio and the room probe as `args` ask, and the pad.
pub fn flythrough(start: Instant, mut args: Args) -> Result<Flythrough, String> {
    println!("{}", look_line(&args.start_look(), &args.look.preset));
    let logic = load_logic(&args.logic)?;
    println!("logic: {}", args.logic);
    let failure = Failure::default();
    let (spawn, pending) = build_world(&mut args, &failure)?;
    if let Some(pose) = args.pose {
        println!(
            "{}: position {:?}, yaw {} deg, pitch {} deg, {}",
            hud::pose_banner(pose.name),
            pose.position,
            pose.yaw_deg,
            pose.pitch_deg,
            args.light
                .exposure
                .map_or("exposure auto".to_owned(), |e| format!(
                    "exposure manual {e}"
                ))
        );
    }
    let camera = start_camera(&args, spawn);
    let audio = if args.audio.on {
        Audio::open(
            args.audio.debug,
            args.audio.absorption,
            args.audio.mic,
            args.audio.room_line,
            args.audio.mix,
            args.voxel_size(),
        )
    } else {
        None
    };
    let room_probe = (audio.is_none() && args.audio.room_line)
        .then(|| RoomProbe::new(args.audio.absorption, args.audio.mix));
    if args.audio.on || args.audio.room_line {
        println!("{}", args.audio.mix.line());
    }
    let pad = if args.wants_pad() { Pad::open() } else { None };
    let inspect = crate::inspect::open(&args.inspect);
    if !args.headless && !args.autopilot {
        println!(
            "{}",
            pad.as_ref()
                .map_or_else(|| "pad: none".to_owned(), Pad::startup_line)
        );
    }
    Ok(Flythrough {
        start,
        args,
        camera,
        logic: Some(logic),
        pending: Some(pending),
        run: None,
        audio,
        room_probe,
        inspect,
        pad,
        failure,
        splash: None,
        switching: None,
        state_gen_base: 0,
        embedded: false,
        want_pass_timings: false,
        pipeline_cache: None,
        pending_began: None,
        pending_switch: None,
    })
}

/// The stream workers' per-chunk work ([`svet_render::bake::ChunkWork`]) under a profiler
/// scope, so a dump reads a worker's time apart from the source's generation.
struct ScopedPrep(svet_render::bake::ChunkWork);

impl svet_world::stream::ChunkPrep for ScopedPrep {
    fn prepare(
        &self,
        coord: svet_world::ChunkCoord,
        chunk: &svet_world::layout::Chunk,
    ) -> svet_world::stream::Prepared {
        profiling::scope!("stream: prepare chunk");
        self.0.prepare(coord, chunk)
    }

    fn prepare_clip(
        &self,
        at: svet_world::lod::ClipCoord,
        chunk: &svet_world::lod::ClipChunk,
    ) -> Option<svet_world::stream::Prepared> {
        profiling::scope!("stream: mesh clip chunk");
        self.0.prepare_clip(at, chunk)
    }
}

/// Spawns a world's generation (or the castle's build) on a thread named `gen <n>`, `n`
/// counting the process's generation threads, so a profile names its lane.
fn spawn_gen<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> std::thread::JoinHandle<T> {
    static SPAWNED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SPAWNED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    svet_render::threads::spawn_named(format!("gen {n}"), move || {
        profiling::scope!("stream: generate chunks");
        f()
    })
    .expect("the generation thread starts")
}

/// Edits `frame`'s settings with `edit` and applies them: [`Frame::apply_settings`], then
/// [`Frame::built_with`] for a changed store pool ([`svet_render::settings::Lighting::bake_pool_bytes`]).
pub(crate) fn apply_to(frame: &mut Frame, edit: impl FnOnce(&mut svet_render::RenderSettings)) {
    let mut s = frame.settings();
    edit(&mut s);
    frame.apply_settings(&s);
    frame.built_with(&s);
}
