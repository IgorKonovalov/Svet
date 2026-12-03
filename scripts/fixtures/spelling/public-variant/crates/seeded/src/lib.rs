//! Seeded: line 8 is a variant of a public enum spelled British. A private enum's variant
//! and a variant named in a comment are silent.

#[derive(Clone, Copy)]
pub enum Shade {
    /// Not grey.
    White,
    Grey,
    #[default]
    Black(u8),
}

enum Private {
    Grey,
}
