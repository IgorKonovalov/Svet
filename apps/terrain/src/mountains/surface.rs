//! Column evaluation, snow/scree/timberline surface rules, and [`WorldSource`] implementation
//! for [`MountainSource`] (Plan 0166, ADR-0102).

use svet_world::WorldSource;
use svet_world::hash::hash3;
use svet_world::lod::{ClipCoord, ClipFill, MipRule};

use super::*;

impl MountainSource {
    /// Evaluates one column with a caller-supplied erosion [`Pivots`] cache.
    pub(super) fn column_with_pivots(&self, p: [i32; 2], pivots: &mut Pivots) -> MountainColumn {
        let base = self.macro_height(p);
        let delta = {
            let mut eroder = self.erosion.over_with(|q| self.macro_height(q), pivots);
            eroder.delta(p)
        };
        let base_z = (base.height >> 16) as i32;
        // Fade couloir erosion cleanly to 0 on the smooth lakebed and cobble shoreline.
        let erode_mask_q8 = i64::from(((base_z - (LAKE_LEVEL + 20)) * 256 / 240).clamp(0, 256));
        let eff_delta_h = (delta.height * erode_mask_q8) >> 8;
        let eff_delta_g = delta.grad.map(|g| (g * erode_mask_q8) >> 8);
        let total_h = base.height + eff_delta_h;
        let terrain = ((total_h + (1 << 15)) >> 16).clamp(20, i64::from(MAX_PEAK_Z)) as i32;
        let water = terrain.max(LAKE_LEVEL);
        let gx = base.grad[0] + eff_delta_g[0];
        let gy = base.grad[1] + eff_delta_g[1];
        let slope_q16 = (gx * gx + gy * gy).isqrt();
        let slope_q8 = (slope_q16 >> 8).min(4_096) as i32;
        // North-facing slopes have negative gy (sloping down toward +y north -> normal has +y).
        let aspect_north_q8 = if slope_q16 > 0 {
            ((-gy << 8) / slope_q16).clamp(-256, 256) as i32
        } else {
            0
        };
        let couloir = (eff_delta_h >> 16) as i32;
        let (snow_q8, scree_q8) =
            self.surface_weights(p, terrain, slope_q8, aspect_north_q8, couloir);
        let timber_density = self.timberline_density_at(p, terrain, slope_q8, couloir);
        MountainColumn {
            terrain,
            water,
            slope_q8,
            aspect_north_q8,
            couloir,
            snow_q8,
            scree_q8,
            timber_density,
        }
    }

    /// Evaluates full terrain state at column `(x, y)` using the thread-local erosion cache.
    pub fn column(&self, x: i32, y: i32) -> MountainColumn {
        EROSION_CACHE.with_borrow_mut(|cache| {
            if cache.seed != self.seed || cache.pivots.len() > PIVOT_CACHE_LIMIT {
                cache.seed = self.seed;
                cache.pivots.clear();
            }
            self.column_with_pivots([x, y], &mut cache.pivots)
        })
    }

    /// Terrain surface height (solid top voxel `z`) at column `(x, y)`.
    pub fn height(&self, x: i32, y: i32) -> i32 {
        self.column(x, y).terrain
    }

    /// Subalpine conifer planting density (`0..=65535`) at column `(x, y)` for [`svet_world::plant`].
    pub fn timberline_density(&self, x: i32, y: i32) -> u16 {
        self.column(x, y).timber_density
    }

    /// Computes snow and scree retention weights (`0..=256`) at column `p`.
    /// Snow holds selectively in upper concave couloirs/chutes (`couloir < 0`) and on high
    /// ridge crests/ledges (low `slope_q8`), shedding cleanly off steep convex cliff walls.
    fn surface_weights(
        &self,
        p: [i32; 2],
        terrain: i32,
        slope_q8: i32,
        aspect_north_q8: i32,
        couloir: i32,
    ) -> (i32, i32) {
        if terrain <= LAKE_LEVEL + 500 {
            // Below 70 m: no alpine snow; scree only on steep talus fans.
            let scree = ((slope_q8 - 170) * 2).clamp(0, 256);
            return (0, scree);
        }
        let n_macro = GradientNoise::new(self.seed ^ SNOW_NOISE_SALT, 10)
            .sample2(p)
            .value;
        let n_detail = GradientNoise::new(self.seed ^ SNOW_NOISE_SALT ^ 1, 7)
            .sample2(p)
            .value;
        let snow_jitter = ((i64::from(n_macro) * 650 + i64::from(n_detail) * 240) >> 15) as i32;
        // North-facing slopes hold snow ~450 voxels lower; concave couloirs hold snow pockets
        // selectively down to ~2,000 voxels below open snowline.
        let aspect_shift = (aspect_north_q8 * 450) >> 8;
        let couloir_bonus = if couloir < -8 {
            ((-couloir - 8) * 22).min(2_100)
        } else {
            -couloir * 10
        };
        let eff_z = terrain + snow_jitter + aspect_shift + couloir_bonus;

        // Steepness shedding: vertical cliffs (`slope_q8 > 390` ~ 57 deg) shed snow except inside
        // concave couloirs and high summit ledges; ridge crests & couloirs hold crisp snow caps.
        let max_snow_slope =
            355 + if couloir < -10 {
                ((-couloir - 10) * 4).min(210)
            } else {
                0
            } + ((terrain - 3_800).max(0) / 32).min(130);
        let slope_keep = ((max_snow_slope - slope_q8) * 3).clamp(0, 256);

        // Localized dither band (~560 voxels wide) keeps pure snowfields & rock faces greedy-meshing
        // cleanly while breaking up snowline edges with spatial-hash dithering.
        let alt_snow = ((eff_z - (SNOWLINE_BASE_Z - 280)) * 256 / 560).clamp(0, 256);
        let snow_q8 = ((alt_snow * slope_keep) >> 8).clamp(0, 256);

        // Scree / talus: moderate-to-steep aprons (`slope_q8` in `155..345`) below solid snow.
        let scree_lo = ((slope_q8 - 145) * 4).clamp(0, 256);
        let scree_hi = ((365 - slope_q8) * 4).clamp(0, 256);
        let scree_q8 = scree_lo.min(scree_hi);
        (snow_q8, scree_q8)
    }

    /// Subalpine conifer density (`0..=65535`): dense carpet along the valley floor, lake shores
    /// and lower talus aprons, thinning organically up steep faces and vanishing above timberline.
    fn timberline_density_at(&self, p: [i32; 2], terrain: i32, slope_q8: i32, couloir: i32) -> u16 {
        // Keep conifers off the water, wet cobble beach (`<= LAKE_LEVEL + 8`), and above timberline.
        if terrain <= LAKE_LEVEL + 8 || terrain > TIMBERLINE_MAX_Z {
            return 0;
        }
        // Keep a clean beach/lakefront sightline right around the `lake` shot eye at `(0, 0)`.
        if p[0].unsigned_abs() < 160 && p[1].unsigned_abs() < 160 {
            let d2_eye = i64::from(p[0]) * i64::from(p[0]) + i64::from(p[1]) * i64::from(p[1]);
            if d2_eye < 160 * 160 {
                return 0;
            }
        }
        // Too steep for conifers (> ~57 degrees, `slope_q8 > 390`).
        if slope_q8 > 390 {
            return 0;
        }
        let n_line = GradientNoise::new(self.seed ^ TIMBER_NOISE_SALT, 10)
            .sample2(p)
            .value;
        let n_patch = GradientNoise::new(self.seed ^ TIMBER_NOISE_SALT ^ 7, 7)
            .sample2(p)
            .value;
        // Organic timberline height undulation (±380 voxels) + shelter in mild hollows.
        let timber_z = TIMBERLINE_BASE_Z + ((i64::from(n_line) * 380) >> 15) as i32
            - (couloir / 2).clamp(-120, 120);
        if terrain > timber_z + 240 {
            return 0;
        }
        // Altitude taper: full density up to `timber_z - 360`, tapering to 0 at `timber_z + 240`.
        let alt_q8 = ((timber_z + 240 - terrain) * 256 / 600).clamp(0, 256);
        // Slope taper: dense on valley floor & lower talus aprons (`slope_q8 <= 210`), thinning up
        // steepening valley walls (`210..390`) so trees finger naturally up chutes & ledges.
        let slope_q8_keep = ((390 - slope_q8) * 256 / 180).clamp(0, 256);
        // Subtle clearing variation so stands cluster naturally without bald checkerboards.
        let stand_q8 = (210 + ((i64::from(n_patch) * 60) >> 15) as i32).clamp(120, 256);
        let combined_q8 = (((alt_q8 * slope_q8_keep) >> 8) * stand_q8) >> 8;
        ((combined_q8 * 65_535) >> 8).clamp(0, 65_535) as u16
    }

    /// Surface material for an exposed or near-surface voxel `(x, y, z)` on column `col`.
    /// Uses clip-coherent band-limited `GradientNoise` micro-patch dithering across snow,
    /// scree, meadow and granite transition bands (`hash3` on 2-voxel shore cobbles) so
    /// altitude/slope boundaries show no 10 cm terraces.
    #[inline]
    pub fn material_at(&self, col: &MountainColumn, x: i32, y: i32, z: i32) -> MaterialId {
        if z > col.terrain {
            return if z <= col.water {
                self.materials.water
            } else {
                AIR
            };
        }
        let depth = col.terrain - z;
        // Deep subsurface past the exposed rock skin is uniform bedrock so `fill_deep_rock`,
        // `coarse_chunk`, and `WorldSource::column` stay 100% voxel-identical everywhere while
        // steep cliff faces keep full warm/cool granite mottling.
        if depth > ROCK_SKIN_DEPTH {
            return self.materials.bedrock;
        }
        // Subsurface rock past thin surface mantle (4 voxels for snow/meadow/gravel).
        if depth > 4 {
            return self.rock_material(x, y, z);
        }
        // Shallow gravelly shoreline and cobble-strewn beach / lakebed (2-voxel cobble clusters
        // stay consistent between Level 0 and Level 1).
        if col.terrain <= LAKE_LEVEL + 26 && col.slope_q8 < 185 {
            let h_cob =
                (hash3(self.seed ^ COBBLE_NOISE_SALT, [x >> 1, y >> 1, z >> 1]) & 0xff) as i32;
            let cob_cluster = GradientNoise::new(self.seed ^ COBBLE_NOISE_SALT, 5)
                .sample2([x, y])
                .value;
            // Higher cobble density right along the water edge (`LAKE_LEVEL - 18 .. +12`).
            let shore_dist = (col.terrain - LAKE_LEVEL).abs();
            let cob_w =
                (72 - shore_dist * 2 + ((i64::from(cob_cluster) * 48) >> 15) as i32).clamp(0, 180);
            if h_cob < cob_w {
                return self.materials.cobble;
            }
            return self.materials.gravel;
        }
        // Clip-coherent band-limited micro-patch threshold in `0..=255` (1.6 m + 0.8 m integer
        // gradient noise): breaks up 10 cm terraces organically while sampling the same patches
        // across clip levels 0..=3 with zero re-rolled speckle jump at `switch_t[1]`/`switch_t[2]`.
        let p16 = GradientNoise::new(self.seed ^ DITHER_SALT, 4)
            .sample2([x, y])
            .value;
        let p8 = GradientNoise::new(self.seed ^ DITHER_SALT ^ 3, 3)
            .sample2([x + (z >> 1), y - (z >> 1)])
            .value;
        let patch_v = (i64::from(p16) * 2 + i64::from(p8)) / 3;
        let h = (((patch_v + 20_000) * 256) / 40_000).clamp(0, 255) as i32;
        if col.snow_q8 > h {
            // Cool blue-white firn at thin snow edges, deep couloir margins, or steep snow slopes.
            if depth >= 2 || (col.snow_q8 < 170 && (h & 3) == 0) || col.slope_q8 > 230 {
                return self.materials.ice;
            }
            return self.materials.snow;
        }
        // Subalpine forest floor / alpine meadow below timberline on moderate slopes.
        if col.terrain <= TIMBERLINE_MAX_Z && col.slope_q8 < 225 {
            let meadow_alt = ((TIMBERLINE_BASE_Z + 280 - col.terrain) * 256 / 640).clamp(0, 256);
            let meadow_slope = ((225 - col.slope_q8) * 256 / 85).clamp(0, 256);
            let meadow_w = (meadow_alt * meadow_slope) >> 8;
            if meadow_w > h {
                return self.materials.meadow;
            }
        }
        // Loose scree/talus aprons on moderate slopes.
        if col.scree_q8 > h && depth <= 2 {
            return self.materials.scree;
        }
        self.rock_material(x, y, z)
    }

    /// Organic alpine granite / gneiss rock material at `(x, y, z)`: broad non-periodic warm
    /// and cool granite patches modulated by multi-scale noise and slight geological dip, with a
    /// narrow spatial-hash dither margin and zero repeating horizontal zebra stripes.
    #[inline]
    fn rock_material(&self, x: i32, y: i32, z: i32) -> MaterialId {
        let macro_n = GradientNoise::new(self.seed ^ STRATA_SALT, 11)
            .sample2([x + (z >> 2), y - (z >> 3)])
            .value;
        let grain_n = GradientNoise::new(self.seed ^ STRATA_SALT ^ 3, 8)
            .sample2([x - (z >> 1), y + (z >> 2)])
            .value;
        let mix = i64::from(macro_n) * 3 + i64::from(grain_n) * 2; // roughly -163840..163840
        // Narrow dither transition around 0 so pure patches greedy-mesh cleanly.
        let warm_q8 = (((mix + 20_000) * 256) / 40_000).clamp(0, 256) as i32;
        if warm_q8 == 0 {
            return self.materials.bedrock;
        }
        if warm_q8 == 256 {
            return self.materials.rock_warm;
        }
        let p8 = GradientNoise::new(self.seed ^ STRATA_SALT ^ 9, 4)
            .sample2([x + (z >> 2), y - (z >> 2)])
            .value;
        let h = (((i64::from(p8) + 20_000) * 256) / 40_000).clamp(0, 255) as i32;
        if warm_q8 > h {
            self.materials.rock_warm
        } else {
            self.materials.bedrock
        }
    }
}

impl WorldSource for MountainSource {
    fn macro_surface(&self, xy: [i32; 2], _cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        let col = self.column(xy[0], xy[1]);
        let material = self.material_at(&col, xy[0], xy[1], col.terrain);
        let liquid = (col.water > col.terrain).then_some((col.water, self.materials.water));
        Some(svet_world::MacroSurface {
            solid_z: col.terrain,
            material,
            liquid,
        })
    }

    fn direct_column(&self) -> bool {
        true
    }

    fn column(&self, xy: [i32; 2], z: std::ops::Range<i32>, out: &mut [MaterialId]) {
        if z.start > MAX_PEAK_Z {
            out.fill(AIR);
            return;
        }
        if z.end <= 0 {
            out.fill(self.materials.bedrock);
            return;
        }
        let col = self.column(xy[0], xy[1]);
        for (o, wz) in out.iter_mut().zip(z) {
            *o = self.material_at(&col, xy[0], xy[1], wz);
        }
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.fill(coord, out);
    }

    fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = 1i32 << at.level;
        let span = CHUNK_EDGE * e;
        let lo = at.min_voxel().map(|v| v as i32);
        let z0 = lo[2];
        let z1 = z0 + span - 1;

        if z0 > MAX_PEAK_Z {
            return ClipFill::Uniform(AIR);
        }
        if z1 < 0 {
            return ClipFill::Uniform(self.materials.bedrock);
        }

        let (fz_lo, fz_hi) = self.footprint_z_bounds([lo[0], lo[1]], span);
        if z0 > fz_hi {
            return ClipFill::Uniform(AIR);
        }
        if z1 < fz_lo - ROCK_SKIN_DEPTH - e {
            return ClipFill::Uniform(self.materials.bedrock);
        }

        // Point-sample test column `lo + c * e + e / 2 - 1` matching `OutdoorSource` and `RuinsSource`.
        let half = e / 2 - 1;
        let mut cols = [MountainColumn {
            terrain: 0,
            water: 0,
            slope_q8: 0,
            aspect_north_q8: 0,
            couloir: 0,
            snow_q8: 0,
            scree_q8: 0,
            timber_density: 0,
        }; (CHUNK_EDGE * CHUNK_EDGE) as usize];
        let mut col_lo = i32::MAX;
        let mut col_hi = i32::MIN;
        EROSION_CACHE.with_borrow_mut(|cache| {
            if cache.seed != self.seed || cache.pivots.len() > PIVOT_CACHE_LIMIT {
                cache.seed = self.seed;
                cache.pivots.clear();
            }
            for cy in 0..CHUNK_EDGE {
                let ty = lo[1] + cy * e + half;
                let row = (cy * CHUNK_EDGE) as usize;
                for cx in 0..CHUNK_EDGE {
                    let c = self.column_with_pivots([lo[0] + cx * e + half, ty], &mut cache.pivots);
                    col_lo = col_lo.min(c.terrain);
                    col_hi = col_hi.max(c.water);
                    cols[row + cx as usize] = c;
                }
            }
        });

        if z0 + half > col_hi {
            return ClipFill::Uniform(AIR);
        }
        if z1 < col_lo - ROCK_SKIN_DEPTH - e {
            return ClipFill::Uniform(self.materials.bedrock);
        }

        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let bx0 = b[0] * BRICK_EDGE;
            let by0 = b[1] * BRICK_EDGE;
            let bz0 = b[2] * BRICK_EDGE;
            let wz_lo = z0 + bz0 * e + half;
            let wz_hi = z0 + (bz0 + BRICK_EDGE - 1) * e + half;

            let mut b_lo = i32::MAX;
            let mut b_hi = i32::MIN;
            let mut b_terrain_hi = i32::MIN;
            for dy in 0..BRICK_EDGE {
                let row = ((by0 + dy) * CHUNK_EDGE + bx0) as usize;
                for dx in 0..BRICK_EDGE {
                    let c = &cols[row + dx as usize];
                    b_lo = b_lo.min(c.terrain);
                    b_terrain_hi = b_terrain_hi.max(c.terrain);
                    b_hi = b_hi.max(c.water);
                }
            }
            if wz_lo > b_hi {
                out.set_brick(slot, Brick::Uniform(AIR));
                continue;
            }
            if wz_lo > b_terrain_hi && wz_hi <= LAKE_LEVEL {
                out.set_brick(slot, Brick::Uniform(self.materials.water));
                continue;
            }
            if wz_hi < b_lo - ROCK_SKIN_DEPTH - e {
                out.set_brick(slot, Brick::Uniform(self.materials.bedrock));
                continue;
            }
            out.set_brick(
                slot,
                Brick::from_fn(|[dx, dy, dz]| {
                    let tx = lo[0] + (bx0 + dx) * e + half;
                    let ty = lo[1] + (by0 + dy) * e + half;
                    let tz = z0 + (bz0 + dz) * e + half;
                    let col = &cols[((by0 + dy) * CHUNK_EDGE + bx0 + dx) as usize];
                    // Ensure the top solid cell in every column evaluates the surface material
                    // (`z = col.terrain`) so snow, scree, meadow and cobble stay consistent
                    // across clip levels 1..=5.
                    let sample_z = if tz <= col.terrain && tz + e > col.terrain {
                        col.terrain
                    } else {
                        tz
                    };
                    self.material_at(col, tx, ty, sample_z)
                }),
            );
        }
        ClipFill::Cells
    }
}
