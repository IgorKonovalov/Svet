//! A seeded cave: integer value noise thresholded into rock and air, ore veins from a second
//! noise, an indestructible shell around the extent, and an air pocket at the spawn point.
//! The unbounded cave ([`CaveSource::unbounded`]) is the same noise everywhere, with no extent
//! and no shell, and its spawn pocket at the fixed voxel [`UNBOUNDED_SPAWN`].
//!
//! Every value is a pure integer function of the seed and the voxel coordinate, so chunks can
//! be generated in any order on any thread and on any platform with identical bytes.
//!
//! Density is the sum of two octaves, caverns at cell 64 and a fine octave at cell 16 (one eighth
//! weight); ore veins come from a third noise at cell 16. All lattices align with bricks, so inside one brick each octave is a trilinear function of one cell, and a
//! trilinear function over a box takes its extremes at the box's corners. A brick whose eight
//! corner densities all lie beyond `MARGIN` on one side of a threshold is therefore uniform
//! on that side and is emitted without evaluating its voxels. `MARGIN` covers the integer
//! rounding in `ValueNoise::sample` (under one unit per octave, plus the fine shift).

use std::sync::Arc;

use crate::brick_halo::fill_from_bricks;
use svet_world::hash::{SplitMix64, ValueNoise};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, ChunkExtent, MaterialId, Prefab, Rot, StampedSource,
    VoxelCoord, WorldSource, decorate::Halo, layout::Brick, layout::CHUNK_BRICKS, layout::Chunk,
    layout::brick_of_slot,
};

pub const ROCK: MaterialId = 1;
pub const ORE: MaterialId = 2;
pub const SHELL: MaterialId = 3;

/// The material file's rows of the dim and the beacon ore, appended to the cave scene's table
/// when the ore has three kinds (`--ore-kinds three`).
pub const ORE_KIND_ROWS: [&str; 2] = ["ore dim", "ore beacon"];

/// Mixed into the seed before a vein's peak is hashed, so the kind draw is independent of the
/// ore noise's own lattice values.
const KIND_SALT: u64 = 0x6B1D_0B3A_C0DE_0126;

/// The ore's kinds: which row an ore voxel takes, chosen once per vein. A vein is a blob of
/// the ore noise around a high lattice value (value noise takes its extremes on the lattice);
/// the voxel's peak is the lattice's local maximum reached by [`climb`] from the highest corner
/// of the voxel's ore-noise cell, and the peak's hash, `SplitMix64(seed ^ KIND_SALT ^
/// pack(peak))`'s low 16 bits, picks the kind: beacon below the beacon share, dim below the
/// beacon and dim shares, else ore. The kinds relabel ore voxels only; which voxels are ore
/// does not depend on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OreKinds {
    /// Dim, ore, beacon; all [`ORE`] in [`OreKinds::ONE`].
    pub ids: [MaterialId; 3],
    /// The dim and beacon shares of veins, out of 65536; the ore takes the rest.
    pub shares: [u16; 2],
}

impl OreKinds {
    /// One kind: every ore voxel is [`ORE`], as the cave has always generated.
    pub const ONE: Self = Self {
        ids: [ORE; 3],
        shares: [0, 0],
    };

    /// The three kinds' shares: dim 40 % (26214) and beacon 5 % (3277) of veins.
    pub const THREE_SHARES: [u16; 2] = [26214, 3277];

    /// Three kinds at [`OreKinds::THREE_SHARES`], their ids the rows of `table` named
    /// [`ORE_KIND_ROWS`] around [`ORE`]; `None` when `table` lacks either row.
    pub fn three(table: &svet_world::MaterialTable) -> Option<Self> {
        let id = |name: &str| {
            (1..table.len())
                .map(|i| i as MaterialId)
                .find(|&i| table.get(i).is_some_and(|m| m.name == name))
        };
        Some(Self {
            ids: [id(ORE_KIND_ROWS[0])?, ORE, id(ORE_KIND_ROWS[1])?],
            shares: Self::THREE_SHARES,
        })
    }

    /// These kinds with the beacon's share of veins at `beacon` out of 65536 (`--beacon-share`;
    /// [`OreKinds::THREE_SHARES`]' 3277 is 5 %), the dim's share kept. One kind stays one.
    pub fn with_beacon_share(self, beacon: u16) -> Self {
        if self.is_one() {
            return self;
        }
        Self {
            shares: [self.shares[0], beacon],
            ..self
        }
    }

    /// Whether every kind is one row.
    pub fn is_one(&self) -> bool {
        self.ids.iter().all(|&i| i == self.ids[1])
    }

    /// The cave's generation version under these kinds, written into a save's header: 1 for
    /// one kind, 2 for three kinds at [`OreKinds::THREE_SHARES`] (and the material file's row
    /// order), 3 for three at another share (`--beacon-share`), which no replay rebuilds: the
    /// header does not carry the share, so the replay refuses the save.
    pub fn version(&self) -> u32 {
        if self.is_one() {
            1
        } else if self.shares == Self::THREE_SHARES {
            2
        } else {
            3
        }
    }

    /// The row of a vein whose peak draws `draw`.
    pub fn of_draw(&self, draw: u16) -> MaterialId {
        let [dim, beacon] = self.shares.map(u32::from);
        let d = u32::from(draw);
        if d < beacon {
            self.ids[2]
        } else if d < beacon + dim {
            self.ids[0]
        } else {
            self.ids[1]
        }
    }
}

/// `--ore-kinds one|three`: the cave's ore as one row, or as three kinds per vein
/// ([`OreKinds`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OreChoice {
    /// One row, [`ORE`]: the cave as it generated before the kinds.
    One,
    /// Dim, ore and beacon veins.
    #[default]
    Three,
}

impl OreChoice {
    /// The flag's and the banner's word.
    pub fn name(self) -> &'static str {
        match self {
            Self::One => "one",
            Self::Three => "three",
        }
    }
}

/// Lattice point `c` packed into 63 bits, 21 per axis (two's complement, masked): the kind
/// draw's hash input and the climb's tie-break.
fn pack(c: [i32; 3]) -> u64 {
    c.iter().enumerate().fold(0u64, |a, (k, &v)| {
        a | (u64::from(v as u32) & 0x1F_FFFF) << (21 * k)
    })
}

/// The kind draw of the vein peaking at ore-noise lattice point `peak`, for the cave of
/// `seed`: 16 bits, uniform.
pub fn kind_draw(seed: u64, peak: [i32; 3]) -> u16 {
    (SplitMix64(seed ^ KIND_SALT ^ pack(peak)).next_u64() & 0xFFFF) as u16
}

/// The order the climb ascends: the lattice value, ties to the lower packed coordinate. A
/// strict total order over the points it compares, so every climb ends.
fn climb_key(c: [i32; 3], v: i64) -> (i64, std::cmp::Reverse<u64>) {
    (v, std::cmp::Reverse(pack(c)))
}

/// The lattice's local maximum of `noise` reached from `cell`'s highest corner (`corners` its
/// lattice values) by steepest ascent: step to the highest of the 26 lattice neighbours while
/// it is higher than the point, under [`climb_key`]. Depends on the cell alone, and reads
/// lattice values only, so it is integer and order-free.
pub fn climb(noise: &ValueNoise, cell: [i32; 3], corners: &[i64; 8]) -> [i32; 3] {
    let mut at = corner_point(cell, 0);
    let mut key = climb_key(at, corners[0]);
    for (i, &v) in corners.iter().enumerate().skip(1) {
        let c = corner_point(cell, i);
        if climb_key(c, v) > key {
            (at, key) = (c, climb_key(c, v));
        }
    }
    loop {
        let mut best = (key, at);
        for d in 0..27 {
            let o = [d % 3 - 1, d / 3 % 3 - 1, d / 9 - 1];
            let q = [0, 1, 2].map(|k| at[k].wrapping_add(o[k]));
            let k = climb_key(q, noise.lattice(q));
            if k > best.0 {
                best = (k, q);
            }
        }
        if best.1 == at {
            return at;
        }
        (key, at) = best;
    }
}

/// Whether lattice point `c` of `noise` is where a climb ends: no one of its 26 neighbours is
/// above it under [`climb_key`]. Every vein's peak is one, and a peak's own cell climbs to it.
pub fn is_peak(noise: &ValueNoise, c: [i32; 3]) -> bool {
    let key = climb_key(c, noise.lattice(c));
    (0..27).filter(|&d| d != 13).all(|d| {
        let q = [0, 1, 2].map(|k| c[k].wrapping_add([d % 3, d / 3 % 3, d / 9][k] - 1));
        climb_key(q, noise.lattice(q)) < key
    })
}

/// The lattice point of corner `i` of `cell`.
fn corner_point(cell: [i32; 3], i: usize) -> [i32; 3] {
    [0, 1, 2].map(|k| cell[k].wrapping_add((i >> k & 1) as i32))
}

/// Density above which a voxel is air.
const AIR_ABOVE: i64 = 6000;
/// Ore-noise value above which rock is ore.
pub const ORE_ABOVE: i64 = 28000;
/// The fine octave is divided by `1 << FINE_SHIFT` before it is added to the caverns.
const FINE_SHIFT: u32 = 3;
/// Rounding slack for the per-brick early-out.
const MARGIN: i64 = 4;
/// Voxels of indestructible shell inside each face of the extent.
const SHELL_THICKNESS: i32 = 2;
/// Radius of the spawn pocket, in voxels (3 m at 10 cm).
pub const SPAWN_POCKET_RADIUS: i64 = 30;
/// Chunks of the level the fly-through generates: 1280 x 1280 x 512 voxels.
pub const LEVEL_CHUNKS: [i32; 3] = [20, 20, 8];
/// The spawn voxel of the unbounded cave: the centre of chunk `[0, 0, 0]`.
pub const UNBOUNDED_SPAWN: VoxelCoord = VoxelCoord([32, 32, 32]);

/// Edge of the `--vault` room, in voxels (160 cm at 10 cm).
pub const VAULT_EDGE: u32 = 16;
/// How far along +x from the spawn the `--vault` room's minimum corner sits (10 m).
pub const VAULT_AHEAD: i32 = 100;

/// The `--vault` room: a [`VAULT_EDGE`] cube of [`SHELL`] around air.
pub fn vault() -> Prefab {
    Prefab::vault(VAULT_EDGE, SHELL)
}

/// The cave over a bounded extent of chunks, or unbounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaveSource {
    pub seed: u64,
    /// The bounded cave's extent; empty for the unbounded cave.
    pub extent: ChunkExtent,
    /// Whether the extent's faces carry the indestructible shell.
    pub bounded: bool,
    /// The ore's kinds; [`OreKinds::ONE`] unless [`CaveSource::with_ore_kinds`] sets them.
    pub kinds: OreKinds,
}

impl CaveSource {
    /// The cave over `extent`, inside a shell, with its spawn pocket at the extent's centre.
    pub fn new(seed: u64, extent: ChunkExtent) -> Self {
        Self {
            seed,
            extent,
            bounded: true,
            kinds: OreKinds::ONE,
        }
    }

    /// The cave everywhere: no extent, no shell, the spawn pocket at [`UNBOUNDED_SPAWN`].
    pub fn unbounded(seed: u64) -> Self {
        Self {
            seed,
            extent: ChunkExtent::new([0, 0, 0], [0, 0, 0]),
            bounded: false,
            kinds: OreKinds::ONE,
        }
    }

    /// This cave with its ore in `kinds`.
    pub fn with_ore_kinds(self, kinds: OreKinds) -> Self {
        Self { kinds, ..self }
    }

    /// The cave's generation version, written into a save's header
    /// ([`OreKinds::version`]). A save made under another version names other voxels and
    /// does not replay.
    pub fn version(&self) -> u32 {
        self.kinds.version()
    }

    /// The ore-noise lattice point voxel `p`'s vein peaks at, [`climb`]ed to from `p`'s cell
    /// (see [`OreKinds`]), whatever `p`'s material.
    pub fn ore_peak(&self, p: [i32; 3]) -> [i32; 3] {
        let on = self.ore_noise();
        let cell = on.cell_of(p);
        climb(&on, cell, &on.corners(cell))
    }

    /// The ore row of the ore voxel `p`.
    fn ore_kind(&self, p: [i32; 3]) -> MaterialId {
        if self.kinds.is_one() {
            return self.kinds.ids[1];
        }
        self.kinds.of_draw(kind_draw(self.seed, self.ore_peak(p)))
    }

    /// The voxel where the spawn pocket is carved: the centre of the extent, or
    /// [`UNBOUNDED_SPAWN`].
    pub fn spawn(&self) -> VoxelCoord {
        if !self.bounded {
            return UNBOUNDED_SPAWN;
        }
        VoxelCoord(
            [0, 1, 2].map(|k| (self.extent.min.0[k] + self.extent.max.0[k]) * CHUNK_EDGE / 2),
        )
    }

    /// The `--vault` room's minimum corner: [`VAULT_AHEAD`] voxels along +x from the spawn,
    /// clamped on the bounded cave so the whole room lies inside the extent.
    pub fn vault_origin(&self) -> VoxelCoord {
        let s = self.spawn().0;
        let mut o = [s[0] + VAULT_AHEAD, s[1], s[2]];
        if self.bounded {
            let edge = VAULT_EDGE as i32;
            for (k, c) in o.iter_mut().enumerate() {
                let lo = self.extent.min.0[k] * CHUNK_EDGE;
                let hi = self.extent.max.0[k] * CHUNK_EDGE - edge;
                *c = (*c).min(hi).max(lo);
            }
        }
        VoxelCoord(o)
    }

    /// This cave with the `--vault` room placed at [`CaveSource::vault_origin`].
    pub fn with_vault(self) -> StampedSource<CaveSource> {
        let origin = self.vault_origin();
        StampedSource::new(self, vec![(Arc::new(vault()), origin, Rot::IDENTITY)])
    }

    fn density_noise(&self) -> (ValueNoise, ValueNoise) {
        (
            ValueNoise::new(self.seed, 6),
            ValueNoise::new(self.seed ^ 0xD3A5_17C0_0000_0001, 4),
        )
    }

    /// The ore's value noise: rock above [`ORE_ABOVE`] is ore.
    pub fn ore_noise(&self) -> ValueNoise {
        ValueNoise::new(self.seed ^ 0x0EE0_0EE0_0000_0002, 4)
    }

    fn density(&self, p: [i32; 3]) -> i64 {
        let (a, b) = self.density_noise();
        a.sample(p) + (b.sample(p) >> FINE_SHIFT)
    }

    /// Rock, ore or air from the noise alone, before shell and pocket.
    fn base(&self, p: [i32; 3]) -> MaterialId {
        if self.density(p) > AIR_ABOVE {
            AIR
        } else if self.ore_noise().sample(p) > ORE_ABOVE {
            self.ore_kind(p)
        } else {
            ROCK
        }
    }

    fn in_shell(&self, p: [i32; 3]) -> bool {
        self.bounded
            && (0..3).any(|k| {
                p[k] < self.extent.min.0[k] * CHUNK_EDGE + SHELL_THICKNESS
                    || p[k] >= self.extent.max.0[k] * CHUNK_EDGE - SHELL_THICKNESS
            })
    }

    fn in_pocket(&self, p: [i32; 3]) -> bool {
        let s = self.spawn().0;
        let d2: i64 = (0..3)
            .map(|k| (i64::from(p[k]) - i64::from(s[k])).pow(2))
            .sum();
        d2 <= SPAWN_POCKET_RADIUS * SPAWN_POCKET_RADIUS
    }

    /// The final material of voxel `p`.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        if self.in_shell(p) {
            SHELL
        } else if self.in_pocket(p) {
            AIR
        } else {
            self.base(p)
        }
    }

    /// The brick with minimum voxel `b`: uniform from its corners when they allow it, else
    /// evaluated per voxel.
    pub fn brick(&self, b: [i32; 3]) -> Brick {
        let hi = b.map(|v| v + BRICK_EDGE - 1);
        let near_shell = self.bounded
            && (0..3).any(|k| {
                b[k] < self.extent.min.0[k] * CHUNK_EDGE + SHELL_THICKNESS
                    || hi[k] >= self.extent.max.0[k] * CHUNK_EDGE - SHELL_THICKNESS
            });
        let s = self.spawn().0;
        let pocket_near: i64 = (0..3)
            .map(|k| (i64::from(s[k].clamp(b[k], hi[k])) - i64::from(s[k])).pow(2))
            .sum();
        let near_pocket = pocket_near <= SPAWN_POCKET_RADIUS * SPAWN_POCKET_RADIUS;
        if !near_shell
            && !near_pocket
            && let Some(m) = self.uniform_from_corners(b, hi)
        {
            return Brick::Uniform(m);
        }
        // Every octave's lattice cell is at least a brick and brick-aligned, so one set of
        // corners per noise serves all 512 voxels.
        let (dn, dd) = self.density_noise();
        let on = self.ore_noise();
        let ocell = on.cell_of(b);
        let (dc, ddc, oc) = (
            dn.corners(dn.cell_of(b)),
            dd.corners(dd.cell_of(b)),
            on.corners(ocell),
        );
        // The ore cell is at least a brick and brick-aligned, so the whole brick climbs to one
        // peak: its row is found at the brick's first ore voxel and kept for the rest.
        let one = self.kinds.is_one();
        let mut kind = one.then_some(self.kinds.ids[1]);
        Brick::from_fn(|l| {
            let p = [0, 1, 2].map(|k| b[k] + l[k]);
            if self.in_shell(p) {
                SHELL
            } else if self.in_pocket(p)
                || dn.interpolate(&dc, p) + (dd.interpolate(&ddc, p) >> FINE_SHIFT) > AIR_ABOVE
            {
                AIR
            } else if on.interpolate(&oc, p) > ORE_ABOVE {
                *kind.get_or_insert_with(|| {
                    self.kinds
                        .of_draw(kind_draw(self.seed, climb(&on, ocell, &oc)))
                })
            } else {
                ROCK
            }
        })
    }

    /// The material of every voxel in `lo..=hi` when the corner values prove it uniform.
    fn uniform_from_corners(&self, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
        let corners: [[i32; 3]; 8] =
            std::array::from_fn(|i| [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] }));
        let d = corners.map(|c| self.density(c));
        if d.iter().all(|&v| v > AIR_ABOVE + MARGIN) {
            return Some(AIR);
        }
        if !d.iter().all(|&v| v <= AIR_ABOVE - MARGIN) {
            return None;
        }
        let ore = self.ore_noise();
        corners
            .iter()
            .all(|&c| ore.sample(c) <= ORE_ABOVE - MARGIN)
            .then_some(ROCK)
    }
}

/// The `--castle` hall's air before its noise, as voxel half-open ranges per axis: 80 x 80 x
/// 48 m around the castle's box, its floor at `z = 12`.
pub const HALL_LO: [i32; 3] = [-18, -368, 12];
/// The exclusive upper corner of the hall's air before its noise.
pub const HALL_HI: [i32; 3] = [782, 432, 492];
/// The most voxels the hall's noise pushes a wall or the ceiling outward.
pub const HALL_NOISE: i32 = 16;
/// The bottom of the rock plinth under the hall, inclusive; the plinth's top is the floor.
pub const PLINTH_BOTTOM: i32 = -138;

/// `--castle`'s base: the unbounded cave with a hall of air carved in it and a plinth of solid
/// rock under the hall's floor, so a building stamped on the floor stands on rock and what it
/// carves below the floor is carved from rock, not from the cave's voids.
///
/// The hall is the box [`HALL_LO`]..[`HALL_HI`] with each of its four walls and its ceiling
/// pushed outward by 0 to [`HALL_NOISE`] voxels of value noise (one 2D field per face, sampled
/// on a 32-voxel lattice); the floor is flat. The plinth is solid [`ROCK`] for `z` in
/// [`PLINTH_BOTTOM`]..`HALL_LO.z` under the hall's footprint grown by [`HALL_NOISE`], and wins
/// over the cave's spawn pocket. Everywhere else the cave's own voxels. Pure integer, like
/// [`CaveSource`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HallSource {
    pub cave: CaveSource,
}

impl HallSource {
    /// The hall in the unbounded cave of `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            cave: CaveSource::unbounded(seed),
        }
    }

    /// How far face `face` (0 and 1: low and high x; 2 and 3: low and high y; 4: the
    /// ceiling) is pushed outward at the face's coordinates `(a, b)`: 0 to [`HALL_NOISE`].
    fn push(&self, face: i32, a: i32, b: i32) -> i32 {
        let n = ValueNoise::new(self.cave.seed ^ 0x4A11_0000_0000_0000, 5);
        let s = n.sample([a, b, face * 4096]);
        (((s + 32768) * i64::from(HALL_NOISE + 1)) >> 16) as i32
    }

    /// Whether voxel `p` is the hall's air.
    pub fn in_hall(&self, p: [i32; 3]) -> bool {
        let [x, y, z] = p;
        let outer = |k: usize, c: i32| c >= HALL_LO[k] - HALL_NOISE && c < HALL_HI[k] + HALL_NOISE;
        if z < HALL_LO[2] || !outer(0, x) || !outer(1, y) || !outer(2, z) {
            return false;
        }
        x >= HALL_LO[0] - self.push(0, y, z)
            && x < HALL_HI[0] + self.push(1, y, z)
            && y >= HALL_LO[1] - self.push(2, x, z)
            && y < HALL_HI[1] + self.push(3, x, z)
            && z < HALL_HI[2] + self.push(4, x, y)
    }

    fn in_plinth(&self, p: [i32; 3]) -> bool {
        (PLINTH_BOTTOM..HALL_LO[2]).contains(&p[2])
            && (0..2).all(|k| p[k] >= HALL_LO[k] - HALL_NOISE && p[k] < HALL_HI[k] + HALL_NOISE)
    }

    /// The final material of voxel `p`.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        if self.in_plinth(p) {
            ROCK
        } else if self.in_hall(p) {
            AIR
        } else {
            self.cave.material(p)
        }
    }

    /// The brick with minimum voxel `b`: air inside the hall's noiseless box, rock inside the
    /// plinth, the cave's brick clear of both, else evaluated per voxel.
    pub fn brick(&self, b: [i32; 3]) -> Brick {
        let hi = b.map(|v| v + BRICK_EDGE - 1);
        let within = |lo: [i32; 3], top: [i32; 3]| (0..3).all(|k| b[k] >= lo[k] && hi[k] < top[k]);
        let g = HALL_NOISE;
        if within(HALL_LO, HALL_HI) {
            return Brick::Uniform(AIR);
        }
        let foot_lo = [HALL_LO[0] - g, HALL_LO[1] - g, PLINTH_BOTTOM];
        let foot_hi = [HALL_HI[0] + g, HALL_HI[1] + g, HALL_LO[2]];
        if within(foot_lo, foot_hi) {
            return Brick::Uniform(ROCK);
        }
        let outer_hi = [HALL_HI[0] + g, HALL_HI[1] + g, HALL_HI[2] + g];
        let clear = (0..3).any(|k| hi[k] < foot_lo[k] || b[k] >= outer_hi[k]);
        if clear {
            return self.cave.brick(b);
        }
        Brick::from_fn(|l| self.material([0, 1, 2].map(|k| b[k] + l[k])))
    }
}

impl WorldSource for HallSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let b = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
            out.set_brick(slot, self.brick(b));
        }
    }

    /// Direct: each brick that meets the box built as [`WorldSource::chunk`] builds it.
    fn halo(&self, out: &mut Halo) {
        fill_from_bricks(out, |b| self.brick(b));
    }
}

/// Voxels of rock around a [`RoomSource`]'s air: 2 m at 10 cm.
pub const ROOM_ROCK: i32 = 20;

/// `--room`: a closed cube of air `edge` voxels on a side inside [`ROOM_ROCK`] voxels of
/// [`ROCK`] on every side, the extent the smallest whole number of chunks holding both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomSource {
    pub edge: i32,
    pub extent: ChunkExtent,
}

impl RoomSource {
    pub fn new(edge: i32) -> Self {
        let edge = edge.max(1);
        let chunks = (edge + 2 * ROOM_ROCK + CHUNK_EDGE - 1) / CHUNK_EDGE;
        Self {
            edge,
            extent: ChunkExtent::new([0, 0, 0], [chunks; 3]),
        }
    }

    /// The air's centre voxel.
    pub fn spawn(&self) -> VoxelCoord {
        VoxelCoord([ROOM_ROCK + self.edge / 2; 3])
    }

    /// Whether voxel coordinate `c` lies inside the air on one axis.
    fn inside(&self, c: i32) -> bool {
        (ROOM_ROCK..ROOM_ROCK + self.edge).contains(&c)
    }

    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        if p.iter().all(|&c| self.inside(c)) {
            AIR
        } else {
            ROCK
        }
    }
}

impl WorldSource for RoomSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let lo = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
            let hi = lo.map(|v| v + BRICK_EDGE - 1);
            // A brick wholly inside the air on every axis is air; one wholly outside on any
            // axis is rock.
            let brick = if (0..3).all(|k| self.inside(lo[k]) && self.inside(hi[k])) {
                Brick::Uniform(AIR)
            } else if (0..3).any(|k| hi[k] < ROOM_ROCK || lo[k] >= ROOM_ROCK + self.edge) {
                Brick::Uniform(ROCK)
            } else {
                Brick::from_fn(|l| self.material([0, 1, 2].map(|k| lo[k] + l[k])))
            };
            out.set_brick(slot, brick);
        }
    }
}

impl WorldSource for CaveSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let b = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
            out.set_brick(slot, self.brick(b));
        }
    }

    /// Direct: each brick that meets the box built as [`WorldSource::chunk`] builds it. The
    /// cave has no coarse path, so the default `coarse_halo` answers `Unsupported` on its
    /// first ask.
    fn halo(&self, out: &mut Halo) {
        fill_from_bricks(out, |b| self.brick(b));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cave(seed: u64) -> CaveSource {
        CaveSource::new(seed, ChunkExtent::new([0, 0, 0], [4, 4, 4]))
    }

    /// Three kinds with the dim at id 5 and the beacon at id 6, as the cave's table composes
    /// them without the castle.
    const THREE: OreKinds = OreKinds {
        ids: [5, ORE, 6],
        shares: OreKinds::THREE_SHARES,
    };

    /// Three kinds at a third each, so a small sample holds every kind's row.
    const EVEN: OreKinds = OreKinds {
        ids: [5, ORE, 6],
        shares: [21845, 21845],
    };

    /// The early-out never disagrees with evaluating every voxel, under one kind and three.
    #[test]
    fn corner_early_out_matches_per_voxel_evaluation() {
        for kinds in [OreKinds::ONE, THREE, EVEN] {
            let c = cave(0x5EED_0001).with_ore_kinds(kinds);
            let mut uniform = 0;
            let mut seen = [false; 7];
            for bz in 0..12 {
                for by in 0..12 {
                    for bx in 0..12 {
                        let b = [bx, by, bz].map(|v| 8 + v * BRICK_EDGE);
                        let fast = c.brick(b);
                        let slow = Brick::from_fn(|l| c.material([0, 1, 2].map(|k| b[k] + l[k])));
                        assert_eq!(fast, slow, "brick at {b:?}");
                        uniform += i32::from(!fast.is_full());
                        for i in 0..BRICK_EDGE * BRICK_EDGE * BRICK_EDGE {
                            seen[usize::from(fast.get(i as usize))] = true;
                        }
                    }
                }
            }
            // Most of the sample is uniform, so the early-out is doing work.
            assert!(uniform > 12 * 12 * 12 / 2, "{uniform}");
            // The sample holds every kind's row, so both paths chose kinds; at the default
            // shares its veins climb to no beacon peak, which `EVEN`'s sample holds.
            let rows = if kinds == THREE {
                &kinds.ids[..2]
            } else {
                &kinds.ids[..]
            };
            for &id in rows {
                assert!(seen[usize::from(id)], "{kinds:?}: no voxel of {id}");
            }
        }
    }

    /// Chunks `[0, 2)^3` of the bounded cave of `seed` over `[0, 2)^3`.
    fn chunks_of(c: CaveSource) -> Vec<Chunk> {
        let mut out = Vec::new();
        for z in 0..2 {
            for y in 0..2 {
                for x in 0..2 {
                    let mut ch = Chunk::default();
                    c.chunk(ChunkCoord([x, y, z]), &mut ch);
                    out.push(ch);
                }
            }
        }
        out
    }

    fn small(seed: u64) -> CaveSource {
        CaveSource::new(seed, ChunkExtent::new([0, 0, 0], [2, 2, 2]))
    }

    /// Every voxel of `chunks`, chunk by chunk, brick slot by slot.
    fn voxels(chunks: &[Chunk]) -> impl Iterator<Item = MaterialId> + '_ {
        chunks.iter().flat_map(|ch| {
            (0..CHUNK_BRICKS).flat_map(move |s| {
                let b = ch.brick(s);
                (0..BRICK_EDGE * BRICK_EDGE * BRICK_EDGE).map(move |i| b.get(i as usize))
            })
        })
    }

    /// `OreKinds::ONE` generates the cave's bytes as a source without a kinds call does.
    #[test]
    fn one_kind_is_the_cave_without_kinds() {
        assert_eq!(small(7).kinds, OreKinds::ONE);
        assert_eq!(
            chunks_of(small(7).with_ore_kinds(OreKinds::ONE)),
            chunks_of(small(7))
        );
        assert_eq!(small(7).version(), 1);
        assert_eq!(small(7).with_ore_kinds(THREE).version(), 2);
    }

    /// Under three kinds, the dim and beacon voxels mapped back to the ore give the one-kind
    /// cave's voxels exactly.
    #[test]
    fn the_kinds_only_relabel_the_ore() {
        let one = chunks_of(small(7));
        let three = chunks_of(small(7).with_ore_kinds(THREE));
        let back = |m: MaterialId| if m == 5 || m == 6 { ORE } else { m };
        let mut n = 0u64;
        for (a, b) in voxels(&one).zip(voxels(&three)) {
            assert_eq!(a, back(b));
            n += 1;
        }
        assert_eq!(n, 128 * 128 * 128);
    }

    /// The voxels of dim, ore and beacon in `[0, 2)^3` chunks of `seed`'s cave under three
    /// kinds.
    fn kind_counts(seed: u64) -> [u64; 3] {
        kind_counts_at(seed, THREE)
    }

    /// [`kind_counts`] under `kinds`.
    fn kind_counts_at(seed: u64, kinds: OreKinds) -> [u64; 3] {
        let mut n = [0u64; 3];
        for m in voxels(&chunks_of(small(seed).with_ore_kinds(kinds))) {
            if let Some(k) = kinds.ids.iter().position(|&i| i == m) {
                n[k] += 1;
            }
        }
        n
    }

    /// Seed 7's kinds over `[0, 2)^3` chunks, pinned: integer and seeded, so the same on every
    /// platform; seed 8's differ.
    #[test]
    fn the_kind_counts_are_seeded_and_pinned() {
        let seven = kind_counts(7);
        assert_eq!(seven, [129, 209, 81]);
        assert_ne!(kind_counts(8), seven);
    }

    /// The beacon's share at 1638 (`--beacon-share 2.5`) gives shares `[26214, 1638]`, at 3277
    /// the default's; one kind stays one. Seeds 7's and 12's kinds at 2.5 over `[0, 2)^3` chunks, pinned: the ore voxels
    /// are the default's, relabelled, no beacon voxel more, and the version is 3.
    #[test]
    fn the_beacon_share_moves_the_beacon_draw_only() {
        assert_eq!(THREE.with_beacon_share(3277), THREE);
        let half = THREE.with_beacon_share(1638);
        assert_eq!(half.shares, [26214, 1638]);
        assert_eq!(OreKinds::ONE.with_beacon_share(1638), OreKinds::ONE);
        // Seed 7's 81 beacon voxels (one vein) fall out of the halved draw; seed 12's 58 stay.
        for (seed, pinned) in [(7, [187, 232, 0]), (12, [101, 1018, 58])] {
            let (n, five) = (kind_counts_at(seed, half), kind_counts(seed));
            assert_eq!(n, pinned, "seed {seed}");
            assert_eq!(n.iter().sum::<u64>(), five.iter().sum::<u64>());
            assert!(n[2] <= five[2]);
        }
        assert_eq!(small(7).with_ore_kinds(half).version(), 3);
    }

    #[test]
    fn the_unbounded_cave_has_no_shell_and_a_fixed_pocket() {
        let bounded = cave(1);
        let open = CaveSource::unbounded(1);
        assert_eq!(open.spawn(), UNBOUNDED_SPAWN);
        assert_eq!(open.material([32, 32, 32]), AIR);
        assert_eq!(open.material([32 + 30, 32, 32]), AIR);
        // Where the bounded cave has its shell, the unbounded one has rock, ore or air.
        for p in [[0, 100, 100], [255, 100, 100], [-5000, 77, 1 << 20]] {
            assert_ne!(open.material(p), SHELL, "{p:?}");
        }
        assert_eq!(bounded.material([0, 100, 100]), SHELL);
        // Away from both pockets and the shell, both caves are the same noise.
        for p in [[10, 200, 40], [200, 20, 220], [100, 100, 10]] {
            assert_eq!(open.material(p), bounded.material(p), "{p:?}");
        }
        // The early-out agrees with per-voxel evaluation without a shell too.
        for b in [[-64, 0, 0], [1024, -512, 64], [24, 24, 24]] {
            let fast = open.brick(b);
            let slow = Brick::from_fn(|l| open.material([0, 1, 2].map(|k| b[k] + l[k])));
            assert_eq!(fast, slow, "brick at {b:?}");
        }
    }

    /// `--vault` puts the room 100 voxels along +x from the spawn and changes nothing else.
    #[test]
    fn the_vault_sits_ahead_of_the_spawn_inside_the_extent() {
        let c = cave(1);
        assert_eq!(c.vault_origin(), VoxelCoord([228, 128, 128]));
        let v = c.with_vault();
        // Chunk [3, 2, 2] holds the whole room (x 228..=243, y and z 128..=143).
        let coord = ChunkCoord([3, 2, 2]);
        let (mut plain, mut vaulted) = (Chunk::default(), Chunk::default());
        c.chunk(coord, &mut plain);
        v.chunk(coord, &mut vaulted);
        let at = |ch: &Chunk, p: [i32; 3]| {
            let p = VoxelCoord(p);
            ch.brick(p.brick_slot()).get(p.index_in_brick())
        };
        assert_eq!(at(&vaulted, [228, 128, 128]), SHELL);
        assert_eq!(at(&vaulted, [243, 143, 143]), SHELL);
        assert_eq!(at(&vaulted, [235, 128, 135]), SHELL);
        assert_eq!(at(&vaulted, [235, 135, 135]), AIR);
        let mut differ = 0;
        for z in 128..192 {
            for y in 128..192 {
                for x in 192..256 {
                    let p = [x, y, z];
                    let inside =
                        (0..3).all(|k| p[k] >= [228, 128, 128][k] && p[k] <= [243, 143, 143][k]);
                    if inside {
                        differ += i32::from(at(&plain, p) != at(&vaulted, p));
                    } else {
                        assert_eq!(at(&plain, p), at(&vaulted, p), "{p:?}");
                    }
                }
            }
        }
        assert!(differ > 0);
        // Other chunks are the plain cave's.
        let (mut a, mut b) = (Chunk::default(), Chunk::default());
        c.chunk(ChunkCoord([2, 2, 2]), &mut a);
        v.chunk(ChunkCoord([2, 2, 2]), &mut b);
        assert_eq!(a, b);

        // On a small extent the room is clamped inside it: x at most 128 - 16.
        let small = CaveSource::new(1, ChunkExtent::new([0, 0, 0], [2, 2, 2]));
        assert_eq!(small.vault_origin(), VoxelCoord([112, 64, 64]));
        // Unbounded: no clamp.
        assert_eq!(
            CaveSource::unbounded(1).vault_origin(),
            VoxelCoord([132, 32, 32])
        );
    }

    /// The hall is air inside its noiseless box and rock on its plinth, its walls move
    /// outward only, and the brick early-outs agree with the voxels around every face.
    #[test]
    fn the_hall_is_air_over_a_rock_plinth_and_its_bricks_match_its_voxels() {
        let h = HallSource::new(1);
        assert_eq!(h.material([32, 32, 32]), AIR, "the spawn");
        assert_eq!(h.material([32, 32, 0]), ROCK, "under the floor");
        assert_eq!(
            h.material([32, 32, 11]),
            ROCK,
            "the pocket's lower half stays rock"
        );
        assert_eq!(h.material([-18, -368, 12]), AIR);
        assert_eq!(h.material([781, 431, 491]), AIR);
        assert_eq!(h.material([400, 32, PLINTH_BOTTOM]), ROCK);
        // Past the noise on every side the cave's own voxels.
        for p in [
            [-35, 32, 100],
            [798, 32, 100],
            [400, -385, 100],
            [400, 448, 100],
            [400, 32, 508],
        ] {
            assert_eq!(h.material(p), h.cave.material(p), "{p:?}");
        }
        // The noise reaches past the box somewhere on each face.
        let pushed = |f: i32| (0..800).step_by(7).any(|a| h.push(f, a - 300, 100) > 0);
        assert!((0..5).all(pushed));
        for b in [
            [-24, 24, 24],
            [-40, -376, 8],
            [776, 424, 488],
            [400, 32, 488],
            [400, 440, 200],
            [-40, 32, -144],
            [0, 0, 0],
            [800, 0, 100],
        ] {
            let fast = h.brick(b);
            let slow = Brick::from_fn(|l| h.material([0, 1, 2].map(|k| b[k] + l[k])));
            assert_eq!(fast, slow, "brick at {b:?}");
        }
    }

    #[test]
    fn a_room_is_a_closed_cube_of_air_in_two_meters_of_rock() {
        let r = RoomSource::new(120);
        // 120 + 40 voxels fit in 3 chunks.
        assert_eq!(r.extent, ChunkExtent::new([0, 0, 0], [3, 3, 3]));
        assert_eq!(r.spawn(), VoxelCoord([80, 80, 80]));
        assert_eq!(r.material([20, 20, 20]), AIR);
        assert_eq!(r.material([139, 139, 139]), AIR);
        assert_eq!(r.material([19, 80, 80]), ROCK);
        assert_eq!(r.material([140, 80, 80]), ROCK);
        // The brick early-outs agree with the voxels.
        for c in [[0, 0, 0], [0, 1, 1], [1, 1, 1], [2, 2, 2], [1, 2, 0]] {
            let coord = ChunkCoord(c);
            let mut chunk = Chunk::default();
            r.chunk(coord, &mut chunk);
            let base = coord.min_voxel().0;
            for slot in 0..CHUNK_BRICKS {
                let b = brick_of_slot(slot);
                let lo = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
                let slow = Brick::from_fn(|l| r.material([0, 1, 2].map(|k| lo[k] + l[k])));
                assert_eq!(*chunk.brick(slot), slow, "brick {lo:?}");
            }
        }
    }

    #[test]
    fn shell_is_indestructible_and_the_pocket_is_air() {
        let c = cave(1);
        assert!(crate::cave_materials().is_indestructible(SHELL));
        assert_eq!(c.material([0, 100, 100]), SHELL);
        assert_eq!(c.material([255, 100, 100]), SHELL);
        assert_eq!(c.material([128, 128, 128]), AIR);
        assert_eq!(c.material([128 + 30, 128, 128]), AIR);
        assert_eq!(c.spawn(), VoxelCoord([128, 128, 128]));
    }
}
