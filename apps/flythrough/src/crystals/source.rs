//! Endless streamed seven-hue Naica crystal cave `WorldSource` (pure integer math, zero floats).

use svet_world::hash::{ValueNoise, hash3};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, MaterialId, VoxelCoord, WorldSource,
    layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot},
};

use crate::cave::ROCK;
use crate::showcase::{AMETHYST, CITRINE, CRYSTAL, EMBER, JADE, ROSE, SAPPHIRE};

use super::habits::{build_crust_shelf, build_hero_atrium, build_rosette};
use super::prism::{
    FacetSpec, K, Prism, eval_prisms, norm_k, pick_surface_dir, roll_cs, tangent_axes,
};
use super::{CRYSTAL_HUES, SPAWN};

/// Macro cell edge for interlocking multi-beam crystal chambers (2 chunks = 12.8 m).
const MEGA_CELL: i32 = CHUNK_EDGE * 2;
/// Maximum axis-aligned reach (voxels) of any mega-beam or root cluster outside its macro cell.
const MAX_MEGA_REACH: i32 = 160;

/// Coarse cell edge for dense basal cauliflower rosettes and wall crusts (1 chunk = 6.4 m).
const ROSETTE_CELL: i32 = CHUNK_EDGE;
/// Maximum axis-aligned reach (voxels) of any rosette blade outside its coarse cell.
const MAX_ROSETTE_REACH: i32 = 64;

/// Density threshold above which a voxel is cavern air (~38-45% air: wide interconnected
/// subterranean chambers with solid rock floors, walls, arches and ceilings).
const AIR_ABOVE: i64 = 3600;
/// Medium octave shift (1/4 weight).
const MID_SHIFT: u32 = 2;
/// Fine octave shift (1/8 weight).
const FINE_SHIFT: u32 = 3;
/// Corner-bound rounding slack across the three brick-aligned octaves.
const MARGIN: i64 = 12;

/// Hydrothermal mineralization chamber threshold (`vein_n + vein_mid_n / 2`):
/// below [`MINERAL_CHAMBER`] (~45-55% of cavern volume) fault tunnels stay 100% completely
/// bare dark fractured host rock (`0` crystals, zero lone sticks); above [`MINERAL_CHAMBER`]
/// mineralized cathedral chambers grow interlocking multi-beam sprays (`2–4` crisscrossing
/// girders) anchored in dense basal cauliflower rosette beds and tabular crust shelves.
const MINERAL_CHAMBER: i64 = 650;

/// Spawn atrium ellipsoid centre, semi-axes and undulating floor height (voxels).
const ATRIUM_CENTER: [i64; 3] = [56, 32, 28];
const ATRIUM_AXES: [i64; 3] = [84, 72, 48];
const ATRIUM_FLOOR_Z: i64 = 2;
const ATRIUM_FLOOR_THICK: i64 = 12;
const ATRIUM_K: i64 = 1 << 16;

/// Minimum clearance (voxels) between any crystal prism and [`SPAWN`].
const SPAWN_EYE_CLEAR: i64 = 22;

const MACRO_SALT: u64 = 0xC275_7A10_0000_0001;
const MID_SALT: u64 = 0xC275_7A10_0000_0002;
const FINE_SALT: u64 = 0xC275_7A10_0000_0003;
const VEIN_SALT: u64 = 0xC275_7A10_0000_0007;
const VEIN_MID_SALT: u64 = 0xC275_7A10_0000_0008;
const HUE_SALT: u64 = 0xC275_7A10_0000_0009;
const MEGA_SALT: u64 = 0xC275_7A10_0000_000A;
const ROSETTE_SALT: u64 = 0xC275_7A10_0000_000B;
const PRISM_SALT: u64 = 0xC275_7A10_0000_0005;

/// Regional `(primary, secondary)` hue pairs so chambers read as coherent hydrothermal veins
/// while every one of the 7 crystal hues appears equally across the cavern.
const VEIN_PALETTES: [(MaterialId, MaterialId); 7] = [
    (CRYSTAL, SAPPHIRE),
    (AMETHYST, ROSE),
    (CITRINE, EMBER),
    (JADE, CRYSTAL),
    (SAPPHIRE, AMETHYST),
    (ROSE, CITRINE),
    (EMBER, JADE),
];

/// Six cardinal directions used when searching opposing cavern surfaces around a chamber hub.
const CARDINALS: [[i64; 3]; 6] = [
    [0, 0, -1],
    [0, 0, 1],
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
];

/// Endless streamed seven-hue crystal cave world source.
#[derive(Clone, Debug)]
pub struct CrystalCaveSource {
    pub seed: u64,
    macro_n: ValueNoise,
    mid_n: ValueNoise,
    fine_n: ValueNoise,
    vein_n: ValueNoise,
    vein_mid_n: ValueNoise,
    hue_n: ValueNoise,
    hero_prisms: Vec<Prism>,
    hero_lo: [i32; 3],
    hero_hi: [i32; 3],
}

impl CrystalCaveSource {
    /// Constructs a seeded endless crystal cave source.
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            seed,
            macro_n: ValueNoise::new(seed ^ MACRO_SALT, 7),
            mid_n: ValueNoise::new(seed ^ MID_SALT, 6),
            fine_n: ValueNoise::new(seed ^ FINE_SALT, 4),
            vein_n: ValueNoise::new(seed ^ VEIN_SALT, 7),
            vein_mid_n: ValueNoise::new(seed ^ VEIN_MID_SALT, 6),
            hue_n: ValueNoise::new(seed ^ HUE_SALT, 7),
            hero_prisms: Vec::new(),
            hero_lo: [i32::MAX; 3],
            hero_hi: [i32::MIN; 3],
        };
        let hero = build_hero_atrium(
            seed,
            SPAWN.0.map(i64::from),
            SPAWN_EYE_CLEAR,
            |x, y| s.atrium_floor_z(x, y),
            |x, y, z0| s.ceiling_at(x, y, z0),
        );
        for p in hero {
            for a in 0..3 {
                s.hero_lo[a] = s.hero_lo[a].min(p.lo[a]);
                s.hero_hi[a] = s.hero_hi[a].max(p.hi[a]);
            }
            s.hero_prisms.push(p);
        }
        s
    }

    /// The spawn voxel in the open crystal atrium.
    pub fn spawn(&self) -> VoxelCoord {
        SPAWN
    }

    /// Raw three-octave cavern density at `p`.
    fn density(&self, p: [i32; 3]) -> i64 {
        self.macro_n.sample(p)
            + (self.mid_n.sample(p) >> MID_SHIFT)
            + (self.fine_n.sample(p) >> FINE_SHIFT)
    }

    /// Low-frequency 3D hydrothermal mineralization field separating bare tunnels from
    /// mineralized cathedral chambers.
    fn mineral_at(&self, p: [i32; 3]) -> i64 {
        self.vein_n.sample(p) + (self.vein_mid_n.sample(p) >> 1)
    }

    /// Regional hydrothermal `(primary, secondary)` hue pair at `p`.
    fn vein_palette_at(&self, p: [i32; 3]) -> (MaterialId, MaterialId) {
        let n = self.hue_n.sample(p);
        let idx = (((n + 32768) >> 13)
            + i64::from(p[0].div_euclid(MEGA_CELL)) * 2
            + i64::from(p[1].div_euclid(MEGA_CELL)) * 3
            + i64::from(p[2].div_euclid(MEGA_CELL)) * 5)
            .rem_euclid(VEIN_PALETTES.len() as i64) as usize;
        VEIN_PALETTES[idx]
    }

    /// Picks a crystal hue from the local vein palette with occasional contrasting accents.
    fn pick_hue(&self, p: [i32; 3], h: u64) -> (MaterialId, MaterialId) {
        let (primary, secondary) = self.vein_palette_at(p);
        match h % 10 {
            0..=5 => (primary, secondary),
            6..=8 => (secondary, primary),
            _ => (
                CRYSTAL_HUES[((h >> 8) as usize) % CRYSTAL_HUES.len()],
                primary,
            ),
        }
    }

    /// Horizontal ellipsoid footprint term `q_xy` of the spawn atrium, fixed-point `ATRIUM_K`.
    fn atrium_q_xy(x: i64, y: i64) -> i64 {
        let dx = x - ATRIUM_CENTER[0];
        let dy = y - ATRIUM_CENTER[1];
        dx * dx * ATRIUM_K / (ATRIUM_AXES[0] * ATRIUM_AXES[0])
            + dy * dy * ATRIUM_K / (ATRIUM_AXES[1] * ATRIUM_AXES[1])
    }

    /// Full 3D ellipsoid term `q` of the spawn atrium, fixed-point `ATRIUM_K`.
    fn atrium_q(p: [i32; 3]) -> i64 {
        let dz = i64::from(p[2]) - ATRIUM_CENTER[2];
        Self::atrium_q_xy(i64::from(p[0]), i64::from(p[1]))
            + dz * dz * ATRIUM_K / (ATRIUM_AXES[2] * ATRIUM_AXES[2])
    }

    /// Gently undulating floor height inside the spawn atrium.
    fn atrium_floor_z(&self, x: i32, y: i32) -> i64 {
        ATRIUM_FLOOR_Z + (self.fine_n.sample([x, y, 0]) >> 13)
    }

    /// Whether `p` is air before crystal prisms are stamped (natural caverns + spawn atrium).
    fn base_air(&self, p: [i32; 3]) -> bool {
        let qxy = Self::atrium_q_xy(i64::from(p[0]), i64::from(p[1]));
        if qxy <= ATRIUM_K {
            let floor = self.atrium_floor_z(p[0], p[1]);
            let z = i64::from(p[2]);
            if z <= floor && z > floor - ATRIUM_FLOOR_THICK {
                return false;
            }
            if z > floor && Self::atrium_q(p) <= ATRIUM_K {
                return true;
            }
        }
        self.density(p) > AIR_ABOVE
    }

    /// Whether box `lo..=hi` can intersect the spawn atrium or its floor slab.
    fn box_near_atrium(lo: [i32; 3], hi: [i32; 3]) -> bool {
        let min_b = [
            (ATRIUM_CENTER[0] - ATRIUM_AXES[0] - 4) as i32,
            (ATRIUM_CENTER[1] - ATRIUM_AXES[1] - 4) as i32,
            (ATRIUM_FLOOR_Z - ATRIUM_FLOOR_THICK - 6) as i32,
        ];
        let max_b = [
            (ATRIUM_CENTER[0] + ATRIUM_AXES[0] + 4) as i32,
            (ATRIUM_CENTER[1] + ATRIUM_AXES[1] + 4) as i32,
            (ATRIUM_CENTER[2] + ATRIUM_AXES[2] + 4) as i32,
        ];
        (0..3).all(|k| lo[k] <= max_b[k] && hi[k] >= min_b[k])
    }

    fn ceiling_at(&self, x: i32, y: i32, z_start: i32) -> i64 {
        let mut z = z_start;
        while z < 115 && self.base_air([x, y, z]) {
            z += 1;
        }
        i64::from(z)
    }

    /// Locates an open cavern hub inside mineralized macro cell `cell` away from the spawn atrium.
    fn find_chamber_hub(&self, cell: [i32; 3], base: [i32; 3]) -> Option<[i64; 3]> {
        for probe in 0..12 {
            let hp = hash3(
                self.seed ^ MEGA_SALT,
                [
                    cell[0].wrapping_mul(16).wrapping_add(probe),
                    cell[1],
                    cell[2],
                ],
            );
            let p = [
                base[0] + 16 + ((hp >> 4) % 96) as i32,
                base[1] + 16 + ((hp >> 12) % 96) as i32,
                base[2] + 16 + ((hp >> 20) % 96) as i32,
            ];
            if Self::atrium_q(p) <= ATRIUM_K || self.mineral_at(p) < MINERAL_CHAMBER {
                continue;
            }
            if self.base_air(p)
                && self.base_air([p[0] + 8, p[1], p[2]])
                && self.base_air([p[0], p[1], p[2] + 8])
            {
                return Some(p.map(i64::from));
            }
        }
        None
    }

    /// Appends an interlocking Naica multi-beam spray (`2..=4` crisscrossing colossal girders
    /// `6–13 m` long at contrasting angles) anchored in dense basal cauliflower rosettes and
    /// chunky tabular crust shelves inside mineralized macro cell `cell` (`128`-voxel edge).
    ///
    /// Never emits an isolated single beam: if a pocket cannot seat at least `2` crisscrossing
    /// mega-beams, it emits nothing (leaving rosette cells or bare rock to occupy the space).
    pub(super) fn mega_cell_prisms(&self, cell: [i32; 3], out: &mut Vec<Prism>) {
        let base = cell.map(|v| v * MEGA_CELL);
        let center = base.map(|v| v + MEGA_CELL / 2);
        if self.mineral_at(center) < MINERAL_CHAMBER {
            return;
        }
        let h_cell = hash3(self.seed ^ MEGA_SALT, [cell[0], cell[1], cell[2] ^ 0x55AA]);
        // ~67% of mineralized macro cells form mega-beam cathedrals; the rest hold rosette
        // beds so mineralized chambers vary organically in density.
        if h_cell.is_multiple_of(3) {
            return;
        }
        let target_beams = 2 + ((h_cell >> 4) % 3) as usize; // 2..=4 crisscrossing beams
        let spawn = SPAWN.0.map(i64::from);

        let Some(hub) = self.find_chamber_hub(cell, base) else {
            return;
        };

        // Unified hydrothermal hue for this multi-beam chamber spray so whole glowing girders,
        // whole translucent twin girders and their basal rosettes share the exact same color.
        let (spray_hue, _) = self.pick_hue(hub.map(|v| v as i32), h_cell >> 16);

        // Anchor 2..=4 beams from contrasting surrounding rock walls/floor/ceiling crisscrossing
        // through the shared chamber hub (never a single lone stick).
        type SprayBeam = ([i64; 3], [i64; 3], FacetSpec, [i64; 3], [i64; 3]);
        let mut spray_beams: Vec<SprayBeam> = Vec::new();
        for slot in 0..12 {
            if spray_beams.len() >= target_beams {
                break;
            }
            let h = hash3(
                self.seed ^ PRISM_SALT,
                [
                    cell[0].wrapping_mul(32).wrapping_add(slot),
                    cell[1],
                    cell[2],
                ],
            );
            let dir_idx = ((h_cell as usize) + slot as usize) % CARDINALS.len();
            let search = CARDINALS[dir_idx];
            let (tu_ax, tv_ax) = tangent_axes(search);
            let off_u = ((h % 37) as i64) - 18;
            let off_v = (((h >> 8) % 37) as i64) - 18;
            let start = [0, 1, 2].map(|k| (hub[k] + tu_ax[k] * off_u + tv_ax[k] * off_v) as i32);
            if !self.base_air(start) {
                continue;
            }
            // March from open cavern into rock along `search`; beam grows along `-search`.
            let Some(foot) = self.march_air_to_rock(start, search, 60, 4) else {
                continue;
            };
            let foot_i32 = foot.map(|v| v as i32);
            if Self::atrium_q(foot_i32) <= ATRIUM_K || self.mineral_at(foot_i32) < MINERAL_CHAMBER {
                continue;
            }
            let out_dir = search.map(|v| -v);
            // Aim back across the chamber hub with deliberate lateral crisscross skew so beams
            // intersect in mid-air like a Naica truss rather than converging to one point.
            let (cs, sn) = roll_cs(((h >> 16) as usize) + slot as usize * 3);
            let skew_r = 10 + ((h >> 22) % 16) as i64;
            let aim_target = [0, 1, 2]
                .map(|k| hub[k] + tu_ax[k] * ((cs * skew_r) / K) + tv_ax[k] * ((sn * skew_r) / K));
            let raw_dir = [0, 1, 2].map(|k| aim_target[k] - foot[k]);
            let dir_k = norm_k(raw_dir);
            // Verify open chamber space along the first 2.2 m out of the rock wall.
            let p1 = [0, 1, 2].map(|k| (foot[k] + (dir_k[k] * 10) / K) as i32);
            let p2 = [0, 1, 2].map(|k| (foot[k] + (dir_k[k] * 22) / K) as i32);
            if !self.base_air(p1) || !self.base_air(p2) {
                continue;
            }

            let len = 64 + ((h >> 32) % 64) as i64; // 6.4..12.7 m colossal girder
            let r_wide = 5 + ((h >> 40) % 4) as i64; // 5..=8 voxels (1.0..1.6 m wide blade)
            let a = [0, 1, 2].map(|k| foot[k] - (dir_k[k] * 6) / K);
            let b = [0, 1, 2].map(|k| foot[k] + (dir_k[k] * len) / K);
            let spec = FacetSpec::new(
                r_wide,
                1600 + (((h >> 44) % 360) as i64),
                83 + (((h >> 50) % 5) as i64),
                460 + (((h >> 54) % 180) as i64),
                (((h >> 58) % 5) as i64 - 2) * 85,
                ((h >> 28) & 15) as usize,
            );
            let probe = Prism::new(a, b, spec, spray_hue);
            if !probe.clears_point(spawn, SPAWN_EYE_CLEAR)
                || !probe.within_cell_reach(base, MEGA_CELL, MAX_MEGA_REACH)
            {
                continue;
            }
            spray_beams.push((a, b, spec, foot, out_dir));
        }

        // Strict anti-lone-stick rule: never emit a solitary mega-beam!
        let beam_count = spray_beams.len();
        if beam_count < 2 {
            return;
        }

        for (idx, (a, b, spec, foot, out_dir)) in spray_beams.into_iter().enumerate() {
            // Pair 33–50% whole glowing mega-beams with 50–67% whole translucent companion
            // mega-beams of the exact same hue inside the spray (at least 1 of each).
            let beam = if idx == 0 || (beam_count >= 4 && idx == 2) {
                Prism::new(a, b, spec, spray_hue)
            } else {
                Prism::translucent(a, b, spec, spray_hue)
            };
            out.push(beam);
            // Anchor every mega-beam spray in dense basal cauliflower rosettes & crust shelves
            // of the exact same hue so glowing & transparent blades erupt together from the roots.
            let hk = hash3(
                self.seed ^ PRISM_SALT,
                [
                    cell[0].wrapping_mul(32).wrapping_add(idx as i32 + 16),
                    cell[1],
                    cell[2],
                ],
            );
            let mut root_buf = Vec::new();
            if idx < 2 {
                build_rosette(
                    foot,
                    out_dir,
                    spray_hue,
                    self.seed ^ PRISM_SALT,
                    [cell[0].wrapping_mul(32) + idx as i32 + 16, cell[1], cell[2]],
                    hk,
                    &mut root_buf,
                );
            } else {
                build_crust_shelf(
                    foot,
                    out_dir,
                    spray_hue,
                    self.seed ^ PRISM_SALT,
                    [cell[0].wrapping_mul(32) + idx as i32 + 24, cell[1], cell[2]],
                    hk,
                    &mut root_buf,
                );
            }
            for rp in root_buf {
                if rp.clears_point(spawn, SPAWN_EYE_CLEAR)
                    && rp.within_cell_reach(base, MEGA_CELL, MAX_MEGA_REACH)
                {
                    out.push(rp);
                }
            }
        }
    }

    /// Appends dense radiating cauliflower rosettes and chunky wall crust beds anchored inside
    /// coarse cell `cell = [cx, cy, cz]` (`64`-voxel cell edge) within mineralized chambers.
    fn rosette_cell_prisms(&self, cell: [i32; 3], out: &mut Vec<Prism>) {
        let base = cell.map(|v| v * ROSETTE_CELL);
        let center = base.map(|v| v + ROSETTE_CELL / 2);
        if self.mineral_at(center) < MINERAL_CHAMBER {
            return;
        }
        let h_cell = hash3(self.seed ^ ROSETTE_SALT, cell);
        // Irregular clumping inside mineralized pockets (~30% hold 1..=2 dense rosette beds).
        let target: i32 = match h_cell % 20 {
            0..=13 => 0,
            14..=18 => 1,
            _ => 2,
        };
        if target == 0 {
            return;
        }

        let max_probes = target * 3 + 1;
        let mut placed = 0;
        let spawn = SPAWN.0.map(i64::from);
        for slot in 0..max_probes {
            if placed >= target {
                break;
            }
            let h = hash3(
                self.seed ^ ROSETTE_SALT,
                [
                    cell[0].wrapping_mul(8).wrapping_add(slot + 1),
                    cell[1],
                    cell[2],
                ],
            );
            let ox = 6 + (h % 52) as i32;
            let oy = 6 + ((h >> 8) % 52) as i32;
            let oz = 6 + ((h >> 16) % 52) as i32;
            let start = [base[0] + ox, base[1] + oy, base[2] + oz];
            let out_dir = pick_surface_dir(h >> 24);
            let Some(foot) = self.find_surface_in_box(base, ROSETTE_CELL, start, out_dir, 4) else {
                continue;
            };
            let foot_i32 = foot.map(|v| v as i32);
            if Self::atrium_q(foot_i32) <= ATRIUM_K || self.mineral_at(foot_i32) < MINERAL_CHAMBER {
                continue;
            }
            let p1 = [0, 1, 2].map(|k| (foot[k] + out_dir[k] * 6) as i32);
            let p2 = [0, 1, 2].map(|k| (foot[k] + out_dir[k] * 14) as i32);
            if !self.base_air(p1) || !self.base_air(p2) {
                continue;
            }
            let (mat_a, mat_b) = self.vein_palette_at(foot_i32);
            let hue = if ((h >> 36) & 3) == 0 { mat_b } else { mat_a };

            let mut buf = Vec::new();
            // 75% dense radiating cauliflower rosettes, 25% chunky tabular crust shelves.
            if ((h >> 40) & 3) != 0 {
                build_rosette(
                    foot,
                    out_dir,
                    hue,
                    self.seed ^ PRISM_SALT,
                    [cell[0].wrapping_mul(16) + slot, cell[1], cell[2]],
                    h,
                    &mut buf,
                );
            } else {
                build_crust_shelf(
                    foot,
                    out_dir,
                    hue,
                    self.seed ^ PRISM_SALT,
                    [cell[0].wrapping_mul(16) + slot + 8, cell[1], cell[2]],
                    h,
                    &mut buf,
                );
            }
            let mut kept = false;
            for pr in buf {
                if pr.clears_point(spawn, SPAWN_EYE_CLEAR)
                    && pr.within_cell_reach(base, ROSETTE_CELL, MAX_ROSETTE_REACH)
                {
                    out.push(pr);
                    kept = true;
                }
            }
            if kept {
                placed += 1;
            }
        }
    }

    /// Marches from open-air voxel `start` along `dir` up to `max_dist` voxels to locate the
    /// first rock surface voxel.
    fn march_air_to_rock(
        &self,
        start: [i32; 3],
        dir: [i64; 3],
        max_dist: i32,
        step: i32,
    ) -> Option<[i64; 3]> {
        let mut p = start;
        let steps = (max_dist / step).max(1);
        for _ in 0..steps {
            let next = [0, 1, 2].map(|k| p[k] + (dir[k] as i32) * step);
            if !self.base_air(next) {
                return Some(next.map(i64::from));
            }
            p = next;
        }
        None
    }

    /// Marches from `start` along `±out_dir` inside `[base, base + edge)` to locate a
    /// rock-to-air boundary (`foot` rock, next step air).
    fn find_surface_in_box(
        &self,
        base: [i32; 3],
        edge: i32,
        start: [i32; 3],
        out_dir: [i64; 3],
        step: i32,
    ) -> Option<[i64; 3]> {
        let start_air = self.base_air(start);
        let step_dir: [i32; 3] = if start_air {
            out_dir.map(|v| -(v as i32) * step)
        } else {
            out_dir.map(|v| (v as i32) * step)
        };
        let steps = (edge / step).clamp(1, 24);
        let mut p = start;
        for _ in 0..steps {
            let next = [0, 1, 2].map(|k| p[k] + step_dir[k]);
            if (0..3).any(|k| next[k] < base[k] || next[k] >= base[k] + edge) {
                return None;
            }
            let next_air = self.base_air(next);
            if next_air != start_air {
                let rock = if start_air { next } else { p };
                return Some(rock.map(i64::from));
            }
            p = next;
        }
        None
    }

    /// Collects every prism (hero + mega-beam sprays + rosettes/shelves) whose AABB overlaps
    /// `lo..=hi`. Exact across chunk and macro-cell boundaries via [`MAX_MEGA_REACH`] and
    /// [`MAX_ROSETTE_REACH`].
    pub(super) fn prisms_overlapping(&self, lo: [i32; 3], hi: [i32; 3]) -> Vec<Prism> {
        let mut prisms = Vec::new();
        if (0..3).all(|k| self.hero_lo[k] <= hi[k] && self.hero_hi[k] >= lo[k]) {
            for p in &self.hero_prisms {
                if p.overlaps(lo, hi) {
                    prisms.push(*p);
                }
            }
        }

        let mut cell_buf = Vec::new();
        let mut collect =
            |cell_edge: i32, reach: i32, fill: fn(&Self, [i32; 3], &mut Vec<Prism>)| {
                let c_lo = lo.map(|v| (v - reach).div_euclid(cell_edge));
                let c_hi = hi.map(|v| (v + reach).div_euclid(cell_edge));
                for cz in c_lo[2]..=c_hi[2] {
                    for cy in c_lo[1]..=c_hi[1] {
                        for cx in c_lo[0]..=c_hi[0] {
                            cell_buf.clear();
                            fill(self, [cx, cy, cz], &mut cell_buf);
                            prisms.extend(cell_buf.iter().copied().filter(|p| p.overlaps(lo, hi)));
                        }
                    }
                }
            };
        collect(MEGA_CELL, MAX_MEGA_REACH, Self::mega_cell_prisms);
        collect(ROSETTE_CELL, MAX_ROSETTE_REACH, Self::rosette_cell_prisms);
        prisms
    }

    /// Pure per-voxel evaluation, matching [`WorldSource::chunk`] byte for byte.
    pub fn material(&self, p: [i32; 3]) -> MaterialId {
        if let Some(m) = eval_prisms(&self.prisms_overlapping(p, p), p) {
            return m;
        }
        if self.base_air(p) { AIR } else { ROCK }
    }

    /// Uniform-brick proof from the eight brick corners when no prism or spawn atrium overlaps.
    fn uniform_from_corners(&self, lo: [i32; 3], hi: [i32; 3]) -> Option<MaterialId> {
        let corners: [[i32; 3]; 8] =
            std::array::from_fn(|i| [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] }));
        let d = corners.map(|c| self.density(c));
        if d.iter().all(|&v| v > AIR_ABOVE + MARGIN) {
            return Some(AIR);
        }
        if d.iter().all(|&v| v <= AIR_ABOVE - MARGIN) {
            return Some(ROCK);
        }
        None
    }

    /// Evaluates one 8x8x8 brick at minimum voxel `b` given the chunk's overlapping prisms.
    fn brick_with(&self, b: [i32; 3], chunk_prisms: &[Prism]) -> Brick {
        let hi = b.map(|v| v + BRICK_EDGE - 1);
        let brick_prisms: Vec<Prism> = chunk_prisms
            .iter()
            .copied()
            .filter(|pr| pr.overlaps(b, hi))
            .collect();
        let near_atrium = Self::box_near_atrium(b, hi);
        if brick_prisms.is_empty()
            && !near_atrium
            && let Some(m) = self.uniform_from_corners(b, hi)
        {
            return Brick::Uniform(m);
        }
        let mc = self.macro_n.corners(self.macro_n.cell_of(b));
        let dc = self.mid_n.corners(self.mid_n.cell_of(b));
        let fc = self.fine_n.corners(self.fine_n.cell_of(b));
        Brick::from_fn(|l| {
            let p = [0, 1, 2].map(|k| b[k] + l[k]);
            if let Some(m) = eval_prisms(&brick_prisms, p) {
                return m;
            }
            if near_atrium {
                return if self.base_air(p) { AIR } else { ROCK };
            }
            let d = self.macro_n.interpolate(&mc, p)
                + (self.mid_n.interpolate(&dc, p) >> MID_SHIFT)
                + (self.fine_n.interpolate(&fc, p) >> FINE_SHIFT);
            if d > AIR_ABOVE { AIR } else { ROCK }
        })
    }
}

impl WorldSource for CrystalCaveSource {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        let hi = base.map(|v| v + CHUNK_EDGE - 1);
        let prisms = self.prisms_overlapping(base, hi);
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let b = [0, 1, 2].map(|k| base[k] + b[k] * BRICK_EDGE);
            out.set_brick(slot, self.brick_with(b, &prisms));
        }
    }
}
