//! Compact PackBits-RLE stained-glass colour plates for the `9.60 m` West Rose Window,
//! the `13.10 m` North and South Transept Rose Windows, and Nave/Choir/Transept clerestory
//! & triforium lancets (`ADR-0132`, `ADR-0131`, `Plan 0179 Phase 1`, `Plan 0222 Phase 1`).
//!
//! All four `.rle` plates under `assets/glass/` (`< 128 KiB` combined) decode once on first
//! use into immutable integer lookup grids (`OnceLock`), mapping each glazed `5 cm` voxel to
//! one of `192` `MaterialFlags::TRANSLUCENT` rows (`rows.glass(0..192)`) or dark oxidized
//! lead cames (`rows.lead_came`). Zero floating point, zero wall clock, bit-identical across
//! threads and platforms.

use std::sync::OnceLock;

use crate::Rows;
use crate::tracery::{TRANSEPT_ROSE_RADIUS, rose_radius};
use svet_world::{AIR, MaterialId};

/// Number of `MaterialFlags::TRANSLUCENT` pot-metal stained-glass rows in `materials.txt`.
pub const GLASS_ROW_COUNT: usize = 192;

/// Pixel edge of each decoded `NDG1` circular rose stained-glass plate (`258 x 258`, half-edge `129`).
pub const ROSE_GRID_EDGE: u16 = 258;
const ROSE_PLATE_HALF: i32 = 129;

/// Pixel width of the clerestory/triforium lancet stained-glass plate.
pub const LANCET_GRID_W: u16 = 64;

/// Pixel height of the clerestory/triforium lancet stained-glass plate.
pub const LANCET_GRID_H: u16 = 160;

/// Sentinel pixel value inside `.rle` glass plates representing a dark oxidized lead came.
pub const PIXEL_LEAD_CAME: u8 = 254;

/// Sentinel pixel value inside `.rle` glass plates representing clear/outside aperture.
pub const PIXEL_CLEAR: u8 = 255;

const WEST_ROSE_RLE: &[u8] = include_bytes!("../assets/glass/west_rose.rle");
const NORTH_ROSE_RLE: &[u8] = include_bytes!("../assets/glass/north_rose.rle");
const SOUTH_ROSE_RLE: &[u8] = include_bytes!("../assets/glass/south_rose.rle");
const LANCET_RLE: &[u8] = include_bytes!("../assets/glass/lancet.rle");

/// All committed stained-glass `.rle` binary payloads for size-budget and format verification.
pub const RAW_GLASS_ASSETS: [(&str, &[u8]); 4] = [
    ("west_rose.rle", WEST_ROSE_RLE),
    ("north_rose.rle", NORTH_ROSE_RLE),
    ("south_rose.rle", SOUTH_ROSE_RLE),
    ("lancet.rle", LANCET_RLE),
];

/// Identifies which of Notre-Dame's three Rayonnant Rose Windows is evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoseKind {
    West,
    North,
    South,
}

/// Compact radial rose stained-glass plate metadata (`Plan 0179`, `Plan 0222 Phase 1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RosePlate {
    /// Circular aperture radius in `5 cm` voxels (`96` on West = `9.60 m`, `131` on Transepts = `13.10 m`).
    pub radius_vox: i32,
    /// Quantized plate grid edge (`258 x 258` glass-row indices decoded from `.rle`).
    pub grid_edge: u16,
    /// First [`MaterialId`] of the `192` contiguous `TRANSLUCENT` stained-glass rows.
    pub base_material: MaterialId,
}

struct DecodedGrid {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

struct DecodedPlates {
    west: DecodedGrid,
    north: DecodedGrid,
    south: DecodedGrid,
    lancet: DecodedGrid,
}

fn decode_ndg1(data: &[u8], expected_w: u16, expected_h: u16) -> DecodedGrid {
    assert!(
        data.len() >= 8 && &data[..4] == b"NDG1",
        "invalid NDG1 glass plate header"
    );
    let width = u16::from_le_bytes([data[4], data[5]]);
    let height = u16::from_le_bytes([data[6], data[7]]);
    assert_eq!(
        (width, height),
        (expected_w, expected_h),
        "unexpected glass plate dimensions"
    );
    let total = usize::from(width) * usize::from(height);
    let mut pixels = Vec::with_capacity(total);
    let mut i = 8usize;
    while i < data.len() {
        let ctrl = data[i];
        i += 1;
        if ctrl < 128 {
            let count = usize::from(ctrl) + 1;
            assert!(i + count <= data.len(), "truncated NDG1 literal run");
            pixels.extend_from_slice(&data[i..i + count]);
            i += count;
        } else {
            let count = usize::from(ctrl - 128) + 2;
            assert!(i < data.len(), "truncated NDG1 repeat run");
            let val = data[i];
            i += 1;
            pixels.resize(pixels.len() + count, val);
        }
    }
    assert_eq!(pixels.len(), total, "NDG1 decoded pixel count mismatch");
    DecodedGrid {
        width: usize::from(width),
        height: usize::from(height),
        pixels,
    }
}

fn plates() -> &'static DecodedPlates {
    static PLATES: OnceLock<DecodedPlates> = OnceLock::new();
    PLATES.get_or_init(|| DecodedPlates {
        west: decode_ndg1(WEST_ROSE_RLE, ROSE_GRID_EDGE, ROSE_GRID_EDGE),
        north: decode_ndg1(NORTH_ROSE_RLE, ROSE_GRID_EDGE, ROSE_GRID_EDGE),
        south: decode_ndg1(SOUTH_ROSE_RLE, ROSE_GRID_EDGE, ROSE_GRID_EDGE),
        lancet: decode_ndg1(LANCET_RLE, LANCET_GRID_W, LANCET_GRID_H),
    })
}

/// Returns the [`RosePlate`] descriptor for `kind` bound to `rows`.
#[inline]
pub const fn rose_plate_for(kind: RoseKind, rows: &Rows) -> RosePlate {
    RosePlate {
        radius_vox: rose_radius(kind),
        grid_edge: ROSE_GRID_EDGE,
        base_material: rows.glass_base,
    }
}

/// Returns the Transept [`RosePlate`] descriptor bound to `rows`.
#[inline]
pub const fn rose_plate(rows: &Rows) -> RosePlate {
    RosePlate {
        radius_vox: TRANSEPT_ROSE_RADIUS,
        grid_edge: ROSE_GRID_EDGE,
        base_material: rows.glass_base,
    }
}

#[inline]
fn map_pixel(px: u8, rows: &Rows) -> MaterialId {
    if usize::from(px) < GLASS_ROW_COUNT {
        rows.glass(px)
    } else if px == PIXEL_LEAD_CAME {
        rows.lead_came
    } else {
        AIR
    }
}

/// Remaps local wall-plane offset `(du, dv)` (`-radius..radius`, half-voxel centered) onto
/// the `258 x 258` (`[-129, 129)`) `NDG1` plate index in pure integer arithmetic (`Plan 0222`).
#[inline]
fn plate_coords(kind: RoseKind, du: i32, dv: i32) -> Option<(usize, usize)> {
    let r = rose_radius(kind);
    if !(-r..r).contains(&du) || !(-r..r).contains(&dv) {
        return None;
    }
    let edge = i32::from(ROSE_GRID_EDGE);
    let (ix, iy) = match kind {
        RoseKind::West => (
            (((du * ROSE_PLATE_HALF) / r) + ROSE_PLATE_HALF).clamp(0, edge - 1),
            (((dv * ROSE_PLATE_HALF) / r) + ROSE_PLATE_HALF).clamp(0, edge - 1),
        ),
        RoseKind::North | RoseKind::South => (
            (du.clamp(-127, 126) + ROSE_PLATE_HALF).clamp(0, edge - 1),
            (dv.clamp(-127, 126) + ROSE_PLATE_HALF).clamp(0, edge - 1),
        ),
    };
    Some((ix as usize, iy as usize))
}

/// Evaluates the stained-glass or lead-came [`MaterialId`] at local wall-plane offset `(du, dv)`
/// inside `kind`'s circular aperture (`-96..96` on West, `-131..131` on North/South).
#[inline]
pub fn rose_glass_at(kind: RoseKind, du: i32, dv: i32, rows: &Rows) -> MaterialId {
    let Some((ix, iy)) = plate_coords(kind, du, dv) else {
        return AIR;
    };
    let grid = match kind {
        RoseKind::West => &plates().west,
        RoseKind::North => &plates().north,
        RoseKind::South => &plates().south,
    };
    map_pixel(grid.pixels[iy * grid.width + ix], rows)
}

/// Evaluates the stained-glass or lead-came [`MaterialId`] inside a Gothic clerestory, apse
/// or transept triforium lancet at normalized coordinates `u_px in [0, 64)` and `v_px in [0, 160)`.
#[inline]
pub fn lancet_glass_at(u_px: i32, v_px: i32, cobalt_north_bias: bool, rows: &Rows) -> MaterialId {
    let grid = &plates().lancet;
    let x = u_px.clamp(0, grid.width as i32 - 1) as usize;
    let y = v_px.clamp(0, grid.height as i32 - 1) as usize;
    let mut px = grid.pixels[y * grid.width + x];
    if cobalt_north_bias && usize::from(px) < GLASS_ROW_COUNT {
        let shade = px % 12;
        let bank = if px / 12 >= 14 { 0 } else { 1 };
        px = bank * 12 + shade;
    }
    map_pixel(px, rows)
}

/// Decoded raw pixel byte (`0..192` glass index, `254` lead came, `255` clear) at `258 x 258`
/// plate offset `(du, dv)` (`-129..129`) for chromatic plate verification.
pub fn rose_raw_pixel(kind: RoseKind, du: i32, dv: i32) -> u8 {
    let ix = du + ROSE_PLATE_HALF;
    let iy = dv + ROSE_PLATE_HALF;
    let edge = i32::from(ROSE_GRID_EDGE);
    if !(0..edge).contains(&ix) || !(0..edge).contains(&iy) {
        return PIXEL_CLEAR;
    }
    let grid = match kind {
        RoseKind::West => &plates().west,
        RoseKind::North => &plates().north,
        RoseKind::South => &plates().south,
    };
    grid.pixels[iy as usize * grid.width + ix as usize]
}
