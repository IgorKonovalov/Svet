//! Seeded: svet-net is read for floats, one finding on line 4.

pub fn ratio(a: u32, b: u32) -> u32 {
    (a as f32 / b.max(1) as f32) as u32
}
