//! Parametric integer stone bar tracery and `TRANSLUCENT` stained-glass glazing for the
//! `12.9 m` (`258`-voxel diameter) West, North and South Rayonnant Rose Windows and high
//! Clerestory double-lancet + oculus windows (`ADR-0132`, `Plan 0177 Phase 3`, `Plan 0179 Phase 1`).

use crate::Rows;
use crate::glass::{LANCET_GRID_H, LANCET_GRID_W, RoseKind, lancet_glass_at, rose_glass_at};
use svet_world::{AIR, MaterialId};

/// Radius of the three grand Rose Window circular apertures (`129` voxels -> `258`-voxel = `12.90 m` diameter).
pub const ROSE_RADIUS: i32 = 129;
/// Center elevation `z` above the `z = 0` nave floor of the West, North and South Roses (`24.50 m`).
pub const ROSE_CENTER_Z: i32 = 490;

/// Six Q14 (`16,384`) line normals at `30`-degree steps (`12` primary radiating rose spokes).
const PRIMARY_SPOKE_NORMALS_Q14: [[i32; 2]; 6] = [
    [0, 16384],
    [8192, 14189],
    [14189, 8192],
    [16384, 0],
    [14189, -8192],
    [8192, -14189],
];

/// Six Q14 (`16,384`) line normals offset by `15` degrees (`12` secondary outer rose spokes,
/// subdividing the outer ring into `24` Rayonnant petals).
const SECONDARY_SPOKE_NORMALS_Q14: [[i32; 2]; 6] = [
    [4240, 15826],
    [11585, 11585],
    [15826, 4240],
    [15826, -4240],
    [11585, -11585],
    [4240, -15826],
];

/// Evaluates circular Rayonnant bar tracery and `TRANSLUCENT` stained glass at local
/// wall-plane offset `(du, dv)` around a Rose Window center and wall depth `depth`
/// (`0..wall_thickness`).
///
/// Returns:
/// - `None` outside the outer stone hood-mold (`r >= ROSE_RADIUS + 10 + pad`), leaving surrounding wall ashlar;
/// - `Some(rows.trim)` on the circular hood-mold (`ROSE_RADIUS <= r < ROSE_RADIUS + 10 + pad`) and interior stone mullions/rings;
/// - `Some(glass | lead_came)` on the central `2`-voxel (`10 cm` = `1.0 dm`) glazed plane inside open rose petals;
/// - `Some(AIR)` across the splayed embrasure outside the glass and stone bar tracery.
pub fn rose_tracery_at(
    kind: RoseKind,
    du: i32,
    dv: i32,
    depth: i32,
    wall_thickness: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let r2 = du * du + dv * dv;
    let outer = ROSE_RADIUS + 10 + pad;
    if r2 >= outer * outer {
        return None;
    }
    let inner_r = (ROSE_RADIUS - pad).max(64);
    if r2 >= inner_r * inner_r {
        return Some(rows.trim);
    }

    // Outside the central stone tracery plane (`depth` near middle of wall), keep the full
    // `258`-voxel circular embrasure open so oblique sun rays enter cleanly.
    let mid = wall_thickness / 2;
    let bar_half_depth = 5 + pad;
    if (depth - mid).abs() > bar_half_depth {
        return Some(AIR);
    }

    let r = (r2 as u32).isqrt() as i32;
    let bar_w = 2 + pad;
    let on_glass_plane =
        depth == mid || depth == mid + 1 || (pad > 0 && (depth - mid).abs() <= pad);

    // Central carved ring (`11..=16`), inner arcade ring (`50..=55`), and outer trefoil ring (`90..=95`).
    if (11..=15 + pad).contains(&r)
        || (50 - pad..=54 + pad).contains(&r)
        || (90 - pad..=94 + pad).contains(&r)
    {
        return Some(rows.trim);
    }
    // Glazed central oculus (`r < 11`).
    if r < 11 {
        return Some(if on_glass_plane {
            rose_glass_at(kind, du, dv, rows)
        } else {
            AIR
        });
    }

    // 12 primary radiating stone spokes (`r in 15..129`).
    for [nx, ny] in PRIMARY_SPOKE_NORMALS_Q14 {
        let perp = ((du * nx + dv * ny).abs()) >> 14;
        if perp <= bar_w {
            return Some(rows.trim);
        }
    }

    // 12 secondary outer spokes (`r in 54..129`) creating 24 outer Rayonnant petals.
    if r >= 52 {
        for [nx, ny] in SECONDARY_SPOKE_NORMALS_Q14 {
            let perp = ((du * nx + dv * ny).abs()) >> 14;
            if perp <= bar_w {
                return Some(rows.trim);
            }
        }
    }

    Some(if on_glass_plane {
        rose_glass_at(kind, du, dv, rows)
    } else {
        AIR
    })
}

/// Evaluates high Clerestory double-lancet + circular rose oculus bar tracery and
/// `TRANSLUCENT` stained glass inside a bay of half-width `win_half` (`36` in Nave,
/// `28` in Choir) across `z in [444, 598)`.
///
/// Returns `Some(glass | lead_came)` on the `2`-voxel (`10 cm`) central glazing plane,
/// `Some(AIR)` in splayed embrasures, `Some(rows.trim)` on mullions, archivolts and
/// oculus rings, and `None` in solid clerestory wall ashlar outside the window frame.
pub fn clerestory_window_at(
    u_signed: i32,
    z: i32,
    win_half: i32,
    depth: i32,
    wall_thickness: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(440 - pad..604 + pad).contains(&z) {
        return None;
    }
    let u = u_signed.abs();
    if u > win_half + 6 + pad {
        return None;
    }

    // Outer pointed Gothic window arch rising from `z = 540` at `u = win_half` to `z = 598` at `u = 0`.
    let t = (u.clamp(0, win_half) * 256) / win_half.max(1);
    let outer_arch_z = 598 - ((t * (256 + t)) * 58) / (256 * 512);
    if z >= outer_arch_z + 6 + pad || z < 440 - pad {
        return None;
    }

    // Molded stone window jambs, sill (`440..446`) and outer pointed archivolt (`outer_arch_z..+6`).
    if u >= win_half - pad || z < 446 + pad || z >= outer_arch_z - pad {
        return Some(rows.trim);
    }

    // Splayed embrasure outside the central tracery plane stays clear `AIR`.
    let mid = wall_thickness / 2;
    if (depth - mid).abs() > 4 + pad {
        return Some(AIR);
    }
    let on_glass_plane =
        depth == mid || depth == mid + 1 || (pad > 0 && (depth - mid).abs() <= pad);

    // Upper circular oculus (`center = (0, 566)`, inner clear radius `17`, stone ring `17..=22`).
    let dz_oc = z - 566;
    let r2_oc = u * u + dz_oc * dz_oc;
    let r_in = (17 - pad).max(6);
    let r_out = 22 + pad;
    if r2_oc < r_in * r_in {
        return Some(if on_glass_plane {
            rose_glass_at(RoseKind::West, u_signed * 6, dz_oc * 6, rows)
        } else {
            AIR
        });
    }
    if r2_oc <= r_out * r_out {
        return Some(rows.trim);
    }

    // Lower twin pointed lancets (`z in 446..544`) separated by central stone mullion (`u <= 3 + pad`).
    if z < 546 {
        if u <= 3 + pad {
            return Some(rows.trim);
        }
        let lancet_mid = (win_half + 3) / 2;
        let lancet_half = ((win_half - 3) / 2).max(6);
        let lu_signed = u_signed.abs() - lancet_mid;
        let lu = lu_signed.abs();
        let lt = (lu.clamp(0, lancet_half) * 256) / lancet_half;
        let lancet_arch = 544 - ((lt * (256 + lt)) * 22) / (256 * 512);
        if z < lancet_arch - pad {
            if on_glass_plane {
                let u_px = ((lu_signed + lancet_half) * i32::from(LANCET_GRID_W))
                    / (2 * lancet_half).max(1);
                let v_px = ((z - 446) * i32::from(LANCET_GRID_H)) / 98;
                return Some(lancet_glass_at(u_px, v_px, false, rows));
            }
            return Some(AIR);
        }
        if z <= lancet_arch + 4 + pad {
            return Some(rows.trim);
        }
    }

    // Glazed pierced spandrel foils flanking the oculus.
    Some(if on_glass_plane {
        let u_px = ((u_signed + win_half) * i32::from(LANCET_GRID_W)) / (2 * win_half).max(1);
        let v_px = ((z - 446) * i32::from(LANCET_GRID_H)) / 152;
        lancet_glass_at(u_px, v_px, false, rows)
    } else {
        AIR
    })
}
