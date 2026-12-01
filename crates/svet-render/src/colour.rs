//! The voxels' colour in layers (ADR-0090): a render-side row per material id that the
//! composite reads at the hit, from the voxel's key and the world position alone, with no
//! history and no random stream. Layer 1, the speckle, multiplies the albedo by
//! `1 + a * s`, `s` one of four shades `{-1, -1/3, 1/3, 1}` picked by two bits of a hash of the
//! voxel key (`floor(p - 0.5 n)`, ADR-0043) and the row's seed.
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
    /// Layer 2: the drift's hue turn (turns) and brightness fraction. Unread until the drift.
    pub drift: [f32; 2],
    /// Layer 2's arm: the AO ramp's dark, mid and bright colours. Unread until the ramp.
    pub ramp: [[f32; 3]; 3],
    /// The ramp's `t_mid` and `t_high`; `[0, 0]` is no ramp. Unread until the ramp.
    pub ramp_t: [f32; 2],
    /// Layer 3, the grain's amplitude, the rich form. Unread until the grain.
    pub grain: f32,
}

/// The colour layers a frame draws ([`crate::RenderSettings::colour`], `Live`): each on draws
/// its layer for the materials whose row gives it an amplitude.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColourLayers {
    /// Layer 1, the per-voxel speckle.
    pub speckle: bool,
}

impl ColourLayers {
    /// The layers' bits of `Params::flags`.
    pub(crate) fn flags(&self) -> u32 {
        if self.speckle {
            crate::frame::FLAG_COLOUR_SPECKLE
        } else {
            0
        }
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

/// A probe's source: the prelude, `common.wgsl`, `hitrec.wgsl` and `colour.wgsl` (as the
/// composite joins them), then `entry`, a compute entry point that calls the layers'
/// functions. A test compiles it with an automatic layout, which binds only what `entry` uses.
pub fn colour_probe_source(entry: &str) -> String {
    crate::frame::compose(&[
        crate::frame::COMMON_WGSL,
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
