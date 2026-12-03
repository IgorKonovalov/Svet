//! The voxels' colour in layers (ADR-0090): a render-side row per material id that the
//! composite reads at the hit, from the voxel's key and the world position alone, with no
//! history and no random stream. Layer 1, the speckle, multiplies the albedo by
//! `1 + a * s`, `s` one of four shades `{-1, -1/3, 1/3, 1}` picked by two bits of a hash of the
//! voxel key (`floor(p - 0.5 n)`, ADR-0043) and the row's seed. Layer 2, the drift, scales the
//! brightness by a value noise over cells tens of metres wide, read at the voxel's centre
//! (with [`ColourLayers::drift_octave`] a second noise at [`DRIFT_OCTAVE_CELL_M`] and half the
//! weight added), and turns the hue of its brighter half one way by the same noise; its arm, the AO ramp, replaces the albedo by a colour along the row's
//! dark, mid and bright ones, picked by the openness of the face's corners (the face's 8
//! neighbours one voxel out, read from the mirror at the hit). Layer 3, the grain (off in
//! every profile), multiplies by `1 + g * w * n`: `n` a value noise in the face's plane at
//! [`ColourLayers::grain_cells`] cells a voxel, in [-1, 1), `g` the row's grain amplitude and
//! `w` a smoothstep over the voxel's size on screen in output pixels across
//! [`ColourLayers::grain_band`], 0 below it, so a grain cell is drawn over 2 output pixels or
//! not at all.
//!
//! The rows live in the frame's emission-scale buffer after its three blocks of
//! `EMISSION_ROWS` words (the pixels' and the probes' emission scales, the style words), 16
//! words a row ([`COLOUR_WORDS`]): no binding of their own, so the composite's storage
//! buffers stay at `device::STORAGE_BUFFERS_NEEDED`. The buffer grows to the highest set id
//! plus one row and is re-created when it grows; with no row set it holds none, and the
//! composite reads every material's albedo as it is. A row of every amplitude 0 leaves the
//! albedo as it is too.

/// Words a colour row occupies in the buffer (64 bytes).
pub(crate) const COLOUR_WORDS: usize = 16;

/// The colour of one material id, set by the consumer ([`crate::Frame::set_material_colours`]).
/// The amplitudes are render settings of the look, not properties of the world: a row of
/// zeros is the material's albedo unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MaterialColour {
    /// The hash's seed; its low 24 bits are kept (the word is stored as an `f32` integer, as the
    /// style words are).
    pub seed: u32,
    /// Layer 1, the speckle's amplitude `a`, 0 to 0.3: the albedo times `1 + a * s`.
    pub speckle: f32,
    /// Layer 2, the drift: the hue's turn (in turns of the hue circle, signed: positive
    /// turns red toward green) and the brightness amount. With `n` the drift's noise over cells
    /// of [`ColourLayers::drift_cell_m`], in [-0.5, 0.5) (one octave), the brightness factor is
    /// `1 + drift[1] * n`, spanning `drift[1]` about 1, and the hue turns by
    /// `drift[0] * clamp(2 n, 0, 1)`: the brighter half of the ground turns, the darker keeps
    /// its hue. Zeros are no drift.
    pub drift: [f32; 2],
    /// Layer 2's arm, the AO ramp: the dark, mid and bright linear colours that replace the
    /// albedo by the openness of the hit's face (0 closed, 1 open).
    pub ramp: [[f32; 3]; 3],
    /// The ramp's `t_mid` and `t_high`: dark toward mid by `smoothstep(0, t_mid, t)`, toward
    /// bright by `smoothstep(t_high, 1, t)`; `0 < t_mid` and `t_high < 1`. A `t_high` of 0 is
    /// no ramp.
    pub ramp_t: [f32; 2],
    /// Layer 3, the grain's amplitude `g`: the albedo times `1 + g * w * n`,
    /// `n` in [-1, 1) and `w` the fade by the voxel's size on screen.
    pub grain: f32,
}

/// The colour layers a frame draws ([`crate::RenderSettings::colour`], `Live`): each on draws
/// its layer for the materials whose row gives it an amplitude.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColourLayers {
    /// Layer 1, the per-voxel speckle.
    pub speckle: bool,
    /// Layer 2, the world-space drift of hue and brightness over cells of `drift_cell_m`.
    pub drift: bool,
    /// The drift's cell in metres, 16 to 64 ([`DRIFT_CELL_M`] by default); a voxel is the
    /// [`crate::GpuWorld::voxel_size`] of the mirror the frame encodes over.
    pub drift_cell_m: f32,
    /// The drift's second octave: a value noise over cells of [`DRIFT_OCTAVE_CELL_M`] at half
    /// the weight added to the first, so patches a few metres across vary inside the large
    /// cells.
    pub drift_octave: bool,
    /// Layer 2's arm: the AO ramp, the albedo picked along the row's three colours by the
    /// openness of the hit's face corners.
    pub ao_ramp: bool,
    /// Layer 3, the grain, off in every profile: a value noise in the face's plane, faded by the
    /// voxel's size on screen.
    pub grain: bool,
    /// The grain's fade band in output pixels a voxel: none of it at or below the low end,
    /// all of it at or over the high end ([`GRAIN_PX`] by default; [`ColourLayers::grain_band`]
    /// holds the low end at `2 * grain_cells` or over).
    pub grain_px: [f32; 2],
    /// The grain's cells a voxel on each of the face's axes, held in [`GRAIN_CELLS_RANGE`].
    pub grain_cells: u32,
}

/// The grain's cells a voxel by default.
pub(crate) const GRAIN_CELLS: u32 = 4;

/// The grain's cells a voxel at least and at most.
pub const GRAIN_CELLS_RANGE: [u32; 2] = [4, 8];

/// The grain's default fade band in output pixels a voxel: from `2 * GRAIN_CELLS`, where a
/// grain cell spans 2 output pixels, to twice that.
pub(crate) const GRAIN_PX: [f32; 2] = [2.0 * GRAIN_CELLS as f32, 4.0 * GRAIN_CELLS as f32];

/// The drift's default cell in metres.
pub const DRIFT_CELL_M: f32 = 48.0;

/// The drift's second octave's cell in metres ([`ColourLayers::drift_octave`]).
pub const DRIFT_OCTAVE_CELL_M: f32 = 6.0;

/// The drift cell's range in metres; [`ColourLayers::drift_cell_voxels`] clamps to it.
pub const DRIFT_CELL_RANGE_M: [f32; 2] = [16.0, 64.0];

impl Default for ColourLayers {
    fn default() -> Self {
        Self {
            speckle: false,
            drift: false,
            drift_cell_m: DRIFT_CELL_M,
            drift_octave: false,
            ao_ramp: false,
            grain: false,
            grain_px: GRAIN_PX,
            grain_cells: GRAIN_CELLS,
        }
    }
}

impl ColourLayers {
    /// Whether any layer is on.
    pub fn any(&self) -> bool {
        self.speckle || self.drift || self.ao_ramp || self.grain
    }

    /// The layers' bits of `Params::flags`.
    pub(crate) fn flags(&self) -> u32 {
        let bit = |on: bool, b: u32| if on { b } else { 0 };
        bit(self.speckle, crate::frame::FLAG_COLOUR_SPECKLE)
            | bit(self.drift, crate::frame::FLAG_COLOUR_DRIFT)
            | bit(self.drift_octave, crate::frame::FLAG_COLOUR_DRIFT_OCTAVE)
            | bit(self.ao_ramp, crate::frame::FLAG_COLOUR_RAMP)
            | bit(self.grain, crate::frame::FLAG_COLOUR_GRAIN)
    }

    /// The grain's cells a voxel, `grain_cells` held in [`GRAIN_CELLS_RANGE`].
    pub fn grain_cells(&self) -> u32 {
        let [lo, hi] = GRAIN_CELLS_RANGE;
        self.grain_cells.clamp(lo, hi)
    }

    /// The grain's fade band the shader reads, in output pixels a voxel: `grain_px` with its
    /// low end raised to `2 * grain_cells()` (a grain cell under 2 output pixels is never
    /// drawn) and its high end to the low end (a step there). A band that is not finite is
    /// [`GRAIN_PX`]'s.
    pub fn grain_band(&self) -> [f32; 2] {
        let [lo, hi] = if self.grain_px.iter().all(|v| v.is_finite()) {
            self.grain_px
        } else {
            GRAIN_PX
        };
        let lo = lo.max(2.0 * self.grain_cells() as f32);
        [lo, hi.max(lo)]
    }

    /// The drift's cell in voxels of `voxel_size` metres (the mirror's
    /// [`crate::GpuWorld::voxel_size`]): `drift_cell_m` held in [`DRIFT_CELL_RANGE_M`], over
    /// `voxel_size`.
    pub fn drift_cell_voxels(&self, voxel_size: f32) -> f32 {
        let [lo, hi] = DRIFT_CELL_RANGE_M;
        let m = if self.drift_cell_m.is_finite() {
            self.drift_cell_m.clamp(lo, hi)
        } else {
            DRIFT_CELL_M
        };
        m / voxel_size
    }

    /// The drift's second octave's cell in voxels of `voxel_size` metres:
    /// [`DRIFT_OCTAVE_CELL_M`] over `voxel_size`.
    pub(crate) fn drift_octave_cell_voxels(&self, voxel_size: f32) -> f32 {
        DRIFT_OCTAVE_CELL_M / voxel_size
    }
}

/// The seed's bits a row keeps: an integer below 2^24 is exact as an `f32`.
const SEED_MASK: u32 = (1 << 24) - 1;

impl MaterialColour {
    /// The row as the buffer holds it: the seed as an integer `f32`, the speckle, the drift's
    /// two, the ramp's nine, the ramp's two thresholds and the grain.
    pub fn pack(&self) -> [f32; COLOUR_WORDS] {
        let r = &self.ramp;
        [
            (self.seed & SEED_MASK) as f32,
            self.speckle,
            self.drift[0],
            self.drift[1],
            r[0][0],
            r[0][1],
            r[0][2],
            r[1][0],
            r[1][1],
            r[1][2],
            r[2][0],
            r[2][1],
            r[2][2],
            self.ramp_t[0],
            self.ramp_t[1],
            self.grain,
        ]
    }

    /// The row [`MaterialColour::pack`] packed (its seed's low 24 bits).
    pub fn unpack(w: &[f32; COLOUR_WORDS]) -> Self {
        Self {
            seed: w[0] as u32,
            speckle: w[1],
            drift: [w[2], w[3]],
            ramp: [
                [w[4], w[5], w[6]],
                [w[7], w[8], w[9]],
                [w[10], w[11], w[12]],
            ],
            ramp_t: [w[13], w[14]],
            grain: w[15],
        }
    }
}

/// The colour rows as the frame last set them: one per material id up to the highest set,
/// the unset ones zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ColourTable {
    rows: Vec<MaterialColour>,
}

impl ColourTable {
    /// The table of `rows`, each a material id and its colour; a later row for an id replaces
    /// an earlier one. It holds `highest id + 1` rows, none for an empty list.
    pub(crate) fn new(rows: &[(u16, MaterialColour)]) -> Self {
        let len = rows
            .iter()
            .map(|&(m, _)| usize::from(m) + 1)
            .max()
            .unwrap_or(0);
        let mut t = vec![MaterialColour::default(); len];
        for &(m, c) in rows {
            t[usize::from(m)] = c;
        }
        Self { rows: t }
    }

    /// Rows the table holds: the highest set id plus one.
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the table holds no row.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Material `m`'s row, zero past the table's end.
    #[cfg(test)]
    pub(crate) fn row(&self, m: u16) -> MaterialColour {
        self.rows.get(usize::from(m)).copied().unwrap_or_default()
    }

    /// The rows packed, then zero rows up to `rows` in all (at least the table's length).
    pub(crate) fn words(&self, rows: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(rows.max(self.len()) * COLOUR_WORDS);
        for r in &self.rows {
            out.extend_from_slice(&r.pack());
        }
        out.resize(rows.max(self.len()) * COLOUR_WORDS, 0.0);
        out
    }
}

/// `colour.wgsl`: the colour layers' functions, with no binding of their own.
pub const COLOUR_WGSL: &str = include_str!("shaders/colour.wgsl");

/// A probe's source: the prelude, `common.wgsl`, `mirror.wgsl`, `walk.wgsl`, `hitrec.wgsl`
/// and `colour.wgsl` (as the composite joins them), then `entry`, a compute entry point that calls the layers'
/// functions. A test compiles it with an automatic layout, which binds only what `entry` uses.
pub fn colour_probe_source(entry: &str) -> String {
    crate::frame::compose(&[
        crate::frame::COMMON_WGSL,
        crate::frame::MIRROR_WGSL,
        crate::frame::WALK_WGSL,
        crate::frame::HITREC_WGSL,
        COLOUR_WGSL,
        entry,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row packs to 16 words and unpacks to itself, and a table set on ids 3 and 200 holds
    /// 201 rows, the others zero.
    #[test]
    fn the_table_round_trips() {
        let row = MaterialColour {
            seed: 0x00AB_CDEF,
            speckle: 0.2,
            drift: [0.05, -0.1],
            ramp: [[0.1, 0.2, 0.3], [0.4, 0.5, 0.6], [0.7, 0.8, 0.9]],
            ramp_t: [0.25, 0.75],
            grain: 0.15,
        };
        assert_eq!(size_of::<[f32; COLOUR_WORDS]>(), 64);
        assert_eq!(MaterialColour::unpack(&row.pack()), row);
        // A seed past 24 bits keeps its low 24.
        let wide = MaterialColour {
            seed: 0xFFAB_CDEF,
            ..row
        };
        assert_eq!(MaterialColour::unpack(&wide.pack()).seed, 0x00AB_CDEF);
        let other = MaterialColour {
            seed: 7,
            speckle: 0.3,
            ..MaterialColour::default()
        };
        let t = ColourTable::new(&[(3, row), (200, other)]);
        assert_eq!(t.len(), 201);
        assert_eq!(t.row(3), row);
        assert_eq!(t.row(200), other);
        assert_eq!(t.row(4), MaterialColour::default());
        assert_eq!(t.row(201), MaterialColour::default());
        let w = t.words(0);
        assert_eq!(w.len(), 201 * COLOUR_WORDS);
        assert_eq!(&w[3 * COLOUR_WORDS..4 * COLOUR_WORDS], &row.pack());
        assert!(w[..3 * COLOUR_WORDS].iter().all(|&x| x == 0.0));
        assert_eq!(t.words(300).len(), 300 * COLOUR_WORDS);
        assert!(ColourTable::new(&[]).is_empty());
    }

    /// The grain's band keeps a grain cell at 2 output pixels or over: its low end is at
    /// least `2 * cells`, its high end at least its low end, and the cells stay in 4 to 8.
    #[test]
    fn the_grain_band_holds_a_cell_at_two_pixels() {
        let c = ColourLayers::default();
        assert_eq!(c.grain_band(), [8.0, 16.0]);
        let narrow = ColourLayers {
            grain_px: [2.0, 6.0],
            ..c
        };
        assert_eq!(narrow.grain_band(), [8.0, 8.0]);
        let fine = ColourLayers {
            grain_cells: 8,
            ..c
        };
        assert_eq!(fine.grain_band(), [16.0, 16.0]);
        let wide = ColourLayers {
            grain_cells: 20,
            grain_px: [10.0, 40.0],
            ..c
        };
        assert_eq!(wide.grain_cells(), 8);
        assert_eq!(wide.grain_band(), [16.0, 40.0]);
        assert_eq!(
            ColourLayers {
                grain_cells: 1,
                ..c
            }
            .grain_cells(),
            4
        );
        let nan = ColourLayers {
            grain_px: [f32::NAN, 3.0],
            ..c
        };
        assert_eq!(nan.grain_band(), GRAIN_PX);
        assert!(ColourLayers { grain: true, ..c }.any());
    }

    /// Each layer and the drift's octave sets its own bit of `Params::flags`, and the default
    /// sets none.
    #[test]
    fn each_layer_sets_its_own_flag() {
        use crate::frame::{
            FLAG_COLOUR_DRIFT, FLAG_COLOUR_DRIFT_OCTAVE, FLAG_COLOUR_GRAIN, FLAG_COLOUR_RAMP,
            FLAG_COLOUR_SPECKLE,
        };
        let c = ColourLayers::default();
        assert_eq!(c.flags(), 0);
        let on = |f: fn(&mut ColourLayers)| {
            let mut l = c;
            f(&mut l);
            l.flags()
        };
        let bits = [
            on(|l| l.speckle = true),
            on(|l| l.drift = true),
            on(|l| l.drift_octave = true),
            on(|l| l.ao_ramp = true),
            on(|l| l.grain = true),
        ];
        assert_eq!(
            bits,
            [
                FLAG_COLOUR_SPECKLE,
                FLAG_COLOUR_DRIFT,
                FLAG_COLOUR_DRIFT_OCTAVE,
                FLAG_COLOUR_RAMP,
                FLAG_COLOUR_GRAIN,
            ]
        );
        assert_eq!(bits.iter().fold(0, |a, b| a | b).count_ones(), 5);
    }
}
