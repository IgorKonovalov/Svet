//! Planted subalpine conifer forest over [`terrain::MountainSource`] (Plan 0166, Plan 0199):
//! builds `apps/flora` spruce, lodgepole pine, blue spruce and timberline scrub pine across
//! ecological [`flora::Habit`]s (`Natural`, `Sapling`, `Ancient`, `Windswept`, `DeadSnag`,
//! `StormBroken`), biasing upper timberline and wind-scoured ridges toward `Windswept` and
//! `DeadSnag` conifers via [`terrain::timberline_mix_index`].

use flora::Habit;
use flora::conifer::{
    ConiferOverrides, blue_spruce_recipe, grow_conifer_recipe, lodgepole_pine_recipe,
    scrub_pine_recipe, spruce_recipe,
};
use svet_world::MaterialId;
use terrain::{TimberHabit, timberline_mix_index, timberline_mixes};

/// [`svet_world::scatter::PlantSurface`] driving subalpine conifers over a
/// [`terrain::MountainSource`]: dense spruce/pine stands on the valley floor and lower talus
/// aprons, thinning organically up steep slopes and shifting mix index toward `Windswept` and
/// `DeadSnag` habits near upper timberline.
#[derive(Clone, Debug)]
struct MountainTimberSurface {
    base: terrain::MountainSource,
    /// Per-layer density scale in `0..=65535` (layer 0 tall conifers, layer 1 timberline scrub).
    scale: [u16; 2],
}

impl svet_world::scatter::PlantSurface for MountainTimberSurface {
    fn sample(&self, layer: u8, xy: [i32; 2]) -> Option<(i32, u16)> {
        let s = self.scale.get(usize::from(layer)).copied().unwrap_or(0);
        if s == 0 {
            return None;
        }
        let col = self.base.column(xy[0], xy[1]);
        if col.timber_density == 0 {
            return None;
        }
        let base_d = if layer == 1 {
            col.timber_density
        } else if col.terrain > terrain::MOUNTAIN_TIMBERLINE_Z - 150 {
            col.timber_density / 3
        } else {
            col.timber_density
        };
        let d = (u32::from(base_d) * u32::from(s) / 65_535) as u16;
        (d > 0).then_some((col.terrain, d))
    }

    fn mix(&self, _layer: u8, xy: [i32; 2]) -> u8 {
        timberline_mix_index(&self.base.column(xy[0], xy[1])) as u8
    }

    fn is_ground(&self, m: MaterialId) -> bool {
        m != svet_world::AIR && m != self.base.materials.water
    }
}

fn timber_habit(h: Habit) -> TimberHabit {
    match h {
        Habit::Natural => TimberHabit::Natural,
        Habit::Sapling => TimberHabit::Sapling,
        Habit::Ancient => TimberHabit::Ancient,
        Habit::Windswept => TimberHabit::Windswept,
        Habit::DeadSnag => TimberHabit::DeadSnag,
        Habit::StormBroken | Habit::Uprooted => TimberHabit::StormBroken,
    }
}

/// [`terrain::MountainSource`] clothed in `apps/flora` conifers (`spruce`, `lodgepole_pine`,
/// `blue_spruce`, `scrub_pine`) across ecological [`Habit`]s and elevation-driven timberline
/// mixes, behind tight `z`-band bounds so air, deep-rock and upper-wall chunks bypass scatter.
#[derive(Clone, Debug)]
pub struct MountainForest {
    base: terrain::MountainSource,
    planted: svet_world::plant::PlantedSource<
        terrain::MountainSource,
        svet_world::plant::Scattered<MountainTimberSurface>,
    >,
    /// Maximum horizontal reach (voxels) of any planted item from its anchor.
    max_reach: i32,
    /// Maximum vertical crown height (voxels) above anchor of any planted item.
    max_up: i32,
    /// Maximum vertical footing/drape depth (voxels) below anchor of any planted item.
    max_down: i32,
}

impl MountainForest {
    /// Builds the planted alpine conifer forest over `base` at `density` using `apps/flora`
    /// recipes and elevation-biased [`terrain::timberline_mixes`].
    pub fn new(base: terrain::MountainSource, density: crate::trees::TreeDensity) -> Self {
        use svet_world::plant::{Layer, PlantedSource, Planting, Scattered, drape};

        let pal = crate::outdoor::flora_palette();
        let spruce = spruce_recipe(&pal);
        let lodgepole = lodgepole_pine_recipe(&pal);
        let blue = blue_spruce_recipe(&pal);
        let scrub = scrub_pine_recipe(&pal);

        // Tall subalpine conifer layer: spruce, lodgepole and blue spruce across ecological
        // habits, weighted per elevation zone (`Valley` / `Subalpine` / `UpperTimberline`).
        let tall_specs: [(&flora::conifer::ConiferRecipe, Habit, u64); 12] = [
            (&spruce, Habit::Natural, 0x01),
            (&spruce, Habit::Sapling, 0x02),
            (&spruce, Habit::Ancient, 0x03),
            (&spruce, Habit::Windswept, 0x04),
            (&spruce, Habit::DeadSnag, 0x05),
            (&lodgepole, Habit::Natural, 0x11),
            (&lodgepole, Habit::Windswept, 0x12),
            (&lodgepole, Habit::DeadSnag, 0x13),
            (&lodgepole, Habit::StormBroken, 0x14),
            (&blue, Habit::Natural, 0x21),
            (&blue, Habit::Sapling, 0x22),
            (&blue, Habit::Windswept, 0x23),
        ];
        let scrub_specs: [(Habit, u64); 5] = [
            (Habit::Natural, 0x31),
            (Habit::Windswept, 0x32),
            (Habit::Windswept, 0x33),
            (Habit::Ancient, 0x34),
            (Habit::DeadSnag, 0x35),
        ];

        let tall_habits: Vec<TimberHabit> = tall_specs
            .iter()
            .map(|(_, h, _)| timber_habit(*h))
            .collect();
        let scrub_habits: Vec<TimberHabit> =
            scrub_specs.iter().map(|(h, _)| timber_habit(*h)).collect();

        let (tall_items, scrub_items) = std::thread::scope(|s| {
            let t_jobs = &tall_specs;
            let s_jobs = &scrub_specs;
            let base_seed = base.seed;
            let scrub_ref = &scrub;
            let h1 = s.spawn(move || {
                t_jobs
                    .iter()
                    .map(|&(rec, habit, salt)| {
                        grow_conifer_recipe(
                            rec,
                            base_seed ^ salt,
                            habit,
                            ConiferOverrides::default(),
                        )
                        .item
                    })
                    .collect::<Vec<_>>()
            });
            let h2 = s.spawn(move || {
                s_jobs
                    .iter()
                    .map(|&(habit, salt)| {
                        grow_conifer_recipe(
                            scrub_ref,
                            base_seed ^ salt,
                            habit,
                            ConiferOverrides::default(),
                        )
                        .item
                    })
                    .collect::<Vec<_>>()
            });
            (
                h1.join().expect("mountain tall worker"),
                h2.join().expect("mountain scrub worker"),
            )
        });

        let layers = vec![
            Layer {
                cell_log2: 6,
                radius: 56,
                cross: Vec::new(),
                items: tall_items,
                mixes: timberline_mixes(&tall_habits),
            },
            Layer {
                cell_log2: 5,
                radius: 36,
                cross: vec![(0, 42)],
                items: scrub_items,
                mixes: timberline_mixes(&scrub_habits),
            },
        ];
        let scale = match density {
            crate::trees::TreeDensity::None => [0, 0],
            crate::trees::TreeDensity::Sparse => [52_000, 36_000],
            crate::trees::TreeDensity::Forest => [65_535, 58_000],
        };
        let surface = MountainTimberSurface {
            base: base.clone(),
            scale,
        };
        let scattered = Scattered::new(base.seed ^ 0xA1F0_0000_0000_0001, layers, surface)
            .expect("mountain conifer layers valid");
        let planted = PlantedSource::new(base.clone(), scattered);
        let mut max_reach = 0i32;
        let mut max_up = 0i32;
        let mut max_down = 0i32;
        for item in planted.planting().items() {
            max_reach = max_reach.max(item.reach());
            let up = (item.prefab.size()[2] as i32 - 1 - item.anchor[2]).max(0);
            max_up = max_up.max(up);
            let mut down = item.anchor[2].max(0);
            if item.rest || item.footing.is_some() {
                down += drape::REST_DEPTH;
            }
            if item.drape.is_some() {
                down = down.max(drape::DRAPE_WINDOW);
            }
            max_down = max_down.max(down);
        }
        Self {
            base,
            planted,
            max_reach,
            max_up,
            max_down,
        }
    }

    pub fn base(&self) -> &terrain::MountainSource {
        &self.base
    }

    /// Total bit-plane `Prefab` + `FarCopy` RAM bytes held by this forest's item table.
    pub fn table_bytes(&self) -> usize {
        use svet_world::plant::Planting;
        self.planted
            .planting()
            .items()
            .iter()
            .map(|i| {
                let far: usize = [1u8, 2, 3]
                    .into_iter()
                    .filter_map(|l| i.far_copy(l, svet_world::Rot::IDENTITY))
                    .map(|c| c.cells.bytes())
                    .sum();
                i.prefab.bytes() + far
            })
            .sum()
    }

    /// Whether a vertical voxel band `z0..=z1` over `[x0..x0+span, y0..y0+span]` (widened by
    /// `reach` horizontally) can hold any planted conifer voxel, including footings/drapes down
    /// to `max_down` and crowns up to `max_up`.
    #[inline]
    fn band_has_conifers(
        &self,
        origin_xy: [i32; 2],
        span: i32,
        reach: i32,
        z0: i32,
        z1: i32,
    ) -> bool {
        if z1 < terrain::MOUNTAIN_LAKE_LEVEL - self.max_down
            || z0 > terrain::MOUNTAIN_TIMBERLINE_MAX_Z + self.max_up
        {
            return false;
        }
        let (lo, hi) = self.base.footprint_z_bounds(
            [origin_xy[0] - reach, origin_xy[1] - reach],
            span + 2 * reach,
        );
        z0 <= hi + self.max_up && z1 >= lo - self.max_down
    }
}

impl svet_world::WorldSource for MountainForest {
    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.base.water_tint(chunk_xy)
    }

    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        let lo = coord.min_voxel().0;
        let z0 = lo[2];
        let z1 = z0 + svet_world::CHUNK_EDGE - 1;
        if !self.band_has_conifers(
            [lo[0], lo[1]],
            svet_world::CHUNK_EDGE,
            self.max_reach,
            z0,
            z1,
        ) {
            self.base.fill(coord, out);
            return;
        }
        self.planted.chunk(coord, out);
    }

    fn coarse_chunk(
        &self,
        at: svet_world::lod::ClipCoord,
        rule: svet_world::lod::MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> svet_world::lod::ClipFill {
        let e = 1i32 << at.level;
        let span = svet_world::CHUNK_EDGE * e;
        let lo = at.min_voxel().map(|v| v as i32);
        let z0 = lo[2];
        let z1 = z0 + span - 1;
        if !self.band_has_conifers([lo[0], lo[1]], span, self.max_reach + e, z0, z1) {
            return self.base.coarse_chunk(at, rule, out);
        }
        self.planted.coarse_chunk(at, rule, out)
    }
}
