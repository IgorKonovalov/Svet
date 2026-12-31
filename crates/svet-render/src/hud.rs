//! A text overlay drawn over a finished frame (ADR-0009): rows of ASCII bytes laid out as a
//! grid of 8 x 8 glyph cells at an integer scale, and a strip of bars for recent samples (such
//! as frame times), alpha-blended onto the target by one fullscreen fragment pass. The
//! overlay knows nothing of what the rows or samples say; the application supplies them.
//!
//! The cell grid is laid out at its cap, [`GRID_COLS`] x `GRID_ROWS` cells, with a fixed row
//! stride of [`GRID_COLS`]; the part a target shows is `ceil(width / (8 scale))` x
//! `ceil(height / (8 scale))` cells from the top-left, and the rest is clipped, never wrapped.
//! The grid may start at an origin pixel instead ([`HudOverlay::set_origin`]).
//! A box of cells may carry a dim backdrop ([`HudBox`]): black at alpha [`BACKDROP_ALPHA`]
//! under the cells' pixels that no glyph covers. A box of cells may be recoloured over the
//! written rows (a span, [`HudPaint::spans`]), and a 4 x 4 block of cells may show an image
//! tile (ADR-0075): one of [`MAX_TILES`] 64 x 64 RGBA8 pictures in an atlas
//! ([`HudOverlay::set_tile`]), nearest-sampled at any scale, under the glyphs and over the
//! backdrop.

use crate::font8x8::{FONT, printable};

/// The source of the overlay shader, for headless validation.
pub(crate) const HUD_WGSL: &str = include_str!("shaders/hud.wgsl");

/// The most columns of cells the overlay holds; the cell buffer's row stride.
pub const GRID_COLS: u32 = 256;
/// The most rows of cells the overlay holds.
pub(crate) const GRID_ROWS: u32 = 128;
/// Bytes of the cell buffer: one `u32` per cell at the cap (128 KiB).
pub const CELL_BYTES: u64 = (GRID_COLS * GRID_ROWS * 4) as u64;
/// The most samples the strip holds.
pub(crate) const MAX_SAMPLES: usize = 256;
/// The strip's height in glyph pixels: `64 scale` target pixels.
pub(crate) const STRIP_PX: u32 = 64;
/// The frame time the strip's red line marks when its ceiling is above it: one 60 Hz frame.
pub(crate) const LINE_MS: f32 = 1000.0 / 60.0;
/// The frame time the strip's second red line marks: two 60 Hz frames, drawn on the strip's
/// top row when the ceiling rounds to it (`round(GUIDE_MS / ceiling * STRIP_PX)` at most the
/// strip's height).
pub(crate) const GUIDE_MS: f32 = 2000.0 / 60.0;
/// `Params::line_px` and `guide_px` for no line, `pick` for no picked sample.
const NO_LINE: u32 = u32::MAX;
/// Foreground / border colour shift and mask in a cell word (bits 8..12).
pub(crate) const COLOR_SHIFT: u32 = 8;
pub(crate) const COLOR_MASK: u32 = 0x0f00;
/// Card fill style shift and mask in a cell word (bits 12..16).
pub(crate) const FILL_SHIFT: u32 = 12;
pub(crate) const FILL_MASK: u32 = 0xf000;
/// The backdrop bit of a cell word (bit 16).
pub(crate) const BACKDROP_BIT: u32 = 1 << 16;
/// The backdrop's opacity: a backdrop pixel is `mix(target, black, BACKDROP_ALPHA)`.
pub const BACKDROP_ALPHA: f32 = 0.7;
/// A cell word's tile bit (bit 17); the tile's index from `TILE_INDEX_SHIFT` (6 bits,
/// `0..64`) and the cell's place in its 4 x 4 block from `TILE_POS_SHIFT` (4 bits,
/// `dy * 4 + dx`): bits 17..28.
pub const TILE_BIT: u32 = 1 << 17;
pub(crate) const TILE_INDEX_SHIFT: u32 = 18;
pub(crate) const TILE_POS_SHIFT: u32 = 24;
/// Mask covering `TILE_BIT`, tile index and sub-cell position (bits 17..28).
const TILE_MASK: u32 = 0x0ffe_0000;
/// Shift of the 4-bit pixel border mask in a cell word (bits 28..32).
pub(crate) const BORDER_SHIFT: u32 = 28;
/// Crisp 1-glyph-pixel top border of a cell.
pub const BORDER_TOP: u8 = 1 << 0;
/// Crisp 1-glyph-pixel right border of a cell.
pub const BORDER_RIGHT: u8 = 1 << 1;
/// Crisp 1-glyph-pixel bottom border of a cell.
pub const BORDER_BOTTOM: u8 = 1 << 2;
/// Crisp 1-glyph-pixel left border of a cell.
pub const BORDER_LEFT: u8 = 1 << 3;
/// All four edges of a cell border.
pub const BORDER_ALL: u8 = BORDER_TOP | BORDER_RIGHT | BORDER_BOTTOM | BORDER_LEFT;
/// A tile's side in pixels.
pub const TILE_PX: u32 = 64;
/// A tile's side in cells.
pub(crate) const TILE_CELLS: u32 = 4;
/// The tiles the atlas holds: 64 of 64 x 64 RGBA8, 1,024 KiB (Plan 0198 Phase 1).
pub const MAX_TILES: u32 = 64;
/// Bytes of the tile atlas.
pub const ATLAS_BYTES: u64 = (MAX_TILES * TILE_PX * TILE_PX * 4) as u64;

/// Semantic foreground and border colour of a HUD cell (4-bit palette index, ADR-0140).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HudColor {
    #[default]
    /// White text.
    White = 0,
    /// Amber / yellow accent (active world placement, warnings, highlights).
    Amber = 1,
    /// Red accent (refusal / invalid placement / errors).
    Red = 2,
    /// Muted grey (unavailable entries, hints).
    Gray = 3,
    /// Cyan accent (palette open / belt drop targets / active switches).
    Cyan = 4,
    /// Green accent (valid / enabled pill).
    Green = 5,
    /// Cool slate (neutral card borders / chrome).
    Slate = 6,
}

impl HudColor {
    /// Legacy alias for [`HudColor::Amber`] kept for existing callers and tests.
    #[allow(
        non_upper_case_globals,
        reason = "compatibility alias for HudColor::Amber"
    )]
    pub const Yellow: Self = Self::Amber;
}

/// Semantic card backdrop / fill tint style carried in cell bits 12..16 (ADR-0140).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HudFill {
    #[default]
    /// No semantic fill (falls back to `BACKDROP_BIT` or transparent).
    None = 0,
    /// Deep charcoal card fill.
    Card = 1,
    /// Warm amber-tinted active card / action pill fill.
    Amber = 2,
    /// Cool cyan-tinted palette drop-target / active-tab fill.
    Cyan = 3,
    /// Dark crimson refusal fill.
    Red = 4,
    /// Dark emerald enabled-pill fill.
    Green = 5,
    /// Muted slate header / holstered pill fill.
    Slate = 6,
    /// Translucent dark panel / drawer surface.
    Panel = 7,
}

/// A rectangular pixel-bordered frame laid around a box of cells (ADR-0140).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudBorder {
    /// Outer cell bounds of the framed box.
    pub box_: HudBox,
    /// Colour of the border pixels.
    pub color: HudColor,
    /// Which outer sides of `box_` draw a border (`BORDER_TOP | RIGHT | BOTTOM | LEFT`).
    pub edges: u8,
}

impl HudBorder {
    /// Full 4-sided pixel border around `box_` in `color`.
    pub const fn frame(box_: HudBox, color: HudColor) -> Self {
        Self {
            box_,
            color,
            edges: BORDER_ALL,
        }
    }
}

/// Pixel-positioned floating atlas tile drawn above the cell grid (e.g. a dragged card icon).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragSprite {
    /// Atlas tile index (`0..MAX_TILES`).
    pub tile: u32,
    /// Top-left target pixel coordinate of the `32 * scale` sprite.
    pub origin_px: [u32; 2],
}

/// A box of cells, `cols` x `rows` from cell (`col`, `row`), whose cells carry the dim
/// backdrop. Cells past the grid's cap are dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudBox {
    /// The box's first column, in cells.
    pub col: u32,
    /// The box's first row, in cells.
    pub row: u32,
    /// The box's width, in cells.
    pub cols: u32,
    /// The box's height, in cells.
    pub rows: u32,
}

impl HudBox {
    /// Whether cell (`col`, `row`) is inside the box.
    pub fn contains(&self, col: u32, row: u32) -> bool {
        (self.col..self.col + self.cols).contains(&col)
            && (self.row..self.row + self.rows).contains(&row)
    }
}

/// Tile `index` of the atlas shown over the `TILE_CELLS` x `TILE_CELLS` cells from cell
/// (`col`, `row`). Cells past the grid's cap are dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudTile {
    /// The tile's first column, in cells.
    pub col: u32,
    /// The tile's first row, in cells.
    pub row: u32,
    /// The tile's index in the atlas.
    pub index: u32,
}

/// What [`HudOverlay::set_lines_painted`] lays over the written rows: the backdrop's boxes
/// (a panel's and a bar's apart, say), semantic card fills, pixel borders, the spans (each
/// box's cells take its colour, later spans over earlier ones) and the tiles.
#[derive(Clone, Copy, Debug, Default)]
pub struct HudPaint<'a> {
    /// The boxes whose cells carry the dim backdrop.
    pub backdrops: &'a [HudBox],
    /// Each box's cells take its semantic card fill (later fills over earlier ones).
    pub fills: &'a [(HudBox, HudFill)],
    /// Pixel-bordered rectangular frames drawn along box perimeters.
    pub borders: &'a [HudBorder],
    /// Each box's cells take its colour, later spans over earlier ones.
    pub spans: &'a [(HudBox, HudColor)],
    /// The atlas tiles shown.
    pub tiles: &'a [HudTile],
}

impl HudPaint<'_> {
    /// The rows the paint reaches: one past its last box's or tile's row.
    fn rows(&self) -> u32 {
        let spans = self.spans.iter().map(|(b, _)| b.row.saturating_add(b.rows));
        let tiles = self.tiles.iter().map(|t| t.row.saturating_add(TILE_CELLS));
        let backdrop = self.backdrops.iter().map(|b| b.row.saturating_add(b.rows));
        let fills = self.fills.iter().map(|(b, _)| b.row.saturating_add(b.rows));
        let borders = self
            .borders
            .iter()
            .map(|b| b.box_.row.saturating_add(b.box_.rows));
        spans
            .chain(tiles)
            .chain(backdrop)
            .chain(fills)
            .chain(borders)
            .max()
            .unwrap_or(0)
    }

    /// Lays the paint over `cells` (rows of [`GRID_COLS`] words): the backdrop bit in the
    /// backdrop's boxes, each fill's tint, each border's perimeter mask and colour, each
    /// span's colour in its box (the byte and the other bits kept), and each tile's bits in
    /// its block. What falls outside `cells` is dropped.
    pub fn apply(&self, cells: &mut [u32]) {
        let rows = (cells.len() / GRID_COLS as usize) as u32;
        let mut each = |b: &HudBox, f: &mut dyn FnMut(&mut u32, u32, u32)| {
            for row in b.row..b.row.saturating_add(b.rows).min(rows) {
                for col in b.col..b.col.saturating_add(b.cols).min(GRID_COLS) {
                    f(
                        &mut cells[(row * GRID_COLS + col) as usize],
                        col - b.col,
                        row - b.row,
                    );
                }
            }
        };
        for b in self.backdrops {
            each(b, &mut |c, _, _| *c |= BACKDROP_BIT);
        }
        for (b, fill) in self.fills {
            let bits = (*fill as u32) << FILL_SHIFT;
            each(b, &mut |c, _, _| *c = (*c & !FILL_MASK) | bits);
        }
        for border in self.borders {
            let b = &border.box_;
            if b.cols == 0 || b.rows == 0 || border.edges == 0 {
                continue;
            }
            let max_dx = b.cols - 1;
            let max_dy = b.rows - 1;
            let color_bits = (border.color as u32) << COLOR_SHIFT;
            each(b, &mut |c, dx, dy| {
                let mut mask = 0u8;
                if dy == 0 && (border.edges & BORDER_TOP) != 0 {
                    mask |= BORDER_TOP;
                }
                if dx == max_dx && (border.edges & BORDER_RIGHT) != 0 {
                    mask |= BORDER_RIGHT;
                }
                if dy == max_dy && (border.edges & BORDER_BOTTOM) != 0 {
                    mask |= BORDER_BOTTOM;
                }
                if dx == 0 && (border.edges & BORDER_LEFT) != 0 {
                    mask |= BORDER_LEFT;
                }
                if mask != 0 {
                    *c = (*c & !COLOR_MASK) | color_bits | (u32::from(mask) << BORDER_SHIFT);
                }
            });
        }
        for (b, color) in self.spans {
            let code = (*color as u32) << COLOR_SHIFT;
            each(b, &mut |c, _, _| *c = (*c & !COLOR_MASK) | code);
        }
        for t in self.tiles.iter().filter(|t| t.index < MAX_TILES) {
            let b = HudBox {
                col: t.col,
                row: t.row,
                cols: TILE_CELLS,
                rows: TILE_CELLS,
            };
            let index = t.index << TILE_INDEX_SHIFT;
            each(&b, &mut |c, dx, dy| {
                *c = (*c & !TILE_MASK)
                    | TILE_BIT
                    | index
                    | ((dy * TILE_CELLS + dx) << TILE_POS_SHIFT);
            });
        }
    }
}

/// The uniform block of `hud.wgsl`, field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Params {
    pub(crate) scale: u32,
    pub(crate) sample_count: u32,
    pub(crate) ceiling_ms: f32,
    pub(crate) line_px: u32,
    pub(crate) guide_px: u32,
    pub(crate) pick: u32,
    pub(crate) origin: [u32; 2],
    pub(crate) drag_tile: u32,
    pub(crate) drag_pad: u32,
    pub(crate) drag_origin: [u32; 2],
}

/// The overlay's GPU state: its pipeline, the cell grid and the strip's samples, written by
/// the `set_*` calls and drawn by [`HudOverlay::encode`] over whatever the target holds.
/// After the first call of each, the `set_*` calls and `encode` reuse every buffer they
/// write through; [`HudOverlay::allocations`] counts the overlay's own CPU allocations.
pub struct HudOverlay {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    params: wgpu::Buffer,
    cells: wgpu::Buffer,
    samples: wgpu::Buffer,
    atlas: wgpu::Buffer,
    /// The queue the overlay was built with (ADR-0105), which every write goes through.
    queue: wgpu::Queue,
    /// Target pixels per glyph pixel along each axis: a cell covers `8 scale` x `8 scale`.
    scale: u32,
    /// The strip's samples and ceiling as the last `set_samples` gave them, kept so a
    /// `set_scale` rewrites the uniform block whole.
    sample_count: u32,
    ceiling_ms: f32,
    /// The picked sample's column ([`HudOverlay::set_pick`]), `NO_LINE` for none.
    pick: u32,
    /// The target pixel the grid's first cell starts at ([`HudOverlay::set_origin`]).
    origin: [u32; 2],
    /// Optional floating dragged atlas tile ([`HudOverlay::set_drag_sprite`]).
    drag_sprite: Option<DragSprite>,
    /// Rows of cells the last `set_text` wrote; the next one clears any it does not reuse.
    rows: u32,
    /// The CPU copy of the rows being written, reused between calls.
    staging: Vec<u32>,
    /// Mirror of the cell words currently on the GPU (`rows * GRID_COLS`), reused between calls
    /// to skip unchanged `cells` uploads (Plan 0151 Phase 5).
    last_cells: Vec<u32>,
    /// Mirror of the samples currently on the GPU, pre-allocated to `MAX_SAMPLES`.
    last_samples: Vec<f32>,
    /// Mirror of the uniform block currently on the GPU.
    last_params: Params,
    /// Times `staging` grew its allocation.
    allocations: u32,
    /// Total `queue.write_buffer` calls issued by the overlay (Plan 0151 Phase 5).
    buffer_writes: u64,
}

impl HudOverlay {
    /// An overlay for targets of `format`, each glyph pixel drawn as `scale` x `scale` target
    /// pixels. `scale` is at least 1.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        scale: u32,
    ) -> Self {
        let scale = scale.max(1);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hud.wgsl"),
            source: wgpu::ShaderSource::Wgsl(HUD_WGSL.into()),
        });
        let layout = bind_layout(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let cache = crate::gpu_util::pipeline_cache(device);
        let pipeline = crate::gpu_util::create_render_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("hud"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: cache.as_ref(),
            },
        );
        let buffer = |label, size, usage, contents: Option<&[u8]>| {
            let b = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: contents.is_some(),
            });
            if let Some(bytes) = contents {
                if let Ok(mut view) = b.slice(..).get_mapped_range_mut() {
                    view.copy_from_slice(bytes);
                    drop(view);
                    b.unmap();
                } else {
                    b.unmap();
                    queue.write_buffer(&b, 0, bytes);
                }
            }
            b
        };
        let init_params = Params {
            scale,
            sample_count: 0,
            ceiling_ms: 1.0,
            line_px: NO_LINE,
            guide_px: NO_LINE,
            pick: NO_LINE,
            origin: [0, 0],
            drag_tile: NO_LINE,
            drag_pad: 0,
            drag_origin: [0, 0],
        };
        let params = buffer(
            "hud params",
            size_of::<Params>() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            Some(bytemuck::bytes_of(&init_params)),
        );
        let cells = buffer(
            "hud cells",
            CELL_BYTES,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            None,
        );
        let samples = buffer(
            "hud samples",
            (MAX_SAMPLES * size_of::<f32>()) as u64,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            None,
        );
        let atlas = buffer(
            "hud tiles",
            ATLAS_BYTES,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            None,
        );
        let font = buffer(
            "hud font",
            size_of_val(&FONT) as u64,
            wgpu::BufferUsages::STORAGE,
            Some(FONT.as_flattened()),
        );
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hud"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: cells.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: font.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: samples.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: atlas.as_entire_binding(),
                },
            ],
        });
        Self {
            queue: queue.clone(),
            pipeline,
            bind,
            params,
            cells,
            samples,
            atlas,
            scale,
            sample_count: 0,
            ceiling_ms: 0.0,
            pick: NO_LINE,
            origin: [0, 0],
            drag_sprite: None,
            rows: 0,
            staging: Vec::new(),
            last_cells: Vec::with_capacity((GRID_COLS * GRID_ROWS) as usize),
            last_samples: Vec::with_capacity(MAX_SAMPLES),
            last_params: init_params,
            allocations: 0,
            buffer_writes: 0,
        }
    }

    /// Writes `self.params` only when its encoded bytes differ from the last upload.
    fn write_params_if_changed(&mut self) {
        let next = self.params();
        if bytemuck::bytes_of(&next) == bytemuck::bytes_of(&self.last_params) {
            return;
        }
        self.last_params = next;
        self.queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&next));
        self.buffer_writes += 1;
    }

    /// Target pixels per glyph pixel along each axis, as given to [`HudOverlay::new`] or
    /// the last [`HudOverlay::set_scale`].
    pub fn scale(&self) -> u32 {
        self.scale
    }

    /// Draws each glyph pixel as `scale` x `scale` target pixels (at least 1) from the next
    /// draw on: the cells and the strip grow or shrink about the top-left, and the strip's
    /// samples and ceiling stay. Writes the uniform block only when the scale changes.
    pub fn set_scale(&mut self, scale: u32) {
        let scale = scale.max(1);
        if scale == self.scale {
            return;
        }
        self.scale = scale;
        self.write_params_if_changed();
    }

    /// Starts the grid's first cell at target pixel (`x`, `y`) from the next draw on: the
    /// cells move with it, nothing shows above or left of it, and the draw covers only the
    /// target from there, so a corner's row costs no fullscreen pass; the strip keeps its place
    /// at the target's edges, shown only inside that area. Writes the uniform block only when
    /// changed.
    pub fn set_origin(&mut self, x: u32, y: u32) {
        if self.origin == [x, y] {
            return;
        }
        self.origin = [x, y];
        self.write_params_if_changed();
    }

    /// Sets or clears the pixel-smooth floating dragged atlas tile drawn above the cell grid.
    /// An index at or past [`MAX_TILES`] clears the sprite. Writes the uniform block only when
    /// changed.
    pub fn set_drag_sprite(&mut self, sprite: Option<DragSprite>) {
        let next = sprite.filter(|s| s.tile < MAX_TILES);
        if self.drag_sprite == next {
            return;
        }
        self.drag_sprite = next;
        self.write_params_if_changed();
    }

    /// The uniform block for the current scale, sample count, ceiling, pick and drag sprite.
    fn params(&self) -> Params {
        let shown = self.sample_count > 0;
        let strip_px = STRIP_PX * self.scale;
        let (drag_tile, drag_origin) = match self.drag_sprite {
            Some(s) => (s.tile, s.origin_px),
            None => (NO_LINE, [0, 0]),
        };
        Params {
            scale: self.scale,
            sample_count: self.sample_count,
            ceiling_ms: if shown { self.ceiling_ms } else { 1.0 },
            line_px: if shown && self.ceiling_ms > LINE_MS {
                ((LINE_MS / self.ceiling_ms * strip_px as f32).round() as u32).min(strip_px - 1)
            } else {
                NO_LINE
            },
            guide_px: match (GUIDE_MS / self.ceiling_ms * strip_px as f32).round() as u32 {
                px if shown && px <= strip_px => px.min(strip_px - 1),
                _ => NO_LINE,
            },
            pick: self.pick,
            origin: self.origin,
            drag_tile,
            drag_pad: 0,
            drag_origin,
        }
    }

    /// Picks sample `pick` of the strip (its index in the last [`Self::set_samples`]'
    /// slice after the cut to `MAX_SAMPLES`), or none: the picked sample's bar draws yellow
    /// and the strip's height above it grey, a cursor over the bars. Writes the uniform block
    /// only when changed.
    pub fn set_pick(&mut self, pick: Option<usize>) {
        let next = pick.map_or(NO_LINE, |p| p.min(MAX_SAMPLES) as u32);
        if self.pick == next {
            return;
        }
        self.pick = next;
        self.write_params_if_changed();
    }

    /// The CPU allocations the overlay has made: each time its staging copy of the rows grew.
    /// Rows that fit the cells already staged allocate nothing.
    pub fn allocations(&self) -> u32 {
        self.allocations
    }

    /// Total `queue.write_buffer` calls issued by this overlay (unchanged updates issue 0).
    pub fn buffer_writes(&self) -> u64 {
        self.buffer_writes
    }

    /// Replaces the text with `rows`, all white, from the top-left cell.
    pub fn set_text(&mut self, rows: &[&[u8]]) {
        let white = rows.iter().map(|&r| (r, HudColor::White));
        self.write_rows(rows.len(), white, HudPaint::default());
    }

    /// Replaces the text with the lines of `text`, line `i` in `colors[i]` (white past the
    /// end of `colors`), as [`Self::set_rows`] does, without a slice of rows to build.
    pub fn set_lines(&mut self, text: &str, colors: &[HudColor]) {
        self.set_lines_painted(text, colors, HudPaint::default());
    }

    /// [`Self::set_lines`] with the cells of `backdrop` dimmed under the text: each pixel of
    /// a box cell that no glyph covers is black at alpha [`BACKDROP_ALPHA`] over the target
    /// (a glyph's shadow inside the box stays the shadow).
    pub fn set_lines_over(&mut self, text: &str, colors: &[HudColor], backdrop: HudBox) {
        let paint = HudPaint {
            backdrops: std::slice::from_ref(&backdrop),
            ..HudPaint::default()
        };
        self.set_lines_painted(text, colors, paint);
    }

    /// [`Self::set_lines`] with `paint` laid over the rows: its backdrop, its spans' colours
    /// and its tiles ([`HudPaint::apply`]).
    pub fn set_lines_painted(&mut self, text: &str, colors: &[HudColor], paint: HudPaint<'_>) {
        let color = |i| colors.get(i).copied().unwrap_or_default();
        let rows = text
            .lines()
            .enumerate()
            .map(|(i, l)| (l.as_bytes(), color(i)));
        self.write_rows(text.lines().count(), rows, paint);
    }

    /// Writes tile `index` of the atlas from `rgba`, [`TILE_PX`] x [`TILE_PX`] RGBA8 pixels
    /// row-major from the top-left; a pixel whose alpha is under 128 is not drawn (the
    /// backdrop or the target shows). An index past [`MAX_TILES`] or a slice of another
    /// length writes nothing.
    pub fn set_tile(&mut self, index: u32, rgba: &[u8]) {
        let len = (TILE_PX * TILE_PX * 4) as usize;
        if index >= MAX_TILES || rgba.len() != len {
            return;
        }
        self.queue
            .write_buffer(&self.atlas, u64::from(index) * len as u64, rgba);
        self.buffer_writes += 1;
    }

    /// Replaces the text with `rows`, each in its colour, from the top-left cell. A row past
    /// `GRID_ROWS` or a byte past [`GRID_COLS`] is dropped; a byte outside 32 to 126 draws
    /// as `?`.
    pub fn set_rows(&mut self, rows: &[(&[u8], HudColor)]) {
        self.write_rows(rows.len(), rows.iter().copied(), HudPaint::default());
    }

    /// Writes `count` rows, `rows`, with `paint` over them.
    fn write_rows<'a>(
        &mut self,
        count: usize,
        rows: impl Iterator<Item = (&'a [u8], HudColor)>,
        paint: HudPaint<'_>,
    ) {
        let n = (count as u32).max(paint.rows()).min(GRID_ROWS);
        // Rows the previous text used and this one does not are written blank.
        let written = n.max(self.rows);
        let capacity = self.staging.capacity();
        self.staging.clear();
        self.staging.resize((written * GRID_COLS) as usize, 0);
        self.allocations += u32::from(self.staging.capacity() != capacity);
        for (cells, (bytes, color)) in self.staging.chunks_mut(GRID_COLS as usize).zip(rows) {
            for (cell, &b) in cells.iter_mut().zip(bytes) {
                *cell = u32::from(printable(b)) | (color as u32) << 8;
            }
        }
        paint.apply(&mut self.staging[..(n * GRID_COLS) as usize]);
        let active = (n * GRID_COLS) as usize;
        if written > 0 && (written != n || self.staging.as_slice() != self.last_cells.as_slice()) {
            self.queue
                .write_buffer(&self.cells, 0, bytemuck::cast_slice(&self.staging));
            self.buffer_writes += 1;
            self.last_cells.clear();
            self.last_cells.extend_from_slice(&self.staging[..active]);
        }
        self.rows = n;
    }

    /// Replaces the strip with `samples`, oldest first; past `MAX_SAMPLES` only the last
    /// ones are kept. A sample of `ceiling_ms` fills the strip's height and larger ones clamp;
    /// when `ceiling_ms` is above `LINE_MS` a one-pixel red line marks that height, and a second
    /// marks `GUIDE_MS` on the strip's top row when the ceiling rounds to it. An empty
    /// slice or a `ceiling_ms` that is not above zero hides the strip.
    pub fn set_samples(&mut self, samples: &[f32], ceiling_ms: f32) {
        let samples = &samples[samples.len().saturating_sub(MAX_SAMPLES)..];
        let shown = ceiling_ms > 0.0 && ceiling_ms.is_finite();
        self.sample_count = if shown { samples.len() as u32 } else { 0 };
        self.ceiling_ms = if shown { ceiling_ms } else { 0.0 };
        if !samples.is_empty()
            && bytemuck::cast_slice::<f32, u8>(samples)
                != bytemuck::cast_slice::<f32, u8>(&self.last_samples)
        {
            self.queue
                .write_buffer(&self.samples, 0, bytemuck::cast_slice(samples));
            self.buffer_writes += 1;
            self.last_samples.clear();
            self.last_samples.extend_from_slice(samples);
        }
        self.write_params_if_changed();
    }

    /// Records the overlay onto `view`, a `width` x `height` target, into `encoder`; what the
    /// target holds stays under it.
    pub fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) {
        self.encode_timed(encoder, view, width, height, None);
    }

    /// [`Self::encode`], writing the pass's start and end timestamps when `timestamps` is
    /// given.
    pub fn encode_timed(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hud"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            timestamp_writes: timestamps,
            ..Default::default()
        });
        let [x, y] = self.origin;
        if x >= width || y >= height {
            return;
        }
        pass.set_scissor_rect(x, y, width - x, height - y);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        // The first instance is the target height, read by the shader as `instance_index`.
        pass.draw(0..3, height..height + 1);
    }
}

/// The overlay's group 0, as `hud.wgsl` declares it: the uniform block, then the cells, the
/// font, the samples and the tile atlas, read-only storage.
fn bind_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let storage = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("hud"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            storage(1),
            storage(2),
            storage(3),
            storage(4),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan 0077 Phase 7 done-when 4: two rows written white, one span of three cells yellow
    /// on the second: exactly those three words carry the yellow code, the rest of the row
    /// white, their bytes kept; a span reaching past the grid's columns is clipped; the
    /// backdrop bit under a span survives; a tile's block carries its bits.
    #[test]
    fn a_span_colors_its_cells() {
        let mut cells = vec![0u32; 2 * GRID_COLS as usize];
        for c in cells.iter_mut().take(10) {
            *c = u32::from(b'a');
        }
        let row = |r: u32, col: u32, cols: u32| HudBox {
            col,
            row: r,
            cols,
            rows: 1,
        };
        let spans = [
            (row(1, 4, 3), HudColor::Yellow),
            (row(0, GRID_COLS - 2, 9), HudColor::Red),
        ];
        let tiles = [HudTile {
            col: 20,
            row: 0,
            index: 5,
        }];
        HudPaint {
            backdrops: &[row(1, 0, 6)],
            spans: &spans,
            tiles: &tiles,
            ..Default::default()
        }
        .apply(&mut cells);
        let color = |w: u32| (w >> COLOR_SHIFT) & 0x0f;
        let second = &cells[GRID_COLS as usize..];
        let yellow: Vec<usize> = (0..GRID_COLS as usize)
            .filter(|&i| color(second[i]) == HudColor::Yellow as u32)
            .collect();
        assert_eq!(yellow, [4, 5, 6]);
        assert!((0..GRID_COLS as usize).all(|i| yellow.contains(&i) || color(second[i]) == 0));
        assert_eq!(
            second[4] & BACKDROP_BIT,
            BACKDROP_BIT,
            "the backdrop survives"
        );
        assert_eq!(second[6] & BACKDROP_BIT, 0);
        let red: Vec<usize> = (0..GRID_COLS as usize)
            .filter(|&i| color(cells[i]) == HudColor::Red as u32)
            .collect();
        assert_eq!(red, [GRID_COLS as usize - 2, GRID_COLS as usize - 1]);
        assert_eq!(
            cells[0],
            u32::from(b'a'),
            "an unpainted cell keeps its word"
        );
        assert_eq!(
            cells[21],
            TILE_BIT | 5 << TILE_INDEX_SHIFT | 1 << TILE_POS_SHIFT
        );
        assert_eq!(
            second[23],
            TILE_BIT | 5 << TILE_INDEX_SHIFT | 7 << TILE_POS_SHIFT,
            "the block's second row; the third and fourth are past these two rows"
        );
    }

    #[test]
    fn hud_wgsl_validates_through_naga() {
        let module = wgpu::naga::front::wgsl::parse_str(HUD_WGSL).expect("hud.wgsl parses");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .expect("hud.wgsl validates");
    }
}
