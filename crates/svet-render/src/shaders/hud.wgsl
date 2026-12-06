// The HUD overlay: a grid of 8 x 8 glyph cells at an integer scale, alpha-blended over
// whatever the target already holds. One fullscreen triangle; every decision is integer
// pixel math on the fragment's own pixel, so the result is exact on every adapter.
//
// Bindings, group 0:
//   0  uniform  params   scale, the strip's sample count, ceiling, two lines and pick, and
//                        the grid's origin in target pixels
//   1  storage  cells    256 x 128 u32 cells, row-major with a fixed stride of 256:
//                        bits 0..8 the ASCII byte (below 32 is blank), bits 8..16 the colour,
//                        bit 16 the backdrop, bit 17 a tile, bits 18..23 its index, bits
//                        23..27 the cell's place in the tile's 4 x 4 block (dy * 4 + dx)
//   2  storage  font     95 glyphs x 8 row bytes packed little-endian into 190 u32s;
//                        bit 0 of a row byte is the glyph's leftmost pixel
//   3  storage  samples  up to 256 f32 strip samples, oldest first
//   4  storage  atlas    32 tiles of 64 x 64 RGBA8 pixels (one u32 each, red lowest),
//                        row-major from each tile's top-left (ADR-0075)
//
// The draw's first instance carries the target's height in pixels (see `vs_main`).
//
// A set glyph bit is opaque in its cell's colour. Otherwise, inside the strip, a sample's
// bar is opaque white (the picked sample's yellow, and its column above the bar grey) and
// the two line rows are opaque red where neither covers them. Otherwise, in
// a tile cell whose tile pixel's alpha is at least one half, the tile pixel, opaque (the
// glyph shadow mixed over it at 0.75). Otherwise a pixel whose up-left neighbour (-1, -1) is
// a set glyph bit is the shadow: black at alpha 0.75. Otherwise a pixel in a cell with the
// backdrop bit is black at alpha 0.7. Everything else is transparent.
//
// The grid's cell (0, 0) starts at the target pixel `origin`: a pixel's grid position is its
// own less the origin, which wraps past the grid above or left of it, so no cell shows there.
// The strip is placed from the target's own edges.
//
// A tile covers its 4 x 4 block of cells, 32 scale target pixels a side, nearest-sampled: the
// block's pixel `p` shows tile pixel `p * 64 / (32 scale)`.
//
// The strip: sample i is column i, `scale` pixels wide, from the left edge. Its bottom row
// sits directly above the last text row of the target (8 scale pixels up from the bottom
// edge) and it is 64 scale pixels tall. A sample of `ceiling_ms` fills the height; larger
// ones clamp. The bar of sample s is round(min(s / ceiling_ms, 1) * 64 scale) pixels tall.

struct Params {
    scale: u32,
    sample_count: u32,
    ceiling_ms: f32,
    // Pixel rows above the strip's bottom row of the red line; NONE for no line.
    line_px: u32,
    // The same for the second red line (two 60 Hz frames); NONE for none.
    guide_px: u32,
    // The picked sample's index; NONE for none.
    pick: u32,
    // The target pixel the grid's first cell starts at.
    origin: vec2<u32>,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> cells: array<u32>;
@group(0) @binding(2) var<storage, read> font: array<u32, 190>;
@group(0) @binding(3) var<storage, read> samples: array<f32, 256>;
@group(0) @binding(4) var<storage, read> atlas: array<u32>;

const GRID_COLS: u32 = 256u;
const GRID_ROWS: u32 = 128u;
const FIRST: u32 = 32u;
const LAST: u32 = 126u;
const NONE: u32 = 0xffffffffu;
const SHADOW_ALPHA: f32 = 0.75;
const BACKDROP_BIT: u32 = 0x10000u;
const BACKDROP_ALPHA: f32 = 0.7;
const TILE_BIT: u32 = 0x20000u;
const TILE_INDEX_SHIFT: u32 = 18u;
const TILE_POS_SHIFT: u32 = 23u;
const TILE_PX: u32 = 64u;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) height: u32,
}

// One triangle covering the screen: vertices 0, 1, 2 at (-1,-1), (3,-1), (-1,3). The
// instance index is the draw's first instance, which the encoder sets to the target height
// so the fragment stage can anchor things to the bottom edge without a uniform write.
@vertex
fn vs_main(@builtin(vertex_index) i: u32, @builtin(instance_index) height: u32) -> VsOut {
    let xy = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: VsOut;
    out.pos = vec4<f32>(xy * 2.0 - 1.0, 0.0, 1.0);
    out.height = height;
    return out;
}

// Row byte `row` of glyph `g`.
fn font_row(g: u32, row: u32) -> u32 {
    let i = g * 8u + row;
    return (font[i / 4u] >> ((i % 4u) * 8u)) & 0xffu;
}

// The cell word under grid pixel `q`, 0 (blank, no backdrop, no tile) past the grid.
fn cell_at(q: vec2<u32>) -> u32 {
    let cell_px = 8u * params.scale;
    let col = q.x / cell_px;
    let row = q.y / cell_px;
    if col >= GRID_COLS || row >= GRID_ROWS {
        return 0u;
    }
    return cells[row * GRID_COLS + col];
}

// The colour index of the text pixel at grid pixel `q`, or NONE where no glyph bit is set.
fn text_at(q: vec2<u32>) -> u32 {
    let cell_px = 8u * params.scale;
    let cell = cell_at(q);
    let code = cell & 0xffu;
    if code < FIRST || code > LAST {
        return NONE;
    }
    let gx = (q.x % cell_px) / params.scale;
    let gy = (q.y % cell_px) / params.scale;
    if ((font_row(code - FIRST, gy) >> gx) & 1u) == 0u {
        return NONE;
    }
    return (cell >> 8u) & 0xffu;
}

// The strip's colour at `q` on a target `height` pixels tall: 0 white (a bar), 1 yellow
// (the picked sample's bar), 3 grey (the picked column above its bar), 2 red (a line), or
// NONE outside the strip or where none is.
fn strip_at(q: vec2<u32>, height: u32) -> u32 {
    let s = params.scale;
    let strip_px = 64u * s;
    let bottom = 8u * s;
    if height < bottom + strip_px || q.x >= params.sample_count * s {
        return NONE;
    }
    let base = height - bottom; // the first pixel row below the strip
    if q.y >= base || q.y < base - strip_px {
        return NONE;
    }
    let up = base - 1u - q.y; // 0 on the strip's bottom row
    let i = q.x / s;
    let v = clamp(samples[i] / params.ceiling_ms, 0.0, 1.0);
    let bar = u32(floor(v * f32(strip_px) + 0.5));
    let picked = i == params.pick;
    if up < bar {
        return select(0u, 1u, picked);
    }
    if picked {
        return 3u;
    }
    if up == params.line_px || up == params.guide_px {
        return 2u;
    }
    return NONE;
}

// Whether the cell under grid pixel `q` carries the backdrop bit.
fn backdrop_at(q: vec2<u32>) -> bool {
    return (cell_at(q) & BACKDROP_BIT) != 0u;
}

// The tile pixel under grid pixel `q` (rgba), alpha 0 outside a tile cell.
fn tile_at(q: vec2<u32>) -> vec4<f32> {
    let cell_px = 8u * params.scale;
    let cell = cell_at(q);
    if (cell & TILE_BIT) == 0u {
        return vec4<f32>(0.0);
    }
    let index = (cell >> TILE_INDEX_SHIFT) & 31u;
    let pos = (cell >> TILE_POS_SHIFT) & 15u;
    let local = vec2<u32>(pos & 3u, pos >> 2u) * cell_px + q % vec2<u32>(cell_px);
    let t = local * TILE_PX / (4u * cell_px);
    return unpack4x8unorm(atlas[index * TILE_PX * TILE_PX + t.y * TILE_PX + t.x]);
}

// 0 white, 1 yellow, 2 red, 3 grey; anything else white.
fn palette(c: u32) -> vec3<f32> {
    switch c {
        case 1u: { return vec3<f32>(1.0, 0.8, 0.0); }
        case 2u: { return vec3<f32>(1.0, 0.25, 0.25); }
        case 3u: { return vec3<f32>(0.6, 0.6, 0.6); }
        default: { return vec3<f32>(1.0, 1.0, 1.0); }
    }
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let q = vec2<u32>(in.pos.xy);
    let g = q - params.origin; // the grid pixel; wraps past the grid before the origin
    let lit = text_at(g);
    if lit != NONE {
        return vec4<f32>(palette(lit), 1.0);
    }
    let bar = strip_at(q, in.height);
    if bar != NONE {
        return vec4<f32>(palette(bar), 1.0);
    }
    let shadow = g.x >= 1u && g.y >= 1u && text_at(g - vec2<u32>(1u, 1u)) != NONE;
    let tile = tile_at(g);
    if tile.a >= 0.5 {
        return vec4<f32>(select(tile.rgb, tile.rgb * (1.0 - SHADOW_ALPHA), shadow), 1.0);
    }
    if shadow {
        return vec4<f32>(0.0, 0.0, 0.0, SHADOW_ALPHA);
    }
    if backdrop_at(g) {
        return vec4<f32>(0.0, 0.0, 0.0, BACKDROP_ALPHA);
    }
    return vec4<f32>(0.0);
}
