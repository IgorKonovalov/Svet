//! Studio floor, coarse-mip plinth slabs, isolated single-specimen stage and multi-plinth
//! gallery [`SpecimensSource`] (`--source specimens`; ADR-0141, Plan 0199 Phase 5, Plan 0200).
//!
//! Pure integer / fixed-point math (`0` floats, `0` `HashMap`).

use std::ops::Range;
use std::sync::Arc;

use svet_world::decorate::Halo;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Item, Plant, PlantedSource, Planting};
use svet_world::prefab::Rot;
use svet_world::{BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, Prefab, VoxelCoord, WorldSource};

use super::catalog::{grow_specimen, preset_by_id};
use super::{STAGE_ORIGIN, STAGE_PLINTH_HALF};
use crate::FloraPalette;
use crate::habit::Habit;

/// Canonical 7-stage lifecycle comparison row order (`Sapling` through `Uprooted`).
pub const LIFECYCLE_STAGES: [(Habit, &str); 7] = [
    (Habit::Sapling, "SAPLING"),
    (Habit::Natural, "NATURAL"),
    (Habit::Ancient, "ANCIENT"),
    (Habit::Windswept, "WIND"),
    (Habit::DeadSnag, "SNAG"),
    (Habit::StormBroken, "BROKEN"),
    (Habit::Uprooted, "UPROOT"),
];

/// Computes the minimum plinth half-width covering `item`'s full horizontal footprint (prefab +
/// drape) with an 8-voxel stone apron margin, clamped to `>= min_half`.
pub fn specimen_plinth_half(item: &Item, min_half: i32) -> i32 {
    (item.reach() + 8).max(min_half)
}

/// 3x5 bitmap font rows (MSB = left pixel, 3 bits per row) for plinth front-apron labels.
fn glyph_3x5(ch: u8) -> [u8; 5] {
    match ch.to_ascii_uppercase() {
        b'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        b'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        b'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        b'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        b'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        b'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        b'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        b'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        b'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        b'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        b'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        b'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        b'M' => [0b101, 0b111, 0b101, 0b101, 0b101],
        b'N' => [0b111, 0b101, 0b101, 0b101, 0b101],
        b'O' => [0b111, 0b101, 0b101, 0b101, 0b111],
        b'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        b'Q' => [0b010, 0b101, 0b101, 0b111, 0b001],
        b'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        b'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        b'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        b'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        b'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        b'W' => [0b101, 0b101, 0b101, 0b111, 0b101],
        b'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        b'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        b'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        b'-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        _ => [0; 5],
    }
}

#[inline]
fn plinth_apron_ink(dx: i32, dy: i32, z: i32, half_w: i32, tag: &str) -> bool {
    if z == 3 && dy > -half_w && dy <= -half_w + 5 {
        let row = (half_w + dy - 1) as usize;
        let bytes = tag.as_bytes();
        let total_w = (bytes.len() as i32) * 4 - 1;
        let lx = dx + total_w / 2;
        if lx >= 0 && lx < total_w && (lx % 4) < 3 {
            let ch = bytes[(lx / 4) as usize];
            let col = (lx % 4) as u8;
            let bits = glyph_3x5(ch)[4 - row];
            return (bits >> (2 - col)) & 1 == 1;
        }
    }
    false
}

/// Builds a labeled raised stone plinth [`Prefab`] (`z = 1..=3`) centered at `center` with
/// half-width `half_w`, returning `(prefab, world_origin)` ready for `WorldWriter` stamping.
pub fn build_plinth_prefab(
    center: [i32; 2],
    half_w: i32,
    tag: &str,
    palette: &FloraPalette,
) -> (Prefab, [i32; 3]) {
    let hw = half_w.clamp(12, 220);
    let side = (2 * hw + 1) as u32;
    let prefab = Prefab::from_fn([side, side, 3], |l| {
        let dx = l[0] as i32 - hw;
        let dy = l[1] as i32 - hw;
        let wz = l[2] as i32 + 1;
        if plinth_apron_ink(dx, dy, wz, hw, tag) {
            Some(palette.label_ink)
        } else {
            Some(palette.plinth_stone)
        }
    });
    (prefab, [center[0] - hw, center[1] - hw, 1])
}

/// One labeled stone plinth in the studio floor.
#[derive(Clone, Debug)]
struct Plinth {
    center: [i32; 2],
    half_w: i32,
    tag: &'static str,
}

/// Base studio floor + raised stone plinths with inlaid 3x5 voxel tags on each plinth's front apron.
#[derive(Clone, Debug)]
struct StudioFloor {
    ground: MaterialId,
    plinth: MaterialId,
    ink: MaterialId,
    plinths: Arc<[Plinth]>,
}

impl StudioFloor {
    fn sample(&self, x: i32, y: i32, z: i32) -> MaterialId {
        if z < 0 {
            return self.plinth;
        }
        if z == 0 {
            return self.ground;
        }
        if z > 3 {
            return svet_world::AIR;
        }
        for p in self.plinths.iter() {
            let dx = x - p.center[0];
            let dy = y - p.center[1];
            if dx.abs() <= p.half_w && dy.abs() <= p.half_w {
                if plinth_apron_ink(dx, dy, z, p.half_w, p.tag) {
                    return self.ink;
                }
                return self.plinth;
            }
        }
        svet_world::AIR
    }

    fn plinth_at_xy(&self, x: i32, y: i32) -> Option<&Plinth> {
        self.plinths
            .iter()
            .find(|p| (x - p.center[0]).abs() <= p.half_w && (y - p.center[1]).abs() <= p.half_w)
    }
}

impl WorldSource for StudioFloor {
    fn direct_column(&self) -> bool {
        true
    }

    fn column(&self, xy: [i32; 2], z: Range<i32>, out: &mut [MaterialId]) {
        let on = self.plinth_at_xy(xy[0], xy[1]);
        for (dst, zz) in out.iter_mut().zip(z) {
            *dst = if zz < 0 {
                self.plinth
            } else if zz == 0 {
                self.ground
            } else if zz <= 3 {
                match on {
                    Some(p) => {
                        if plinth_apron_ink(
                            xy[0] - p.center[0],
                            xy[1] - p.center[1],
                            zz,
                            p.half_w,
                            p.tag,
                        ) {
                            self.ink
                        } else {
                            self.plinth
                        }
                    }
                    None => svet_world::AIR,
                }
            } else {
                svet_world::AIR
            };
        }
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.0.map(|c| c * CHUNK_EDGE);
        if base[2] >= CHUNK_EDGE {
            *out = Chunk::uniform(svet_world::AIR);
            return;
        }
        if base[2] + CHUNK_EDGE <= 0 {
            *out = Chunk::uniform(self.plinth);
            return;
        }
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot).map(|v| v * BRICK_EDGE);
            let brick = Brick::from_fn(|l| {
                self.sample(
                    base[0] + b[0] + l[0],
                    base[1] + b[1] + l[1],
                    base[2] + b[2] + l[2],
                )
            });
            out.set_brick(slot, brick);
        }
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let lo = at.min_voxel();
        let e = at.cell_edge();
        let span = i64::from(CHUNK_EDGE) * i64::from(e);
        // Plinth slabs sit at `z = 1..=3`: anything strictly above `z = 3` is pure air.
        if lo[2] >= 4 {
            return ClipFill::Uniform(svet_world::AIR);
        }
        if lo[2] + span <= 0 {
            return ClipFill::Uniform(self.plinth);
        }
        let x0 = lo[0];
        let x1 = lo[0] + span - 1;
        let y0 = lo[1];
        let y1 = lo[1] + span - 1;
        let active: Vec<&Plinth> = self
            .plinths
            .iter()
            .filter(|p| {
                i64::from(p.center[0] + p.half_w) >= x0
                    && i64::from(p.center[0] - p.half_w) <= x1
                    && i64::from(p.center[1] + p.half_w) >= y0
                    && i64::from(p.center[1] - p.half_w) <= y1
            })
            .collect();

        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot).map(|v| v * BRICK_EDGE);
            let brick = Brick::from_fn(|l| {
                let wz = lo[2] + i64::from((b[2] + l[2]) * e);
                if wz < 0 {
                    return self.plinth;
                }
                if wz >= 4 {
                    return svet_world::AIR;
                }
                let wx = lo[0] + i64::from((b[0] + l[0]) * e);
                let wy = lo[1] + i64::from((b[1] + l[1]) * e);
                let e64 = i64::from(e);
                let on_plinth = active.iter().any(|p| {
                    wx + e64 > i64::from(p.center[0] - p.half_w)
                        && wx <= i64::from(p.center[0] + p.half_w)
                        && wy + e64 > i64::from(p.center[1] - p.half_w)
                        && wy <= i64::from(p.center[1] + p.half_w)
                });
                if on_plinth {
                    self.plinth
                } else if wz == 0 {
                    self.ground
                } else {
                    svet_world::AIR
                }
            });
            out.set_brick(slot, brick);
        }
        ClipFill::Cells
    }
}

#[derive(Clone, Debug)]
struct FixedPlanting {
    items: Vec<Item>,
    plants: Vec<Plant>,
}

impl Planting for FixedPlanting {
    fn items(&self) -> &[Item] {
        &self.items
    }

    fn plants_near(&self, xy_min: [i32; 2], xy_max: [i32; 2], out: &mut Vec<Plant>) {
        for &p in &self.plants {
            let r = self.items[p.item as usize].reach() + 4;
            if p.at.0[0] + r >= xy_min[0]
                && p.at.0[0] - r < xy_max[0]
                && p.at.0[1] + r >= xy_min[1]
                && p.at.0[1] - r < xy_max[1]
            {
                out.push(p);
            }
        }
    }
}

/// Plinth studio [`WorldSource`] supporting both an isolated single-specimen stage
/// ([`Self::new_stage`], default for `--source specimens --shot stage`) and the full multi-plinth
/// gallery ([`Self::new_gallery`] / [`Self::new`];
/// `--shot trees|conifers|palms|undergrowth|rocks|fungi|all`, ADR-0141).
#[derive(Clone, Debug)]
pub struct SpecimensSource {
    planted: PlantedSource<StudioFloor, FixedPlanting>,
    /// True for [`Self::new_stage`]: `coarse_chunk` / `coarse_halo` emit only [`StudioFloor`]
    /// (`0` static `FarCopy` tree voxels in `L1..L3`) so live `L0` specimen restamps never clash
    /// with a stale `L1` ghost shadow.
    stage: bool,
    /// Material palette for growing specimens on this source.
    pub palette: FloraPalette,
}

/// Places a horizontal row of specimens centered at `x = 0`, sizing every plinth dynamically
/// to `>= reach + 8`, leaving a `gap`-voxel grass aisle between adjacent plinths, and placing
/// the row center at `y_cursor + max_half_w` so consecutive rows never overlap; returns the new
/// `y_cursor` past the row's north edge (`row_y + max_half_w + row_gap`).
#[allow(
    clippy::too_many_arguments,
    reason = "gallery row placer takes entries, layout cursors, seed, palette and output tables"
)]
fn place_row(
    entries: &[(&str, Habit, &'static str)],
    y_cursor: i32,
    min_half: i32,
    gap: i32,
    row_gap: i32,
    seed: u64,
    palette: &FloraPalette,
    items: &mut Vec<Item>,
    plants: &mut Vec<Plant>,
    plinths: &mut Vec<Plinth>,
) -> i32 {
    let mut grown: Vec<(Item, i32, &'static str)> = Vec::with_capacity(entries.len());
    for &(id, habit, tag) in entries {
        let Some(preset) = preset_by_id(id) else {
            continue;
        };
        let mut params = preset.defaults;
        params.seed = seed;
        params.habit = habit;
        if let Some(res) = grow_specimen(id, params, palette) {
            let half_w = specimen_plinth_half(&res.item, min_half);
            grown.push((res.item, half_w, tag));
        }
    }
    if grown.is_empty() {
        return y_cursor;
    }
    let max_hw = grown.iter().map(|(_, hw, _)| *hw).max().unwrap_or(min_half);
    let row_y = y_cursor + max_hw;
    let total_w: i32 = grown.iter().map(|(_, hw, _)| 2 * hw).sum::<i32>()
        + gap * (grown.len().saturating_sub(1) as i32);
    let mut cursor = -total_w / 2;
    for (item, half_w, tag) in grown {
        let cx = cursor + half_w;
        let idx = items.len() as u32;
        items.push(item);
        plants.push(Plant {
            item: idx,
            at: VoxelCoord([cx, row_y, 3]),
            rot: Rot::IDENTITY,
            remap: 0,
        });
        plinths.push(Plinth {
            center: [cx, row_y],
            half_w,
            tag,
        });
        cursor += 2 * half_w + gap;
    }
    row_y + max_hw + row_gap
}

type GalleryRowSpec = (Vec<(&'static str, Habit, &'static str)>, i32, i32, i32);

fn gallery_rows() -> Vec<GalleryRowSpec> {
    let species_entries = |ids: &[&'static str], fallback: &'static str| {
        ids.iter()
            .map(|&id| {
                let tag = preset_by_id(id).map_or(fallback, |p| p.plinth_tag);
                (id, Habit::Natural, tag)
            })
            .collect::<Vec<_>>()
    };
    vec![
        (
            species_entries(&["oak", "beech", "birch", "willow", "poplar"], "TREE"),
            40,
            24,
            32,
        ),
        (
            LIFECYCLE_STAGES
                .into_iter()
                .map(|(h, tag)| ("oak", h, tag))
                .collect(),
            40,
            24,
            48,
        ),
        (
            species_entries(
                &[
                    "spruce",
                    "blue-spruce",
                    "scots-pine",
                    "lodgepole-pine",
                    "scrub-pine",
                    "pinyon",
                ],
                "CONIFER",
            ),
            36,
            24,
            32,
        ),
        (
            LIFECYCLE_STAGES
                .into_iter()
                .filter(|&(h, _)| h != Habit::Natural)
                .map(|(h, tag)| ("spruce", h, tag))
                .collect(),
            36,
            24,
            48,
        ),
        (
            vec![
                ("coconut-palm", Habit::Natural, "PALM"),
                ("coconut-palm", Habit::Sapling, "YOUNG"),
                ("coconut-palm", Habit::Windswept, "WIND"),
                ("coconut-palm", Habit::DeadSnag, "SNAG"),
                ("coconut-palm", Habit::Uprooted, "FALLEN"),
            ],
            40,
            24,
            32,
        ),
        (
            species_entries(
                &[
                    "littoral-scrub",
                    "table-coral",
                    "staghorn-coral",
                    "brain-coral",
                    "barrel-sponge",
                ],
                "CORAL",
            ),
            28,
            20,
            32,
        ),
        (
            species_entries(
                &[
                    "woody-bush",
                    "woodland-fern",
                    "sedge-tussock",
                    "alpine-cushion",
                ],
                "PLANT",
            ),
            26,
            20,
            32,
        ),
        (
            species_entries(
                &[
                    "erratic-boulder",
                    "mossy-boulder",
                    "stratified-outcrop",
                    "talus-scree",
                    "shore-boulder",
                ],
                "ROCK",
            ),
            30,
            20,
            32,
        ),
        (
            species_entries(&["driftwood-log", "driftwood-root"], "DRIFT"),
            34,
            20,
            40,
        ),
        (
            species_entries(
                &["toadstool", "shelf-bracket", "coral-club", "goblet-cup"],
                "FUNGUS",
            ),
            26,
            20,
            32,
        ),
        (
            vec![("giant-mushroom", Habit::Natural, "GIANT MSH")],
            56,
            24,
            40,
        ),
    ]
}

impl SpecimensSource {
    /// Builds an isolated single-specimen stage centered on `STAGE_ORIGIN` (`0` distant gallery
    /// rows casting coarse shadows; default for `--source specimens --shot stage`).
    pub fn new_stage(seed: u64, palette: FloraPalette) -> Self {
        let mut items = Vec::with_capacity(1);
        let mut plants = Vec::with_capacity(1);
        let mut plinths = Vec::with_capacity(1);

        if let Some(preset) = preset_by_id("oak") {
            let mut params = preset.defaults;
            params.seed = seed;
            if let Some(res) = grow_specimen(preset.id, params, &palette) {
                let half_w = specimen_plinth_half(&res.item, STAGE_PLINTH_HALF);
                items.push(res.item);
                plants.push(Plant {
                    item: 0,
                    at: VoxelCoord(STAGE_ORIGIN),
                    rot: Rot::IDENTITY,
                    remap: 0,
                });
                plinths.push(Plinth {
                    center: [STAGE_ORIGIN[0], STAGE_ORIGIN[1]],
                    half_w,
                    tag: preset.plinth_tag,
                });
            }
        }

        let floor = StudioFloor {
            ground: palette.studio_ground,
            plinth: palette.plinth_stone,
            ink: palette.label_ink,
            plinths: plinths.into(),
        };
        let planted = PlantedSource::new(floor, FixedPlanting { items, plants });
        Self {
            planted,
            stage: true,
            palette,
        }
    }

    /// Builds the full labeled multi-plinth showcase studio
    /// (`--shot trees|conifers|palms|undergrowth|rocks|fungi|all`) with dynamically sized
    /// non-overlapping plinths (`half_w >= reach + 8`) and coarse-mip plinth rendering.
    pub fn new(seed: u64, palette: FloraPalette) -> Self {
        Self::new_gallery(seed, palette)
    }

    /// Alias for [`Self::new`]: builds the full multi-plinth showcase gallery plus the isolated
    /// `stage` plinth at `STAGE_ORIGIN`.
    pub fn new_gallery(seed: u64, palette: FloraPalette) -> Self {
        let mut items = Vec::new();
        let mut plants = Vec::new();
        let mut plinths = Vec::new();

        // Start gallery rows well north of `STAGE_ORIGIN` (`y = -180`) so no plinth overlaps.
        let mut y_cursor = 0i32;
        for (entries, min_half, gap, row_gap) in gallery_rows() {
            y_cursor = place_row(
                &entries,
                y_cursor,
                min_half,
                gap,
                row_gap,
                seed,
                &palette,
                &mut items,
                &mut plants,
                &mut plinths,
            );
        }

        // Live stage plinth at `STAGE_ORIGIN` (`y = -180`) well south of gallery row 1 (`y >= 0`).
        if let Some(preset) = preset_by_id("oak") {
            let mut params = preset.defaults;
            params.seed = seed;
            if let Some(res) = grow_specimen(preset.id, params, &palette) {
                let half_w = specimen_plinth_half(&res.item, STAGE_PLINTH_HALF);
                let idx = items.len() as u32;
                items.push(res.item);
                plants.push(Plant {
                    item: idx,
                    at: VoxelCoord(STAGE_ORIGIN),
                    rot: Rot::IDENTITY,
                    remap: 0,
                });
                plinths.push(Plinth {
                    center: [STAGE_ORIGIN[0], STAGE_ORIGIN[1]],
                    half_w,
                    tag: "STAGE",
                });
            }
        }

        let floor = StudioFloor {
            ground: palette.studio_ground,
            plinth: palette.plinth_stone,
            ink: palette.label_ink,
            plinths: plinths.into(),
        };
        let planted = PlantedSource::new(floor, FixedPlanting { items, plants });
        Self {
            planted,
            stage: false,
            palette,
        }
    }

    /// Number of plinth specimens placed in this studio world.
    pub fn specimen_count(&self) -> usize {
        self.planted.planting().items().len()
    }

    /// Plinth `(center_xy, half_w)` descriptors in this studio world (for tests/inspection).
    pub fn plinth_bounds(&self) -> Vec<([i32; 2], i32)> {
        self.planted
            .inner()
            .plinths
            .iter()
            .map(|p| (p.center, p.half_w))
            .collect()
    }
}

impl WorldSource for SpecimensSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.planted.chunk(coord, out);
    }

    fn halo(&self, out: &mut Halo) {
        self.planted.halo(out);
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        if self.stage {
            self.planted.inner().coarse_chunk(at, rule, out)
        } else {
            self.planted.coarse_chunk(at, rule, out)
        }
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        if self.stage {
            self.planted.inner().coarse_halo(at, rule, out)
        } else {
            self.planted.coarse_halo(at, rule, out)
        }
    }
}
