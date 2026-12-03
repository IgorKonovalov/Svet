use super::*;

/// The dig's box.
const BOX: [[[i32; 3]; 2]; 1] = [[[8, 8, 24], [23, 23, 31]]];

/// Ground opaque under z = 32 in chunk [0, 0, 0], dug over x and y in 8..24, z in 24..32
/// (bricks [1..=2, 1..=2, 3]); with `roof`, an opaque layer at z = 33 over everything.
fn dug(roof: bool) -> Opaque<'static> {
    Opaque::from_bricks([-3, -3, -3], [10, 10, 10], move |g| {
        let mut m = [0u64; 8];
        for z in 0..8 {
            for y in 0..8 {
                for x in 0..8 {
                    let v = [g[0] * 8 + x, g[1] * 8 + y, g[2] * 8 + z];
                    let hole = (8..24).contains(&v[0])
                        && (8..24).contains(&v[1])
                        && (24..32).contains(&v[2]);
                    if (v[2] < 32 && !hole) || (roof && v[2] == 33) {
                        m[z as usize] |= 1 << (x + 8 * y);
                    }
                }
            }
        }
        m
    })
}

/// Chunk [0, 0, 0]'s block before the dig: the surface bricks `slots` each one record of
/// up visibility 0.9, sides 0.8 and a baked key, and a summary of up 0.9.
fn surface(slots: &[[i32; 3]]) -> BTreeMap<[i32; 3], Vec<u32>> {
    let faces = ChunkFaces {
        bricks: slots
            .iter()
            .map(|b| (brick_slot(*b) as u16, vec![]))
            .collect(),
        glass: vec![],
    };
    let (mut block, words) = super::super::summary::layout(&faces, BRICK_WORDS);
    block.resize(words as usize, 0);
    let rec = |r: &mut [u32]| {
        r[6] = 1 | 0x3F << 16;
        r[VIS_WORD..VIS_WORD + 2]
            .copy_from_slice(&visibility_words([0.8, 0.8, 0.8, 0.8, 0.0, 0.9]));
        r[KEY_WORD] = u32::MAX;
        r[KEY_WORD + 1] = KEY_BAKED | 0xFFFF;
    };
    for b in slots {
        let run = (block[brick_slot(*b)] >> 11) as usize;
        rec(&mut block[run - BRICK_WORDS..run]);
    }
    let at = SUMMARY_AT as usize;
    rec(&mut block[at..at + BRICK_WORDS]);
    BTreeMap::from([([0, 0, 0], block)])
}

/// The floor's up face at voxel [16, 16, 23] (brick [2, 2, 2], voxel [0, 0, 7]), a wall's
/// +x face at voxel [7, 16, 28] (brick [0, 2, 3], voxel [7, 0, 4]), and the ground's up face
/// at voxel [3, 16, 31] beside the hole in the wall's brick, which the dig did not make.
fn faces() -> (ChunkFaces, [u16; 2]) {
    let (floor, wall) = (brick_slot([2, 2, 2]) as u16, brick_slot([0, 2, 3]) as u16);
    let mut bricks = vec![
        (floor, vec![(64 * 7) << 3 | 5]),
        (wall, vec![(7 + 64 * 4) << 3 | 1, (3 + 64 * 7) << 3 | 5]),
    ];
    bricks.sort_unstable();
    (
        ChunkFaces {
            bricks,
            glass: vec![],
        },
        [floor, wall],
    )
}

fn held_of(held: &[(u16, Vec<Option<[f32; 6]>>)], slot: u16) -> [f32; 6] {
    held.iter().find(|(s, _)| *s == slot).expect("the brick").1[0].expect("a value")
}

#[test]
fn a_dug_brick_holds_its_removed_surface_times_its_openness() {
    let words = surface(&[[2, 2, 3], [0, 2, 3]]);
    let (faces, [floor, wall]) = faces();
    let touched = [floor, wall];
    let held = held_visibilities(
        &mut dug(false),
        &words,
        &BOX,
        [0, 0, 0],
        &faces,
        &touched,
        8,
        DigEstimate::Surface,
        None,
    );
    let up = held_of(&held, floor)[5];
    let side = held_of(&held, wall)[1];
    // The floor's up: above the floor and at most the removed surface's 0.9.
    assert!(up > HELD_FLOOR && up <= 0.9, "floor up {up}");
    // A wall's sideways direction: less than the floor's up.
    assert!(side < up, "wall +x {side} against the floor's up {up}");
    // The ground beside the hole in a dug brick, a face the dig did not make: its record's.
    let ground = held_of(&held, wall)[5];
    assert!(
        (ground - (0.9f32 * 255.0).round() / 255.0).abs() < 1e-6,
        "the ground's up {ground}"
    );
    // Under a roof one voxel above the ground, the floor holds the floor value.
    let roofed = held_visibilities(
        &mut dug(true),
        &words,
        &BOX,
        [0, 0, 0],
        &faces,
        &touched,
        8,
        DigEstimate::Surface,
        None,
    );
    assert_eq!(held_of(&roofed, floor)[5], HELD_FLOOR);
    // A kept brick the box touches holds the estimate, not its old record, and its key
    // words go; the held record is not stale.
    let mut block = words[&[0, 0, 0]].clone();
    apply_held(&mut block, &held, BRICK_WORDS);
    let run = (block[usize::from(wall)] >> 11) as usize;
    let r = &block[run - BRICK_WORDS..run];
    let got = record_visibility(r, 1).expect("a visibility");
    assert!(
        (got - side).abs() <= 0.5 / 255.0 + 1e-6,
        "kept brick +x {got} against {side}"
    );
    assert!(
        (got - 0.8).abs() > 1.0 / 255.0,
        "the old record's 0.8 is replaced"
    );
    assert_eq!(r[KEY_WORD + 1] & KEY_BAKED, 0);
    assert!(!record_sky_stale(r));
}

/// Under `Depth` no floor: a floor face at the centre of a shaft 10 voxels wide (x and y in
/// 11..21) and 40 deep (z in 24..64, the ground's top at 64), base 0.9 (its own record and
/// the summary), sees every ray close inside the near reach (the inner ring runs 6.5
/// voxels sideways in 16, the wall is at most 5.5 away): it holds `HELD_FLOOR` under
/// `Surface` and exactly 0 under `Depth`, and so does every direction it fills.
#[test]
fn a_shaft_floor_holds_the_floor_under_surface_and_zero_under_depth() {
    const SHAFT: [[[i32; 3]; 2]; 1] = [[[11, 11, 24], [20, 20, 63]]];
    let shaft = || {
        Opaque::from_bricks([-3, -3, -3], [10, 10, 10], |g| {
            let mut m = [0u64; 8];
            for z in 0..8 {
                for y in 0..8 {
                    for x in 0..8 {
                        let v = [g[0] * 8 + x, g[1] * 8 + y, g[2] * 8 + z];
                        let hole = (11..21).contains(&v[0])
                            && (11..21).contains(&v[1])
                            && (24..64).contains(&v[2]);
                        if v[2] < 64 && !hole {
                            m[z as usize] |= 1 << (x + 8 * y);
                        }
                    }
                }
            }
            m
        })
    };
    let words = surface(&[[2, 2, 2]]);
    let (faces, [floor, _]) = faces();
    let held = |estimate| {
        held_visibilities(
            &mut shaft(),
            &words,
            &SHAFT,
            [0, 0, 0],
            &faces,
            &[floor],
            8,
            estimate,
            None,
        )
    };
    let surface = held_of(&held(DigEstimate::Surface), floor);
    let depth = held_of(&held(DigEstimate::Depth), floor);
    assert_eq!(surface, [HELD_FLOOR; 6], "under surface");
    assert_eq!(depth, [0.0; 6], "under depth");
}

/// Under `Depth` a ray is open only where it rises to its base's height: a floor face at
/// voxel [16, 16, z] of a pit 20 voxels wide (x and y in 6..26) under an open sky, the
/// ground's top at 64 (chunk [0, 0, 0]'s top), its base the summary's 0.9 (no record in
/// the pit's column). 40 voxels down (z 23) it holds more than 0.4 under `Surface` (the
/// near rays clear 16 voxels) and exactly 0 under `Depth` (a ray 24 degrees off the
/// vertical runs 17.9 voxels sideways in 40, the wall is at most 10.5 away); 8 voxels down
/// (z 55) it holds more than 0 under `Depth`.
#[test]
fn a_pit_floor_is_open_under_depth_only_where_its_rays_reach_the_summarys_height() {
    let pit = |deep: i32| {
        Opaque::from_bricks([-3, -3, -3], [10, 10, 10], move |g| {
            let mut m = [0u64; 8];
            for z in 0..8 {
                for y in 0..8 {
                    for x in 0..8 {
                        let v = [g[0] * 8 + x, g[1] * 8 + y, g[2] * 8 + z];
                        let hole = (6..26).contains(&v[0])
                            && (6..26).contains(&v[1])
                            && (64 - deep..64).contains(&v[2]);
                        if v[2] < 64 && !hole {
                            m[z as usize] |= 1 << (x + 8 * y);
                        }
                    }
                }
            }
            m
        })
    };
    let words = surface(&[[0, 0, 7]]);
    let held = |deep: i32, estimate| {
        let floor = brick_slot([2, 2, (63 - deep) / 8]) as u16;
        let faces = ChunkFaces {
            bricks: vec![(floor, vec![((64 * ((63 - deep) % 8)) << 3 | 5) as _])],
            glass: vec![],
        };
        let boxes = [[[6, 6, 64 - deep], [25, 25, 63]]];
        held_of(
            &held_visibilities(
                &mut pit(deep),
                &words,
                &boxes,
                [0, 0, 0],
                &faces,
                &[floor],
                8,
                estimate,
                None,
            ),
            floor,
        )[5]
    };
    let surface40 = held(40, DigEstimate::Surface);
    assert!(surface40 > 0.4, "40 down under surface {surface40}");
    assert_eq!(held(40, DigEstimate::Depth), 0.0, "40 down under depth");
    let depth8 = held(8, DigEstimate::Depth);
    assert!(depth8 > 0.0, "8 down under depth {depth8}");
}

/// The depth form: the share up to one ray in twelve, its root from two, `s^0.75` at 1/8,
/// 0 at 0, and never falling over the shares a direction's mean over 8 faces of 12 rays
/// takes (k/96).
#[test]
fn the_depth_form_slides_from_the_share_to_its_root_between_one_and_two_rays_in_twelve() {
    let near = |s: f32, want: f32| {
        let got = depth_form(s);
        assert!(
            (got - want).abs() < 5e-4,
            "depth_form({s}) {got}, want {want}"
        );
    };
    near(1.0 / 12.0, 1.0 / 12.0);
    near(1.0 / 8.0, 0.210);
    near(1.0 / 6.0, 0.408);
    near(1.0 / 3.0, 0.577);
    assert_eq!(depth_form(0.0), 0.0);
    let mut last = 0.0;
    for k in 0..=96 {
        let v = depth_form(k as f32 / 96.0);
        assert!(v >= last, "falls at {k}/96: {v} after {last}");
        last = v;
    }
    assert_eq!(depth_form(1.0), 1.0);
}

/// The byte a value takes in the record (`visibility_words`' rounding).
fn byte(v: f32) -> u32 {
    visibility_words([v; 6])[0] & 0xFF
}

/// Under `Depth` a held value under one byte holds 0 and one of 1.10 bytes holds one byte;
/// under `Surface` 0.54 and 0.84 of a byte round as every record does.
#[test]
fn a_held_value_under_one_byte_holds_zero_under_depth() {
    for b in [0.54f32, 0.69, 0.84] {
        let v = b / 255.0;
        assert_eq!(written(v, DigEstimate::Depth), 0.0, "{b} of a byte");
        assert_eq!(byte(written(v, DigEstimate::Depth)), 0, "{b} of a byte");
    }
    assert_eq!(byte(written(1.10 / 255.0, DigEstimate::Depth)), 1);
    assert_eq!(byte(written(0.54 / 255.0, DigEstimate::Surface)), 1);
    assert_eq!(byte(written(0.84 / 255.0, DigEstimate::Surface)), 1);
}

/// A cell's up direction of 24 faces the dig did not make (x in 21..24 at z 23, outside the
/// box dilated by one), its old record at 2 bytes, beside 38 dig faces (x in 16..21) under
/// a roof one voxel over them, so every ray closes: under `Depth` the dig faces hold 0 and
/// the mean is 48 / 62 of a byte, which holds 0 in all six values; under `Surface` the dig
/// faces hold `HELD_FLOOR` and the cell more than 0.
#[test]
fn kept_faces_under_one_byte_beside_closed_dig_faces_hold_zero_under_depth() {
    // Opaque but the layer z = 24 (the faces' empty voxels).
    let pocket = || {
        Opaque::from_bricks([-3, -3, -3], [10, 10, 10], |g| {
            let mut m = [0u64; 8];
            for (z, w) in m.iter_mut().enumerate() {
                if g[2] * 8 + z as i32 != 24 {
                    *w = u64::MAX;
                }
            }
            m
        })
    };
    let slot = brick_slot([2, 2, 2]);
    let mut words = surface(&[[2, 2, 2]]);
    let block = words.get_mut(&[0, 0, 0]).expect("the block");
    let run = (block[slot] >> 11) as usize;
    block[run - BRICK_WORDS + VIS_WORD..run - BRICK_WORDS + VIS_WORD + 2]
        .copy_from_slice(&visibility_words([2.0 / 255.0; 6]));
    // Up faces at z 23 (brick voxel z 7): 38 dig faces at x 16..21, then 24 kept at 21..24.
    let up = |x: i32, y: i32| ((((x - 16) + 8 * (y - 16) + 64 * 7) << 3) | 5) as u16;
    let mut keys: Vec<u16> = (16..21)
        .flat_map(|x| (16..24).map(move |y| up(x, y)))
        .take(38)
        .collect();
    keys.extend((21..24).flat_map(|x| (16..24).map(move |y| up(x, y))));
    assert_eq!(keys.len(), 62);
    let faces = ChunkFaces {
        bricks: vec![(slot as u16, keys)],
        glass: vec![],
    };
    let boxes = [[[16, 16, 24], [19, 23, 24]]];
    let held = |estimate| {
        held_of(
            &held_visibilities(
                &mut pocket(),
                &words,
                &boxes,
                [0, 0, 0],
                &faces,
                &[slot as u16],
                8,
                estimate,
                None,
            ),
            slot as u16,
        )
    };
    assert_eq!(held(DigEstimate::Depth), [0.0; 6], "under depth");
    let surface = held(DigEstimate::Surface)[5];
    assert!(surface > 0.0, "under surface {surface}");
}

/// Under `Depth` a direction with a kept face its old record holds no sky value for takes
/// no held value. The rig of the test above with one dig `+x` face added at voxel
/// [16, 16, 23]: (a) the old record lacks the up direction (its mask bit clear, `VIS_BAKED`
/// set): up holds NaN, `apply_held` leaves its bit out of the mask (no visibility, no stored
/// value), `+x` is held; (b) the old record holds up's stored value and no sky byte (every
/// mask bit, `VIS_BAKED` clear): the cell takes no held record. Under `Surface` both cells
/// are held in six directions.
#[test]
fn a_kept_face_with_no_sky_value_takes_no_held_value_under_depth() {
    let pocket = || {
        Opaque::from_bricks([-3, -3, -3], [10, 10, 10], |g| {
            let mut m = [0u64; 8];
            for (z, w) in m.iter_mut().enumerate() {
                if g[2] * 8 + z as i32 != 24 {
                    *w = u64::MAX;
                }
            }
            m
        })
    };
    let slot = brick_slot([2, 2, 2]);
    let up = |x: i32, y: i32| ((((x - 16) + 8 * (y - 16) + 64 * 7) << 3) | 5) as u16;
    let mut keys: Vec<u16> = (16..24)
        .flat_map(|x| (16..24).map(move |y| up(x, y)))
        .collect();
    keys.push((64 * 7) << 3 | 1);
    keys.sort_unstable();
    let faces = ChunkFaces {
        bricks: vec![(slot as u16, keys)],
        glass: vec![],
    };
    let boxes = [[[16, 16, 24], [19, 23, 24]]];
    let with = |edit: &dyn Fn(&mut [u32])| {
        let mut words = surface(&[[2, 2, 2]]);
        let block = words.get_mut(&[0, 0, 0]).expect("the block");
        let run = (block[slot] >> 11) as usize;
        edit(&mut block[run - BRICK_WORDS..run]);
        words
    };
    let held = |words: &BTreeMap<[i32; 3], Vec<u32>>, estimate| {
        held_visibilities(
            &mut pocket(),
            words,
            &boxes,
            [0, 0, 0],
            &faces,
            &[slot as u16],
            8,
            estimate,
            None,
        )
    };
    // (a) no up direction in the old record.
    let no_up = with(&|r| r[6] &= !(1 << (16 + 5)));
    let got = held(&no_up, DigEstimate::Depth);
    let v = held_of(&got, slot as u16);
    assert!(v[5].is_nan(), "up takes no held value: {v:?}");
    assert!(!v[1].is_nan(), "+x is held: {v:?}");
    let mut block = no_up[&[0, 0, 0]].clone();
    apply_held(&mut block, &got, BRICK_WORDS);
    let run = (block[slot] >> 11) as usize;
    let r = &block[run - BRICK_WORDS..run];
    assert_eq!((r[6] >> 16) & 0x3F, 0x1F, "the mask lacks up");
    assert_eq!(record_visibility(r, 5), None);
    assert!(record_visibility(r, 1).is_some());
    assert_eq!(
        held_of(&held(&no_up, DigEstimate::Surface), slot as u16).map(f32::is_nan),
        [false; 6]
    );
    // (b) up's stored value, no sky byte.
    let no_sky = with(&|r| r[VIS_WORD + 1] &= !VIS_BAKED);
    let got = held(&no_sky, DigEstimate::Depth);
    assert_eq!(got[0].1[0], None, "no held record");
    assert!(held(&no_sky, DigEstimate::Surface)[0].1[0].is_some());
}

#[test]
fn the_held_record_is_replaced_by_the_jobs_at_the_landing() {
    let words = surface(&[[2, 2, 3], [0, 2, 3]]);
    let (faces, [floor, wall]) = faces();
    let held = held_visibilities(
        &mut dug(false),
        &words,
        &BOX,
        [0, 0, 0],
        &faces,
        &[floor, wall],
        8,
        DigEstimate::Surface,
        None,
    );
    let mut from = words[&[0, 0, 0]].clone();
    apply_held(&mut from, &held, BRICK_WORDS);
    let mut job = words[&[0, 0, 0]].clone();
    let run = (job[usize::from(wall)] >> 11) as usize;
    job[run - BRICK_WORDS + VIS_WORD..run - BRICK_WORDS + VIS_WORD + 2]
        .copy_from_slice(&visibility_words([0.3; 6]));
    let mut shown = Vec::new();
    super::super::summary::fade_mix(&mut shown, &from, &job, 1.0, BRICK_WORDS, true);
    assert_eq!(shown, job);
}
