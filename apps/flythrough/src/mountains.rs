//! Planted subalpine conifer forest over [`terrain::MountainSource`] (Plan 0166): wraps
//! Plan 0188 whorled conifers (`TALL_CONIFER`, `SLIM_PINE`, `BLUE_SPRUCE`, `SCRUB_PINE`) behind
//! tight per-chunk `z`-band bounds derived from the planted items so air, deep-rock and
//! upper-wall chunks bypass scatter completely.

use svet_world::MaterialId;

/// [`svet_world::scatter::PlantSurface`] driving Plan 0188 whorled conifers over a
/// [`terrain::MountainSource`]: dense subalpine spruce/pine stands on the valley floor and
/// lower talus aprons, thinning organically up steep slopes and vanishing above timberline.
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
        // Layer 1 (krummholz / scrub pine) thrives higher and on steeper talus margins.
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

    fn is_ground(&self, m: MaterialId) -> bool {
        m != svet_world::AIR && m != self.base.materials.water
    }
}

/// [`terrain::MountainSource`] clothed in Plan 0188 grown whorled conifers (`TALL_CONIFER`,
/// `SLIM_PINE`, `BLUE_SPRUCE`, `SCRUB_PINE`) across near chunks and far-field clip levels
/// `1..=3`, behind tight `z`-band bounds derived from the planted items so air, deep-rock and
/// upper-wall chunks bypass scatter completely.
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
    /// Builds the planted alpine conifer forest over `base` at `density` (reusing Plan 0188's
    /// whorled conifers with `MipRule::Porous` far copies and deep trunk footings).
    pub fn new(base: terrain::MountainSource, density: crate::trees::TreeDensity) -> Self {
        use crate::trees::species::{ROWS, grow_row};
        use svet_world::plant::{Layer, PlantedSource, Planting, Scattered, drape};

        // Indices in `species::ROWS`: 1 = TALL_CONIFER (spruce), 6 = SLIM_PINE,
        // 7 = SCRUB_PINE (timberline pine), 11 = BLUE_SPRUCE.
        let mut tall_items = Vec::new();
        for &idx in &[1usize, 6, 11] {
            let n = ROWS[idx].variants.min(4);
            for v in 0..n {
                tall_items.push(grow_row(base.seed, idx, v));
            }
        }
        let mut scrub_items = Vec::new();
        for v in 0..ROWS[7].variants.min(4) {
            scrub_items.push(grow_row(base.seed, 7, v));
        }

        let layers = vec![
            Layer {
                cell_log2: 6,
                radius: 56,
                cross: Vec::new(),
                items: tall_items,
                mixes: Vec::new(),
            },
            Layer {
                cell_log2: 5,
                radius: 36,
                cross: vec![(0, 42)],
                items: scrub_items,
                mixes: Vec::new(),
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
