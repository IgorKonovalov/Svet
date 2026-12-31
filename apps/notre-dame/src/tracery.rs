//! Parametric integer stone bar tracery and `TRANSLUCENT` stained-glass glazing for the
//! historical `9.60 m` (`192`-voxel diameter) West Rose Window, the `13.10 m` (`262`-voxel
//! diameter) North and South Rayonnant Transept Rose Windows, and high Clerestory
//! double-lancet + oculus windows (`ADR-0132`, `Plan 0177`, `Plan 0179`, `Plan 0222 Phase 1`).

use crate::Rows;
use crate::glass::{LANCET_GRID_H, LANCET_GRID_W, RoseKind, lancet_glass_at, rose_glass_at};
use svet_world::{AIR, MaterialId};

/// Historical clear aperture radius of the c. 1225 West Rose Window (`96` voxels -> `192`-voxel = `9.60 m` diameter).
pub const WEST_ROSE_RADIUS: i32 = 96;
/// Historical clear aperture radius of Jean de Chelles / Pierre de Montreuil's North & South Transept Roses (`131` voxels -> `262`-voxel = `13.10 m` diameter).
pub const TRANSEPT_ROSE_RADIUS: i32 = 131;
/// Center elevation `z` above the `z = 0` nave floor of the West, North and South Roses (`24.50 m`).
pub const ROSE_CENTER_Z: i32 = 490;

/// Clear circular aperture radius in `5 cm` voxels for `kind`.
#[inline]
pub const fn rose_radius(kind: RoseKind) -> i32 {
    match kind {
        RoseKind::West => WEST_ROSE_RADIUS,
        RoseKind::North | RoseKind::South => TRANSEPT_ROSE_RADIUS,
    }
}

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

/// Evaluates circular Rayonnant bar tracery, concentric stepped outer hood moldings, and
/// `TRANSLUCENT` stained glass at local wall-plane offset `(du, dv)` around a Rose Window
/// center (`(-0.5, ROSE_CENTER_Z - 0.5)` in half-voxels so horizontal and vertical diameters
/// span exact `2 * rose_radius(kind)` integer voxels: `192` on West, `262` on North/South)
/// and wall depth `depth` (`0..wall_thickness`).
pub fn rose_tracery_at(
    kind: RoseKind,
    du: i32,
    dv: i32,
    depth: i32,
    wall_thickness: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let radius = rose_radius(kind);
    let two_u = 2 * du + 1;
    let two_v = 2 * dv + 1;
    let two_r2 = two_u * two_u + two_v * two_v;

    // West Rose sits inside 3 concentric stepped archivolt hood moldings (`28` voxels = `1.40 m`
    // wide on the outer West Front `depth < 15`), while Transept Roses carry a `12`-voxel hood-mold.
    let hood_w = match kind {
        RoseKind::West => {
            if depth < 5 {
                28
            } else if depth < 10 {
                20
            } else if depth < 15 {
                13
            } else {
                10
            }
        }
        RoseKind::North | RoseKind::South => 12,
    };
    let two_outer = 2 * (radius + hood_w + pad);
    if two_r2 >= two_outer * two_outer {
        return None;
    }

    let two_inner = 2 * (radius - pad).max(48);
    if two_r2 >= two_inner * two_inner {
        if pad == 0 && matches!(kind, RoseKind::West) && depth < 14 {
            let r_vox = ((two_r2 as u32).isqrt() as i32) / 2;
            let ring_off = r_vox - radius;
            // Stepped archivolt hollow grooves carry dark sheltered soffit patina on the upper arch.
            if (ring_off == 7 || ring_off == 15 || ring_off == 23) && dv > -24 {
                return Some(rows.soffit_patina);
            }
        }
        return Some(rows.trim);
    }

    // Outside the central stone tracery plane (`depth` near middle of wall), keep the full
    // `2 * radius` circular embrasure open (`AIR`) so oblique sun rays enter cleanly.
    let mid = wall_thickness / 2;
    let bar_half_depth = 5 + pad;
    if (depth - mid).abs() > bar_half_depth {
        return Some(AIR);
    }

    let r = ((two_r2 as u32).isqrt() as i32) / 2;
    let bar_w = 2 + pad;
    let on_glass_plane =
        depth == mid || depth == mid + 1 || (pad > 0 && (depth - mid).abs() <= pad);

    let (oc_hi, ring1, ring2, sec_start) = match kind {
        RoseKind::West => (8, 37, 67, 39),
        RoseKind::North | RoseKind::South => (11, 50, 91, 52),
    };

    if (oc_hi..=oc_hi + 3 + pad).contains(&r)
        || (ring1 - pad..=ring1 + 3 + pad).contains(&r)
        || (ring2 - pad..=ring2 + 3 + pad).contains(&r)
    {
        return Some(rows.trim);
    }
    if r < oc_hi {
        return Some(if on_glass_plane {
            rose_glass_at(kind, du, dv, rows)
        } else {
            AIR
        });
    }

    // 12 primary radiating stone spokes.
    for [nx, ny] in PRIMARY_SPOKE_NORMALS_Q14 {
        let perp = ((two_u * nx + two_v * ny).abs()) >> 15;
        if perp <= bar_w {
            return Some(rows.trim);
        }
    }

    // 12 secondary outer spokes creating 24 outer Rayonnant petals.
    if r >= sec_start {
        for [nx, ny] in SECONDARY_SPOKE_NORMALS_Q14 {
            let perp = ((two_u * nx + two_v * ny).abs()) >> 15;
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
/// `TRANSLUCENT` stained glass inside a bay of half-width `win_half` (`38` in Nave,
/// `28` in Choir) across `z in [444, 598)`.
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
            rose_glass_at(RoseKind::West, u_signed * 5, dz_oc * 5, rows)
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
