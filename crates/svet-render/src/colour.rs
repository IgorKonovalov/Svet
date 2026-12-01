//! The voxels' colour in layers (ADR-0090): a render-side row per material id that the
//! composite reads at the hit, from the voxel's key and the world position alone, with no
//! history and no random stream. Layer 1, the speckle, multiplies the albedo by
//! `1 + a * s`, `s` one of four shades `{-1, -1/3, 1/3, 1}` picked by two bits of a hash of the
//! voxel key (`floor(p - 0.5 n)`, ADR-0043) and the row's seed. Layer 2, the drift, turns
//! the hue and scales the brightness by value noises over cells tens of metres wide, read at
//! the voxel's centre; its arm, the AO ramp, replaces the albedo by a colour along the row's
//! dark, mid and bright ones, picked by the openness of the face's corners (the face's 8
//! neighbours one voxel out, read from the mirror at the hit).
//!
//! The rows live in the frame's emission-scale buffer after its three blocks of
//! `EMISSION_ROWS` words (the pixels' and the probes' emission scales, the style words), 16
//! words a row ([`COLOUR_WORDS`]): no binding of their own, so the composite's storage
//! buffers stay at [`crate::STORAGE_BUFFERS_NEEDED`]. The buffer grows to the highest set id
//! plus one row and is re-created when it grows; with no row set it holds none, and the
//! composite reads every material's albedo as it is. A row of every amplitude 0 leaves the
//! albedo as it is too.

/// Words a colour row occupies in the buffer (64 bytes).
pub const COLOUR_WORDS: usize = 16;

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
    /// Layer 2, the drift: the hue's turn (in turns of the hue circle) and the brightness
    /// amount, each times a value noise over cells of [`ColourLayers::drift_cell_m`] in
    /// [-0.5, 0.5): the brightness factor spans `drift[1]` about 1. Zeros are no drift.
    pub drift: [f32; 2],
    /// Layer 2's arm, the AO ramp: the dark, mid and bright linear colours that replace the
    /// albedo by the openness of the hit's face (0 closed, 1 open).
    pub ramp: [[f32; 3]; 3],
    /// The ramp's `t_mid` and `t_high`: dark toward mid by `smoothstep(0, t_mid, t)`, toward
    /// bright by `smoothstep(t_high, 1, t)`; `0 < t_mid` and `t_high < 1`. A `t_high` of 0 is
    /// no ramp.
    pub ramp_t: [f32; 2],
    /// Layer 3, the grain's amplitude, the rich form. Unread until the grain.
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
    /// The drift's cell in metres, 16 to 64 ([`DRIFT_CELL_M`] by default); a voxel is
    /// [`COLOUR_METRES_PER_VOXEL`].
    pub drift_cell_m: f32,
    /// Layer 2's arm: the AO ramp, the albedo picked along the row's three colours by the
    /// openness of the hit's face corners.
    pub ao_ramp: bool,
}

/// The drift's default cell in metres.
pub const DRIFT_CELL_M: f32 = 32.0;

/// The drift cell's range in metres; [`ColourLayers::drift_cell_voxels`] clamps to it.
pub const DRIFT_CELL_RANGE_M: [f32; 2] = [16.0, 64.0];

/// The metres a voxel spans in the drift's cell: 0.1, the light's and the sky's scale.
pub const COLOUR_METRES_PER_VOXEL: f32 = 0.1;

impl Default for ColourLayers {
    fn default() -> Self {
        Self {
            speckle: false,
            drift: false,
            drift_cell_m: DRIFT_CELL_M,
            ao_ramp: false,
        }
    }
}

impl ColourLayers {
    /// Whether any layer is on.
    pub fn any(&self) -> bool {
        self.speckle || self.drift || self.ao_ramp
    }

    /// The layers' bits of `Params::flags`.
    pub(crate) fn flags(&self) -> u32 {
        let bit = |on: bool, b: u32| if on { b } else { 0 };
        bit(self.speckle, crate::frame::FLAG_COLOUR_SPECKLE)
            | bit(self.drift, crate::frame::FLAG_COLOUR_DRIFT)
            | bit(self.ao_ramp, crate::frame::FLAG_COLOUR_RAMP)
    }

    /// The drift's cell in voxels: `drift_cell_m` held in [`DRIFT_CELL_RANGE_M`], over
    /// [`COLOUR_METRES_PER_VOXEL`].
    pub fn drift_cell_voxels(&self) -> f32 {
        let [lo, hi] = DRIFT_CELL_RANGE_M;
        let m = if self.drift_cell_m.is_finite() {
            self.drift_cell_m.clamp(lo, hi)
        } else {
            DRIFT_CELL_M
        };
        m / COLOUR_METRES_PER_VOXEL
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
pub struct ColourTable {
    rows: Vec<MaterialColour>,
}

impl ColourTable {
    /// The table of `rows`, each a material id and its colour; a later row for an id replaces
    /// an earlier one. It holds `highest id + 1` rows, none for an empty list.
    pub fn new(rows: &[(u16, MaterialColour)]) -> Self {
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
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Material `m`'s row, zero past the table's end.
    pub fn row(&self, m: u16) -> MaterialColour {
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
}
