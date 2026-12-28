//! Compact PackBits-RLE stained-glass colour plates for the `12.9 m` West, North and South
//! Rose Windows and Nave/Choir/Transept clerestory & triforium lancets (`ADR-0132`,
//! `ADR-0131`, `Plan 0179 Phase 1`).
//!
//! All four `.rle` plates under `assets/glass/` (`< 128 KiB` combined) decode once on first
//! use into immutable integer lookup grids (`OnceLock`), mapping each glazed `5 cm` voxel to
//! one of `192` `MaterialFlags::TRANSLUCENT` rows (`rows.glass(0..192)`) or dark oxidized
//! lead cames (`rows.lead_came`). Zero floating point, zero wall clock, bit-identical across
//! threads and platforms.

use std::sync::OnceLock;

use crate::Rows;
use crate::tracery::ROSE_RADIUS;
use svet_world::{AIR, MaterialId};

/// Number of `MaterialFlags::TRANSLUCENT` pot-metal stained-glass rows in `materials.txt`.
pub const GLASS_ROW_COUNT: usize = 192;

/// Pixel edge of each circular `12.9 m` (`258`-voxel diameter) rose stained-glass plate.
pub const ROSE_GRID_EDGE: u16 = 258;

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

/// Identifies which of Notre-Dame's three `12.9 m` Rayonnant Rose Windows is evaluated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoseKind {
    West,
    North,
    South,
}

/// Compact radial rose stained-glass plate metadata (`Plan 0179`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RosePlate {
    /// Circular aperture radius in `5 cm` voxels (`129` voxels = `6.45 m`, `12.9 m` diameter).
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

/// Returns the [`RosePlate`] descriptor bound to `rows`.
#[inline]
pub const fn rose_plate(rows: &Rows) -> RosePlate {
    RosePlate {
        radius_vox: ROSE_RADIUS,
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

/// Evaluates the stained-glass or lead-came [`MaterialId`] at local wall-plane offset `(du, dv)`
/// (`-129..129`) inside `kind`'s `12.9 m` Rose Window.
#[inline]
pub fn rose_glass_at(kind: RoseKind, du: i32, dv: i32, rows: &Rows) -> MaterialId {
    let ix = du + ROSE_RADIUS;
    let iy = dv + ROSE_RADIUS;
    let edge = i32::from(ROSE_GRID_EDGE);
    if !(0..edge).contains(&ix) || !(0..edge).contains(&iy) {
        return AIR;
    }
    let grid = match kind {
        RoseKind::West => &plates().west,
        RoseKind::North => &plates().north,
        RoseKind::South => &plates().south,
    };
    let px = grid.pixels[iy as usize * grid.width + ix as usize];
    map_pixel(px, rows)
}

/// Evaluates the stained-glass or lead-came [`MaterialId`] inside a Gothic clerestory, apse
/// or transept triforium lancet at normalized coordinates `u_px in [0, 64)` and `v_px in [0, 160)`.
///
/// When `cobalt_north_bias` is true (North Transept glazed triforium beneath the North Rose),
/// warm ruby/gold quarries shift into Chartres cobalt/sapphire so the north transept keeps a
/// cohesive cool sky-bleed palette.
#[inline]
pub fn lancet_glass_at(u_px: i32, v_px: i32, cobalt_north_bias: bool, rows: &Rows) -> MaterialId {
    let grid = &plates().lancet;
    let x = u_px.clamp(0, grid.width as i32 - 1) as usize;
    let y = v_px.clamp(0, grid.height as i32 - 1) as usize;
    let mut px = grid.pixels[y * grid.width + x];
    if cobalt_north_bias && usize::from(px) < GLASS_ROW_COUNT {
        // Shift warm ruby/grisaille cells into the Chartres cobalt / royal sapphire banks (`0..24`).
        let shade = px % 12;
        let bank = if px / 12 >= 14 { 0 } else { 1 };
        px = bank * 12 + shade;
    }
    map_pixel(px, rows)
}

/// Decoded raw pixel byte (`0..192` glass index, `254` lead came, `255` clear) for testing.
pub fn rose_raw_pixel(kind: RoseKind, du: i32, dv: i32) -> u8 {
    let ix = du + ROSE_RADIUS;
    let iy = dv + ROSE_RADIUS;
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
