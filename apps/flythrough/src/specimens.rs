//! `--source specimens` wiring for `apps/flythrough`: palette resolution, `--shot
//! trees|conifers|palms|stage` cameras and streamed studio world construction (ADR-0141, Plan 0199).

use std::sync::Arc;
use std::time::Instant;

use flora::{
    CATALOG, FloraPalette, KnobKind, STAGE_ORIGIN, SpecimenParams, SpecimenResult, SpecimenStats,
    SpecimensSource, grow_specimen_stage, preset_by_id,
};
use svet_render::Camera;
use svet_world::grow::SparseBricks;
use svet_world::plant::drape::{ColumnReader, lay};
use svet_world::prefab::Rot;
use svet_world::{
    CHUNK_EDGE, ChunkCoord, EditOp, FIXED_ONE, Fixed3, MaterialId, MaterialTable, Mode, Op, Prefab,
    StampPolicy, StreamConfig, Streamer, VoxelCoord, World, WorldSource, WorldWriter,
    persist::PersistConfig, stream::Residency,
};

/// Half-width of the stage plinth top (`z = STAGE_ORIGIN[2]`) in voxels.
const STAGE_PLINTH_HALF: i32 = 44;

/// Live single-specimen staging state for `specimen` inspect verbs (`list`, `load`, `set`,
/// `reset`; ADR-0141, Plan 0199 Phase 2).
#[derive(Clone, Debug)]
pub struct SpecimenStage {
    /// Active catalog preset id (e.g. `"oak"`).
    pub preset_id: String,
    /// Active live-tunable parameters.
    pub params: SpecimenParams,
    /// Last regrown near [`Prefab::id`].
    pub last_prefab_id: u64,
    /// Last regrown resource stats.
    pub last_stats: SpecimenStats,
    /// Wall CPU time of the last regrow + restamp in microseconds.
    pub last_build_us: u64,
    /// Inclusive world voxel box `[lo, hi]` strictly above `STAGE_ORIGIN[2]` written by the
    /// active specimen, cleared to `AIR` before restamping the next regrow.
    pub active_box: Option<[[i32; 3]; 2]>,
}

impl SpecimenStage {
    /// Creates an initial stage positioned on `CATALOG[0]` (`oak`), optionally priming
    /// `active_box` to cover the default specimen placed by [`SpecimensSource::new`].
    pub fn new(on_specimens_source: bool) -> Self {
        let preset = &CATALOG[0];
        let active_box = on_specimens_source.then_some([
            [
                STAGE_ORIGIN[0] - 88,
                STAGE_ORIGIN[1] - 88,
                STAGE_ORIGIN[2] + 1,
            ],
            [
                STAGE_ORIGIN[0] + 88,
                STAGE_ORIGIN[1] + 88,
                STAGE_ORIGIN[2] + 240,
            ],
        ]);
        Self {
            preset_id: preset.id.to_owned(),
            params: preset.defaults,
            last_prefab_id: 0,
            last_stats: SpecimenStats {
                voxels: 0,
                bricks: 0,
                bytes: 0,
                skeleton_hash: 0,
            },
            last_build_us: 0,
            active_box,
        }
    }

    /// Emits `specimen\t<id>\t<category>\t<label>` rows for every catalog preset.
    pub fn write_list(out: &mut Vec<String>) {
        for p in CATALOG {
            out.push(format!(
                "specimen\t{}\t{}\t{}",
                p.id,
                p.kind.name(),
                p.label
            ));
        }
    }

    /// Emits typed `knob` and `stat` rows for the active stage specimen.
    pub fn write_knobs_and_stats(&self, out: &mut Vec<String>) {
        for (key, val, kind) in self.params.knobs() {
            match kind {
                KnobKind::Int { min, max } => {
                    out.push(format!("knob\t{key}\tint\t{val}\t{min}..{max}"));
                }
                KnobKind::Enum(choices) => {
                    out.push(format!("knob\t{key}\tenum\t{val}\t{}", choices.join("|")));
                }
            }
        }
        out.push(format!("stat\tvoxels\t{}", self.last_stats.voxels));
        out.push(format!("stat\tbricks\t{}", self.last_stats.bricks));
        out.push(format!("stat\tbytes\t{}", self.last_stats.bytes));
        out.push(format!("stat\tbuild_us\t{}", self.last_build_us));
        out.push(format!("stat\tprefab_id\t{:016x}", self.last_prefab_id));
    }

    /// Loads catalog preset `id` into the stage without touching a world (for headless `Sink`
    /// protocol tests).
    pub fn load_dry(&mut self, id: &str, palette: &FloraPalette) -> Result<(), String> {
        let preset = preset_by_id(id).ok_or_else(|| format!("unknown specimen \"{id}\""))?;
        self.preset_id = preset.id.to_owned();
        self.params = preset.defaults;
        self.regrow_dry(palette)
    }

    /// Updates knob `key = val` and regrows without touching a world.
    pub fn set_dry(&mut self, key: &str, val: &str, palette: &FloraPalette) -> Result<(), String> {
        let mut next = self.params;
        next.set_knob(key, val)?;
        self.params = next;
        self.regrow_dry(palette)
    }

    /// Restores active preset defaults and regrows without touching a world.
    pub fn reset_dry(&mut self, palette: &FloraPalette) -> Result<(), String> {
        let preset = preset_by_id(&self.preset_id)
            .ok_or_else(|| format!("unknown specimen \"{}\"", self.preset_id))?;
        self.params = preset.defaults;
        self.regrow_dry(palette)
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "reports UI build_us telemetry only; never enters world generation"
    )]
    fn regrow_dry(&mut self, palette: &FloraPalette) -> Result<(), String> {
        let t0 = Instant::now();
        let res = grow_specimen_stage(&self.preset_id, self.params, palette)
            .ok_or_else(|| format!("failed to grow specimen \"{}\"", self.preset_id))?;
        self.last_prefab_id = res.prefab.id();
        self.last_stats = res.stats;
        self.last_build_us = t0.elapsed().as_micros() as u64;
        Ok(())
    }

    /// Loads preset `id`, regrows and restamps the stage plinth directly through `writer`
    /// (clearing any prior bounding box strictly above `STAGE_ORIGIN[2]`).
    pub fn load_on_writer(
        &mut self,
        id: &str,
        writer: &mut WorldWriter,
        palette: &FloraPalette,
    ) -> Result<(), String> {
        let preset = preset_by_id(id).ok_or_else(|| format!("unknown specimen \"{id}\""))?;
        self.preset_id = preset.id.to_owned();
        self.params = preset.defaults;
        self.restamp_writer(writer, palette)
    }

    /// Mutates knob `key = val`, regrows and restamps the stage plinth through `writer`.
    pub fn set_on_writer(
        &mut self,
        key: &str,
        val: &str,
        writer: &mut WorldWriter,
        palette: &FloraPalette,
    ) -> Result<(), String> {
        let mut next = self.params;
        next.set_knob(key, val)?;
        self.params = next;
        self.restamp_writer(writer, palette)
    }

    /// Restores active preset defaults, regrows and restamps the stage plinth through `writer`.
    pub fn reset_on_writer(
        &mut self,
        writer: &mut WorldWriter,
        palette: &FloraPalette,
    ) -> Result<(), String> {
        let preset = preset_by_id(&self.preset_id)
            .ok_or_else(|| format!("unknown specimen \"{}\"", self.preset_id))?;
        self.params = preset.defaults;
        self.restamp_writer(writer, palette)
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "reports UI build_us telemetry only; never enters world generation"
    )]
    fn restamp_writer(
        &mut self,
        writer: &mut WorldWriter,
        palette: &FloraPalette,
    ) -> Result<(), String> {
        let t0 = Instant::now();
        let res = grow_specimen_stage(&self.preset_id, self.params, palette)
            .ok_or_else(|| format!("failed to grow specimen \"{}\"", self.preset_id))?;
        let world = Arc::clone(writer.world());
        if let Some(prev) = self.active_box {
            for op in clear_box_ops(&world, prev) {
                let _ = writer.apply(&op);
            }
        }
        let (stamps, new_box) = build_stage_stamps(&res);
        for (prefab, origin, region) in stamps {
            let _ = writer.stamp_with(
                &prefab,
                origin,
                Rot::IDENTITY,
                StampPolicy::Overwrite,
                region,
            );
        }
        self.active_box = Some(new_box);
        self.last_prefab_id = res.prefab.id();
        self.last_stats = res.stats;
        self.last_build_us = t0.elapsed().as_micros() as u64;
        Ok(())
    }

    /// Regrows and restamps the stage plinth through `server`'s live [`WorldWriter`] + tick.
    #[allow(
        clippy::disallowed_methods,
        reason = "reports UI build_us telemetry only; never enters world generation"
    )]
    pub fn restamp_server(
        &mut self,
        server: &mut svet_net::Server,
        palette: &FloraPalette,
    ) -> Result<(), String> {
        let t0 = Instant::now();
        let res = grow_specimen_stage(&self.preset_id, self.params, palette)
            .ok_or_else(|| format!("failed to grow specimen \"{}\"", self.preset_id))?;
        let world = Arc::clone(server.world());
        if let Some(prev) = self.active_box {
            for op in clear_box_ops(&world, prev) {
                server.submit(Op::Edit(op));
            }
        }
        let (stamps, new_box) = build_stage_stamps(&res);
        for (prefab, origin, region) in stamps {
            let arc = Arc::new(prefab);
            let id = arc.id();
            let _ = server.register_prefab(arc);
            server.submit(Op::Stamp {
                prefab: id,
                origin: VoxelCoord(origin),
                rot: Rot::IDENTITY,
                policy: StampPolicy::Overwrite,
                region,
            });
        }
        let _ = server.tick();
        self.active_box = Some(new_box);
        self.last_prefab_id = res.prefab.id();
        self.last_stats = res.stats;
        self.last_build_us = t0.elapsed().as_micros() as u64;
        Ok(())
    }
}

/// Camera pose framing the isolated `stage` plinth cleanly for a specimen of `height` voxels.
pub(crate) fn stage_camera(height: i32) -> Camera {
    let h = height.clamp(12, 480) as f32;
    let dist = (h * 1.15).clamp(28.0, 420.0);
    let eye = [
        STAGE_ORIGIN[0] as f32 + 0.5,
        STAGE_ORIGIN[1] as f32 - dist,
        STAGE_ORIGIN[2] as f32 + (h * 0.52).clamp(10.0, 220.0),
    ];
    let target = [
        STAGE_ORIGIN[0] as f32 + 0.5,
        STAGE_ORIGIN[1] as f32 + 0.5,
        STAGE_ORIGIN[2] as f32 + (h * 0.42).clamp(6.0, 180.0),
    ];
    crate::camera_looking_at(eye, target)
}

/// Builds per-resident-chunk carve ops covering inclusive box `[lo, hi]` strictly above the
/// plinth top (`z >= STAGE_ORIGIN[2] + 1`).
fn clear_box_ops(world: &World, [mut lo, hi]: [[i32; 3]; 2]) -> Vec<EditOp> {
    lo[2] = lo[2].max(STAGE_ORIGIN[2] + 1);
    if (0..3).any(|k| lo[k] > hi[k]) {
        return Vec::new();
    }
    let clo = lo.map(|v| v.div_euclid(CHUNK_EDGE));
    let chi = hi.map(|v| v.div_euclid(CHUNK_EDGE));
    let mut ops = Vec::new();
    for cz in clo[2]..=chi[2] {
        for cy in clo[1]..=chi[1] {
            for cx in clo[0]..=chi[0] {
                if world.store().get(ChunkCoord([cx, cy, cz])).is_none() {
                    continue;
                }
                let b0 = [cx * CHUNK_EDGE, cy * CHUNK_EDGE, cz * CHUNK_EDGE];
                let b1 = b0.map(|v| v + CHUNK_EDGE - 1);
                let sub_lo = [0, 1, 2].map(|k| lo[k].max(b0[k]));
                let sub_hi = [0, 1, 2].map(|k| hi[k].min(b1[k]));
                ops.push(EditOp::box_(
                    Fixed3(sub_lo.map(|v| i64::from(v) * FIXED_ONE)),
                    Fixed3(sub_hi.map(|v| i64::from(v + 1) * FIXED_ONE)),
                    Mode::Carve,
                ));
            }
        }
    }
    ops
}

struct StagePlinthGround;

impl WorldSource for StagePlinthGround {
    fn direct_column(&self) -> bool {
        true
    }

    fn chunk(&self, _coord: ChunkCoord, out: &mut svet_world::layout::Chunk) {
        *out = svet_world::layout::Chunk::uniform(svet_world::AIR);
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        let on_plinth = (xy[0] - STAGE_ORIGIN[0]).abs() <= STAGE_PLINTH_HALF
            && (xy[1] - STAGE_ORIGIN[1]).abs() <= STAGE_PLINTH_HALF;
        let top = if on_plinth { STAGE_ORIGIN[2] } else { 0 };
        for (dst, zz) in out.iter_mut().zip(z) {
            *dst = if zz <= top { 1 } else { svet_world::AIR };
        }
    }
}

type StageStamp = (Prefab, [i32; 3], Option<([i32; 3], [i32; 3])>);

/// Converts a regrown [`SpecimenResult`] into `(stamps, world_aabb)` clipped strictly above the
/// plinth top (`z >= STAGE_ORIGIN[2] + 1`).
fn build_stage_stamps(res: &SpecimenResult) -> (Vec<StageStamp>, [[i32; 3]; 2]) {
    let origin = [0, 1, 2].map(|k| STAGE_ORIGIN[k] - res.anchor[k]);
    let sz = res.prefab.size().map(|v| v as i32);
    let min_local_z = (STAGE_ORIGIN[2] + 1 - origin[2]).max(0);
    let mut lo = [
        origin[0],
        origin[1],
        (origin[2] + min_local_z).max(STAGE_ORIGIN[2] + 1),
    ];
    let mut hi = [
        origin[0] + sz[0] - 1,
        origin[1] + sz[1] - 1,
        (origin[2] + sz[2] - 1).max(STAGE_ORIGIN[2] + 1),
    ];
    let mut stamps = Vec::with_capacity(2);
    if min_local_z < sz[2] {
        let region = Some(([0, 0, min_local_z], [sz[0] - 1, sz[1] - 1, sz[2] - 1]));
        stamps.push((res.prefab.clone(), origin, region));
    }
    if let Some(drape) = &res.item.drape {
        let ground = StagePlinthGround;
        let mut reader = ColumnReader::new(&ground);
        let laid = lay(
            drape,
            VoxelCoord(STAGE_ORIGIN),
            Rot::IDENTITY,
            &mut reader,
            &|m| m != svet_world::AIR,
        );
        let mut voxels = Vec::new();
        laid.voxels(drape.material, &mut voxels);
        voxels.retain(|&(v, _)| v[2] > STAGE_ORIGIN[2]);
        if !voxels.is_empty() {
            let mut dlo = [i32::MAX; 3];
            let mut dhi = [i32::MIN; 3];
            for &(v, _) in &voxels {
                for k in 0..3 {
                    dlo[k] = dlo[k].min(v[k]);
                    dhi[k] = dhi[k].max(v[k]);
                }
            }
            let dsz = [0, 1, 2].map(|k| (dhi[k] - dlo[k] + 1) as u32);
            let mut sparse = SparseBricks::new(dlo, dsz);
            for (v, m) in voxels {
                sparse.set(v, m);
            }
            for k in 0..3 {
                lo[k] = lo[k].min(dlo[k]);
                hi[k] = hi[k].max(dhi[k]);
            }
            stamps.push((sparse.prefab(dlo, dsz), dlo, None));
        }
    }
    (stamps, [lo, hi])
}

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
    COLUMNAR_LEAVES, CONIFER_HEARTWOOD, CONIFER_SAPWOOD, DRY_GRASS, FLOWER_VIOLET, FLOWER_YELLOW,
    GIANT_BROAD_LEAVES, GIANT_CONIFER_LEAVES, GRASS, HEARTWOOD, MOSS, OAK_LEAVES, PINE_LEAVES,
    SAPWOOD, SCRUB_PINE_LEAVES, SLIM_PINE_LEAVES, TALL_BROAD_LEAVES, TALL_CONIFER_LEAVES,
    WILLOW_LEAVES,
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
        dry_frond: find_row(table, "dry-frond", DRY_GRASS),
        coastal_scrub: find_row(table, "coastal-scrub", OAK_LEAVES[0]),
        limestone,
        coral: [
            find_row(table, "coral-ochre", DRY_GRASS),
            find_row(table, "coral-rose", BARK_RED),
            find_row(table, "coral-lavender", BARK_PALE),
            find_row(table, "coral-olive", OAK_LEAVES[0]),
            find_row(table, "sponge-amber", SAPWOOD),
        ],
        fern_stem: BARK_DARK,
        fern_frond: find_row(table, "fern-frond", TALL_BROAD_LEAVES[1]),
        tussock_blade: DRY_GRASS,
        tussock_plume: FLOWER_YELLOW,
        cushion_foliage: MOSS,
        cushion_bloom: FLOWER_VIOLET,
        stone_primary: crate::cave::ROCK,
        stone_band: find_row(table, "rubble", crate::cave::ROCK),
        moss: MOSS,
        driftwood_outer: find_row(table, "driftwood", BARK_PALE),
        driftwood_inner: SAPWOOD,
        fungus_cap_red: find_row(table, "fungus cap red", BARK_RED),
        fungus_cap_violet: find_row(table, "fungus cap violet", FLOWER_VIOLET),
        fungus_gill: find_row(table, "fungus gill", SAPWOOD),
        fungus_stalk: find_row(table, "fungus stalk", BARK_PALE),
        fungus_bracket: find_row(table, "fungus bracket", BARK),
        fungus_coral: find_row(table, "fungus coral", FLOWER_YELLOW),
        fungus_cup: find_row(table, "fungus cup", BARK_RED),
        fungus_glow: find_row(table, "fungus glow", crate::cave::ORE),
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
