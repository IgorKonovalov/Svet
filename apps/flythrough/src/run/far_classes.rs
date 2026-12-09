//! The motion reading's classes of a far pixel's change (`--far-read motion,FROM,...,cls`;
//! feature `far-read`; Plan 0033 brief 7c, R4). A far display pixel (a hit past level 1's band)
//! that changes by more than the reading's step against the previous frame, reprojected, is
//! classed by the lighting pixel under it against the lighting pixel under the reprojected
//! previous one: (1) another sun term cell (the hit's level or its map cell differs); (2) the
//! same cell, another branch (the record's shading normal turns by over [`NORMAL_COS`]'s angle
//! or its key slot moves by over [`SLOT_STEP`]: a value the read picks or, filtered, blends);
//! (3) the same cell while the sun term's pass wrote tiles this frame or the one before (other bytes); (4)
//! none of these: the upsample's tap or the upscaler. With `maskw` the run writes its own changed
//! pixels per pair to [`MASK`]; with `maskr` it reads them and leaves out each pixel that changed
//! under that run (the `heldlit` arm's) in the same pair.

use super::far_read::region;

/// The per-pair changed-pixel bits a `maskw` run writes and a `maskr` run reads.
const MASK: &str = "target/far-read-mask.bin";

/// The cosine under which two shading normals differ (about 1 degree).
const NORMAL_COS: f32 = 0.99985;

/// The key slot's move that counts, of the slot's value (2/255).
const SLOT_STEP: f32 = 2.0 / 255.0;

/// The class names, as the line prints them.
const NAMES: [&str; 4] = [
    "another cell",
    "same cell, another branch",
    "same cell, other bytes",
    "none",
];

/// The map's colour per class.
const COLOURS: [[u8; 3]; 4] = [[230, 60, 60], [60, 200, 60], [70, 110, 255], [230, 230, 60]];

/// The lighting grid's offset of its full-resolution sample (`frame::settings::HALF_OFFSET`).
const HALF_OFFSET: [u32; 2] = [0, 1];

/// What one frame gives the classes: its lighting pixels' key slots and the sun term's tiles.
pub(super) struct LightShot {
    pub(super) pair: Vec<[f32; 4]>,
    pub(super) size: [u32; 2],
    pub(super) tiles: u32,
    pub(super) eye: [f32; 3],
}

/// The running counts.
#[derive(Default)]
pub(super) struct Classes {
    counts: [u64; 4],
    /// Far pixels over the step left out because the mask run changed them too.
    excluded: u64,
    /// Per display pixel, the pairs it fell in each class.
    map: Vec<[u16; 4]>,
    /// The mask run's bits (read), or this run's (written), a pair after another.
    mask: Vec<u8>,
    read: bool,
    write: bool,
    pair: usize,
}

/// The unit normal of a hit record's octahedral snorm16 code (`hitrec.wgsl`'s `octa16_decode`).
pub(super) fn octa16(c: [u16; 2]) -> [f32; 3] {
    let p = c.map(|q| f32::from(q as i16) / 32767.0);
    let mut n = [p[0], p[1], 1.0 - p[0].abs() - p[1].abs()];
    if n[2] < 0.0 {
        n = [
            (1.0 - n[1].abs()).copysign(n[0]),
            (1.0 - n[0].abs()).copysign(n[1]),
            n[2],
        ];
    }
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    n.map(|v| v / l)
}

/// The dot product of the normals of two octahedral codes.
fn dot(a: [u16; 2], b: [u16; 2]) -> f32 {
    let (a, b) = (octa16(a), octa16(b));
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A lighting pixel's view of a hit: its level, its sun term map cell, its normal code and its
/// key slot; `None` off the far levels.
fn light_key(
    lp: [u32; 2],
    shot: &LightShot,
    records: &[[u16; 4]],
    pos: &[[f32; 4]],
    internal: [u32; 2],
) -> Option<([i32; 3], [u16; 2], f32)> {
    let scale = internal[0].div_ceil(shot.size[0]);
    let fx = (lp[0] * scale + HALF_OFFSET[0]).min(internal[0] - 1);
    let fy = (lp[1] * scale + HALF_OFFSET[1]).min(internal[1] - 1);
    let j = (fy * internal[0] + fx) as usize;
    let r = records[j];
    let level = region(r);
    if !(1..4).contains(&level) {
        return None;
    }
    let p = pos[j];
    let axis = (u32::from(r[3]) >> 3 & 3) as i32 - 1;
    let mut nf = [0.0f32; 3];
    if let Ok(a) = usize::try_from(axis) {
        let d = p[a] - shot.eye[a];
        nf[a] = -d.signum();
    }
    let half = 0.5 * f32::from(1u16 << level);
    let col = [0, 1].map(|k| (p[k] - nf[k] * half).floor() as i32);
    let shift = u32::from(level) + 1;
    let slot = shot.pair[(lp[1] * shot.size[0] + lp[0]) as usize][1];
    Some((
        [i32::from(level), col[0] >> shift, col[1] >> shift],
        [r[0], r[1]],
        slot,
    ))
}

/// The lighting pixel under internal pixel `j`.
fn light_of(j: usize, internal: [u32; 2], size: [u32; 2]) -> [u32; 2] {
    let scale = internal[0].div_ceil(size[0]);
    let (x, y) = (j as u32 % internal[0], j as u32 / internal[0]);
    [(x / scale).min(size[0] - 1), (y / scale).min(size[1] - 1)]
}

/// One compared pixel's two frames: the internal pixel, its records and positions, its light.
pub(super) struct Side<'a> {
    pub(super) j: usize,
    pub(super) records: &'a [[u16; 4]],
    pub(super) pos: &'a [[f32; 4]],
    pub(super) light: &'a LightShot,
}

impl Classes {
    /// Starts the classes for an arm that writes (`write`) or reads (`read`) the mask.
    pub(super) fn new(read: bool, write: bool, pixels: usize) -> Self {
        let mask = if read {
            std::fs::read(MASK).unwrap_or_else(|e| {
                eprintln!("far read classes: cannot read {MASK}: {e}");
                Vec::new()
            })
        } else {
            Vec::new()
        };
        Self {
            map: vec![[0; 4]; pixels],
            mask,
            read,
            write,
            ..Self::default()
        }
    }

    /// Opens the next pair: the mask grows by a pair's bits when written.
    pub(super) fn next_pair(&mut self, pixels: usize) {
        if self.write {
            self.mask.resize(self.mask.len() + pixels.div_ceil(8), 0);
        }
        self.pair += 1;
    }

    /// Display pixel `i` changed over the step (`far`: past the band): the mask's bit, and its
    /// class when it is far and the mask run did not change it.
    pub(super) fn over(
        &mut self,
        i: usize,
        pixels: usize,
        far: bool,
        now: &Side<'_>,
        prev: &Side<'_>,
        internal: [u32; 2],
    ) {
        let bit = (self.pair - 1) * pixels.div_ceil(8) * 8 + i;
        if self.write {
            self.mask[bit / 8] |= 1 << (bit % 8);
        }
        if !far {
            return;
        }
        if self.read
            && self
                .mask
                .get(bit / 8)
                .is_some_and(|b| b & (1 << (bit % 8)) != 0)
        {
            self.excluded += 1;
            return;
        }
        let key = |s: &Side<'_>| {
            light_key(
                light_of(s.j, internal, s.light.size),
                s.light,
                s.records,
                s.pos,
                internal,
            )
        };
        let class = match (key(now), key(prev)) {
            (Some(a), Some(b)) if a.0 == b.0 => {
                if now.light.tiles > 0 || prev.light.tiles > 0 {
                    2
                } else if dot(a.1, b.1) < NORMAL_COS || (a.2 - b.2).abs() > SLOT_STEP {
                    1
                } else {
                    3
                }
            }
            _ => 0,
        };
        self.counts[class] += 1;
        self.map[i][class] = self.map[i][class].saturating_add(1);
    }

    /// The line, the map (each pixel in its most frequent class's colour) and, for a `maskw`
    /// run, the mask file.
    pub(super) fn finish(&self, size: [u32; 2]) {
        let n = self.counts.iter().sum::<u64>().max(1) as f64;
        let mut line = format!(
            "far read classes: {} far px over the step, {} left out as the mask run's;",
            self.counts.iter().sum::<u64>(),
            self.excluded
        );
        for (name, c) in NAMES.iter().zip(self.counts) {
            line += &format!(" ({name}) {c}, {:.2} %;", 100.0 * c as f64 / n);
        }
        println!("{line}");
        let rgb: Vec<u8> = self
            .map
            .iter()
            .flat_map(|c| {
                let (k, &m) = c
                    .iter()
                    .enumerate()
                    .max_by_key(|e| e.1)
                    .expect("four classes");
                if m == 0 { [0; 3] } else { COLOURS[k] }
            })
            .collect();
        super::far_motion::write("target/far-read/motion-classes.png", &rgb, size);
        if self.write {
            match std::fs::write(MASK, &self.mask) {
                Ok(()) => println!("far read classes: wrote {MASK}"),
                Err(e) => eprintln!("far read classes: cannot write {MASK}: {e}"),
            }
        }
    }
}
