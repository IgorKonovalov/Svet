//! Seeded: line 7 is a public field spelled British. The private fields and a `centre`
//! local are silent.

fn centre_of(v: u32) -> u32 { let centre = v; centre }

pub struct Shown {
    pub centre: [i32; 3],
    radius: u32,
    grey: u8,
}
