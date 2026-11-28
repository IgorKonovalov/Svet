//! Silent: albedo is exempt from the float rule.

pub struct Albedo(pub [f32; 3]);

pub const GREY: Albedo = Albedo([0.5, 0.5, 0.5]);
