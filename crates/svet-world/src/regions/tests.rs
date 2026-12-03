use super::*;
use crate::hash::Fnv1a;

/// The fly-through's map (Plan 0122, amended to Minecraft's size): a 3072-voxel lattice, full
/// jitter, a warp of 384 voxels over a 1024-voxel noise.
fn map(seed: u64) -> Regions {
    Regions {
        seed,
        cell: 3072,
        jitter: 256,
        warp: Some((10, 384)),
    }
}

/// The nearest and second-nearest sites of the warped column by brute force over the 9 x 9
/// cells about its cell, ties to the lower `(cy, cx)`, and the bisector distance.
fn brute(r: &Regions, xy: [i32; 2]) -> RegionSample {
    let q = r.warped(xy);
    let c = r.cell_of(q);
    let mut all: Vec<(i64, i32, i32, Site)> = Vec::new();
    for dy in -4..=4 {
        for dx in -4..=4 {
            let s = r.site([c[0] + dx, c[1] + dy]);
            all.push((dist2(q, s.at), s.cell[1], s.cell[0], s));
        }
    }
    all.sort_unstable_by_key(|a| (a.0, a.1, a.2));
    let (d1, s1) = (all[0].0, all[0].3);
    let (d2, s2) = (all[1].0, all[1].3);
    RegionSample {
        site: s1,
        next: s2,
        edge: bisector(d1, d2, s1.at, s2.at),
    }
}

/// For 4 096 hashed columns at cell 3072, full jitter and the warp on, the nearest and the
/// second-nearest sites equal a brute force over the 9 x 9 cells about the column, and the
/// edge equals the brute force's integer bisector distance.
#[test]
fn the_nearest_sites_are_the_brute_force() {
    let r = map(1);
    for i in 0..4096 {
        let h = hash3(7, [i, 0, 0]);
        let xy = [
            (h & 0xFFFFF) as i32 - (1 << 19),
            ((h >> 20) & 0xFFFFF) as i32 - (1 << 19),
        ];
        assert_eq!(r.sample(xy), brute(&r, xy), "column {xy:?}");
    }
}

/// A hash of `(site cell, next cell, edge)` over 256 x 256 columns at a stride of 64 voxels,
/// seed 1 with the warp on: integer throughout, so it is the same on every platform.
#[test]
fn regions_vector() {
    let r = map(1);
    let mut f = Fnv1a::default();
    for y in 0..256 {
        for x in 0..256 {
            let s = r.sample([x * 64 - 8192, y * 64 - 8192]);
            for v in [
                s.site.cell[0],
                s.site.cell[1],
                s.next.cell[0],
                s.next.cell[1],
                s.edge,
            ] {
                f.write(&v.to_le_bytes());
            }
        }
    }
    assert_eq!(f.finish(), REGIONS_VECTOR, "{:#018x}", f.finish());
}

const REGIONS_VECTOR: u64 = 0xbfdc_2bdf_a400_2918;

/// With band 288, every column with `edge >= 288` blends to its nearest site whatever the
/// hash. Among the columns of a 4096-voxel square (every fourth column on each axis) with
/// `edge < 32`, the second site's share lies in 0.40 to 0.52: the expected share is
/// `(288 - 15.5) / 576` = 0.473 for an edge spread evenly over 0 to 31.
#[test]
fn the_band_dithers_and_the_core_does_not() {
    const BAND: u32 = 288;
    let r = map(1);
    let (mut near, mut second, mut core) = (0u64, 0u64, 0u64);
    for y in (0..4096).step_by(4) {
        for x in (0..4096).step_by(4) {
            let s = r.sample([x, y]);
            let h = hash3(11, [x, y, 3]);
            let picked = s.blend(BAND, h);
            if s.edge >= BAND as i32 {
                assert_eq!(picked, &s.site, "column {x}, {y}");
                core += 1;
            } else if s.edge < 32 {
                near += 1;
                second += u64::from(picked == &s.next);
            }
        }
    }
    // The share in thousandths, compared in integers: 0.40 to 0.52.
    let share = second * 1000 / near.max(1);
    println!(
        "{second} of {near} border columns take the second site ({share} per mille); {core} core"
    );
    assert!(near > 1000 && core > 1000, "{near} border, {core} core");
    assert!(
        100 * second >= 40 * near && 100 * second <= 52 * near,
        "{second} of {near}: {share} per mille"
    );
}
