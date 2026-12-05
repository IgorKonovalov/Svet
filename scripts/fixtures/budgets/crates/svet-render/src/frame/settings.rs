// Seeded for check-budgets.mjs: Lighting has three fields (a doc comment and a private field
// among them); LightingOther's fields are not Lighting's.
pub struct LightingOther {
    pub x: u32,
}

pub struct Lighting {
    /// The first.
    pub a: u32,
    pub(crate) b: bool,
    c: f32,
}
