//! App-side TOML settings layer over `svet_render::RenderSettings` (ADR-0058, Plan 0073).
//!
//! `svet-render` stays free of `serde` and `toml`; this module owns the 1:1 field table over
//! [`svet_render::RenderSettings::FIELDS`], precedence layering (`profile < file < flags < window`),
//! metric `[metres]` distance formatting shared by `--settings` and `inspect::tree`, and
//! line-numbered TOML loading and serialization.

pub mod fields;
mod helpers;
pub mod layers;
pub mod path;
pub mod toml_io;

pub use fields::{FIELDS, FieldKind, FieldRow, field, field_by_flag, field_by_menu_label};
pub use layers::{Layer, Layers, Source};
pub use path::{
    ConfigTarget, ENV_CONFIG, Os, default_config_path_for, host_config_target,
    resolve_config_target,
};
pub use toml_io::{
    LoadResult, LoadWarning, format_save_toml, format_settings_toml, load_file, load_str,
    load_target, reset_file, save_atomic, tmp_path_for,
};

/// Default config directory name for the fly-through app.
pub const APP_FLYTHROUGH: &str = "svet-flythrough";
/// Default config directory name for the tester launcher app.
pub const APP_TESTER: &str = "svet-tester";
/// Settings file name inside the per-OS config directory.
pub const FILE_NAME: &str = "settings.toml";

/// Converts a chunk radius to rounded integer metres at `voxel_size` (`64 * voxel_size` m/chunk).
pub fn chunks_to_meters(chunks: i32, voxel_size: f32) -> i64 {
    (f64::from(chunks) * f64::from(svet_world::CHUNK_EDGE) * f64::from(voxel_size)).round() as i64
}

/// Formats a voxel distance in metres at `voxel_size` (integer when close to whole, else 1 decimal).
pub fn voxels_to_meters(voxels: f32, voxel_size: f32) -> String {
    let m = f64::from(voxels) * f64::from(voxel_size);
    if (m - m.round()).abs() < 0.05 {
        format!("{} m", m.round() as i64)
    } else {
        format!("{m:.1} m")
    }
}

/// Computes the far-field limit in rounded metres for `r_full`, `profile` clip levels, and `voxel_size`.
pub fn far_limit_m(r_full: i32, profile: svet_render::Profile, voxel_size: f32) -> u32 {
    let levels = svet_runtime::far::far_levels(profile);
    let voxels = svet_runtime::far::switch_t(
        r_full,
        svet_runtime::far::R_CLIP_INNER,
        svet_runtime::far::R_CLIP_OUTER,
        levels,
    )[5];
    (f64::from(voxels) * f64::from(voxel_size)).round().max(0.0) as u32
}
