//! The start-up banner's rows of the mirror and the bake thread.

/// The mirror's packing row of the HUD and the banner: `mirror pack inline` or
/// `mirror pack workers`.
pub fn mirror_pack_row(p: svet_render::Packing) -> String {
    format!("mirror pack {}", p.name())
}

/// The streamed mirror's sync budget in the start-up banner (`--sync-ms`):
/// `mirror sync 6 ms a frame`, or `mirror sync unbudgeted` under `--sync-ms 0`.
pub fn mirror_sync_row(t: Option<std::time::Duration>) -> String {
    match t {
        Some(d) => format!("mirror sync {} ms a frame", d.as_millis()),
        None => "mirror sync unbudgeted".to_owned(),
    }
}

/// The bake thread's apply cap in the start-up banner (`--apply-mib`):
/// `bake apply 2 MiB a frame`.
pub fn bake_apply_row(mib: usize) -> String {
    format!("bake apply {mib} MiB a frame")
}
