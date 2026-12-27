// The HUD overlay: a grid of 8 x 8 glyph cells at an integer scale, alpha-blended over
// whatever the target already holds. One fullscreen triangle; every decision is integer
// pixel math on the fragment's own pixel, so the result is exact on every adapter.
//
// Bindings, group 0:
//   0  uniform  params   scale, the strip's sample count, ceiling, two lines and pick,
//                        the grid's origin in target pixels, and the optional floating
//                        dragged tile sprite (Plan 0198 Phase 1)
//   1  storage  cells    256 x 128 u32 cells, row-major with a fixed stride of 256:
//                        bits 0..8   ASCII byte (below 32 is blank)
//                        bits 8..12  4-bit semantic foreground / border colour index
//                        bits 12..16 4-bit semantic card fill tint style (0 = none)
//                        bit 16      legacy dim backdrop bit
//                        bit 17      atlas tile present bit
//                        bits 18..24 tile index (0..64)
//                        bits 24..28 cell's place in the tile's 4 x 4 block (dy * 4 + dx)
//                        bits 28..32 4-bit crisp pixel border mask (top/right/bottom/left)
//   2  storage  font     95 glyphs x 8 row bytes packed little-endian into 190 u32s;
//                        bit 0 of a row byte is the glyph's leftmost pixel
//   3  storage  samples  up to 256 f32 strip samples, oldest first
//   4  storage  atlas    64 tiles of 64 x 64 RGBA8 pixels (one u32 each, red lowest),
//                        row-major from each tile's top-left (ADR-0075, ADR-0140)
//
// The draw's first instance carries the target's height in pixels (see `vs_main`).
//
// Priority top to bottom:
//   1. Floating `drag_tile` sprite (at `drag_origin`, `32 * scale` px, alpha >= 0.5).
//   2. Set glyph bit, opaque in its cell's colour.
//   3. Frame-time strip bar / guide line.
//   4. 1-glyph-pixel cell border bit (`top | right | bottom | left`), opaque in its colour.
//   5. Atlas tile pixel (alpha >= 0.5), with glyph shadow mixed over it at 0.75.
//   6. Glyph drop shadow (-1, -1): black at alpha 0.75.
//   7. Semantic card fill (bits 12..16 != 0).
//   8. Legacy backdrop bit: black at alpha 0.7.
//   9. Transparent.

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
    // Atlas tile index of the floating dragged sprite; NONE for none.
    drag_tile: u32,
    _drag_pad: u32,
    // Top-left target pixel of the floating dragged sprite.
    drag_origin: vec2<u32>,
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
const TILE_POS_SHIFT: u32 = 24u;
const BORDER_SHIFT: u32 = 28u;
const TILE_PX: u32 = 64u;
const MAX_TILES: u32 = 64u;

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

// The cell word under grid pixel `q`, 0 (blank, no backdrop, no tile, no border) past the grid.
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
    return (cell >> 8u) & 0xfu;
}

// The colour index of a crisp 1-glyph-pixel border at grid pixel `q`, or NONE.
fn border_at(q: vec2<u32>) -> u32 {
    let cell = cell_at(q);
    let mask = (cell >> BORDER_SHIFT) & 0xfu;
    if mask == 0u {
        return NONE;
    }
    let cell_px = 8u * params.scale;
    let lx = q.x % cell_px;
    let ly = q.y % cell_px;
    let t = params.scale;
    let hit = ((mask & 1u) != 0u && ly < t)
        || ((mask & 2u) != 0u && lx >= cell_px - t)
        || ((mask & 4u) != 0u && ly >= cell_px - t)
        || ((mask & 8u) != 0u && lx < t);
    if hit {
        return (cell >> 8u) & 0xfu;
    }
    return NONE;
}

// The strip's colour at `q` on a target `height` pixels tall: 0 white (a bar), 1 amber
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

// The tile pixel under grid pixel `q` (rgba), alpha 0 outside a tile cell.
fn tile_at(q: vec2<u32>) -> vec4<f32> {
    let cell_px = 8u * params.scale;
    let cell = cell_at(q);
    if (cell & TILE_BIT) == 0u {
        return vec4<f32>(0.0);
    }
    let index = (cell >> TILE_INDEX_SHIFT) & 63u;
    let pos = (cell >> TILE_POS_SHIFT) & 15u;
    let local = vec2<u32>(pos & 3u, pos >> 2u) * cell_px + q % vec2<u32>(cell_px);
    let t = local * TILE_PX / (4u * cell_px);
    return unpack4x8unorm(atlas[index * TILE_PX * TILE_PX + t.y * TILE_PX + t.x]);
}

// Floating dragged atlas tile pixel at target pixel `q`, alpha 0 outside or transparent.
fn drag_at(q: vec2<u32>) -> vec4<f32> {
    if params.drag_tile >= MAX_TILES {
        return vec4<f32>(0.0);
    }
    let side = 32u * params.scale;
    if q.x < params.drag_origin.x || q.y < params.drag_origin.y {
        return vec4<f32>(0.0);
    }
    let local = q - params.drag_origin;
    if local.x >= side || local.y >= side {
        return vec4<f32>(0.0);
    }
    let t = local * TILE_PX / side;
    return unpack4x8unorm(atlas[params.drag_tile * TILE_PX * TILE_PX + t.y * TILE_PX + t.x]);
}

// 0 white, 1 amber, 2 red, 3 grey, 4 cyan, 5 green, 6 slate; anything else white.
fn palette(c: u32) -> vec3<f32> {
    switch c {
        case 1u: { return vec3<f32>(1.0, 0.8, 0.0); }
        case 2u: { return vec3<f32>(1.0, 0.25, 0.25); }
        case 3u: { return vec3<f32>(0.6, 0.6, 0.6); }
        case 4u: { return vec3<f32>(64.0 / 255.0, 230.0 / 255.0, 1.0); }
        case 5u: { return vec3<f32>(90.0 / 255.0, 235.0 / 255.0, 115.0 / 255.0); }
        case 6u: { return vec3<f32>(140.0 / 255.0, 158.0 / 255.0, 184.0 / 255.0); }
        default: { return vec3<f32>(1.0, 1.0, 1.0); }
    }
}

// Semantic card fill tint for cell bits 12..16 (1 Card, 2 Amber, 3 Cyan, 4 Red, 5 Green,
// 6 Slate, 7 Panel).
fn fill_color(f: u32) -> vec4<f32> {
    switch f {
        case 1u: { return vec4<f32>(0.06, 0.08, 0.11, 0.84); }
        case 2u: { return vec4<f32>(0.24, 0.17, 0.03, 0.88); }
        case 3u: { return vec4<f32>(0.03, 0.19, 0.24, 0.88); }
        case 4u: { return vec4<f32>(0.24, 0.05, 0.05, 0.88); }
        case 5u: { return vec4<f32>(0.05, 0.20, 0.09, 0.88); }
        case 6u: { return vec4<f32>(0.11, 0.14, 0.19, 0.86); }
        case 7u: { return vec4<f32>(0.04, 0.05, 0.08, 0.84); }
        default: { return vec4<f32>(0.0); }
    }
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let q = vec2<u32>(in.pos.xy);
    let drag = drag_at(q);
    if drag.a >= 0.5 {
        return vec4<f32>(drag.rgb, 1.0);
    }
    let g = q - params.origin; // the grid pixel; wraps past the grid before the origin
    let lit = text_at(g);
    if lit != NONE {
        return vec4<f32>(palette(lit), 1.0);
    }
    let bar = strip_at(q, in.height);
    if bar != NONE {
        return vec4<f32>(palette(bar), 1.0);
    }
    let edge = border_at(g);
    if edge != NONE {
        return vec4<f32>(palette(edge), 1.0);
    }
    let shadow = g.x >= 1u && g.y >= 1u && text_at(g - vec2<u32>(1u, 1u)) != NONE;
    let tile = tile_at(g);
    if tile.a >= 0.5 {
        return vec4<f32>(select(tile.rgb, tile.rgb * (1.0 - SHADOW_ALPHA), shadow), 1.0);
    }
    if shadow {
        return vec4<f32>(0.0, 0.0, 0.0, SHADOW_ALPHA);
    }
    let cell = cell_at(g);
    let fill = (cell >> 12u) & 0xfu;
    if fill != 0u {
        return fill_color(fill);
    }
    if (cell & BACKDROP_BIT) != 0u {
        return vec4<f32>(0.0, 0.0, 0.0, BACKDROP_ALPHA);
    }
    return vec4<f32>(0.0);
}
