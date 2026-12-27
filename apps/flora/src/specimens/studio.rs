//! Plinth-grid studio [`SpecimensSource`] displaying labeled broadleaves, conifers, palms,
//! corals, undergrowth, boulders, driftwood, fungi and the live-editable `stage` plinth
//! (`--source specimens`; ADR-0141, Plan 0199, Plan 0200).

use std::sync::Arc;

use svet_world::decorate::Halo;
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Item, Plant, PlantedSource, Planting};
use svet_world::prefab::Rot;
use svet_world::{BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, VoxelCoord, WorldSource};

use crate::FloraPalette;
use crate::habit::Habit;
use crate::specimens::{STAGE_ORIGIN, grow_specimen, preset_by_id};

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
                if z == 3 && dy > -p.half_w && dy <= -p.half_w + 5 {
                    let row = (p.half_w + dy - 1) as usize;
                    let bytes = p.tag.as_bytes();
                    let total_w = (bytes.len() as i32) * 4 - 1;
                    let lx = dx + total_w / 2;
                    if lx >= 0 && lx < total_w && (lx % 4) < 3 {
                        let ch = bytes[(lx / 4) as usize];
                        let col = (lx % 4) as u8;
                        let bits = glyph_3x5(ch)[4 - row];
                        if (bits >> (2 - col)) & 1 == 1 {
                            return self.ink;
                        }
                    }
                }
                return self.plinth;
            }
        }
        svet_world::AIR
    }
}

impl WorldSource for StudioFloor {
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
        if lo[2] >= i64::from(4 * e) {
            return ClipFill::Uniform(svet_world::AIR);
        }
        if lo[2] + i64::from(64 * e) <= 0 {
            return ClipFill::Uniform(self.plinth);
        }
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot).map(|v| v * BRICK_EDGE);
            let brick = Brick::from_fn(|l| {
                let wz = (lo[2] + i64::from((b[2] + l[2]) * e)) as i32;
                if wz < 0 {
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

/// Plinth-grid studio [`WorldSource`] displaying labeled broadleaves, conifers, palms, corals,
/// undergrowth, boulders, driftwood, fungi and the live-editable `stage` plinth.
#[derive(Clone, Debug)]
pub struct SpecimensSource {
    planted: PlantedSource<StudioFloor, FixedPlanting>,
    /// Material palette for growing specimens on this source.
    pub palette: FloraPalette,
}

impl SpecimensSource {
    /// Builds the full labeled plinth studio for `seed` and `palette`.
    pub fn new(seed: u64, palette: FloraPalette) -> Self {
        let mut builder = GalleryBuilder::new(seed, palette);
        builder.place_trees_and_palms();
        builder.place_undergrowth_rocks_and_fungi();
        builder.place(
            "oak",
            Habit::Natural,
            STAGE_ORIGIN[0],
            STAGE_ORIGIN[1],
            44,
            "STAGE",
        );

        let floor = StudioFloor {
            ground: palette.studio_ground,
            plinth: palette.plinth_stone,
            ink: palette.label_ink,
            plinths: builder.plinths.into(),
        };
        let planted = PlantedSource::new(
            floor,
            FixedPlanting {
                items: builder.items,
                plants: builder.plants,
            },
        );
        Self { planted, palette }
    }

    /// Number of plinth specimens placed across all galleries (including the stage plinth).
    pub fn specimen_count(&self) -> usize {
        self.planted.planting().items().len()
    }
}

struct GalleryBuilder {
    seed: u64,
    palette: FloraPalette,
    items: Vec<Item>,
    plants: Vec<Plant>,
    plinths: Vec<Plinth>,
}

impl GalleryBuilder {
    fn new(seed: u64, palette: FloraPalette) -> Self {
        Self {
            seed,
            palette,
            items: Vec::new(),
            plants: Vec::new(),
            plinths: Vec::new(),
        }
    }

    fn place(&mut self, id: &str, habit: Habit, cx: i32, cy: i32, half_w: i32, tag: &'static str) {
        let Some(preset) = preset_by_id(id) else {
            return;
        };
        let mut params = preset.defaults;
        params.seed = self.seed;
        params.habit = habit;
        if let Some(res) = grow_specimen(id, params, &self.palette) {
            let idx = self.items.len() as u32;
            self.items.push(res.item);
            self.plants.push(Plant {
                item: idx,
                at: VoxelCoord([cx, cy, 3]),
                rot: Rot::IDENTITY,
                remap: 0,
            });
            self.plinths.push(Plinth {
                center: [cx, cy],
                half_w,
                tag,
            });
        }
    }

    fn place_trees_and_palms(&mut self) {
        for (i, id) in ["oak", "beech", "birch", "willow", "poplar"]
            .into_iter()
            .enumerate()
        {
            let tag = preset_by_id(id).map_or("TREE", |p| p.plinth_tag);
            self.place(id, Habit::Natural, (i as i32 - 2) * 140, 30, 38, tag);
        }
        for (i, (h, tag)) in [
            (Habit::Natural, "NATURAL"),
            (Habit::Sapling, "SAPLING"),
            (Habit::Ancient, "ANCIENT"),
            (Habit::Windswept, "WIND"),
            (Habit::DeadSnag, "SNAG"),
            (Habit::StormBroken, "BROKEN"),
            (Habit::Uprooted, "UPROOT"),
        ]
        .into_iter()
        .enumerate()
        {
            self.place("oak", h, (i as i32 - 3) * 140, 170, 38, tag);
        }

        for (i, id) in [
            "spruce",
            "blue-spruce",
            "scots-pine",
            "lodgepole-pine",
            "scrub-pine",
            "pinyon",
        ]
        .into_iter()
        .enumerate()
        {
            let tag = preset_by_id(id).map_or("CONIFER", |p| p.plinth_tag);
            self.place(id, Habit::Natural, (i as i32 - 2) * 120, 420, 34, tag);
        }
        for (i, (h, tag)) in [
            (Habit::Sapling, "SAPLING"),
            (Habit::Ancient, "ANCIENT"),
            (Habit::Windswept, "WIND"),
            (Habit::DeadSnag, "SNAG"),
            (Habit::StormBroken, "BROKEN"),
            (Habit::Uprooted, "UPROOT"),
        ]
        .into_iter()
        .enumerate()
        {
            self.place("spruce", h, (i as i32 - 2) * 120, 560, 34, tag);
        }

        for (i, (h, tag)) in [
            (Habit::Natural, "PALM"),
            (Habit::Sapling, "YOUNG"),
            (Habit::Windswept, "WIND"),
            (Habit::DeadSnag, "SNAG"),
            (Habit::Uprooted, "FALLEN"),
        ]
        .into_iter()
        .enumerate()
        {
            self.place("coconut-palm", h, (i as i32 - 2) * 130, 820, 36, tag);
        }
        for (i, id) in [
            "littoral-scrub",
            "table-coral",
            "staghorn-coral",
            "brain-coral",
            "barrel-sponge",
        ]
        .into_iter()
        .enumerate()
        {
            let tag = preset_by_id(id).map_or("CORAL", |p| p.plinth_tag);
            self.place(id, Habit::Natural, (i as i32 - 2) * 90, 940, 26, tag);
        }
    }

    fn place_undergrowth_rocks_and_fungi(&mut self) {
        for (i, id) in [
            "woody-bush",
            "woodland-fern",
            "sedge-tussock",
            "alpine-cushion",
        ]
        .into_iter()
        .enumerate()
        {
            let tag = preset_by_id(id).map_or("PLANT", |p| p.plinth_tag);
            self.place(id, Habit::Natural, (i as i32 - 1) * 76 - 38, 1220, 26, tag);
        }

        for (i, id) in [
            "erratic-boulder",
            "mossy-boulder",
            "stratified-outcrop",
            "talus-scree",
            "shore-boulder",
        ]
        .into_iter()
        .enumerate()
        {
            let tag = preset_by_id(id).map_or("ROCK", |p| p.plinth_tag);
            self.place(id, Habit::Natural, (i as i32 - 2) * 86, 1520, 30, tag);
        }
        for (i, id) in ["driftwood-log", "driftwood-root"].into_iter().enumerate() {
            let tag = preset_by_id(id).map_or("DRIFT", |p| p.plinth_tag);
            self.place(id, Habit::Natural, (i as i32 * 2 - 1) * 58, 1620, 34, tag);
        }

        for (i, id) in ["toadstool", "shelf-bracket", "coral-club", "goblet-cup"]
            .into_iter()
            .enumerate()
        {
            let tag = preset_by_id(id).map_or("FUNGUS", |p| p.plinth_tag);
            self.place(id, Habit::Natural, (i as i32 - 1) * 78 - 39, 1920, 26, tag);
        }
        self.place("giant-mushroom", Habit::Natural, 0, 2090, 56, "GIANT MSH");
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
        self.planted.coarse_chunk(at, rule, out)
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        self.planted.coarse_halo(at, rule, out)
    }
}
