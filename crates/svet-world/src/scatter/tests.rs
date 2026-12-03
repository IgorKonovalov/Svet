use super::*;
use crate::hash::Fnv1a;

/// Every column a candidate at full density, ground at z 0.
fn full(_layer: u8, _xy: [i32; 2]) -> Option<(i32, u16)> {
    Some((0, u16::MAX))
}

/// Every passing candidate of `layer` with its column in `lo..hi`, brute force over the cells.
fn passing_in<P: PlantSurface>(
    s: &Scatter<P>,
    layer: u8,
    lo: [i32; 2],
    hi: [i32; 2],
) -> Vec<Candidate> {
    let log2 = u32::from(s.layers()[usize::from(layer)].cell_log2);
    let mut out = Vec::new();
    for cy in (lo[1] >> log2)..=((hi[1] - 1) >> log2) {
        for cx in (lo[0] >> log2)..=((hi[0] - 1) >> log2) {
            if let Some(c) = s.candidate(layer, [cx, cy])
                && (0..2).all(|k| (lo[k]..hi[k]).contains(&c.xy[k]))
            {
                out.push(c);
            }
        }
    }
    out
}

fn survivors_in<P: PlantSurface>(
    s: &Scatter<P>,
    layer: u8,
    lo: [i32; 2],
    hi: [i32; 2],
) -> Vec<Candidate> {
    let mut out = Vec::new();
    s.survivors(layer, lo, hi, &mut ScatterMemo::default(), &mut out);
    out
}

/// Over a 1024 x 1024-voxel square at full density, radius 60 and cell 32: no two survivors
/// are closer than 60 voxels, and the survivors are exactly the brute-force rule's: a passing
/// candidate is dropped exactly when a passing candidate of higher priority lies within 60.
#[test]
fn survivors_are_spaced() {
    let layer = ScatterLayer {
        cell_log2: 5,
        radius: 60,
        cross: vec![],
    };
    let s = Scatter::new(7, vec![layer], full).expect("valid layers");
    let (lo, hi) = ([-512, -512], [512, 512]);
    let got = survivors_in(&s, 0, lo, hi);
    assert!(got.len() > 60, "{} survivors", got.len());
    for (i, a) in got.iter().enumerate() {
        for b in &got[i + 1..] {
            assert!(a.dist2(b) >= 3600, "{a:?} and {b:?} closer than 60");
        }
    }
    // The brute-force rule over every passing candidate within the square grown by the radius.
    let wide = passing_in(&s, 0, lo.map(|v| v - 60), hi.map(|v| v + 60));
    let inside = passing_in(&s, 0, lo, hi);
    let mut want = Vec::new();
    for c in &inside {
        let beaten = wide
            .iter()
            .any(|o| o.cell != c.cell && o.dist2(c) < 3600 && o.beats(c));
        if !beaten {
            want.push(*c);
        }
    }
    assert_eq!(got, want);
    assert!(inside.len() > got.len(), "the rule dropped some candidates");
}

/// A tree layer (cell 32, radius 60) and a shrub layer (cell 16, radius 12) at cross radius
/// 20: no shrub survivor lies within 20 voxels of a tree survivor, and without the cross
/// radius some would.
#[test]
fn the_cross_radius_keeps_layers_apart() {
    let layers = |cross: Vec<(u8, u16)>| {
        vec![
            ScatterLayer {
                cell_log2: 5,
                radius: 60,
                cross: vec![],
            },
            ScatterLayer {
                cell_log2: 4,
                radius: 12,
                cross,
            },
        ]
    };
    let (lo, hi) = ([0, 0], [1024, 1024]);
    let s = Scatter::new(3, layers(vec![(0, 20)]), full).expect("valid layers");
    let trees = survivors_in(&s, 0, [-20, -20], [1044, 1044]);
    let shrubs = survivors_in(&s, 1, lo, hi);
    assert!(shrubs.len() > 500, "{} shrubs", shrubs.len());
    let near = |list: &[Candidate]| {
        list.iter()
            .filter(|c| trees.iter().any(|t| t.dist2(c) < 400))
            .count()
    };
    assert_eq!(near(&shrubs), 0);
    let free = Scatter::new(3, layers(vec![]), full).expect("valid layers");
    assert!(
        near(&survivors_in(&free, 1, lo, hi)) > 0,
        "the cross radius bites"
    );
}

/// A cross radius may only name an earlier layer.
#[test]
fn a_cross_radius_names_an_earlier_layer() {
    let l = |cross| ScatterLayer {
        cell_log2: 4,
        radius: 8,
        cross,
    };
    assert_eq!(
        Scatter::new(0, vec![l(vec![(0, 4)])], full).err(),
        Some(ScatterError::CrossNotEarlier { layer: 0, other: 0 })
    );
    assert!(Scatter::new(0, vec![l(vec![]), l(vec![(0, 4)])], full).is_ok());
}

/// The survivors of a box are the survivors of the whole that lie in it, whatever the box.
#[test]
fn a_box_sees_the_whole_scatters_survivors() {
    let layer = ScatterLayer {
        cell_log2: 5,
        radius: 45,
        cross: vec![],
    };
    let s = Scatter::new(11, vec![layer], full).expect("valid layers");
    let whole = survivors_in(&s, 0, [0, 0], [512, 512]);
    for (lo, hi) in [
        ([0, 0], [64, 64]),
        ([100, 37], [300, 41]),
        ([448, 448], [512, 512]),
    ] {
        let part: Vec<_> = whole
            .iter()
            .filter(|c| (0..2).all(|k| (lo[k]..hi[k]).contains(&c.xy[k])))
            .copied()
            .collect();
        assert_eq!(survivors_in(&s, 0, lo, hi), part, "box {lo:?}..{hi:?}");
    }
}

/// A fixed seed, two layers and a fixed surface give a pinned hash of the survivor list over
/// 1024 x 1024 voxels (the cross-platform vector).
#[test]
fn scatter_vector() {
    let surface = |layer: u8, xy: [i32; 2]| -> Option<(i32, u16)> {
        let [x, y] = xy;
        if (x + 2 * y).rem_euclid(97) < 5 {
            return None;
        }
        let z = (x * 3 + y * 5).rem_euclid(17) + 100;
        let d = ((((x ^ y) & 0xFF) as u16) << 8) | (u16::from(layer) * 0x40);
        Some((z, d))
    };
    let layers = vec![
        ScatterLayer {
            cell_log2: 5,
            radius: 50,
            cross: vec![],
        },
        ScatterLayer {
            cell_log2: 4,
            radius: 14,
            cross: vec![(0, 18)],
        },
    ];
    let s = Scatter::new(0x0116_0001, layers, surface).expect("valid layers");
    let mut h = Fnv1a::default();
    let mut counts = [0usize; 2];
    for layer in 0..2u8 {
        for c in survivors_in(&s, layer, [-512, -512], [512, 512]) {
            counts[usize::from(layer)] += 1;
            for v in [c.cell[0], c.cell[1], c.xy[0], c.xy[1], c.z] {
                h.write(&v.to_le_bytes());
            }
            h.write(&c.priority.to_le_bytes());
            h.write(&c.pick.to_le_bytes());
        }
    }
    assert_eq!((counts, h.finish()), ([130, 1140], 0x7695_839e_33bc_75c8));
}
