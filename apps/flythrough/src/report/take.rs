//! Offline path take fields (`run.json` schema 3's `take` object, ADR-0120) and the sorted
//! resident-chunk set hash recorded on every take frame.

use std::fmt::Write as _;

use super::{write_json_string, write_ms};

/// `run.json`'s `take` object for a `--take DIR` run (ADR-0120): frames written, wall time in
/// seconds, settle steps taken before each frame, and the sorted resident chunk set's FNV-1a
/// 64-bit hex digest per frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TakeLine {
    pub frames: u32,
    pub wall_s: f64,
    pub settle_steps: Vec<u32>,
    pub residency: Vec<String>,
}

impl TakeLine {
    pub(super) fn write_json(&self, o: &mut String) {
        let _ = write!(o, "{{\"frames\": {}, \"wall_s\": ", self.frames);
        write_ms(o, self.wall_s);
        o.push_str(", \"settle_steps\": [");
        for (i, &steps) in self.settle_steps.iter().enumerate() {
            if i > 0 {
                o.push_str(", ");
            }
            let _ = write!(o, "{steps}");
        }
        o.push_str("], \"residency\": [");
        for (i, h) in self.residency.iter().enumerate() {
            if i > 0 {
                o.push_str(", ");
            }
            write_json_string(o, h);
        }
        o.push_str("]}");
    }
}

/// FNV-1a 64-bit hex digest of the sorted full and LOD-only resident chunk coordinate sets,
/// formatted as 16 lower-case hex digits. Sorts `full` and `lod` in place.
pub fn residency_hash(full: &mut [[i32; 3]], lod: &mut [[i32; 3]]) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let feed = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(PRIME);
        }
    };
    full.sort_unstable();
    lod.sort_unstable();
    let mut h = OFFSET;
    feed(&mut h, &(full.len() as u64).to_le_bytes());
    for c in full.iter() {
        for a in c {
            feed(&mut h, &a.to_le_bytes());
        }
    }
    feed(&mut h, &(lod.len() as u64).to_le_bytes());
    for c in lod.iter() {
        for a in c {
            feed(&mut h, &a.to_le_bytes());
        }
    }
    format!("{h:016x}")
}
