//! Silent: svet-net is read for spawns and environment reads, not floats.

pub fn ratio(a: u32, b: u32) -> f64 {
    f64::from(a) / f64::from(b).max(1.0)
}
