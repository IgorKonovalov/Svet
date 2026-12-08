//! The church's structure (Plan 0120 Phase 3), read from the written tiles.

use castle::{EXPLICIT_AIR, STONE, TRIM, Tile};

/// The castle-local indices of the tiles that meet a box, unstaged: a dense copy per tile.
struct Local {
    tiles: Vec<([i32; 3], [i32; 3], Vec<u8>)>,
}

impl Local {
    /// The tiles meeting castle-local `lo..hi` (maximum exclusive), built on 4 threads.
    fn build(lo: [i32; 3], hi: [i32; 3]) -> Self {
        let keep = |t: &Tile| (0..3).all(|k| t.lo[k] < hi[k] && lo[k] < t.lo[k] + t.size[k] as i32);
        let file = castle::castle_vox_tiles_where(4, keep);
        let tiles = file
            .placements()
            .iter()
            .map(|p| {
                let m = &file.models[p.model];
                let lo = p.min_corner(m.size).0;
                let size = m.size.map(|s| s as i32);
                let mut dense = vec![0u8; m.size.iter().map(|&s| s as usize).product()];
                for v in &m.voxels {
                    let [x, y, z] = [0, 1, 2].map(|k| v[k] as usize);
                    dense[x + size[0] as usize * (y + size[1] as usize * z)] = v[3];
                }
                (lo, size, dense)
            })
            .collect();
        Self { tiles }
    }

    /// The index at castle-local `p`: 0 outside every built tile.
    fn at(&self, p: [i32; 3]) -> u8 {
        for (lo, size, dense) in &self.tiles {
            let l = [0, 1, 2].map(|k| p[k] - lo[k]);
            if (0..3).all(|k| (0..size[k]).contains(&l[k])) {
                let [x, y, z] = l.map(|c| c as usize);
                return dense[x + size[0] as usize * (y + size[1] as usize * z)];
            }
        }
        0
    }
}

/// Done-when 1: at every column of the nave's floor the voxels from the floor to one under
/// the vault rule's height are air, and the vault's voxel there is stone or trim.
#[test]
fn the_nave_is_clear_to_its_vault() {
    let (lo, hi) = (castle::NAVE_LO, castle::NAVE_HI);
    let local = Local::build([lo[0], lo[1], 0], [hi[0], hi[1], castle::SPRING + 60]);
    for v in lo[1]..hi[1] {
        for u in lo[0]..hi[0] {
            let low = castle::vault_underside(u, v);
            assert!(low > castle::SPRING - 10, "({u}, {v}): the vault at {low}");
            for w in 0..low {
                assert_eq!(local.at([u, v, w]), 0, "({u}, {v}, {w}) under the vault");
            }
            let top = local.at([u, v, low]);
            assert!(top == STONE || top == TRIM, "({u}, {v}, {low}): {top}");
        }
    }
}

/// Done-when 2: on both nave walls' plane (4 voxels into the 8-voxel wall), over the nave's
/// four bays, the arcade band is more than half open, the triforium's between a quarter and a
/// half, the clerestory's more than a third, and the courses between them are solid. The
/// open cells are pinned from the rules: per wall, of 160 x 100 arcade cells 11 872 are open
/// (pointed arches 32 wide between 8-voxel piers), of 160 x 30 triforium cells 2 176 (four
/// arches 6 wide and 24 tall a bay), of 160 x 70 clerestory cells 5 640 (a lancet 24 wide
/// and 70 tall a bay less its 2-voxel mullion; the glass is in the wall's outer 2 voxels).
#[test]
fn the_elevation_has_three_stories() {
    let (lo, hi) = (castle::NAVE_LO, castle::NAVE_HI);
    let planes = [lo[1] - 4, hi[1] + 3];
    let local = Local::build(
        [lo[0], planes[0], 0],
        [hi[0], planes[1] + 1, castle::SPRING],
    );
    let [tri, tri_top] = castle::TRIFORIUM;
    let [cle, cle_top] = castle::CLERESTORY;
    for v in planes {
        let open = |ws: std::ops::Range<i32>| -> (usize, usize) {
            let mut n = 0;
            let mut area = 0;
            for w in ws {
                for u in lo[0]..hi[0] {
                    area += 1;
                    n += usize::from(local.at([u, v, w]) == 0);
                }
            }
            (n, area)
        };
        let (arcade, a_area) = open(0..castle::ARCADE);
        let (triforium, t_area) = open(tri..tri_top);
        let (clerestory, c_area) = open(cle..cle_top);
        println!(
            "plane v {v}: arcade {arcade}/{a_area}, triforium {triforium}/{t_area}, clerestory {clerestory}/{c_area}"
        );
        assert!(2 * arcade > a_area, "the arcade at v {v}");
        assert!(
            4 * triforium >= t_area && 2 * triforium < t_area,
            "the triforium at v {v}"
        );
        assert!(3 * clerestory > c_area, "the clerestory at v {v}");
        assert_eq!(
            [arcade, triforium, clerestory],
            [11_872, 2_176, 5_640],
            "v {v}"
        );
        for course in [castle::ARCADE..tri, tri_top..cle, cle_top..castle::SPRING] {
            assert_eq!(open(course.clone()).0, 0, "the course {course:?} at v {v}");
        }
    }
}

/// Done-when 3: every voxel of the church's box over the floor is joined, face to face
/// through solid voxels, to the castle's ground under the floor: the flying buttresses, the
/// pinnacles, the bosses and the lantern's roof hang from something. About 3 s (the castle
/// crate builds at opt-level 2), so in the quick tier.
#[test]
fn no_church_voxel_floats() {
    let (lo, hi) = (castle::CHURCH_LO, castle::CHURCH_HI);
    let lo = [lo[0], lo[1], castle::BOX_LO[2]];
    // The fortress's stair house (its roof's eaves ring at w 40 meets its wall only at an edge)
    // stands in the church's box; its voxels are not the church's and are not counted.
    let [su, sv] = castle::STAIR;
    let stair = |p: [i32; 3]| (p[0] - su).abs() <= 35 && (p[1] - sv).abs() <= 35;
    let local = Local::build(lo, hi);
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k]) as usize);
    let idx = |p: [usize; 3]| p[0] + size[0] * (p[1] + size[1] * p[2]);
    let mut solid = vec![false; size.iter().product()];
    for z in 0..size[2] {
        for y in 0..size[1] {
            for x in 0..size[0] {
                let i = local.at([lo[0] + x as i32, lo[1] + y as i32, lo[2] + z as i32]);
                solid[idx([x, y, z])] = i != 0 && i != EXPLICIT_AIR;
            }
        }
    }
    let mut seen = vec![false; solid.len()];
    let mut stack = Vec::new();
    let floor = (-lo[2]) as usize;
    for z in 0..floor {
        for y in 0..size[1] {
            for x in 0..size[0] {
                let i = idx([x, y, z]);
                if solid[i] {
                    seen[i] = true;
                    stack.push([x, y, z]);
                }
            }
        }
    }
    while let Some(p) = stack.pop() {
        for (k, d) in [(0, -1), (0, 1), (1, -1), (1, 1), (2, -1), (2, 1)] {
            let c = p[k] as i64 + d;
            if c < 0 || c >= size[k] as i64 {
                continue;
            }
            let mut q = p;
            q[k] = c as usize;
            let i = idx(q);
            if solid[i] && !seen[i] {
                seen[i] = true;
                stack.push(q);
            }
        }
    }
    let floating: Vec<[i32; 3]> = (0..solid.len())
        .filter(|&i| solid[i] && !seen[i])
        .map(|i| {
            let (x, y, z) = (i % size[0], i / size[0] % size[1], i / size[0] / size[1]);
            [lo[0] + x as i32, lo[1] + y as i32, lo[2] + z as i32]
        })
        .filter(|&p| !stair(p))
        .take(8)
        .collect();
    assert!(
        floating.is_empty(),
        "floating church voxels, the first: {floating:?}"
    );
}
