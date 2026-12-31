//! Integer landform, Seine river channels, quay walls, six historic bridges, Ile de la Cite
//! civic/garden landmarks and Parisian Haussmannian courtyard massing across the `4.2 km`
//! (`+-42,000`-voxel) Paris basin (`5 cm` voxels, `20` voxels = `1.00 m`, zero floating point;
//! Plan 0177, Plan 0201, Plan 0222 Phase 3).

pub use crate::landmarks::park_and_quay_tree_placements;

use crate::Rows;
use crate::landmarks::{
    MEMORIAL_PROW_X, boxwood_hedge_top_z, charlemagne_pedestal_at, charlemagne_pedestal_top_z,
    crypte_rail_at, crypte_stairs_column, fontaine_vierge_at, fontaine_vierge_top_z,
    haussmann_material_at, memorial_prow_column, memorial_slit_at, pack_haussmann_column,
    parvis_inlay_at, ste_genevieve_pylon_at, ste_genevieve_pylon_top_z,
};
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
/// Highest voxel reached by Parisian bank Mansard roofs and chimney pots (`+28.4 m`).
pub const BANK_MAX_Z: i32 = 568;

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

/// Site landmark overlay evaluated inside [`SiteColumn`] (`Plan 0222 Phase 3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LandmarkKind {
    None = 0,
    Boxwood = 1,
    Fountain = 2,
    MemorialSlit = 3,
    SteGenevieve = 4,
    ParvisInlay = 5,
    CrypteRail = 6,
    CharlemagnePedestal = 7,
}

/// Precomputed vertical intervals for a single `(x, y)` column of the Ile de la Cite site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteColumn {
    /// Solid earth, quay or riverbed ceiling (`z < ground_z` is solid).
    pub ground_z: i32,
    /// Seine water ceiling (`SEINE_WATER_Z` in river channels, `i32::MIN` on dry land).
    pub water_z: i32,
    /// Surface dressing over the top courses of `ground_z`.
    pub ground_kind: GroundKind,
    /// Civic/garden landmark kind on this column (`LandmarkKind::None` on ordinary columns).
    pub landmark: LandmarkKind,
    /// Highest solid `z + 1` of [`Self::landmark`] (`i32::MIN` when inactive or flush).
    pub landmark_hi_z: i32,
    /// Bridge masonry span `[bridge_lo_z, bridge_hi_z)` over the river (`0..0` when absent).
    pub bridge_lo_z: i32,
    pub bridge_hi_z: i32,
    /// Whether this bridge column sits on the raised stone parapet rather than the roadway.
    pub bridge_parapet: bool,
    /// Parisian courtyard block cornice (`bldg_wall_z`) and Mansard/chimney top (`bldg_roof_z`);
    /// both `i32::MIN` outside building footprints.
    pub bldg_wall_z: i32,
    pub bldg_roof_z: i32,
    /// Packed Haussmannian facade, balcony, dormer and chimney flags (`pack_haussmann_column`).
    pub bldg_flags: u16,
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
            landmark: LandmarkKind::None,
            landmark_hi_z: i32::MIN,
            bridge_lo_z: bridge.0,
            bridge_hi_z: bridge.1,
            bridge_parapet: bridge.2,
            bldg_wall_z: i32::MIN,
            bldg_roof_z: i32::MIN,
            bldg_flags: 0,
        }
    }

    #[inline]
    const fn with_building(mut self, bldg: (i32, i32, u16)) -> Self {
        self.bldg_wall_z = bldg.0;
        self.bldg_roof_z = bldg.1;
        self.bldg_flags = bldg.2;
        self
    }

    #[inline]
    const fn with_landmark(mut self, kind: LandmarkKind, hi_z: i32) -> Self {
        self.landmark = kind;
        self.landmark_hi_z = hi_z;
        self
    }

    #[inline]
    pub const fn has_landmark(&self) -> bool {
        !matches!(self.landmark, LandmarkKind::None)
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
        if self.landmark_hi_z > self.ground_z {
            hi = hi.max(self.landmark_hi_z - 1);
        }
        hi
    }

    /// Pure integer single-column macro surface for `WorldSource::macro_surface` (`ADR-0142`).
    #[inline]
    pub fn macro_surface(&self, x: i32, y: i32, rows: &Rows) -> svet_world::MacroSurface {
        if self.landmark_hi_z > self.ground_z {
            let top = self.landmark_hi_z - 1;
            if let Some(material) = self.landmark_at(x, y, top, rows)
                && material != AIR
            {
                return svet_world::MacroSurface {
                    solid_z: top,
                    material,
                    liquid: None,
                };
            }
        }
        if self.bldg_roof_z > self.ground_z {
            let top = self.bldg_roof_z - 1;
            return svet_world::MacroSurface {
                solid_z: top,
                material: haussmann_material_at(self, x, y, top, false, rows),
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
        let material = self
            .landmark_at(x, y, solid_z, rows)
            .unwrap_or_else(|| self.ground_material(solid_z, rows));
        let liquid = (self.water_z > self.ground_z).then(|| (self.water_z - 1, rows.water));
        svet_world::MacroSurface {
            solid_z,
            material,
            liquid,
        }
    }

    #[inline]
    fn landmark_at(&self, x: i32, y: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
        match self.landmark {
            LandmarkKind::None => None,
            LandmarkKind::Boxwood => {
                (z >= self.ground_z && z < self.landmark_hi_z).then_some(rows.boxwood)
            }
            LandmarkKind::Fountain => (z >= self.ground_z && z < self.landmark_hi_z)
                .then(|| fontaine_vierge_at(x, y, z, self.landmark_hi_z, rows)),
            LandmarkKind::MemorialSlit => {
                (z < self.ground_z).then(|| memorial_slit_at(x, y, z, rows))
            }
            LandmarkKind::SteGenevieve => {
                (z < self.landmark_hi_z).then(|| ste_genevieve_pylon_at(x, y, z, rows))
            }
            LandmarkKind::ParvisInlay => {
                if z >= self.ground_z - 2 && z < self.ground_z {
                    parvis_inlay_at(x, y, rows)
                } else {
                    None
                }
            }
            LandmarkKind::CrypteRail => (z >= self.ground_z && z < self.landmark_hi_z)
                .then(|| crypte_rail_at(x, y, z, rows)),
            LandmarkKind::CharlemagnePedestal => (z >= self.ground_z && z < self.landmark_hi_z)
                .then(|| charlemagne_pedestal_at(x, y, z, rows)),
        }
    }

    /// Evaluates the exact `5 cm` voxel material at `(x, y, z)`.
    #[inline]
    pub fn material_at(&self, x: i32, y: i32, z: i32, rows: &Rows) -> MaterialId {
        if let Some(m) = self.landmark_at(x, y, z, rows) {
            return m;
        }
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
            return haussmann_material_at(self, x, y, z, false, rows);
        }
        if z < self.ground_z {
            // Flush Parisian in-ground `2200 K` West Facade floodlight pucks (`2 x 2` voxels
            // spaced every `64` voxels at `6.4 m` and `12.0 m` west of the facade, scaled to
            // `0.0` in daylight via `Frame::set_emission_scale`, `Plan 0224 Phase 3`).
            if z == PARVIS_Z - 1
                && self.ground_z == PARVIS_Z
                && matches!(
                    self.ground_kind,
                    GroundKind::Cobble | GroundKind::AshlarPodium
                )
                && ((-128..=-127).contains(&x) || (-240..=-239).contains(&x))
                && (-352..=384).contains(&y)
                && y.rem_euclid(64) < 2
            {
                return rows.facade_flood;
            }
            return self.ground_material(z, rows);
        }
        if z < self.water_z {
            return rows.water;
        }
        AIR
    }

    /// Evaluates a coarse clip cell `[zl, zl + e)` at cell scale `e` (`2, 4, 8, 16, 32`) without
    /// calling `chunk`.
    #[inline]
    pub fn coarse_at(&self, x: i32, y: i32, cz: i32, e: i32, rows: &Rows) -> MaterialId {
        let zl = cz * e;
        let zh = zl + e;
        let zc = zl + e / 2 - 1;
        match self.landmark {
            LandmarkKind::SteGenevieve if zc < self.landmark_hi_z => {
                return ste_genevieve_pylon_at(x, y, zc, rows);
            }
            LandmarkKind::Fountain if zc >= self.ground_z && zc < self.landmark_hi_z => {
                let m = fontaine_vierge_at(x, y, zc, self.landmark_hi_z, rows);
                return if m == AIR && e >= 4 { rows.trim } else { m };
            }
            LandmarkKind::CharlemagnePedestal if zc >= self.ground_z && zc < self.landmark_hi_z => {
                let m = charlemagne_pedestal_at(x, y, zc, rows);
                return if m == AIR { rows.trim } else { m };
            }
            LandmarkKind::Boxwood if zl < self.landmark_hi_z && zh > self.ground_z && e <= 8 => {
                return rows.boxwood;
            }
            LandmarkKind::CrypteRail if zl < self.landmark_hi_z && zh > self.ground_z && e <= 4 => {
                return rows.iron;
            }
            LandmarkKind::MemorialSlit if zc < self.ground_z => {
                return memorial_slit_at(x, y, zc, rows);
            }
            _ => {}
        }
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
            return haussmann_material_at(self, x, y, zc, e >= 4, rows);
        }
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
            if matches!(self.landmark, LandmarkKind::ParvisInlay)
                && zc >= self.ground_z - e.max(2)
                && let Some(m) = parvis_inlay_at(x, y, rows)
            {
                return m;
            }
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
}

/// Smooth reference envelope `(y_south_ref, y_north_ref)` of Ile de la Cite's shores.
#[inline]
pub fn island_envelope_y(x: i32) -> (i32, i32) {
    let xc = x.clamp(-3200, 1800);
    let t = xc + 3200;
    let mut y_s = -1120 + (t * 180) / 5000;
    let mut y_n = 2240 - (t * 460) / 5000;

    if x > 1800 {
        let dx = (x - 1800).min(2400);
        let q = (i64::from(dx) * i64::from(dx)) / 2400;
        let lin = (dx + q as i32) / 2;
        y_s = -940 + (lin * (210 - (-940))) / 2400;
        y_n = 1780 - (lin * (1780 - 210)) / 2400;
    } else if x < -3200 {
        let dx = (-3200 - x).min(6000);
        let q = (i64::from(dx) * i64::from(dx)) / 6000;
        let lin = (dx + q as i32) / 2;
        y_s = -1120 + (lin * (420 - (-1120))) / 6000;
        y_n = 2240 - (lin * (2240 - 420)) / 6000;
    }
    (y_s, y_n)
}

/// Active `(y_south, y_north)` shore bounds of Ile de la Cite (`x` in `[-9_200, +4_184]`, ending
/// at the blunt `48`-voxel stone prow of the *Memorial*) or Ile Saint-Louis (`[+5_200, +19_200]`).
#[inline]
pub fn island_y_bounds(x: i32) -> Option<(i32, i32)> {
    if (-9200..=MEMORIAL_PROW_X).contains(&x) {
        let (mut y_s, mut y_n) = island_envelope_y(x);
        if x >= 4148 {
            y_s = y_s.min(186);
            y_n = y_n.max(234);
        }
        return (y_n > y_s + 24).then_some((y_s, y_n));
    }
    if (5200..=19200).contains(&x) {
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

/// Left Bank (Rive Gauche, southern shore) and Right Bank (Rive Droite, northern shore) quay lines.
#[inline]
pub fn bank_quay_y(x: i32) -> (i32, i32) {
    let (env_s, env_n) = if x <= 4200 {
        island_envelope_y(x)
    } else {
        let dx = (x - 4200).min(5000);
        let s = -780 - (dx * 260) / 5000;
        let n = 1520 + (dx * 220) / 5000;
        (s, n)
    };
    let y_left = env_s.min(-940) - PETIT_BRAS_WIDTH;
    let y_right = env_n.max(1540) + GRAND_BRAS_WIDTH;
    (y_left, y_right)
}

#[derive(Clone, Copy)]
struct BridgeSpec {
    x_center: i32,
    half_width: i32,
    north_arm: bool,
    arches: i32,
}

/// Five historic transverse Seine bridges framing Notre-Dame and Ile Saint-Louis:
/// Petit-Pont, Pont au Double, Pont d'Arcole, Pont de l'Archeveche, and Pont de la Tournelle.
const BRIDGES: [BridgeSpec; 5] = [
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
    BridgeSpec {
        x_center: 5160,
        half_width: 150,
        north_arm: false,
        arches: 3,
    },
];

#[inline]
fn bridge_at(x: i32, y: i32) -> (Option<(i32, i32, bool)>, bool) {
    let (y_left, y_right) = bank_quay_y(x);
    let (isl_s, isl_n) = island_y_bounds(x).unwrap_or((330, 330));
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
        if y >= y0 - 40 && y <= y1 + 40 && dx <= b.half_width - 14 {
            approach_open = true;
        }
        if y < y0 - 16 || y > y1 + 16 {
            continue;
        }
        let span = (y1 - y0).max(1);
        let u = (y - y0).clamp(0, span);
        let mid = span / 2;
        let du = u - mid;
        let camber =
            26 - (i64::from(du) * i64::from(du) * 26 / i64::from((mid * mid).max(1))) as i32;
        let road_z = PARVIS_Z + camber.max(0);
        let parapet = dx >= b.half_width - 14;
        let hi_z = if parapet { road_z + 18 } else { road_z };

        let arch_len = span / b.arches;
        let local_u = u.rem_euclid(arch_len.max(1));
        let arch_mid = arch_len / 2;
        let pier_half = if b.arches == 1 { 26 } else { 34 };
        if local_u < pier_half || local_u > arch_len - pier_half || y < y0 || y > y1 {
            return (Some((SEINE_BED_MIN_Z - 8, hi_z, parapet)), approach_open);
        }
        let clear_half = (arch_mid - pier_half).max(1);
        let au = local_u - arch_mid;
        let crown_intrados = road_z - 18;
        let spring_intrados = SEINE_WATER_Z + 18;
        let rise = (crown_intrados - spring_intrados).max(8);
        let intrados = crown_intrados
            - (i64::from(au) * i64::from(au) * i64::from(rise) / i64::from(clear_half * clear_half))
                as i32;
        return (Some((intrados, hi_z, parapet)), approach_open);
    }

    // *Pont Saint-Louis* footbridge linking Ile de la Cite's NE Quai aux Fleurs (`x = 3460,
    // y = 856`, well behind Square Jean-XXIII) to Ile Saint-Louis's NW quay (`x = 5960, y = 472`),
    // leaving the eastern triangular prow tip (`MEMORIAL_PROW_X = 4184`) surrounded by open Seine:
    if (3450..=5970).contains(&x) {
        let cy = 856 - ((x - 3460) * 384) / 2500;
        let dy = (y - cy).abs();
        if dy <= 52 {
            if dy <= 38 {
                approach_open = true;
            }
            if (3464..=5956).contains(&x) {
                let parapet = dy >= 42;
                let hi_z = if parapet { PARVIS_Z + 12 } else { PARVIS_Z };
                return (Some((PARVIS_Z - 12, hi_z, parapet)), approach_open);
            }
        }
    }
    (None, approach_open)
}

#[inline]
const fn mix_block(bx: i32, by: i32) -> u32 {
    let mut h = (bx as u32).wrapping_mul(0x9E37_79B9) ^ (by as u32).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h
}

/// Evaluates Parisian Haussmannian courtyard block massing at `(x, y, base_z)` inside
/// `[x_bounds.0..=x_bounds.1] x [y_bounds.0..=y_bounds.1]`.
#[inline]
fn urban_block_at(
    x: i32,
    y: i32,
    base_z: i32,
    x_bounds: (i32, i32),
    y_bounds: (i32, i32),
) -> (i32, i32, u16) {
    if x < x_bounds.0 || x > x_bounds.1 || y < y_bounds.0 || y > y_bounds.1 {
        return (i32::MIN, i32::MIN, 0);
    }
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
    for &avenue_x in &[-1760, -500, 3040, 5160] {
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
    let wing = 240;
    if edge_d >= wing {
        return (i32::MIN, i32::MIN, 0);
    }

    let h = mix_block(bx, by);
    let stories = 4 + (h % 2) as i32;
    let wall_top = base_z + 78 + stories * 70;
    let along = if edge_x < edge_y { wy } else { wx };
    pack_haussmann_column(wall_top, wing, edge_x, edge_y, along)
}

#[inline]
fn river_column(
    x: i32,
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
    let col = SiteColumn::flat(
        bed_z,
        SEINE_WATER_Z,
        GroundKind::Quay,
        bridge_span.unwrap_or((0, 0, false)),
    );
    if let Some(top_z) = ste_genevieve_pylon_top_z(x, y) {
        return col.with_landmark(LandmarkKind::SteGenevieve, top_z);
    }
    col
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
    // 1. Pingusson's sunken *Memorial des Martyrs de la Deportation* court & river-level prow slit:
    if let Some((floor_z, roofed_slit)) = memorial_prow_column(x, y) {
        if roofed_slit {
            return SiteColumn::flat(QUAY_PARAPET_Z, i32::MIN, GroundKind::Quay, (0, 0, false))
                .with_landmark(LandmarkKind::MemorialSlit, QUAY_PARAPET_Z);
        }
        let kind = if floor_z == QUAY_PARAPET_Z {
            GroundKind::Quay
        } else {
            GroundKind::AshlarPodium
        };
        return SiteColumn::flat(floor_z, i32::MIN, kind, (0, 0, false));
    }

    let dist_shore = (y - ys).min(yn - y).min(if x <= MEMORIAL_PROW_X {
        MEMORIAL_PROW_X + 1 - x
    } else {
        i32::MAX
    });
    if dist_shore < 14 && !approach_open {
        return SiteColumn::flat(QUAY_PARAPET_Z, i32::MIN, GroundKind::Quay, bridge);
    }
    if x >= 5200 {
        return SiteColumn::flat(PARVIS_Z, i32::MIN, GroundKind::Cobble, bridge).with_building(
            urban_block_at(x, y, PARVIS_Z, (5260, 1_000_000), (ys + 140, yn - 140)),
        );
    }

    // 2. Cathedral & 1850 Neo-Gothic Sacristy stepped ashlar podium (`ground_z = 0` interior):
    let in_main_podium = (-36..=2720).contains(&x) && (-640..=660).contains(&y);
    let in_sacristy_podium = (1564..=2096).contains(&x) && (-896..=-488).contains(&y);
    if in_main_podium || in_sacristy_podium {
        let inset_main = if in_main_podium {
            (x + 36).min(2720 - x).min(y + 640).min(660 - y)
        } else {
            0
        };
        let inset_sac = if in_sacristy_podium {
            (x - 1564).min(2096 - x).min(y + 896)
        } else {
            0
        };
        let step_rise = ((inset_main.max(inset_sac) / 12) * 2).clamp(0, 6);
        return SiteColumn::flat(
            PARVIS_Z + step_rise,
            i32::MIN,
            GroundKind::AshlarPodium,
            (0, 0, false),
        );
    }

    // 3. Square Jean-XXIII garden east and south-east of the cathedral chevet & Sacristy:
    if (x > 2720 || (x > 2096 && y < -600) || (x > 1240 && y < -640)) && dist_shore >= 64 {
        if let Some(top_z) = fontaine_vierge_top_z(x, y) {
            return SiteColumn::flat(PARVIS_Z, i32::MIN, GroundKind::Cobble, (0, 0, false))
                .with_landmark(LandmarkKind::Fountain, top_z);
        }
        if let Some(top_z) = boxwood_hedge_top_z(x, y, dist_shore) {
            return SiteColumn::flat(PARVIS_Z, i32::MIN, GroundKind::Park, (0, 0, false))
                .with_landmark(LandmarkKind::Boxwood, top_z);
        }
        let on_walk = (y - 125).abs() < 36 || (x - 3280).abs() < 36 || dist_shore < 110;
        let kind = if on_walk {
            GroundKind::Cobble
        } else {
            GroundKind::Park
        };
        return SiteColumn::flat(PARVIS_Z, i32::MIN, kind, (0, 0, false));
    }

    // 4. Open Parvis Notre-Dame, *Point Zero*, Charlemagne pedestal, *Crypte* & transept court:
    if ((-1960..=120).contains(&x) && y <= 619) || ((121..=2760).contains(&x) && y <= 1420) {
        if let Some(top_z) = charlemagne_pedestal_top_z(x, y) {
            return SiteColumn::flat(PARVIS_Z, i32::MIN, GroundKind::Cobble, (0, 0, false))
                .with_landmark(LandmarkKind::CharlemagnePedestal, top_z);
        }
        if let Some((floor_z, has_rail)) = crypte_stairs_column(x, y) {
            let col = SiteColumn::flat(floor_z, i32::MIN, GroundKind::AshlarPodium, (0, 0, false));
            return if has_rail {
                col.with_landmark(LandmarkKind::CrypteRail, 16)
            } else {
                col
            };
        }
        let ashlar_band = (-1820..=-80).contains(&x)
            && (-560..=560).contains(&y)
            && ((x + 1820).rem_euclid(240) < 8 || y.abs() < 12 || (y.abs() - 552).abs() <= 6);
        let kind = if ashlar_band {
            GroundKind::AshlarPodium
        } else {
            GroundKind::Cobble
        };
        let col = SiteColumn::flat(PARVIS_Z, i32::MIN, kind, bridge);
        if (-1384..=-544).contains(&x) && (-146..=128).contains(&y) {
            return col.with_landmark(LandmarkKind::ParvisInlay, PARVIS_Z);
        }
        return col;
    }

    // 5. Haussmannian flanks along the north Parvis (*Hotel-Dieu* / *Rue du Cloitre*, `y >= 620`)
    // and western Ile de la Cite (`x < -1960`):
    let (x_bounds, y_bounds) = if x < -1960 {
        ((-1_000_000, -1961), (ys + 180, yn - 180))
    } else if x <= 120 {
        ((-1960, 120), ((ys + 180).max(620), yn - 180))
    } else {
        ((121, 2760), ((ys + 180).max(1421), yn - 180))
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
    river_column(x, y, y_left, y_right, isl, bridge_span)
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
    // *Fontaine de la Vierge* (`(2980, 280)`, `z <= 212`) & *Ste-Genevieve* pylon (`(5020, 310)`, `z <= 196`):
    let hits_fountain = x_hi >= 2930 && x_lo <= 3030 && y_hi >= 230 && y_lo <= 330;
    let hits_pylon = x_hi >= 4990 && x_lo <= 5050 && y_hi >= 280 && y_lo <= 340;
    if hits_fountain || hits_pylon {
        return (SUBSURFACE_UNIFORM_Z, 220);
    }
    // Open Parvis, Petit Bras, bridges and Square Jean-XXIII outside Haussmann blocks (`y <= 619`):
    if x_lo >= -1960 && x_hi <= 5199 && y_lo >= -2090 && y_hi <= 619 {
        let hi = if x_hi >= -310 && x_lo <= -210 && y_hi >= -536 && y_lo <= -464 {
            64
        } else {
            PARVIS_Z + 46
        };
        return (SUBSURFACE_UNIFORM_Z, hi);
    }
    (SUBSURFACE_UNIFORM_Z, BANK_MAX_Z)
}

/// Per-chunk-corner Seine water tint at chunk lattice corner `(gx, gy)`.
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
