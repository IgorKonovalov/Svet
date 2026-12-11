//! The near-against-far reading's dump (`--far-read band,FROM`; feature `far-read`; Plan 0033
//! brief 7e, R2): at run frame FROM it writes the display (`band.rgba`) and per display pixel
//! the hit under it (`band.f32`, eight little-endian `f32`s: `t`, the material, the record's
//! axis (0 x, 1 y, 2 z, -1 none), its region (`far_read::region`: level 0 to 3, 4 a miss, 5 an
//! entity), the shading normal's x, y and z, and 0) under `target/far-read/`. A script compares
//! two runs' dumps of one pose.

use super::far_classes::octa16;
use super::far_read::region;

/// Where the dump goes.
const DIR: &str = "target/far-read";

/// Writes the dump of `display` (`output`) and the hits `records` and `pos` (`internal`).
pub(super) fn dump(
    display: &[u8],
    records: &[[u16; 4]],
    pos: &[[f32; 4]],
    output: [u32; 2],
    internal: [u32; 2],
) {
    let [w, h] = output;
    let mut hits = Vec::with_capacity((w * h) as usize * 32);
    for y in 0..h {
        for x in 0..w {
            let ix = ((x as f32 + 0.5) * internal[0] as f32 / w as f32) as u32;
            let iy = ((y as f32 + 0.5) * internal[1] as f32 / h as f32) as u32;
            let j = (iy * internal[0] + ix) as usize;
            let r = records[j];
            let axis = (u32::from(r[3]) >> 3 & 3) as f32 - 1.0;
            let n = octa16([r[0], r[1]]);
            for v in [
                pos[j][3],
                f32::from(r[2]),
                axis,
                f32::from(region(r)),
                n[0],
                n[1],
                n[2],
                0.0,
            ] {
                hits.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    let dir = std::path::Path::new(DIR);
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(dir.join("band.rgba"), display))
        .and_then(|()| std::fs::write(dir.join("band.f32"), &hits));
    match written {
        Ok(()) => println!("far read band: wrote {DIR}/band.rgba and band.f32 ({w} x {h})"),
        Err(e) => eprintln!("far read band: cannot write {DIR}: {e}"),
    }
}
