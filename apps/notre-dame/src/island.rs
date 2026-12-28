//! Integer landform, Seine river channels, quay walls, four historic bridges and Parisian
//! Left/Right Bank massing across the `4.2 km` (`+-42,000`-voxel) Ile de la Cite / Paris
//! basin (`5 cm` voxels, `20` voxels = `1.00 m`, zero floating point; Plan 0177, Plan 0201).

use crate::Rows;
use svet_world::{AIR, MaterialId};

/// First air voxel above the paved Parvis and island street datum (`-0.30 m` below nave `z = 0`).
pub const PARVIS_Z: i32 = -6;
/// Top of the 1.00 m stone quay parapets bordering the Seine (`+0.70 m`).
pub const QUAY_PARAPET_Z: i32 = 14;
/// First air voxel above the lower riverside cobblestone towpaths (`-4.50 m`).
pub const LOWER_QUAY_Z: i32 = -90;
/// Seine water surface (`z < SEINE_WATER_Z` holds optical liquid water; `-5.50 m`).
pub const SEINE_WATER_Z: i32 = -110;
/// Deepest Seine riverbed thalweg (`-10.50 m`, `5.0 m` water depth).
pub const SEINE_BED_MIN_Z: i32 = -210;
/// Deep subsurface ceiling below which all site bricks are solid uniform foundation stone.
pub const SUBSURFACE_UNIFORM_Z: i32 = -232;
/// Highest voxel reached by Parisian bank Mansard roofs (`+28.0 m`); cathedral masonry
/// extends higher in Phases 2 and 3.
pub const BANK_MAX_Z: i32 = 560;

/// Width of the Petit Bras (southern Seine branch between Ile de la Cite and the Left Bank): `40 m`.
pub const PETIT_BRAS_WIDTH: i32 = 800;
/// Width of the Grand Bras (northern Seine branch between Ile de la Cite and the Right Bank): `80 m`.
pub const GRAND_BRAS_WIDTH: i32 = 1600;

/// Surface material role for a flat or terraced ground column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GroundKind {
    Cobble = 0,
    AshlarPodium = 1,
    Quay = 2,
    Park = 3,
}

/// Precomputed vertical intervals for a single `(x, y)` column of the Ile de la Cite site.
///
/// Precomputing `64 x 64 = 4,096` `SiteColumn`s once per `64^3` chunk or coarse clip chunk
/// turns 3D terrain, river, bridge-arch and Parisian facade evaluation into O(1) per-voxel
/// comparisons and unlocks `Brick::Uniform` early-outs on air, water and bedrock bricks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteColumn {
    /// Solid earth, quay or riverbed ceiling (`z < ground_z` is solid).
    pub ground_z: i32,
    /// Seine water ceiling (`SEINE_WATER_Z` in river channels, `i32::MIN` on dry land).
    pub water_z: i32,
    /// Surface dressing over the top courses of `ground_z`.
    pub ground_kind: GroundKind,
    /// Bridge masonry span `[bridge_lo_z, bridge_hi_z)` over the river (`0..0` when absent).
    pub bridge_lo_z: i32,
    pub bridge_hi_z: i32,
    /// Whether this bridge column sits on the raised stone parapet rather than the roadway.
    pub bridge_parapet: bool,
    /// Parisian courtyard block cornice (`bldg_wall_z`) and Mansard ridge (`bldg_roof_z`);
    /// both `i32::MIN` outside building footprints.
    pub bldg_wall_z: i32,
    pub bldg_roof_z: i32,
    /// Packed building facade flags (`bit 0`: recessed window bay, `bit 1`: courtyard wall).
    pub bldg_flags: u8,
}

impl SiteColumn {
    #[inline]
    const fn flat(
        ground_z: i32,
        water_z: i32,
        ground_kind: GroundKind,
        bridge: (i32, i32, bool),
    ) -> Self {
        Self {
            ground_z,
            water_z,
            ground_kind,
            bridge_lo_z: bridge.0,
            bridge_hi_z: bridge.1,
            bridge_parapet: bridge.2,
            bldg_wall_z: i32::MIN,
            bldg_roof_z: i32::MIN,
            bldg_flags: 0,
        }
    }

    #[inline]
    const fn with_building(mut self, bldg: (i32, i32, u8)) -> Self {
        self.bldg_wall_z = bldg.0;
        self.bldg_roof_z = bldg.1;
        self.bldg_flags = bldg.2;
        self
    }

    /// Highest non-air voxel `z` in this site column (inclusive).
    #[inline]
    pub fn max_solid_z(&self) -> i32 {
        let mut hi = self.ground_z - 1;
        if self.water_z > self.ground_z {
            hi = hi.max(self.water_z - 1);
        }
        if self.bridge_hi_z > self.bridge_lo_z {
            hi = hi.max(self.bridge_hi_z - 1);
        }
        if self.bldg_roof_z > self.ground_z {
            hi = hi.max(self.bldg_roof_z - 1);
        }
        hi
    }

    /// Pure integer single-column macro surface for `WorldSource::macro_surface` (`ADR-0142`).
    #[inline]
    pub fn macro_surface(&self, rows: &Rows) -> svet_world::MacroSurface {
        if self.bldg_roof_z > self.ground_z {
            let top = self.bldg_roof_z - 1;
            return svet_world::MacroSurface {
                solid_z: top,
                material: self.building_material(top, rows),
                liquid: None,
            };
        }
        if self.bridge_hi_z > self.bridge_lo_z {
            let top = self.bridge_hi_z - 1;
            let material = if self.bridge_parapet {
                rows.trim
            } else {
                rows.cobble
            };
            return svet_world::MacroSurface {
                solid_z: top,
                material,
                liquid: None,
            };
        }
        let solid_z = self.ground_z - 1;
        let material = self.ground_material(solid_z, rows);
        let liquid = (self.water_z > self.ground_z).then(|| (self.water_z - 1, rows.water));
        svet_world::MacroSurface {
            solid_z,
            material,
            liquid,
        }
    }

    /// Evaluates the exact `5 cm` voxel material at `(x, y, z)`.
    #[inline]
    pub fn material_at(&self, _x: i32, _y: i32, z: i32, rows: &Rows) -> MaterialId {
        if self.bridge_hi_z > self.bridge_lo_z && z >= self.bridge_lo_z && z < self.bridge_hi_z {
            if self.bridge_parapet {
                return if z >= self.bridge_hi_z - 3 {
                    rows.trim
                } else {
                    rows.quay
                };
            }
            return if z >= self.bridge_hi_z - 3 {
                rows.cobble
            } else {
                rows.quay
            };
        }
        if self.bldg_roof_z > self.ground_z && z >= self.ground_z && z < self.bldg_roof_z {
            return self.building_material(z, rows);
        }
        if z < self.ground_z {
            return self.ground_material(z, rows);
        }
        if z < self.water_z {
            return rows.water;
        }
        AIR
    }

    /// Evaluates a coarse clip cell `[zl, zl + e)` at cell scale `e` (`2, 4, 8, 16, 32`) without
    /// calling `chunk`. Thin bridge arches and parapets use interval intersection so no
    /// bridge deck or river surface ever punctures at clip levels `1..=5`.
    #[inline]
    pub fn coarse_at(&self, cz: i32, e: i32, rows: &Rows) -> MaterialId {
        let zl = cz * e;
        let zh = zl + e;
        let zc = zl + e / 2 - 1;
        if self.bridge_hi_z > self.bridge_lo_z && zl < self.bridge_hi_z && zh > self.bridge_lo_z {
            if self.bridge_parapet && zh >= self.bridge_hi_z {
                return rows.quay;
            }
            return if zh >= self.bridge_hi_z - 2 {
                rows.cobble
            } else {
                rows.quay
            };
        }
        if self.bldg_roof_z > self.ground_z && zc >= self.ground_z && zc < self.bldg_roof_z {
            return self.building_material(zc, rows);
        }
        // Keep the Seine water surface level across clip levels without seabed bleed-through.
        if self.water_z > self.ground_z {
            if zh <= self.ground_z {
                return if zc < SUBSURFACE_UNIFORM_Z {
                    rows.plinth
                } else {
                    rows.quay
                };
            }
            if zc < self.water_z {
                return rows.water;
            }
            return AIR;
        }
        if zc < self.ground_z {
            return self.ground_material(zc, rows);
        }
        AIR
    }

    #[inline]
    fn ground_material(&self, z: i32, rows: &Rows) -> MaterialId {
        if z < SUBSURFACE_UNIFORM_Z {
            return rows.plinth;
        }
        if z < self.ground_z - 16 && self.ground_kind != GroundKind::Quay {
            return rows.plinth;
        }
        match self.ground_kind {
            GroundKind::Cobble => {
                if z >= self.ground_z - 4 {
                    rows.cobble
                } else {
                    rows.plinth
                }
            }
            GroundKind::AshlarPodium => {
                if z >= self.ground_z - 4 {
                    rows.ashlar
                } else {
                    rows.plinth
                }
            }
            GroundKind::Park => {
                if z >= self.ground_z - 4 {
                    rows.park
                } else {
                    rows.plinth
                }
            }
            GroundKind::Quay => {
                if z >= QUAY_PARAPET_Z - 3 && self.ground_z == QUAY_PARAPET_Z {
                    rows.trim
                } else {
                    rows.quay
                }
            }
        }
    }

    #[inline]
    fn building_material(&self, z: i32, rows: &Rows) -> MaterialId {
        if z >= self.bldg_wall_z {
            // Attic Mansard dormer/cornice trim band at the roof spring, slate above.
            return if z < self.bldg_wall_z + 5 {
                rows.trim
            } else {
                rows.slate
            };
        }
        let h = z - self.ground_z;
        // Ground-story rusticated plinth (3.8 m = 76 voxels) + cornice stringcourse.
        if h < 72 {
            if (14..60).contains(&h) {
                if (self.bldg_flags & 4) != 0 {
                    return AIR;
                }
                if (self.bldg_flags & 1) != 0 {
                    return rows.slate;
                }
            }
            return rows.plinth;
        }
        if h < 78 {
            return rows.trim;
        }
        // Upper Haussmannian stories: 70 voxels (3.5 m) per story with stone balcony/stringcourse
        // bands and 15 cm recessed dark slate-backed window embrasures.
        let in_story = (h - 78).rem_euclid(70);
        if in_story >= 64 || z >= self.bldg_wall_z - 8 {
            return rows.trim;
        }
        if (10..54).contains(&in_story) {
            if (self.bldg_flags & 4) != 0 {
                return AIR;
            }
            if (self.bldg_flags & 1) != 0 {
                return rows.slate;
            }
        }
        if (self.bldg_flags & 2) != 0 {
            rows.plinth
        } else {
            rows.ashlar
        }
    }
}

/// Smooth reference envelope `(y_south_ref, y_north_ref)` of Ile de la Cite's shores used
/// to position both the island itself (`x` in `[-9_200, +4_200]`) and the Left/Right Bank
/// quay lines across the entire `1.024 km` basin.
#[inline]
pub fn island_envelope_y(x: i32) -> (i32, i32) {
    // Central body around Parvis and Cathedral (`x` in `[-3200, +1800]`):
    // south shore gently curves from `-1120` to `-940`, north shore from `+2240` to `+1780`.
    let xc = x.clamp(-3200, 1800);
    let t = xc + 3200; // 0..=5000
    let mut y_s = -1120 + (t * 180) / 5000;
    let mut y_n = 2240 - (t * 460) / 5000;

    if x > 1800 {
        // Eastern taper toward Square Jean-XXIII prow at `x = 4200, y = 210`.
        let dx = (x - 1800).min(2400);
        let q = (i64::from(dx) * i64::from(dx)) / 2400; // 0..=2400 quadratic ease
        let lin = (dx + q as i32) / 2;
        y_s = -940 + (lin * (210 - (-940))) / 2400;
        y_n = 1780 - (lin * (1780 - 210)) / 2400;
    } else if x < -3200 {
        // Western taper toward Pont-Neuf / Square du Vert-Galant prow at `x = -9200, y = 420`.
        let dx = (-3200 - x).min(6000);
        let q = (i64::from(dx) * i64::from(dx)) / 6000;
        let lin = (dx + q as i32) / 2;
        y_s = -1120 + (lin * (420 - (-1120))) / 6000;
        y_n = 2240 - (lin * (2240 - 420)) / 6000;
    }
    (y_s, y_n)
}

/// Active `(y_south, y_north)` shore bounds of Ile de la Cite (`x` in `[-9_200, +4_200]`) or
/// Ile Saint-Louis (`x` in `[+5_200, +19_200]`), or `None` in the open Seine east/west channels
/// extending past `+-42,000` `5 cm` voxels (`+-2.1 km`, Plan 0201 Phase 3).
#[inline]
pub fn island_y_bounds(x: i32) -> Option<(i32, i32)> {
    if (-9200..=4200).contains(&x) {
        let (y_s, y_n) = island_envelope_y(x);
        return (y_n > y_s + 24).then_some((y_s, y_n));
    }
    if (5200..=19200).contains(&x) {
        // Western prow (`5200..8800`), body (`8800..15600`), and eastern Pont de Sully prow
        // (`15600..19200`) of Ile Saint-Louis; past `x > 19200` the Seine rejoins into one
        // continuous channel out to `+42,000` (`+2.1 km`).
        let dx = if x <= 15600 {
            (x - 5200).min(3600)
        } else {
            (19200 - x).max(0)
        };
        let half_s = 36 + (dx * 980) / 3600;
        let half_n = 36 + (dx * 1240) / 3600;
        return Some((180 - half_s, 180 + half_n));
    }
    None
}

/// Left Bank (Rive Gauche, southern shore) and Right Bank (Rive Droite, northern shore) quay
/// lines at `x`.
#[inline]
pub fn bank_quay_y(x: i32) -> (i32, i32) {
    let (env_s, env_n) = if x <= 4200 {
        island_envelope_y(x)
    } else {
        // Smooth widening past Square Jean-XXIII along Quai de la Tournelle and Quai des Celestins.
        let dx = (x - 4200).min(5000);
        let s = -780 - (dx * 260) / 5000;
        let n = 1520 + (dx * 220) / 5000;
        (s, n)
    };
    let y_left = env_s.min(-940) - PETIT_BRAS_WIDTH;
    let y_right = env_n.max(1540) + GRAND_BRAS_WIDTH;
    (y_left, y_right)
}

/// Historic bridge specification across one arm of the Seine.
#[derive(Clone, Copy)]
struct BridgeSpec {
    x_center: i32,
    half_width: i32,
    north_arm: bool,
    arches: i32,
}

/// Four historic bridges framing Notre-Dame on Ile de la Cite:
/// 1. Petit-Pont (south-west Parvis to Left Bank)
/// 2. Pont au Double (south Parvis to Left Bank)
/// 3. Pont d'Arcole (north Parvis / Rue d'Arcole to Right Bank / Hotel de Ville)
/// 4. Pont de l'Archeveche (Square Jean-XXIII chevet tip to Left Bank)
const BRIDGES: [BridgeSpec; 4] = [
    BridgeSpec {
        x_center: -1760,
        half_width: 200,
        north_arm: false,
        arches: 1,
    },
    BridgeSpec {
        x_center: -460,
        half_width: 180,
        north_arm: false,
        arches: 1,
    },
    BridgeSpec {
        x_center: -540,
        half_width: 200,
        north_arm: true,
        arches: 2,
    },
    BridgeSpec {
        x_center: 3040,
        half_width: 150,
        north_arm: false,
        arches: 3,
    },
];

/// Evaluates whether `(x, y)` lies on one of the four Seine bridges, returning
/// `(bridge_lo_z, bridge_hi_z, is_parapet)` and whether a bridge approach breaks the quay
/// parapet on land.
#[inline]
fn bridge_at(x: i32, y: i32) -> (Option<(i32, i32, bool)>, bool) {
    let (y_left, y_right) = bank_quay_y(x);
    let (isl_s, isl_n) = island_y_bounds(x).unwrap_or((210, 210));
    let mut approach_open = false;

    for b in BRIDGES {
        let dx = (x - b.x_center).abs();
        if dx > b.half_width {
            continue;
        }
        let (y0, y1) = if b.north_arm {
            (isl_n, y_right)
        } else {
            (y_left, isl_s)
        };
        // Break quay parapets across the roadway width on both bridge abutments.
        if y >= y0 - 40 && y <= y1 + 40 && dx <= b.half_width - 14 {
            approach_open = true;
        }
        if y < y0 - 16 || y > y1 + 16 {
            continue;
        }
        let span = (y1 - y0).max(1);
        let u = (y - y0).clamp(0, span);
        // Gentle cambered roadway arch rising 26 voxels (1.30 m) at mid-channel.
        let mid = span / 2;
        let du = u - mid;
        let camber =
            26 - (i64::from(du) * i64::from(du) * 26 / i64::from((mid * mid).max(1))) as i32;
        let road_z = PARVIS_Z + camber.max(0);
        let parapet = dx >= b.half_width - 14;
        let hi_z = if parapet { road_z + 18 } else { road_z };

        // Segmental masonry arch openings over the water, with solid cutwater piers between multi-arch spans.
        let arch_len = span / b.arches;
        let local_u = u.rem_euclid(arch_len.max(1));
        let arch_mid = arch_len / 2;
        let pier_half = if b.arches == 1 { 26 } else { 34 };
        if local_u < pier_half || local_u > arch_len - pier_half || y < y0 || y > y1 {
            // Solid abutment or cutwater pier descending to riverbed.
            return (Some((SEINE_BED_MIN_Z - 8, hi_z, parapet)), approach_open);
        }
        let clear_half = (arch_mid - pier_half).max(1);
        let au = local_u - arch_mid;
        // Parabolic intrados rising from `SEINE_WATER_Z + 18` at the springings to `road_z - 18` at crown.
        let crown_intrados = road_z - 18;
        let spring_intrados = SEINE_WATER_Z + 18;
        let rise = (crown_intrados - spring_intrados).max(8);
        let intrados = crown_intrados
            - (i64::from(au) * i64::from(au) * i64::from(rise) / i64::from(clear_half * clear_half))
                as i32;
        return (Some((intrados, hi_z, parapet)), approach_open);
    }
    (None, approach_open)
}

/// Deterministic integer hash for per-block Parisian roofline variation.
#[inline]
const fn mix_block(bx: i32, by: i32) -> u32 {
    let mut h = (bx as u32).wrapping_mul(0x9E37_79B9) ^ (by as u32).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h
}

/// Evaluates simplified Parisian Haussmannian/medieval courtyard block massing at `(x, y, base_z)`
/// inside bounded urban zone `[x_bounds.0..=x_bounds.1] x [y_bounds.0..=y_bounds.1]`.
/// Clipped remnants narrower than `360` voxels (`18.0 m`) become open plaza/street so avenue and
/// Parvis edges never leave thin free-standing facade slabs.
#[inline]
fn urban_block_at(
    x: i32,
    y: i32,
    base_z: i32,
    x_bounds: (i32, i32),
    y_bounds: (i32, i32),
) -> (i32, i32, u8) {
    if x < x_bounds.0 || x > x_bounds.1 || y < y_bounds.0 || y > y_bounds.1 {
        return (i32::MIN, i32::MIN, 0);
    }
    // Regular urban block lattice: 1120 voxels (56 m) pitch in x, 1040 voxels (52 m) pitch in y,
    // with 240-voxel (12 m) cobblestone streets between blocks.
    let pitch_x = 1120;
    let pitch_y = 1040;
    let street = 240;
    let bx = x.div_euclid(pitch_x);
    let by = y.div_euclid(pitch_y);
    if x.rem_euclid(pitch_x) < street || y.rem_euclid(pitch_y) < street {
        return (i32::MIN, i32::MIN, 0);
    }

    let mut x0 = (bx * pitch_x + street).max(x_bounds.0);
    let mut x1 = ((bx + 1) * pitch_x - 1).min(x_bounds.1);
    // Keep clear avenues aligned with the bridge axes (`Petit-Pont`, `Pont au Double` / `Pont d'Arcole`, `Pont de l'Archeveche`).
    for &avenue_x in &[-1760, -500, 3040] {
        if (x - avenue_x).abs() <= 220 {
            return (i32::MIN, i32::MIN, 0);
        }
        if x < avenue_x {
            x1 = x1.min(avenue_x - 221);
        } else {
            x0 = x0.max(avenue_x + 221);
        }
    }
    let y0 = (by * pitch_y + street).max(y_bounds.0);
    let y1 = ((by + 1) * pitch_y - 1).min(y_bounds.1);
    if x < x0 || x > x1 || y < y0 || y > y1 || x1 - x0 + 1 < 360 || y1 - y0 + 1 < 360 {
        return (i32::MIN, i32::MIN, 0);
    }

    let wx = x - x0;
    let wy = y - y0;
    let edge_x = wx.min(x1 - x);
    let edge_y = wy.min(y1 - y);
    let edge_d = edge_x.min(edge_y);

    // Perimeter wing thickness = 240 voxels (12 m); open interior courtyard inside.
    let wing = 240;
    if edge_d >= wing {
        return (i32::MIN, i32::MIN, 0);
    }

    let h = mix_block(bx, by);
    // 5 or 6 Parisian stories (360..430 voxels = 18..21.5 m cornice height above street).
    let stories = 4 + (h % 2) as i32;
    let wall_top = base_z + 78 + stories * 70;
    // Sloped Mansard roof rising 2 voxels per 1 voxel inset up to a 92-voxel (4.6 m) zinc/slate crest.
    let roof_inset = edge_d.min(wing - 1 - edge_d);
    let mansard_rise = (roof_inset * 2).min(92);
    let roof_top = wall_top + mansard_rise.max(6);

    // Recessed window bays on outer street faces (`edge_d < 3` reveal air, `3..7` slate pane)
    // and courtyard faces (`edge_d >= wing - 4`).
    let mut flags = 0u8;
    if edge_d >= wing - 12 {
        flags |= 2;
    }
    let along = if edge_x < edge_y { wy } else { wx };
    let bay_pos = along.rem_euclid(56);
    if edge_x >= 24 && edge_y >= 24 && (16..40).contains(&bay_pos) {
        if edge_d < 3 {
            flags |= 4;
        } else if edge_d < 7 || edge_d >= wing - 4 {
            flags |= 1;
        }
    }
    (wall_top, roof_top, flags)
}

#[inline]
fn river_column(
    y: i32,
    y_left: i32,
    y_right: i32,
    isl: Option<(i32, i32)>,
    bridge_span: Option<(i32, i32, bool)>,
) -> SiteColumn {
    let mut d_shore = (y - y_left).min(y_right - y);
    if let Some((ys, yn)) = isl {
        if y < ys {
            d_shore = d_shore.min(ys - y);
        } else if y > yn {
            d_shore = d_shore.min(y - yn);
        }
    }
    if d_shore <= 56 && bridge_span.is_none() && (y > y_right - 64 || y < y_left + 64) {
        let ground_z = if d_shore <= 10 {
            LOWER_QUAY_Z - 4
        } else {
            LOWER_QUAY_Z
        };
        let kind = if d_shore <= 12 {
            GroundKind::Quay
        } else {
            GroundKind::Cobble
        };
        return SiteColumn::flat(ground_z, i32::MIN, kind, (0, 0, false));
    }
    let reach = d_shore.clamp(0, 360);
    let depth = 28 + (reach * (100 - 28)) / 360;
    let bed_z = (SEINE_WATER_Z - depth).max(SEINE_BED_MIN_Z);
    SiteColumn::flat(
        bed_z,
        SEINE_WATER_Z,
        GroundKind::Quay,
        bridge_span.unwrap_or((0, 0, false)),
    )
}

#[inline]
fn bank_column(
    x: i32,
    y: i32,
    dist: i32,
    y_bounds: (i32, i32),
    approach_open: bool,
    bridge: (i32, i32, bool),
) -> SiteColumn {
    if dist < 14 && !approach_open {
        return SiteColumn::flat(QUAY_PARAPET_Z, i32::MIN, GroundKind::Quay, bridge);
    }
    const WIDE_X: (i32, i32) = (-1_000_000, 1_000_000);
    SiteColumn::flat(PARVIS_Z, i32::MIN, GroundKind::Cobble, bridge)
        .with_building(urban_block_at(x, y, PARVIS_Z, WIDE_X, y_bounds))
}

#[inline]
fn island_column(
    x: i32,
    y: i32,
    (ys, yn): (i32, i32),
    approach_open: bool,
    bridge: (i32, i32, bool),
) -> SiteColumn {
    let dist_shore = (y - ys).min(yn - y);
    if dist_shore < 14 && !approach_open {
        return SiteColumn::flat(QUAY_PARAPET_Z, i32::MIN, GroundKind::Quay, bridge);
    }
    if x >= 5200 {
        return SiteColumn::flat(PARVIS_Z, i32::MIN, GroundKind::Cobble, bridge).with_building(
            urban_block_at(x, y, PARVIS_Z, (5260, 1_000_000), (ys + 140, yn - 140)),
        );
    }
    // Cathedral stepped ashlar forecourt podium (`x` in `[-36, 2720]`, `y` in `[-640, 660]`).
    if (-36..=2720).contains(&x) && (-640..=660).contains(&y) {
        let inset = (x + 36).min(2720 - x).min(y + 640).min(660 - y);
        let step_rise = ((inset / 12) * 2).clamp(0, 6);
        return SiteColumn::flat(
            PARVIS_Z + step_rise,
            i32::MIN,
            GroundKind::AshlarPodium,
            (0, 0, false),
        );
    }
    // Square Jean-XXIII garden east and south-east of the cathedral chevet.
    if (x > 2720 || (x > 1680 && y < -680)) && dist_shore >= 64 {
        let on_walk = (y - 120).abs() < 40 || (x - 3200).abs() < 36 || dist_shore < 110;
        let kind = if on_walk {
            GroundKind::Cobble
        } else {
            GroundKind::Park
        };
        return SiteColumn::flat(PARVIS_Z, i32::MIN, kind, (0, 0, false));
    }
    // Open Parvis Notre-Dame and clear Gothic cloister / transept light court.
    if ((-1960..=-36).contains(&x) && y <= 960) || ((-36..=2760).contains(&x) && y <= 1420) {
        let ashlar_band = (-1820..=-80).contains(&x)
            && (-560..=560).contains(&y)
            && ((x + 1820).rem_euclid(240) < 8 || y.abs() < 12 || (y.abs() - 552).abs() <= 6);
        let kind = if ashlar_band {
            GroundKind::AshlarPodium
        } else {
            GroundKind::Cobble
        };
        return SiteColumn::flat(PARVIS_Z, i32::MIN, kind, bridge);
    }
    let (x_bounds, y_bounds) = if x < -1960 {
        ((-1_000_000, -1961), (ys + 180, yn - 180))
    } else if x < -36 {
        ((-1960, -37), ((ys + 180).max(961), yn - 180))
    } else {
        ((-35, 2760), ((ys + 180).max(1421), yn - 180))
    };
    SiteColumn::flat(PARVIS_Z, i32::MIN, GroundKind::Cobble, bridge)
        .with_building(urban_block_at(x, y, PARVIS_Z, x_bounds, y_bounds))
}

/// Evaluates the complete site column at `(x, y)` in O(1) integer arithmetic.
pub fn site_column(x: i32, y: i32) -> SiteColumn {
    let (y_left, y_right) = bank_quay_y(x);
    let isl = island_y_bounds(x);
    let (bridge_span, approach_open) = bridge_at(x, y);
    let bridge = bridge_span.unwrap_or((0, 0, false));
    if y <= y_left {
        return bank_column(
            x,
            y,
            y_left - y,
            (-1_000_000, y_left - 360),
            approach_open,
            bridge,
        );
    }
    if y >= y_right {
        return bank_column(
            x,
            y,
            y - y_right,
            (y_right + 360, 1_000_000),
            approach_open,
            bridge,
        );
    }
    if let Some(bounds) = isl
        && y >= bounds.0
        && y <= bounds.1
    {
        return island_column(x, y, bounds, approach_open, bridge);
    }
    river_column(y, y_left, y_right, isl, bridge_span)
}

/// Fast vertical conservative `(z_min_solid, z_max_solid)` envelope over any XY box
/// `[x_lo..=x_hi, y_lo..=y_hi]` for O(1) whole-chunk air/bedrock culling before column setup.
#[inline]
pub fn site_z_band(x_lo: i32, x_hi: i32, y_lo: i32, y_hi: i32) -> (i32, i32) {
    if x_hi >= crate::plan::CATHEDRAL_MIN[0] - 8
        && x_lo <= crate::plan::CATHEDRAL_MAX[0] + 8
        && y_hi >= crate::plan::CATHEDRAL_MIN[1] - 8
        && y_lo <= crate::plan::CATHEDRAL_MAX[1] + 8
    {
        return (SUBSURFACE_UNIFORM_Z, crate::plan::CATHEDRAL_MAX[2]);
    }
    // Open Parvis, Petit Bras, bridges and Square Jean-XXIII outside the cathedral envelope
    // hold zero urban buildings (`y_left_bank - 360 <= -2100`, Hotel-Dieu `y >= 961`, Ile Saint-Louis `x >= 5200`).
    if x_lo >= -1960 && x_hi <= 5199 && y_lo >= -2090 && y_hi <= 960 {
        return (SUBSURFACE_UNIFORM_Z, PARVIS_Z + 46);
    }
    (SUBSURFACE_UNIFORM_Z, BANK_MAX_Z)
}

/// Per-chunk-corner Seine water tint at chunk lattice corner `(gx, gy)` (`vx = gx * 64`,
/// `vy = gy * 64`), grading shallow quay margins into deep emerald-olive mid-channel water
/// and agreeing identically across every shared chunk corner.
pub fn water_tint_corner(gx: i32, gy: i32) -> [u8; 4] {
    const SHALLOW: [i32; 4] = [174, 224, 206, 248];
    const DEEP: [i32; 4] = [48, 126, 118, 156];
    let vx = gx * svet_world::CHUNK_EDGE;
    let vy = gy * svet_world::CHUNK_EDGE;
    let col = site_column(vx, vy);
    if col.water_z <= col.ground_z {
        return SHALLOW.map(|v| v as u8);
    }
    let depth = (col.water_z - col.ground_z).clamp(0, 100);
    let t = (depth * 256) / 100;
    std::array::from_fn(|k| ((SHALLOW[k] * (256 - t) + DEEP[k] * t + 128) >> 8) as u8)
}

/// Grown broadleaf and weeping-willow tree placements across Square Jean-XXIII (east and
/// south-east of the cathedral chevet) and along the Seine quays, reusing `apps/flora`
/// recipes (`ADR-0141`, `Plan 0199`, `Plan 0179 Phase 3`) scaled to `5 cm` voxels.
///
/// Four unique grown [`svet_world::Prefab`] specimens (`2` broadleaf park trees + `2` Seine
/// weeping willows) are cached per `(seed, rows)` and stamped across `28` sites using rotated
/// shared `(Arc<Prefab>, VoxelCoord, Rot)` placements.
pub fn park_and_quay_tree_placements(
    seed: u64,
    rows: &Rows,
) -> Vec<(
    std::sync::Arc<svet_world::Prefab>,
    svet_world::VoxelCoord,
    svet_world::Rot,
)> {
    use std::sync::{Arc, Mutex, OnceLock};

    use flora::broadleaf::{BroadleafOverrides, beech_recipe, grow_broadleaf_near, willow_recipe};
    use flora::{FloraPalette, Habit};
    use svet_world::{Prefab, Rot, VoxelCoord};

    type TreeSpec = (Arc<Prefab>, [i32; 3]);
    type TreeCache = Vec<(u64, Rows, [TreeSpec; 4])>;
    static CACHE: OnceLock<Mutex<TreeCache>> = OnceLock::new();

    let mutex = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let specs: [TreeSpec; 4] = {
        let mut guard = mutex
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, _, cached)) = guard.iter().find(|(s, r, _)| *s == seed && r == rows) {
            cached.clone()
        } else {
            let leaves = [rows.leaf_1, rows.leaf_2, rows.leaf_3];
            let willows = [rows.willow_1, rows.willow_2, rows.willow_3];
            let pal = FloraPalette {
                bark: rows.bark,
                bark_dark: rows.bark_dark,
                bark_pale: rows.bark,
                bark_gray: rows.bark,
                sapwood: rows.oak_plank,
                heartwood: rows.oak_beam,
                beech_leaves: leaves,
                willow_leaves: willows,
                ..FloraPalette::test_palette()
            };

            let mut broad_r = beech_recipe(&pal);
            broad_r.height = (200, 240); // 10-12 m Parisian park broadleaf at 5 cm
            broad_r.radius = (62, 76);
            broad_r.trunk_cap = (7, 9);
            broad_r.plate_radius_xy = 10;
            broad_r.plate_thickness_z = 4;

            let mut willow_r = willow_recipe(&pal);
            willow_r.height = (176, 208); // 8.8-10.4 m Seine weeping willow at 5 cm
            willow_r.radius = (58, 72);
            willow_r.trunk_cap = (6, 8);
            willow_r.plate_radius_xy = 9;
            willow_r.plate_thickness_z = 7;

            let g0 = grow_broadleaf_near(
                &broad_r,
                seed ^ 0x1790_0001,
                Habit::Natural,
                BroadleafOverrides::default(),
            );
            let g1 = grow_broadleaf_near(
                &broad_r,
                seed ^ 0x1790_0002,
                Habit::Natural,
                BroadleafOverrides::default(),
            );
            let w0 = grow_broadleaf_near(
                &willow_r,
                seed ^ 0x1790_0003,
                Habit::Natural,
                BroadleafOverrides::default(),
            );
            let w1 = grow_broadleaf_near(
                &willow_r,
                seed ^ 0x1790_0004,
                Habit::Natural,
                BroadleafOverrides::default(),
            );
            let built: [TreeSpec; 4] = [
                (Arc::new(g0.prefab), g0.anchor),
                (Arc::new(g1.prefab), g1.anchor),
                (Arc::new(w0.prefab), w0.anchor),
                (Arc::new(w1.prefab), w1.anchor),
            ];
            guard.push((seed, *rows, built.clone()));
            built
        }
    };

    let rots = [
        Rot::IDENTITY,
        crate::sculptures::rot_90(),
        crate::sculptures::rot_180(),
        crate::sculptures::rot_270(),
    ];

    // `(x, y, spec_idx 0..4)` planted across Square Jean-XXIII (`GroundKind::Park`) and
    // along the Seine quays (clear of bridges, cathedral chevet and `--shot quai` / `--path`).
    let sites: &[(i32, i32, usize)] = &[
        // Square Jean-XXIII broadleaf grove east of the cathedral chevet (`x in 2860..3920`)
        (2920, 420, 0),
        (2940, -180, 1),
        (3080, 620, 1),
        (3120, 260, 0),
        (3140, -140, 0),
        (3340, 480, 1),
        (3360, 260, 0),
        (3380, -120, 1),
        (3560, 380, 0),
        (3580, -20, 1),
        (3740, 280, 0),
        (3760, 40, 1),
        // South-east chevet lawn (`x in 1960..2700`, `y in -860..-740`)
        (2060, -790, 0),
        (2360, -790, 1),
        (2640, -770, 0),
        // Eastern Square Jean-XXIII prow weeping willows overlooking the Seine confluence
        (3880, 240, 2),
        (3940, 160, 3),
        (3660, -220, 2),
        (3480, 680, 3),
        // Left Bank Quai de Montebello & Quai de la Tournelle riverside willows & plane trees
        // (east and west of `--shot quai`'s `[-680, -1820]` sightline, clear of bridges)
        (-1360, -1880, 2),
        (-1080, -1870, 0),
        (-120, -1840, 3),
        (320, -1830, 2),
        (760, -1820, 1),
        (1240, -1810, 3),
        (1720, -1810, 2),
        (2280, -1810, 0),
        (3560, -1820, 3),
    ];

    let mut out = Vec::with_capacity(sites.len());
    for (idx, &(wx, wy, spec_i)) in sites.iter().enumerate() {
        let col = site_column(wx, wy);
        let rot = rots[idx % 4];
        let (ref prefab, anchor) = specs[spec_i];
        let sz = prefab.size();
        // Rotate local anchor inside the prefab's `[0..sz]` box so trunk meets `(wx, wy, ground_z)`.
        let ra = rot.apply(anchor);
        let mut rmin = [0i32; 3];
        for c0 in [0, sz[0] as i32 - 1] {
            for c1 in [0, sz[1] as i32 - 1] {
                let p = rot.apply([c0, c1, 0]);
                rmin[0] = rmin[0].min(p[0]);
                rmin[1] = rmin[1].min(p[1]);
            }
        }
        let anchor_rot = [ra[0] - rmin[0], ra[1] - rmin[1], anchor[2]];
        let origin = VoxelCoord([
            wx - anchor_rot[0],
            wy - anchor_rot[1],
            col.ground_z - anchor_rot[2],
        ]);
        out.push((Arc::clone(prefab), origin, rot));
    }
    out
}
