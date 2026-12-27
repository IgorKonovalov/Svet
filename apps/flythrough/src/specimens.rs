//! `--source specimens` wiring for `apps/flythrough`: palette resolution, `--shot
//! stage|trees|conifers|palms|all` cameras, live single-specimen + 7-stage lifecycle restamping
//! and streamed studio world construction (ADR-0141, Plan 0199).

use std::sync::Arc;
use std::time::Instant;

use flora::{
    CATALOG, FloraPalette, KnobKind, LIFECYCLE_STAGES, STAGE_ORIGIN, STAGE_PLINTH_HALF,
    SpecimenParams, SpecimenResult, SpecimenStats, SpecimensSource, StudioView,
    build_plinth_prefab, grow_specimen_stage, preset_by_id, specimen_plinth_half,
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

/// Live specimen staging state for `specimen` inspect verbs (`list`, `load`, `set`, `reset`,
/// `view`; ADR-0141, Plan 0199 Phases 2 & 5).
#[derive(Clone, Debug)]
pub struct SpecimenStage {
    /// Active catalog preset id (e.g. `"oak"`).
    pub preset_id: String,
    /// Active live-tunable parameters.
    pub params: SpecimenParams,
    /// Active viewing layout (`single`, `lifecycle`, or `gallery`).
    pub view: StudioView,
    /// Last regrown near [`Prefab::id`].
    pub last_prefab_id: u64,
    /// Last regrown resource stats.
    pub last_stats: SpecimenStats,
    /// Wall CPU time of the last regrow + restamp in microseconds.
    pub last_build_us: u64,
    /// Horizontal span of the active stage layout in voxels (for lifecycle framing).
    pub last_span_x: i32,
    /// Maximum vertical height of the active stage layout in voxels (for camera framing).
    pub last_max_h: i32,
    /// Inclusive world voxel box `[lo, hi]` strictly above grass (`z >= 1`) written by the
    /// active plinth(s) and specimen(s), cleared to `AIR` before restamping the next layout.
    pub active_box: Option<[[i32; 3]; 2]>,
}

impl SpecimenStage {
    /// Creates an initial stage positioned on `CATALOG[0]` (`oak`), optionally priming
    /// `active_box` to cover the default specimen and plinth placed by [`SpecimensSource`].
    pub fn new(on_specimens_source: bool) -> Self {
        let preset = &CATALOG[0];
        let active_box = on_specimens_source.then_some([
            [STAGE_ORIGIN[0] - 128, STAGE_ORIGIN[1] - 128, 1],
            [
                STAGE_ORIGIN[0] + 128,
                STAGE_ORIGIN[1] + 128,
                STAGE_ORIGIN[2] + 240,
            ],
        ]);
        Self {
            preset_id: preset.id.to_owned(),
            params: preset.defaults,
            view: StudioView::Single,
            last_prefab_id: 0,
            last_stats: SpecimenStats {
                voxels: 0,
                bricks: 0,
                bytes: 0,
                skeleton_hash: 0,
            },
            last_build_us: 0,
            last_span_x: STAGE_PLINTH_HALF * 2,
            last_max_h: preset.defaults.height,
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
        out.push(format!("stat\tstudio_view\t{}", self.view.name()));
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

    /// Updates the active view mode (`single`, `lifecycle`, `gallery`) without touching a world.
    pub fn view_dry(&mut self, view: StudioView, palette: &FloraPalette) -> Result<(), String> {
        self.view = view;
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
        self.last_max_h = res.prefab.size()[2] as i32;
        self.last_span_x = specimen_plinth_half(&res.item, STAGE_PLINTH_HALF) * 2;
        self.last_build_us = t0.elapsed().as_micros() as u64;
        Ok(())
    }

    /// Loads preset `id`, regrows and restamps the stage plinth directly through `writer`
    /// (clearing any prior bounding box strictly above grass `z = 0`).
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

    /// Switches view mode and restamps the stage plinth(s) through `writer`.
    pub fn view_on_writer(
        &mut self,
        view: StudioView,
        writer: &mut WorldWriter,
        palette: &FloraPalette,
    ) -> Result<(), String> {
        self.view = view;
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
        let layout = self.build_stage_layout(palette)?;
        let world = Arc::clone(writer.world());
        if let Some(prev) = self.active_box {
            for op in clear_box_ops(&world, prev) {
                let _ = writer.apply(&op);
            }
        }
        for (prefab, origin, region) in layout.stamps {
            for sub in chunk_clipped_regions(&world, &prefab, origin, region) {
                let _ = writer.stamp_with(
                    &prefab,
                    origin,
                    Rot::IDENTITY,
                    StampPolicy::Overwrite,
                    Some(sub),
                );
            }
        }
        self.active_box = Some(layout.world_box);
        self.last_prefab_id = layout.prefab_id;
        self.last_stats = layout.stats;
        self.last_span_x = layout.span_x;
        self.last_max_h = layout.max_h;
        self.last_build_us = t0.elapsed().as_micros() as u64;
        Ok(())
    }

    /// Regrows and restamps the stage plinth(s) through `server`'s live [`WorldWriter`] + tick.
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
        let layout = self.build_stage_layout(palette)?;
        let world = Arc::clone(server.world());
        if let Some(prev) = self.active_box {
            for op in clear_box_ops(&world, prev) {
                server.submit(Op::Edit(op));
            }
        }
        for (prefab, origin, region) in layout.stamps {
            let subs = chunk_clipped_regions(&world, &prefab, origin, region);
            if subs.is_empty() {
                continue;
            }
            let arc = Arc::new(prefab);
            let id = arc.id();
            let _ = server.register_prefab(arc);
            for sub in subs {
                server.submit(Op::Stamp {
                    prefab: id,
                    origin: VoxelCoord(origin),
                    rot: Rot::IDENTITY,
                    policy: StampPolicy::Overwrite,
                    region: Some(sub),
                });
            }
        }
        let _ = server.tick();
        self.active_box = Some(layout.world_box);
        self.last_prefab_id = layout.prefab_id;
        self.last_stats = layout.stats;
        self.last_span_x = layout.span_x;
        self.last_max_h = layout.max_h;
        self.last_build_us = t0.elapsed().as_micros() as u64;
        Ok(())
    }

    /// Builds either the isolated single-specimen layout (`StudioView::Single`) or the 7-stage
    /// side-by-side lifecycle comparison row (`StudioView::Lifecycle`).
    fn build_stage_layout(&self, palette: &FloraPalette) -> Result<StageLayout, String> {
        let preset = preset_by_id(&self.preset_id)
            .ok_or_else(|| format!("unknown specimen \"{}\"", self.preset_id))?;
        if self.view == StudioView::Lifecycle {
            return self.build_lifecycle_layout(preset.id, palette);
        }
        let res = grow_specimen_stage(preset.id, self.params, palette)
            .ok_or_else(|| format!("failed to grow specimen \"{}\"", preset.id))?;
        let half_w = specimen_plinth_half(&res.item, 24).min(200);
        let (plinth, plinth_origin) = build_plinth_prefab(
            [STAGE_ORIGIN[0], STAGE_ORIGIN[1]],
            half_w,
            preset.plinth_tag,
            palette,
        );
        let (mut stamps, mut box_lo_hi) = build_stage_stamps_at(&res, STAGE_ORIGIN, half_w);
        let mut all_stamps = Vec::with_capacity(stamps.len() + 1);
        all_stamps.push((plinth, plinth_origin, None));
        all_stamps.append(&mut stamps);
        let plo = [STAGE_ORIGIN[0] - half_w, STAGE_ORIGIN[1] - half_w, 1];
        let phi = [
            STAGE_ORIGIN[0] + half_w,
            STAGE_ORIGIN[1] + half_w,
            STAGE_ORIGIN[2],
        ];
        for k in 0..3 {
            box_lo_hi[0][k] = box_lo_hi[0][k].min(plo[k]);
            box_lo_hi[1][k] = box_lo_hi[1][k].max(phi[k]);
        }
        Ok(StageLayout {
            stamps: all_stamps,
            world_box: box_lo_hi,
            prefab_id: res.prefab.id(),
            stats: res.stats,
            span_x: half_w * 2,
            max_h: res.prefab.size()[2] as i32,
        })
    }

    fn build_lifecycle_layout(
        &self,
        preset_id: &str,
        palette: &FloraPalette,
    ) -> Result<StageLayout, String> {
        // Keep giant presets compact enough in the 7-stage row so all 7 plinths fit cleanly
        // inside `STUDIO_RESIDENCY` `Tier::Full` (`[-512..512]`).
        let mut base_params = self.params;
        if base_params.height > 200 {
            base_params.height = 170;
            base_params.radius = base_params.radius.min(54);
        }
        let mut stages: Vec<(SpecimenResult, i32, &'static str)> = Vec::with_capacity(7);
        let mut active_id = 0u64;
        let mut active_stats = SpecimenStats {
            voxels: 0,
            bricks: 0,
            bytes: 0,
            skeleton_hash: 0,
        };
        for &(habit, tag) in &LIFECYCLE_STAGES {
            let mut p = base_params;
            p.habit = habit;
            let res = grow_specimen_stage(preset_id, p, palette)
                .ok_or_else(|| format!("failed to grow lifecycle stage for \"{preset_id}\""))?;
            if habit == self.params.habit {
                active_id = res.prefab.id();
                active_stats = res.stats;
            }
            let half_w = specimen_plinth_half(&res.item, 20).min(88);
            stages.push((res, half_w, tag));
        }
        if active_id == 0
            && let Some((first, _, _)) = stages.first()
        {
            active_id = first.prefab.id();
            active_stats = first.stats;
        }
        let gap = 14i32;
        let total_w: i32 = stages.iter().map(|(_, hw, _)| hw * 2).sum::<i32>()
            + gap * (stages.len().saturating_sub(1) as i32);
        let mut cursor = STAGE_ORIGIN[0] - total_w / 2;
        let mut all_stamps = Vec::with_capacity(stages.len() * 3);
        let mut world_lo = [i32::MAX; 3];
        let mut world_hi = [i32::MIN; 3];
        let mut max_h = 16i32;

        for (res, half_w, tag) in stages {
            let cx = cursor + half_w;
            let anchor = [cx, STAGE_ORIGIN[1], STAGE_ORIGIN[2]];
            let (plinth, plinth_origin) =
                build_plinth_prefab([cx, STAGE_ORIGIN[1]], half_w, tag, palette);
            all_stamps.push((plinth, plinth_origin, None));
            let (mut stamps, [slo, shi]) = build_stage_stamps_at(&res, anchor, half_w);
            all_stamps.append(&mut stamps);
            max_h = max_h.max(res.prefab.size()[2] as i32);
            let plo = [cx - half_w, STAGE_ORIGIN[1] - half_w, 1];
            let phi = [cx + half_w, STAGE_ORIGIN[1] + half_w, STAGE_ORIGIN[2]];
            for k in 0..3 {
                world_lo[k] = world_lo[k].min(plo[k]).min(slo[k]);
                world_hi[k] = world_hi[k].max(phi[k]).max(shi[k]);
            }
            cursor += half_w * 2 + gap;
        }
        Ok(StageLayout {
            stamps: all_stamps,
            world_box: [world_lo, world_hi],
            prefab_id: active_id,
            stats: active_stats,
            span_x: total_w,
            max_h,
        })
    }
}

struct StageLayout {
    stamps: Vec<StageStamp>,
    world_box: [[i32; 3]; 2],
    prefab_id: u64,
    stats: SpecimenStats,
    span_x: i32,
    max_h: i32,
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

/// Camera pose framing the 7-stage lifecycle comparison row centered on `STAGE_ORIGIN`.
pub(crate) fn lifecycle_camera(span_x: i32, max_h: i32) -> Camera {
    let w = span_x.clamp(120, 960) as f32;
    let h = max_h.clamp(16, 260) as f32;
    let dist = (w * 0.58).max(h * 1.3).clamp(120.0, 460.0);
    let eye = [
        STAGE_ORIGIN[0] as f32 + 0.5,
        STAGE_ORIGIN[1] as f32 - dist,
        STAGE_ORIGIN[2] as f32 + (h * 0.65).clamp(48.0, 180.0),
    ];
    let target = [
        STAGE_ORIGIN[0] as f32 + 0.5,
        STAGE_ORIGIN[1] as f32 + 0.5,
        STAGE_ORIGIN[2] as f32 + (h * 0.35).clamp(8.0, 110.0),
    ];
    crate::camera_looking_at(eye, target)
}

/// Builds per-resident-chunk carve ops covering inclusive box `[lo, hi]` strictly above grass
/// (`z >= 1`) so both plinths (`z = 1..=3`) and specimen voxels (`z >= 4`) clear cleanly.
fn clear_box_ops(world: &World, [mut lo, hi]: [[i32; 3]; 2]) -> Vec<EditOp> {
    lo[2] = lo[2].max(1);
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

/// Splits a prefab stamp into per-resident-chunk local `region` slices so large plinths or
/// giant trees never exceed `WorldLimits::edit_axis_max` or fail on un-resident chunks.
fn chunk_clipped_regions(
    world: &World,
    prefab: &Prefab,
    origin: [i32; 3],
    region: Option<([i32; 3], [i32; 3])>,
) -> Vec<([i32; 3], [i32; 3])> {
    let sz = prefab.size().map(|v| v as i32);
    if sz.iter().any(|&v| v <= 0) {
        return Vec::new();
    }
    let (rlo, rhi) = region.unwrap_or(([0, 0, 0], [sz[0] - 1, sz[1] - 1, sz[2] - 1]));
    if (0..3).any(|k| rlo[k] > rhi[k]) {
        return Vec::new();
    }
    let wlo = [0, 1, 2].map(|k| origin[k] + rlo[k]);
    let whi = [0, 1, 2].map(|k| origin[k] + rhi[k]);
    let clo = wlo.map(|v| v.div_euclid(CHUNK_EDGE));
    let chi = whi.map(|v| v.div_euclid(CHUNK_EDGE));
    let mut out = Vec::new();
    for cz in clo[2]..=chi[2] {
        for cy in clo[1]..=chi[1] {
            for cx in clo[0]..=chi[0] {
                if world.store().get(ChunkCoord([cx, cy, cz])).is_none() {
                    continue;
                }
                let b0 = [cx * CHUNK_EDGE, cy * CHUNK_EDGE, cz * CHUNK_EDGE];
                let b1 = b0.map(|v| v + CHUNK_EDGE - 1);
                let slo = [0, 1, 2].map(|k| wlo[k].max(b0[k]) - origin[k]);
                let shi = [0, 1, 2].map(|k| whi[k].min(b1[k]) - origin[k]);
                if (0..3).all(|k| slo[k] <= shi[k]) {
                    out.push((slo, shi));
                }
            }
        }
    }
    out
}

struct StagePlinthGround {
    center: [i32; 2],
    top_z: i32,
    half_w: i32,
}

impl WorldSource for StagePlinthGround {
    fn direct_column(&self) -> bool {
        true
    }

    fn chunk(&self, _coord: ChunkCoord, out: &mut svet_world::layout::Chunk) {
        *out = svet_world::layout::Chunk::uniform(svet_world::AIR);
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        let on_plinth = (xy[0] - self.center[0]).abs() <= self.half_w
            && (xy[1] - self.center[1]).abs() <= self.half_w;
        let top = if on_plinth { self.top_z } else { 0 };
        for (dst, zz) in out.iter_mut().zip(z) {
            *dst = if zz <= top { 1 } else { svet_world::AIR };
        }
    }
}

type StageStamp = (Prefab, [i32; 3], Option<([i32; 3], [i32; 3])>);

/// Converts a regrown [`SpecimenResult`] into `(stamps, world_aabb)` clipped strictly above the
/// plinth top (`z >= anchor_world[2] + 1`).
fn build_stage_stamps_at(
    res: &SpecimenResult,
    anchor_world: [i32; 3],
    half_w: i32,
) -> (Vec<StageStamp>, [[i32; 3]; 2]) {
    let origin = [0, 1, 2].map(|k| anchor_world[k] - res.anchor[k]);
    let sz = res.prefab.size().map(|v| v as i32);
    let min_local_z = (anchor_world[2] + 1 - origin[2]).max(0);
    let mut lo = [
        origin[0],
        origin[1],
        (origin[2] + min_local_z).max(anchor_world[2] + 1),
    ];
    let mut hi = [
        origin[0] + sz[0] - 1,
        origin[1] + sz[1] - 1,
        (origin[2] + sz[2] - 1).max(anchor_world[2] + 1),
    ];
    let mut stamps = Vec::with_capacity(2);
    if min_local_z < sz[2] {
        let region = Some(([0, 0, min_local_z], [sz[0] - 1, sz[1] - 1, sz[2] - 1]));
        stamps.push((res.prefab.clone(), origin, region));
    }
    if let Some(drape) = &res.item.drape {
        let ground = StagePlinthGround {
            center: [anchor_world[0], anchor_world[1]],
            top_z: anchor_world[2],
            half_w,
        };
        let mut reader = ColumnReader::new(&ground);
        let laid = lay(
            drape,
            VoxelCoord(anchor_world),
            Rot::IDENTITY,
            &mut reader,
            &|m| m != svet_world::AIR,
        );
        let mut voxels = Vec::new();
        laid.voxels(drape.material, &mut voxels);
        voxels.retain(|&(v, _)| v[2] > anchor_world[2]);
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

/// Studio residency for `--source specimens` when `--residency` is unset (`~153.6 m`
/// full-detail studio radius without 10 km far-field overhead, keeping the isolated stage
/// plinth, 7-stage lifecycle row, and long low-sun shadow rays completely inside `Tier::Full`).
pub const STUDIO_RESIDENCY: Residency = Residency {
    r_full: 24,
    r_lod: 28,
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
        None => crate::camera_looking_at(center([0, -370, 95]), center([0, -180, 71])),
    }
}

/// Builds the streamed plinth-studio world and `Streamer` for `--source specimens`.
/// `--shot stage` (the default) constructs an isolated single-specimen plinth inside `Tier::Full`
/// with zero distant gallery shadows; `--shot trees|conifers|palms|all` constructs the full
/// multi-plinth showcase gallery.
pub(crate) fn world(args: &Args) -> Result<(VoxelCoord, Pending), String> {
    let table = world_table(args, &materials(args)?);
    let palette = palette_from_table(&table);
    let source = if args.specimens_shot == "stage" {
        SpecimensSource::new_stage(args.seed, palette)
    } else {
        SpecimensSource::new_gallery(args.seed, palette)
    };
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
