//! The outdoor testbed: integer hills of grass over soil over rock, caverns from the cave's
//! noise deep under them, and a tunnel from a hillside mouth down to a roofed chamber. Every
//! value is an integer function of the seed and the voxel coordinate, so chunks generate in
//! any order on any thread with identical bytes. The engine sees voxels and materials only.
//!
//! The surface height of column `(x, y)` is `BASE_Z + (A1 n9 + A2 n7 + A3 n5) >> SHIFT`, `nk`
//! the value noise of cell `2^k` at `(x, y, 0)`: hills of about +-20 m. The top voxel is
//! [`GRASS`], the [`SOIL_DEPTH`] below it [`SOIL`], then rock; the cave's density carves
//! caverns only more than [`CAVE_DEPTH`] voxels under the surface, and none within
//! [`CHAMBER_CLEAR`] voxels in xy of the chamber's column or [`TUNNEL_CLEAR`] of the tunnel's
//! axis, so no cavern opens the roof or a second way in. The tunnel is a capsule of radius
//! [`TUNNEL_RADIUS`] from the surface at [`MOUTH`] to the chamber's centre, [`CHAMBER_RUN`]
//! voxels along +x and [`CHAMBER_DEPTH`] under the surface there, a slope of about 1 in 4.

pub mod vines;

use svet_world::hash::ValueNoise;
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, VoxelCoord, WorldSource, decorate::Halo,
    layout::BRICK_VOXELS, layout::Brick, layout::CHUNK_BRICKS, layout::Chunk,
    layout::brick_of_slot, layout::index_in_brick, lod::ClipCoord, lod::ClipFill, lod::MipRule,
    regions::Regions,
};

use crate::brick_halo::{brick_cover, fill_from_bricks, fill_from_voxels};
use crate::cave::{CaveSource, ROCK};

/// The surface's mean height in voxels.
pub const BASE_Z: i32 = 512;
/// The amplitudes of the cell-512, cell-128 and cell-32 octaves before the shift.
const AMPLITUDE: [i64; 3] = [140, 50, 10];
const SHIFT: u32 = 15;
/// The voxels between the lowest and the highest surface the hills reach: every octave at its
/// amplitude both ways, a noise sample within 2^15.
pub const TOP_SPAN: i32 = 2 * (AMPLITUDE[0] + AMPLITUDE[1] + AMPLITUDE[2]) as i32;
/// The outdoor rows, appended after the cave's ([`crate::outdoor_materials`]).
pub const GRASS: MaterialId = 5;
pub const SOIL: MaterialId = 6;
/// The trees' rows ([`crate::trees`]), appended after the soil.
pub const BARK: MaterialId = 7;
pub const LEAF: MaterialId = 8;
/// The trees' other leaf rows, after the first: a yellower and a bluer green.
pub const LEAF_2: MaterialId = 9;
pub const LEAF_3: MaterialId = 10;
/// The leaf rows a tree variant picks from ([`crate::trees::leaf_row`]).
pub const LEAF_ROWS: [MaterialId; 3] = [LEAF, LEAF_2, LEAF_3];

/// The tall and giant species' palettes ([`crate::trees::species`]): three leaf rows each,
/// appended after [`LEAF_3`] in this order, then their bark rows.
pub const TALL_BROAD_LEAVES: [MaterialId; 3] = [11, 12, 13];
pub const TALL_CONIFER_LEAVES: [MaterialId; 3] = [14, 15, 16];
pub const COLUMNAR_LEAVES: [MaterialId; 3] = [17, 18, 19];
pub const GIANT_BROAD_LEAVES: [MaterialId; 3] = [20, 21, 22];
pub const GIANT_CONIFER_LEAVES: [MaterialId; 3] = [23, 24, 25];
/// A dark bark (the tall conifer), a pale one (the columnar tree), a grey one (the giant
/// broadleaf) and a red-brown one (the giant conifer).
pub const BARK_DARK: MaterialId = 26;
pub const BARK_PALE: MaterialId = 27;
pub const BARK_GRAY: MaterialId = 28;
pub const BARK_RED: MaterialId = 29;
/// The region kinds' ground rows (`--woods biomes`, [`crate::trees::biomes`]): needle litter,
/// moss and dry grass, appended after the barks; a kind's ground takes the hills' top voxel
/// in place of [`GRASS`].
pub const NEEDLES: MaterialId = 30;
pub const MOSS: MaterialId = 31;
pub const DRY_GRASS: MaterialId = 32;
/// The open ground's flowers, one column in 64 each in a glade ([`crate::trees::biomes`]).
pub const FLOWER_YELLOW: MaterialId = 33;
pub const FLOWER_VIOLET: MaterialId = 34;
/// The region kinds' ground material ids (`NEEDLES..=FLOWER_VIOLET` plus `MYCELIUM`).
pub const GROUND_MATERIALS: [MaterialId; 6] = [
    NEEDLES,
    MOSS,
    DRY_GRASS,
    FLOWER_YELLOW,
    FLOWER_VIOLET,
    MYCELIUM,
];
/// Whether `m` is one of [`GROUND_MATERIALS`].
pub fn is_ground(m: MaterialId) -> bool {
    GROUND_MATERIALS.contains(&m)
}
/// Additional pine and broadleaf species' leaf palettes ([`crate::trees::species`]): three leaf
/// rows each, appended after [`FLOWER_VIOLET`] so every earlier id keeps its meaning.
pub const PINE_LEAVES: [MaterialId; 3] = [35, 36, 37];
pub const SLIM_PINE_LEAVES: [MaterialId; 3] = [38, 39, 40];
pub const SCRUB_PINE_LEAVES: [MaterialId; 3] = [41, 42, 43];
pub const BIRCH_LEAVES: [MaterialId; 3] = [44, 45, 46];
pub const WILLOW_LEAVES: [MaterialId; 3] = [47, 48, 49];
pub const OAK_LEAVES: [MaterialId; 3] = [50, 51, 52];
pub const BLUE_SPRUCE_LEAVES: [MaterialId; 3] = [53, 54, 55];
/// Concentric interior wood layers (Plan 0194), appended after [`BLUE_SPRUCE_LEAVES`] so
/// every earlier outdoor id keeps its meaning.
pub const SAPWOOD: MaterialId = 56;
pub const HEARTWOOD: MaterialId = 57;
pub const CONIFER_SAPWOOD: MaterialId = 58;
pub const CONIFER_HEARTWOOD: MaterialId = 59;
/// Fungal biome and woodland/giant mushroom rows (Plan 0200 Phase 3), appended after
/// [`CONIFER_HEARTWOOD`] so every earlier outdoor id keeps its meaning.
pub const MYCELIUM: MaterialId = 60;
pub const FUNGUS_CAP_VIOLET: MaterialId = 61;
pub const FUNGUS_CAP_RED: MaterialId = 62;
pub const FUNGUS_GILL: MaterialId = 63;
pub const FUNGUS_STALK: MaterialId = 64;
pub const FUNGUS_BRACKET: MaterialId = 65;
pub const FUNGUS_CORAL: MaterialId = 66;
pub const FUNGUS_GLOW: MaterialId = 67;
/// The species' palettes in [`crate::trees::species::ROWS`]'s order.
pub const SPECIES_LEAVES: [[MaterialId; 3]; 12] = [
    TALL_BROAD_LEAVES,
    TALL_CONIFER_LEAVES,
    COLUMNAR_LEAVES,
    GIANT_BROAD_LEAVES,
    GIANT_CONIFER_LEAVES,
    PINE_LEAVES,
    SLIM_PINE_LEAVES,
    SCRUB_PINE_LEAVES,
    BIRCH_LEAVES,
    WILLOW_LEAVES,
    OAK_LEAVES,
    BLUE_SPRUCE_LEAVES,
];
/// Every leaf row: [`LEAF_ROWS`], then every species palette in [`SPECIES_LEAVES`].
pub const ALL_LEAF_ROWS: [MaterialId; 39] = [
    LEAF, LEAF_2, LEAF_3, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 35, 36, 37,
    38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55,
];

/// Broadleaf rows that sprout `2.5 cm` 6-face cluster fringes (`ADR-0129`, `Plan 0174`).
pub const BROAD_LEAF_ROWS: [MaterialId; 18] = [
    LEAF, LEAF_2, LEAF_3, 11, 12, 13, 17, 18, 19, 20, 21, 22, 44, 45, 46, 50, 51, 52,
];

/// Conifer rows that sprout `2.5 cm` spiky needle fringes (`ADR-0129`, `Plan 0174`).
pub const NEEDLE_LEAF_ROWS: [MaterialId; 18] = [
    14, 15, 16, 23, 24, 25, 35, 36, 37, 38, 39, 40, 41, 42, 43, 53, 54, 55,
];

/// Willow rows that sprout drooping side tufts and weeping hanging tendrils (`Plan 0174`).
pub const WILLOW_LEAF_ROWS: [MaterialId; 3] = WILLOW_LEAVES;

/// Outdoor overhang lip materials that hang downward `2.5 cm` moss/vine strands (`Plan 0174`).
/// Excludes deep `ROCK`/`SOIL` so invisible underground cavern roofs do not burn pool slots;
/// weeping willows hang tendrils via [`WILLOW_LEAF_ROWS`].
pub const VINE_HOST_ROWS: [MaterialId; 1] = [MOSS];

/// Whether `m` is one of [`ALL_LEAF_ROWS`].
pub fn is_leaf(m: MaterialId) -> bool {
    ALL_LEAF_ROWS.contains(&m)
}

/// Shared [`flora::FloraPalette`] wired to `outdoor`'s canonical material row ids.
pub fn flora_palette() -> flora::FloraPalette {
    flora::FloraPalette {
        plinth_stone: ROCK,
        label_ink: BARK_PALE,
        studio_ground: GRASS,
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
        palm_bark: BARK,
        frond_sun: OAK_LEAVES[1],
        frond_shade: OAK_LEAVES[2],
        dry_frond: DRY_GRASS,
        coastal_scrub: OAK_LEAVES[0],
        limestone: ROCK,
        coral: [DRY_GRASS, BARK_RED, BARK_PALE, OAK_LEAVES[0], SAPWOOD],
        fern_stem: BARK_DARK,
        fern_frond: TALL_BROAD_LEAVES[1],
        tussock_blade: DRY_GRASS,
        tussock_plume: FLOWER_YELLOW,
        cushion_foliage: MOSS,
        cushion_bloom: FLOWER_VIOLET,
        stone_primary: ROCK,
        stone_band: crate::logic::RUBBLE,
        moss: MOSS,
        driftwood_outer: BARK_PALE,
        driftwood_inner: SAPWOOD,
        fungus_cap_red: FUNGUS_CAP_RED,
        fungus_cap_violet: FUNGUS_CAP_VIOLET,
        fungus_gill: FUNGUS_GILL,
        fungus_stalk: FUNGUS_STALK,
        fungus_bracket: FUNGUS_BRACKET,
        fungus_coral: FUNGUS_CORAL,
        fungus_cup: FUNGUS_CORAL,
        fungus_glow: FUNGUS_GLOW,
    }
}
/// Soil voxels under the grass.
pub const SOIL_DEPTH: i32 = 8;
/// Caverns open only deeper than this under the surface.
pub const CAVE_DEPTH: i32 = 40;
/// The mouth's column.
pub const MOUTH: [i32; 2] = [0, 0];
/// The tunnel's radius in voxels.
pub const TUNNEL_RADIUS: i64 = 25;
/// The chamber's radius in voxels.
pub const CHAMBER_RADIUS: i64 = 60;
/// The chamber's centre: this many voxels along +x from the mouth's column ...
pub const CHAMBER_RUN: i32 = 600;
/// ... and this many under the surface of its own column.
pub const CHAMBER_DEPTH: i32 = 150;
/// No cavern within this many voxels in xy of the chamber's centre column.
pub const CHAMBER_CLEAR: i64 = 100;
/// No cavern within this many voxels of the tunnel's axis.
pub const TUNNEL_CLEAR: i64 = 60;
/// The tunnel's axis starts this far over the mouth's surface, so its opening is cut whole.
const MOUTH_LIFT: i32 = 10;
/// `--spawn outside`: voxels toward -x from the mouth's column (30 m) ...
pub const OUTSIDE_RUN: i32 = 300;
/// ... and over the ground there (2 m).
pub const OUTSIDE_LIFT: i32 = 20;
/// `--spawn forest`'s column, 640 voxels north of the mouth.
pub const FOREST: [i32; 2] = [0, 640];
/// `--spawn forest`: over the ground there (2 m).
pub const FOREST_LIFT: i32 = 20;
/// `--spawn meadow`: standing eye height over the open glade grass (1.6 m, Plan 0127).
pub const MEADOW_LIFT: i32 = 16;
/// `--spawn vista`, `south` and `far-south`: over the ground at their columns (30 m, over the
/// canopy tops' 11.8 m).
pub const VISTA_LIFT: i32 = 300;
/// `--spawn south` and `far-south`'s columns, south of the forest's box: from the first the box
/// lies across the rings of levels 1 and 2, from the second across those of levels 2 and 3.
pub const SOUTH: [i32; 2] = [0, -2624];
pub const FAR_SOUTH: [i32; 2] = [0, -5568];
/// `--spawn inside`: voxels along x into the hill past the tunnel's entrance (about 3 m along
/// the axis at its slope of about 1 in 4).
pub const INSIDE_RUN: i32 = 29;

/// Where `--spawn` stands the outdoor camera ([`OutdoorSource::spawn`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spawn {
    /// In front of the mouth, facing it.
    #[default]
    Outside,
    /// In the tunnel, facing out.
    Inside,
    /// At [`FOREST`], facing north, pitched 10 degrees down.
    Forest,
    /// In the core of the giant grove nearest [`FOREST`] on the seed's region map
    /// ([`crate::trees::biomes::grove_column`]), facing north, pitched 10 degrees down.
    Grove,
    /// On the border between a giant grove and a glade nearest [`FOREST`]
    /// ([`crate::trees::biomes::edge_column`]), facing north, pitched 10 degrees down.
    Edge,
    /// In the core of the open grassy glade nearest [`FOREST`] on the seed's region map
    /// ([`crate::trees::biomes::meadow_column`]), facing north, pitched 12 degrees down (`Plan 0127`).
    Meadow,
    /// [`VISTA_LIFT`] over [`FOREST`], facing north, level: the far field's forest view.
    Vista,
    /// [`VISTA_LIFT`] over [`SOUTH`], facing north, level: the forest at levels 1 and 2.
    South,
    /// [`VISTA_LIFT`] over [`FAR_SOUTH`], facing north, level: the forest at levels 2 and 3.
    FarSouth,
}

impl Spawn {
    pub const ALL: [Self; 9] = [
        Self::Outside,
        Self::Inside,
        Self::Forest,
        Self::Grove,
        Self::Edge,
        Self::Meadow,
        Self::Vista,
        Self::South,
        Self::FarSouth,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Outside => "outside",
            Self::Inside => "inside",
            Self::Forest => "forest",
            Self::Grove => "grove",
            Self::Edge => "edge",
            Self::Meadow => "meadow",
            Self::Vista => "vista",
            Self::South => "south",
            Self::FarSouth => "far-south",
        }
    }
}

/// The outdoor source of `seed`, unbounded in x and y.
#[derive(Clone, Copy, Debug)]
pub struct OutdoorSource {
    pub seed: u64,
    cave: CaveSource,
    /// The tunnel's axis, from over the mouth to the chamber's centre.
    mouth: [i64; 3],
    chamber: [i64; 3],
    /// The region map whose kinds swap the top row ([`OutdoorSource::with_regions`]), or none:
    /// every top voxel [`GRASS`].
    regions: Option<Regions>,
}

impl OutdoorSource {
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            seed,
            cave: CaveSource::unbounded(seed),
            mouth: [0; 3],
            chamber: [0; 3],
            regions: None,
        };
        let [mx, my] = MOUTH;
        let cx = mx + CHAMBER_RUN;
        s.mouth = [mx, my, s.height(mx, my) + MOUTH_LIFT].map(i64::from);
        s.chamber = [cx, my, s.height(cx, my) - CHAMBER_DEPTH].map(i64::from);
        s
    }

    fn octaves(&self) -> [ValueNoise; 3] {
        [9, 7, 5].map(|k| ValueNoise::new(self.seed ^ 0x0D00_0000_0000_0000, k))
    }

    /// The surface's height at column `(x, y)`: the grass voxel's z.
    pub fn height(&self, x: i32, y: i32) -> i32 {
        let n = self.octaves();
        let sum: i64 = (0..3).map(|k| AMPLITUDE[k] * n[k].sample([x, y, 0])).sum();
        BASE_Z + (sum >> SHIFT) as i32
    }

    /// The tunnel's axis: over the mouth's surface, and the chamber's centre.
    pub fn tunnel(&self) -> [[i64; 3]; 2] {
        [self.mouth, self.chamber]
    }

    /// The chamber's centre voxel.
    pub fn chamber(&self) -> VoxelCoord {
        VoxelCoord(self.chamber.map(|v| v as i32))
    }

    /// The eye voxel of `spawn` and the integer direction it faces: [`Spawn::Outside`]
    /// [`OUTSIDE_RUN`] voxels toward -x from the mouth's column, [`OUTSIDE_LIFT`] over the
    /// ground there, facing +x; [`Spawn::Inside`] on the tunnel's axis [`INSIDE_RUN`] voxels
    /// along x past the first axis voxel under its column's surface, facing out along the axis;
    /// [`Spawn::Forest`] [`FOREST_LIFT`] over the ground at [`FOREST`], facing +y pitched 10
    /// degrees down (`tan 10 deg` is 1763 / 10000).
    pub fn spawn(&self, spawn: Spawn) -> (VoxelCoord, [i64; 3]) {
        let [mx, my] = MOUTH;
        match spawn {
            Spawn::Outside => {
                let x = mx - OUTSIDE_RUN;
                let eye = VoxelCoord([x, my, self.height(x, my) + OUTSIDE_LIFT]);
                (eye, [1, 0, 0])
            }
            Spawn::Inside => {
                let d = [0, 1, 2].map(|k| self.chamber[k] - self.mouth[k]);
                let axis_z = |i: i64| self.mouth[2] + d[2] * i / d[0];
                let x = |i: i64| (self.mouth[0] + i) as i32;
                let enter = (0..d[0])
                    .find(|&i| axis_z(i) < i64::from(self.height(x(i), my)))
                    .unwrap_or(0);
                let i = (enter + i64::from(INSIDE_RUN)).min(d[0]);
                let eye = VoxelCoord([x(i), my, axis_z(i) as i32]);
                (eye, d.map(|v| -v))
            }
            Spawn::Forest => {
                let [fx, fy] = FOREST;
                let eye = VoxelCoord([fx, fy, self.height(fx, fy) + FOREST_LIFT]);
                (eye, [0, 10_000, -1_763])
            }
            Spawn::Vista | Spawn::South | Spawn::FarSouth => {
                let [x, y] = match spawn {
                    Spawn::Vista => FOREST,
                    Spawn::South => SOUTH,
                    _ => FAR_SOUTH,
                };
                let eye = VoxelCoord([x, y, self.height(x, y) + VISTA_LIFT]);
                (eye, [0, 10_000, 0])
            }
            Spawn::Grove | Spawn::Edge => {
                let [x, y] = self.region_spawn(spawn).unwrap_or(FOREST);
                let eye = VoxelCoord([x, y, self.height(x, y) + FOREST_LIFT]);
                (eye, [0, 10_000, -1_763])
            }
            Spawn::Meadow => {
                let [x, y] = self.region_spawn(spawn).unwrap_or(FOREST);
                let eye = VoxelCoord([x, y, self.height(x, y) + MEADOW_LIFT]);
                (eye, [0, 10_000, -2_125])
            }
        }
    }

    /// The column of [`Spawn::Grove`], [`Spawn::Edge`] or [`Spawn::Meadow`] on the seed's region
    /// map ([`crate::trees::biomes::regions`]), or `None` for another spawn or when no such place
    /// lies within its search ([`crate::trees::biomes::grove_column`], `edge_column`, `meadow_column`).
    pub fn region_spawn(&self, spawn: Spawn) -> Option<[i32; 2]> {
        let map = crate::trees::biomes::regions(self.seed);
        match spawn {
            Spawn::Grove => crate::trees::biomes::grove_column(&map, FOREST),
            Spawn::Edge => crate::trees::biomes::edge_column(&map, FOREST),
            Spawn::Meadow => crate::trees::biomes::meadow_column(&map, FOREST),
            _ => None,
        }
    }

    /// This source with its top row swapped per region kind of `regions`
    /// ([`crate::trees::biomes::ground_at`]).
    pub fn with_regions(mut self, regions: Regions) -> Self {
        self.regions = Some(regions);
        self
    }

    /// The top voxel's row of column `xy`: [`GRASS`], or one of its region kind's ground rows
    /// picked by the column's own hash ([`crate::trees::biomes::ground_at`]).
    pub fn top(&self, xy: [i32; 2]) -> MaterialId {
        self.top_in(&std::cell::OnceCell::new(), [xy[0], xy[1]], 1, xy)
    }

    /// [`OutdoorSource::top`] of column `xy` inside the square `[lo, lo + span)²`, whose
    /// region kind `block` holds once looked up ([`crate::trees::biomes::block_kind`]): the
    /// square's one kind when a region holds it clear of every band, else the column's own.
    /// The same row as [`OutdoorSource::top`], at one lookup per square in a region's core.
    fn top_in(
        &self,
        block: &std::cell::OnceCell<Option<crate::trees::biomes::Kind>>,
        lo: [i32; 2],
        span: i32,
        xy: [i32; 2],
    ) -> MaterialId {
        use crate::trees::biomes::{block_kind, ground_at, kind_at};
        match &self.regions {
            None => GRASS,
            Some(r) => {
                let kind = block
                    .get_or_init(|| {
                        if span > 1 {
                            block_kind(r, lo, span)
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| kind_at(r, xy));
                ground_at(r, kind, xy)
            }
        }
    }

    /// The squared distance from `p` to the tunnel's axis, compared exactly: whether it is at
    /// most `r^2` (the capsule edit op's `i64` segment test).
    fn near_axis(&self, p: [i64; 3], r: i64) -> bool {
        let (a, b) = (self.mouth, self.chamber);
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let w = [0, 1, 2].map(|k| p[k] - a[k]);
        let dd: i64 = (0..3).map(|k| d[k] * d[k]).sum();
        let wd: i64 = (0..3).map(|k| w[k] * d[k]).sum();
        let ww: i64 = (0..3).map(|k| w[k] * w[k]).sum();
        if wd <= 0 {
            return ww <= r * r;
        }
        if wd >= dd {
            let e: i64 = (0..3).map(|k| (p[k] - b[k]).pow(2)).sum();
            return e <= r * r;
        }
        i128::from(ww) * i128::from(dd) - i128::from(wd) * i128::from(wd)
            <= i128::from(r * r) * i128::from(dd)
    }

    fn in_chamber(&self, p: [i64; 3]) -> bool {
        (0..3).map(|k| (p[k] - self.chamber[k]).pow(2)).sum::<i64>()
            <= CHAMBER_RADIUS * CHAMBER_RADIUS
    }

    /// Whether the cave's caverns are kept out of `p`.
    fn cavern_excluded(&self, p: [i64; 3]) -> bool {
        let dxy = (p[0] - self.chamber[0]).pow(2) + (p[1] - self.chamber[1]).pow(2);
        dxy <= CHAMBER_CLEAR * CHAMBER_CLEAR || self.near_axis(p, TUNNEL_CLEAR)
    }

    /// Whether `p` lies in the tunnel's capsule or the chamber.
    pub fn carved(&self, p: [i32; 3]) -> bool {
        let q = p.map(i64::from);
        self.near_axis(q, TUNNEL_RADIUS) || self.in_chamber(q)
    }

    /// The material of voxel `p` over a column of surface height `h` ([`OutdoorSource::height`]
    /// of its column): what [`OutdoorSource::material`] reads, with the height given.
    pub fn material_at(&self, p: [i32; 3], h: i32) -> MaterialId {
        self.material_with(p, h, || self.top([p[0], p[1]]))
    }

    /// [`OutdoorSource::material_at`] with the top row read by `top`, called only for the
    /// column's top voxel.
    fn material_with(&self, p: [i32; 3], h: i32, top: impl FnOnce() -> MaterialId) -> MaterialId {
        let q = p.map(i64::from);
        if self.near_axis(q, TUNNEL_RADIUS) || self.in_chamber(q) || p[2] > h {
            AIR
        } else if p[2] == h {
            top()
        } else if p[2] >= h - SOIL_DEPTH {
            SOIL
        } else if p[2] < h - CAVE_DEPTH && !self.cavern_excluded(q) && self.cave.material(p) == AIR
        {
            AIR
        } else {
            ROCK
        }
    }

    /// The bounding box of the voxels [`OutdoorSource::carved`] holds, inclusive: the tunnel's
    /// capsule and the chamber's sphere.
    pub fn carve_bounds(&self) -> [[i64; 3]; 2] {
        let (a, b, c) = (self.mouth, self.chamber, self.chamber);
        [
            [0, 1, 2].map(|k| (a[k].min(b[k]) - TUNNEL_RADIUS).min(c[k] - CHAMBER_RADIUS)),
            [0, 1, 2].map(|k| (a[k].max(b[k]) + TUNNEL_RADIUS).max(c[k] + CHAMBER_RADIUS)),
        ]
    }

    /// Whether the box of `edge` voxels along each axis from `lo` meets
    /// [`OutdoorSource::carve_bounds`].
    fn meets_carve(&self, lo: [i64; 3], edge: i64) -> bool {
        let [a, b] = self.carve_bounds();
        (0..3).all(|k| lo[k] <= b[k] && a[k] < lo[k] + edge)
    }

    /// The final material of voxel `p`.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        self.material_at(p, self.height(p[0], p[1]))
    }

    /// Whether the box `lo..=hi` may meet the tunnel's or the chamber's air, or the caverns'
    /// exclusion: a test against their bounding boxes grown by the reach. Outside it a brick
    /// takes the coarse early-outs of [`OutdoorSource::brick_voxels`]; inside it, the per-brick
    /// tests of [`OutdoorSource::brick_reach`] decide.
    fn near_carve(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        let r = TUNNEL_CLEAR.max(CHAMBER_CLEAR) + 1;
        (0..3).all(|k| {
            let a = self.mouth[k].min(self.chamber[k]) - r;
            let b = self.mouth[k].max(self.chamber[k]) + r;
            i64::from(hi[k]) >= a && i64::from(lo[k]) <= b
        }) || self.near_column(lo, hi)
    }

    /// Whether the xy box of `lo..=hi` meets the square of half side [`CHAMBER_CLEAR`] around
    /// the chamber's column, which holds the column's cavern exclusion.
    fn near_column(&self, lo: [i32; 3], hi: [i32; 3]) -> bool {
        let c = self.chamber;
        (0..2).all(|k| {
            i64::from(hi[k]) >= c[k] - CHAMBER_CLEAR && i64::from(lo[k]) <= c[k] + CHAMBER_CLEAR
        })
    }

    /// What the brick with minimum voxel `b` may meet, tested from its centre `b + 4`: every
    /// voxel lies within 4 sqrt 3 < [`BRICK_REACH`] of it in 3D and 4 sqrt 2 < [`COLUMN_REACH`]
    /// in xy, so a centre farther than a radius plus that reach puts every voxel outside the
    /// radius, and a centre nearer than the radius less it puts every voxel inside.
    fn brick_reach(&self, b: [i32; 3]) -> BrickReach {
        let hi = b.map(|v| v + BRICK_EDGE - 1);
        let c = b.map(|v| i64::from(v) + i64::from(BRICK_EDGE / 2));
        let chamber: i64 = (0..3).map(|k| (c[k] - self.chamber[k]).pow(2)).sum();
        let carve = self.near_axis(c, TUNNEL_RADIUS + BRICK_REACH)
            || chamber <= (CHAMBER_RADIUS + BRICK_REACH).pow(2);
        let column = (0..2).map(|k| (c[k] - self.chamber[k]).pow(2)).sum::<i64>();
        BrickReach {
            carve,
            clear: carve
                || self.near_axis(c, TUNNEL_CLEAR + BRICK_REACH)
                || self.near_column(b, hi),
            excluded: self.near_axis(c, TUNNEL_CLEAR - BRICK_REACH)
                || column <= (CHAMBER_CLEAR - COLUMN_REACH).pow(2),
        }
    }

    /// The brick with minimum voxel `b`, the surface heights of its columns in `heights`
    /// (x fastest).
    fn brick(&self, b: [i32; 3], heights: &[i32; 64]) -> Brick {
        let mut v = [AIR; BRICK_VOXELS];
        match self.brick_voxels(b, heights, &mut v) {
            Some(m) => Brick::Uniform(m),
            None => Brick::from_fn(|l| v[index_in_brick(l)]),
        }
    }

    /// [`OutdoorSource::brick`] before its encoding: the one material when an early-out
    /// proves the brick uniform, else `None` with its voxels written into `v` (brick order).
    ///
    /// A brick over every column is air. Outside [`OutdoorSource::near_carve`]'s grown box a
    /// brick under every column's soil whose lowest voxel is on or over every column's cave
    /// line (the highest column's) is rock, and one under every column's cave line is the
    /// cave's; a brick between the two lines goes per voxel, since a higher column's cavern
    /// may reach into it. Inside it, [`OutdoorSource::brick_reach`] decides
    /// exactly: rock when no voxel can be carved, every voxel is under the soil, and none can
    /// be a cavern (every voxel excluded, or none under any column's cave line); the cave's
    /// when no voxel can be carved or excluded and every voxel is under the cave line; else
    /// [`OutdoorSource::material_at`] per voxel.
    fn brick_voxels(
        &self,
        b: [i32; 3],
        heights: &[i32; 64],
        v: &mut [MaterialId; BRICK_VOXELS],
    ) -> Option<MaterialId> {
        let hi = b.map(|v| v + BRICK_EDGE - 1);
        let (min_h, max_h) = heights
            .iter()
            .fold((i32::MAX, i32::MIN), |(a, c), &h| (a.min(h), c.max(h)));
        if b[2] > max_h {
            return Some(AIR);
        }
        let under_soil = hi[2] < min_h - SOIL_DEPTH;
        let deep = if self.near_carve(b, hi) {
            let reach = self.brick_reach(b);
            if !reach.carve && under_soil && (reach.excluded || b[2] >= max_h - CAVE_DEPTH) {
                return Some(ROCK);
            }
            !reach.clear && hi[2] < min_h - CAVE_DEPTH
        } else {
            if under_soil && b[2] >= max_h - CAVE_DEPTH {
                return Some(ROCK);
            }
            hi[2] < min_h - CAVE_DEPTH
        };
        if deep {
            // The cave's own brick, its pocket and ore read as rock: deep under every column,
            // where only its caverns reach. A mixed brick is decoded once, not read again
            // voxel by voxel: the cave builds it in `material`'s order (shell, pocket, noise).
            let cave = self.cave.brick(b);
            if let Brick::Uniform(m) = cave {
                return Some(if m == AIR { AIR } else { ROCK });
            }
            cave.decode(v);
            for m in v.iter_mut() {
                if *m != AIR {
                    *m = ROCK;
                }
            }
            return None;
        }
        let block = std::cell::OnceCell::new();
        for (i, out) in v.iter_mut().enumerate() {
            let l = [i & 7, (i >> 3) & 7, i >> 6].map(|c| c as i32);
            let p = [0, 1, 2].map(|k| b[k] + l[k]);
            *out = self.material_with(p, heights[(l[0] + BRICK_EDGE * l[1]) as usize], || {
                self.top_in(&block, [b[0], b[1]], BRICK_EDGE, [p[0], p[1]])
            });
        }
        None
    }
}

/// What a brick may meet of the carve ([`OutdoorSource::brick_reach`]).
#[derive(Clone, Copy, Debug)]
struct BrickReach {
    /// Some voxel may lie in the tunnel's capsule or the chamber.
    carve: bool,
    /// Some voxel may be carved or lie in the caverns' exclusion.
    clear: bool,
    /// Every voxel lies in the caverns' exclusion.
    excluded: bool,
}

/// A brick's voxels lie within this of its centre `b + 4` (4 sqrt 3 = 6.93 at most).
const BRICK_REACH: i64 = 7;
/// A brick's voxels lie within this of its centre in xy (4 sqrt 2 = 5.66 at most).
const COLUMN_REACH: i64 = 6;

/// The surface never rises more than this over [`BASE_Z`]: the octaves' amplitudes times the
/// value noise's largest magnitude, 32768, shifted down by [`SHIFT`].
pub const MAX_RISE: i64 = ((AMPLITUDE[0] + AMPLITUDE[1] + AMPLITUDE[2]) * 32768) >> SHIFT;
/// The surface never falls more than this under [`BASE_Z`]: the value noise is at least
/// -32768, so the octaves' sum is at least the amplitudes times -32768, and the arithmetic
/// shift rounds toward minus infinity.
const MAX_FALL: i64 = -((-(AMPLITUDE[0] + AMPLITUDE[1] + AMPLITUDE[2]) * 32768) >> SHIFT);

/// The coarse cell over column height `h` whose voxels span `zl..zl + e`: solid when its test
/// voxel `zc = zl + e / 2 - 1` is (`zc <= h`, so at least half its voxels are). The column's
/// top solid cell, the one whose cell above fails that test (`h < zc + e`), is [`GRASS`] at
/// every level; below it a cell whose test voxel lies within [`SOIL_DEPTH`] of the surface is
/// [`SOIL`], deeper cells rock.
fn coarse_cell(h: i64, zl: i64, e: i64) -> MaterialId {
    let zc = zl + e / 2 - 1;
    if zc > h {
        AIR
    } else if h < zc + e {
        GRASS
    } else if zc >= h - i64::from(SOIL_DEPTH) {
        SOIL
    } else {
        ROCK
    }
}

impl OutdoorSource {
    /// Whether the coarse path answers clip chunk `at` [`ROCK`] with no height read: its top
    /// cell's test voxel lies more than [`SOIL_DEPTH`] under the lowest surface the noise can
    /// make ([`BASE_Z`] less [`MAX_FALL`]), and its box does not meet
    /// [`OutdoorSource::carve_bounds`]. Every such clip chunk is one
    /// [`OutdoorSource::coarse_scan`] answers `Uniform(ROCK)` too: its lowest column is at
    /// least that surface.
    pub fn rock_bound(&self, at: ClipCoord) -> bool {
        let e = i64::from(at.cell_edge());
        let lo = at.min_voxel();
        let z_last = lo[2] + at.span() - e + e / 2 - 1;
        z_last < i64::from(BASE_Z) - MAX_FALL - i64::from(SOIL_DEPTH)
            && !self.meets_carve(lo, at.span())
    }

    /// The coarse path's column scan alone, without [`OutdoorSource::rock_bound`]: each cell
    /// column reads the surface height at its column `lo + e / 2 - 1` (lo the cell's minimum
    /// voxel, `e` its edge) and each cell takes [`coarse_cell`]. The tunnel and the chamber
    /// are carved: a cell whose test voxel `lo + e / 2 - 1` (on each axis) is
    /// [`OutdoorSource::carved`] is air, and a clip chunk or brick whose box meets
    /// [`OutdoorSource::carve_bounds`] never answers rock in one material. `Uniform` answers
    /// exactly when every cell would be that material.
    pub fn coarse_scan(&self, at: ClipCoord, out: &mut Chunk) -> ClipFill {
        let e = i64::from(at.cell_edge());
        let lo = at.min_voxel();
        let span = at.span();
        // The lowest and highest cells' test voxels.
        let z_first = lo[2] + e / 2 - 1;
        let z_last = lo[2] + span - e + e / 2 - 1;
        if z_first > i64::from(BASE_Z) + MAX_RISE {
            return ClipFill::Uniform(AIR);
        }
        let edge = CHUNK_EDGE as usize;
        let mut cols = vec![0i64; edge * edge];
        for cy in 0..edge {
            for cx in 0..edge {
                let x = lo[0] + cx as i64 * e + e / 2 - 1;
                let y = lo[1] + cy as i64 * e + e / 2 - 1;
                cols[cx + edge * cy] = i64::from(self.height(x as i32, y as i32));
            }
        }
        let (min_h, max_h) = cols
            .iter()
            .fold((i64::MAX, i64::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        if z_first > max_h {
            return ClipFill::Uniform(AIR);
        }
        if z_last < min_h - i64::from(SOIL_DEPTH) && !self.meets_carve(lo, span) {
            return ClipFill::Uniform(ROCK);
        }
        let be = i64::from(BRICK_EDGE);
        for slot in 0..CHUNK_BRICKS {
            let s = brick_of_slot(slot).map(i64::from);
            let col = |l: [i64; 2]| {
                cols[(s[0] * be + l[0]) as usize + edge * (s[1] * be + l[1]) as usize]
            };
            let blo = [0, 1, 2].map(|k| lo[k] + s[k] * be * e);
            out.set_brick(slot, self.coarse_brick(blo, e, col));
        }
        ClipFill::Cells
    }

    /// The coarse brick of `8³` cells of `e` voxels whose minimum voxel is `blo`, `col(l)` the
    /// surface height at the test column of its cell column `l`: air when its lowest cells'
    /// test voxels are over every column, rock when its highest cells' lie more than
    /// [`SOIL_DEPTH`] under every column and its box misses [`OutdoorSource::carve_bounds`],
    /// else [`coarse_cell`] per cell, the carve's cells air. The clip chunk's own one-material
    /// answers in [`OutdoorSource::coarse_scan`] and [`OutdoorSource::rock_bound`] imply this
    /// brick's on every brick they cover, so a cell is the same read either way.
    fn coarse_brick(&self, blo: [i64; 3], e: i64, col: impl Fn([i64; 2]) -> i64) -> Brick {
        let be = i64::from(BRICK_EDGE);
        let zl0 = blo[2];
        let (mut bmin, mut bmax) = (i64::MAX, i64::MIN);
        for ly in 0..be {
            for lx in 0..be {
                let h = col([lx, ly]);
                bmin = bmin.min(h);
                bmax = bmax.max(h);
            }
        }
        let carve = self.meets_carve(blo, be * e);
        if zl0 + e / 2 - 1 > bmax {
            Brick::Uniform(AIR)
        } else if !carve && zl0 + (be - 1) * e + e / 2 - 1 < bmin - i64::from(SOIL_DEPTH) {
            Brick::Uniform(ROCK)
        } else {
            let block = std::cell::OnceCell::new();
            let lo = [blo[0] as i32, blo[1] as i32];
            let span = (be * e) as i32;
            Brick::from_fn(|l| {
                let l = l.map(i64::from);
                let m = coarse_cell(col([l[0], l[1]]), zl0 + l[2] * e, e);
                let test = [0, 1, 2].map(|k| (blo[k] + l[k] * e + e / 2 - 1) as i32);
                if carve && m != AIR && self.carved(test) {
                    AIR
                } else if m == GRASS {
                    self.top_in(&block, lo, span, [test[0], test[1]])
                } else {
                    m
                }
            })
        }
    }
}

impl WorldSource for OutdoorSource {
    fn macro_surface(&self, xy: [i32; 2], _cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        Some(svet_world::MacroSurface {
            solid_z: self.height(xy[0], xy[1]),
            material: self.top(xy),
            liquid: None,
        })
    }

    /// The far field's coarse path, centre-sampled: [`OutdoorSource::rock_bound`]'s
    /// `Uniform(ROCK)` deep under every surface the noise can make, else
    /// [`OutdoorSource::coarse_scan`]. The caverns are left out: they open only more than
    /// [`CAVE_DEPTH`] under their own column's surface, and adjacent columns differ by far
    /// less, so no viewer outside sees one (ADR-0028: an interior left out is sealed). The rule
    /// is not read: a column's half count is the same under both readings.
    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        profiling::scope!("source: hills clip chunk");
        if self.rock_bound(at) {
            return ClipFill::Uniform(ROCK);
        }
        self.coarse_scan(at, out)
    }

    /// Direct: the surface heights of the box's columns read once, then each brick of the
    /// world's 8³ lattice that meets the box built as [`WorldSource::chunk`] builds it, so
    /// every voxel is the chunk's.
    fn halo(&self, out: &mut Halo) {
        let (lo, size) = brick_cover(out);
        let w = size[0] as usize;
        let mut cols = vec![0i32; w * size[1] as usize];
        for y in 0..size[1] {
            for x in 0..size[0] {
                cols[x as usize + w * y as usize] = self.height(lo[0] + x, lo[1] + y);
            }
        }
        fill_from_voxels(out, |b, v| {
            let mut heights = [0i32; 64];
            for ly in 0..BRICK_EDGE {
                for lx in 0..BRICK_EDGE {
                    let (x, y) = (b[0] - lo[0] + lx, b[1] - lo[1] + ly);
                    heights[(lx + BRICK_EDGE * ly) as usize] = cols[x as usize + w * y as usize];
                }
            }
            self.brick_voxels(b, &heights, v)
        });
    }

    /// Direct: the heights at the box's cell columns read once, then each coarse brick of
    /// the cell lattice that meets the box built as [`OutdoorSource::coarse_scan`] builds it
    /// ([`OutdoorSource::coarse_brick`]), so every cell is [`WorldSource::coarse_chunk`]'s.
    /// `Uniform` when every such brick is one material, the same one.
    fn coarse_halo(&self, at: ClipCoord, _rule: MipRule, out: &mut Halo) -> ClipFill {
        let e = i64::from(at.cell_edge());
        let (lo, size) = brick_cover(out);
        let w = size[0] as usize;
        let mut cols = vec![0i64; w * size[1] as usize];
        for y in 0..size[1] {
            for x in 0..size[0] {
                let v = [lo[0] + x, lo[1] + y].map(|c| i64::from(c) * e + e / 2 - 1);
                cols[x as usize + w * y as usize] =
                    i64::from(self.height(v[0] as i32, v[1] as i32));
            }
        }
        let one = fill_from_bricks(out, |b| {
            let off = [0, 1].map(|k| i64::from(b[k] - lo[k]));
            let col = |l: [i64; 2]| cols[(off[0] + l[0]) as usize + w * (off[1] + l[1]) as usize];
            self.coarse_brick(b.map(|c| i64::from(c) * e), e, col)
        });
        match one {
            Some(m) => ClipFill::Uniform(m),
            None => ClipFill::Cells,
        }
    }

    /// Direct: the column's surface height read once, then each voxel as
    /// [`OutdoorSource::material_at`] gives it, so every voxel is the chunk's.
    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        let h = self.height(xy[0], xy[1]);
        for (o, zz) in out.iter_mut().zip(z) {
            *o = self.material_at([xy[0], xy[1], zz], h);
        }
    }

    fn direct_column(&self) -> bool {
        true
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        profiling::scope!("source: hills chunk");
        let base = coord.min_voxel().0;
        let edge = CHUNK_EDGE as usize;
        let mut cols = vec![0i32; edge * edge];
        {
            profiling::scope!("hills: column heights");
            for y in 0..edge {
                for x in 0..edge {
                    cols[x + edge * y] = self.height(base[0] + x as i32, base[1] + y as i32);
                }
            }
        }
        // The chunk's class names the brick loop's scope: over every column, under every
        // column's cave line, or the rest.
        let (min_h, max_h) = cols
            .iter()
            .fold((i32::MAX, i32::MIN), |(a, c), &h| (a.min(h), c.max(h)));
        let top = base[2] + CHUNK_EDGE - 1;
        if base[2] > max_h {
            profiling::scope!("hills: sky bricks");
            self.chunk_bricks(base, &cols, out);
        } else if top < min_h - CAVE_DEPTH {
            profiling::scope!("hills: deep bricks");
            self.chunk_bricks(base, &cols, out);
        } else {
            profiling::scope!("hills: surface bricks");
            self.chunk_bricks(base, &cols, out);
        }
    }
}

impl OutdoorSource {
    /// The bricks of the chunk with minimum voxel `base`, its column heights in `cols` (x
    /// fastest).
    fn chunk_bricks(&self, base: [i32; 3], cols: &[i32], out: &mut Chunk) {
        let edge = CHUNK_EDGE as usize;
        for slot in 0..CHUNK_BRICKS {
            let s = brick_of_slot(slot);
            let mut heights = [0i32; 64];
            for ly in 0..BRICK_EDGE {
                for lx in 0..BRICK_EDGE {
                    let (x, y) = (s[0] * BRICK_EDGE + lx, s[1] * BRICK_EDGE + ly);
                    heights[(lx + BRICK_EDGE * ly) as usize] = cols[x as usize + edge * y as usize];
                }
            }
            let b = [0, 1, 2].map(|k| base[k] + s[k] * BRICK_EDGE);
            out.set_brick(slot, self.brick(b, &heights));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl OutdoorSource {
        /// [`OutdoorSource::brick_voxels`] with no per-brick test: every brick inside
        /// [`OutdoorSource::near_carve`]'s grown box is built per voxel, the reference the
        /// per-brick test must reproduce.
        fn brick_voxels_grown_box(
            &self,
            b: [i32; 3],
            heights: &[i32; 64],
            v: &mut [MaterialId; BRICK_VOXELS],
        ) -> Option<MaterialId> {
            let hi = b.map(|v| v + BRICK_EDGE - 1);
            let (min_h, max_h) = heights
                .iter()
                .fold((i32::MAX, i32::MIN), |(a, c), &h| (a.min(h), c.max(h)));
            let near = self.near_carve(b, hi);
            if !near && b[2] > max_h {
                return Some(AIR);
            }
            if !near && hi[2] < min_h - SOIL_DEPTH && b[2] >= max_h - CAVE_DEPTH {
                return Some(ROCK);
            }
            let deep = !near && hi[2] < min_h - CAVE_DEPTH;
            if deep && let Brick::Uniform(m) = self.cave.brick(b) {
                return Some(if m == AIR { AIR } else { ROCK });
            }
            for (i, out) in v.iter_mut().enumerate() {
                let l = [i & 7, (i >> 3) & 7, i >> 6].map(|c| c as i32);
                let p = [0, 1, 2].map(|k| b[k] + l[k]);
                *out = if deep {
                    if self.cave.material(p) == AIR {
                        AIR
                    } else {
                        ROCK
                    }
                } else {
                    self.material_at(p, heights[(l[0] + BRICK_EDGE * l[1]) as usize])
                };
            }
            None
        }

        /// The surface heights of the columns of the brick with minimum voxel `b`.
        fn brick_heights(&self, b: [i32; 3]) -> [i32; 64] {
            std::array::from_fn(|i| {
                let i = i as i32;
                self.height(b[0] + i % BRICK_EDGE, b[1] + i / BRICK_EDGE)
            })
        }

        /// [`WorldSource::chunk`] through [`OutdoorSource::brick_voxels_grown_box`].
        fn chunk_grown_box(&self, coord: ChunkCoord, out: &mut Chunk) {
            let base = coord.min_voxel().0;
            for slot in 0..CHUNK_BRICKS {
                let s = brick_of_slot(slot);
                let b = [0, 1, 2].map(|k| base[k] + s[k] * BRICK_EDGE);
                let mut v = [AIR; BRICK_VOXELS];
                let brick = match self.brick_voxels_grown_box(b, &self.brick_heights(b), &mut v) {
                    Some(m) => Brick::Uniform(m),
                    None => Brick::from_fn(|l| v[index_in_brick(l)]),
                };
                out.set_brick(slot, brick);
            }
        }
    }

    /// The 4 x 4 x 2 chunks around [`MOUTH`] (the vines' order check's): x and y from two
    /// chunks under the mouth's to one over, z the chunk of the mouth's surface and the one
    /// under it.
    fn mouth_chunks(s: &OutdoorSource) -> Vec<ChunkCoord> {
        let c = [MOUTH[0], MOUTH[1], s.height(MOUTH[0], MOUTH[1])].map(|v| v.div_euclid(64));
        let mut v = Vec::new();
        for z in c[2] - 1..c[2] + 1 {
            for y in c[1] - 2..c[1] + 2 {
                for x in c[0] - 2..c[0] + 2 {
                    v.push(ChunkCoord([x, y, z]));
                }
            }
        }
        v
    }

    /// The bricks of the vines' inner boxes around the 32 mouth chunks (each box's brick
    /// cover, the union), ascending.
    fn mouth_halo_bricks(s: &OutdoorSource) -> Vec<[i32; 3]> {
        let source = crate::outdoor::vines::vined(*s, 1);
        let mut set = std::collections::BTreeSet::new();
        for c in mouth_chunks(s) {
            let (min, size) = source.pass().inner_box(c);
            let (lo, cover) = brick_cover(&Halo::with_box(min, size));
            for bz in (0..cover[2]).step_by(BRICK_EDGE as usize) {
                for by in (0..cover[1]).step_by(BRICK_EDGE as usize) {
                    for bx in (0..cover[0]).step_by(BRICK_EDGE as usize) {
                        set.insert([lo[2] + bz, lo[1] + by, lo[0] + bx]);
                    }
                }
            }
        }
        set.into_iter().map(|[z, y, x]| [x, y, z]).collect()
    }

    /// Plan 0121 Phase 5: the per-brick carve test changes no chunk. The 32 chunks around the
    /// mouth equal brick for brick the chunks the grown-box test alone gives, where every
    /// brick inside the box is built per voxel; and so does every brick of the vines' inner
    /// boxes around them (the halo's path), on 8 threads.
    #[test]
    fn the_carve_test_changes_no_chunk() {
        let s = OutdoorSource::new(1);
        let coords = mouth_chunks(&s);
        assert_eq!(coords.len(), 32);
        let bricks = mouth_halo_bricks(&s);
        std::thread::scope(|scope| {
            for run in coords.chunks(4) {
                let s = &s;
                scope.spawn(move || {
                    for &c in run {
                        let (mut new, mut old) = (Chunk::default(), Chunk::default());
                        s.chunk(c, &mut new);
                        s.chunk_grown_box(c, &mut old);
                        assert!(new == old, "chunk {:?} differs", c.0);
                    }
                });
            }
            for run in bricks.chunks(bricks.len().div_ceil(8)) {
                let s = &s;
                scope.spawn(move || {
                    let encode = |r: Option<MaterialId>, v: &[MaterialId; BRICK_VOXELS]| match r {
                        Some(m) => Brick::Uniform(m),
                        None => Brick::from_fn(|l| v[index_in_brick(l)]),
                    };
                    for &b in run {
                        let h = s.brick_heights(b);
                        let (mut vn, mut vo) = ([AIR; BRICK_VOXELS], [AIR; BRICK_VOXELS]);
                        let new = encode(s.brick_voxels(b, &h, &mut vn), &vn);
                        let old = encode(s.brick_voxels_grown_box(b, &h, &mut vo), &vo);
                        assert!(new == old, "brick {b:?} differs");
                    }
                });
            }
        });
    }

    /// Plan 0202 Phase 1: `OutdoorSource` returns `Some(MacroSurface)` and forwards cleanly
    /// through `Vined`/`ClearedSource`/`ForestSource`, while bounded/indoor `CaveSource`,
    /// `HallSource` and `RoomSource` return `None`.
    #[test]
    fn outdoor_macro_surface_and_cave_none() {
        let hills = OutdoorSource::new(1);
        let vined = vines::vined(hills, 1);
        let ms = vined
            .macro_surface([640, -1280], 160)
            .expect("OutdoorSource returns Some(MacroSurface)");
        assert_eq!(ms.solid_z, hills.height(640, -1280));
        assert_eq!(ms.material, hills.top([640, -1280]));
        assert_eq!(ms.liquid, None);

        let cave = CaveSource::unbounded(1);
        assert_eq!(cave.macro_surface([0, 0], 160), None);
        let hall = crate::cave::HallSource::new(1);
        assert_eq!(hall.macro_surface([0, 0], 160), None);
        let room = crate::cave::RoomSource::new(64);
        assert_eq!(room.macro_surface([0, 0], 160), None);
    }
}
