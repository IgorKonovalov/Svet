//! The corrupt-bytes batch: seeds 0 to 3, each a 24-tick session whose save and prefab
//! records are damaged 96 times each. Every case is refused with a typed error or runs in
//! bounded steps (`svet_dst::corrupt`); the counts per outcome are pinned, every path being
//! integer and seeded: the save's bytes; its cases refused by the decoder, refused by
//! re-simulation (ticks that descend, a last tick past the session's, a differing boundary,
//! the seqs spent) and re-simulated; the prefab records refused and decoded.
//!
//! Byte damage reaches re-simulation's tick refusals (seed 1 has the hostile last tick) and
//! its differing-log refusal (`ResimError::Differs`) when damaged inputs cause fewer ops to
//! emit than the op log holds; `svet-net`'s `tests/logic.rs` also covers seq-space exhaustion
//! and duplicate boundaries.

use svet_dst::corrupt::{CorruptReading, Damage, run_corrupt};
use svet_world::hash::SplitMix64;

const TICKS: usize = 24;
const CASES: usize = 96;

fn reading(seed: u64) -> CorruptReading {
    let r = run_corrupt(seed, TICKS, CASES).unwrap_or_else(|f| panic!("{f}"));
    assert_eq!(
        r.refused + r.resim_refused.iter().sum::<usize>() + r.resim_ran,
        CASES,
        "{r:?}"
    );
    assert_eq!(r.prefabs_refused + r.prefabs_decoded, CASES, "{r:?}");
    r
}

macro_rules! seeds {
    ($($name:ident = $seed:expr => $want:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let r = reading($seed);
                let got = (
                    r.file_bytes,
                    (r.refused, r.resim_refused, r.resim_ran),
                    [r.prefabs_refused, r.prefabs_decoded],
                );
                assert_eq!(got, $want);
            }
        )*
    };
}

seeds!(
    corrupt_seed_0 = 0 => (76_470, (46, [7, 0, 1, 0], 42), [27, 69]),
    corrupt_seed_1 = 1 => (76_348, (38, [8, 1, 0, 0], 49), [33, 63]),
    corrupt_seed_2 = 2 => (72_468, (60, [7, 0, 1, 0], 28), [24, 72]),
    corrupt_seed_3 = 3 => (46_831, (51, [10, 0, 0, 0], 35), [27, 69]),
);

/// Each kind of damage changes the bytes as its line says, and a cut is always shorter.
#[test]
fn damage_changes_the_bytes_it_names() {
    let bytes: Vec<u8> = (0..40).collect();
    assert_eq!(Damage::Flip { at: 3, bit: 7 }.apply(&bytes)[3], 0x83);
    assert_eq!(Damage::Set { at: 5, to: 9 }.apply(&bytes)[5], 9);
    let maxed = Damage::Max { at: 36, len: 8 }.apply(&bytes);
    assert_eq!(maxed.len(), 40);
    assert_eq!(maxed[35..], [35, 0xff, 0xff, 0xff, 0xff]);
    assert_eq!(Damage::Cut { len: 12 }.apply(&bytes), bytes[..12]);
    let mut rng = SplitMix64(7);
    for _ in 0..1000 {
        let d = Damage::draw(&mut rng, &bytes);
        let bad = d.apply(&bytes);
        match d {
            Damage::Cut { len } => assert!(len < 40 && bad.len() == len),
            Damage::Max { .. } => assert_eq!(bad.len(), 40),
            Damage::Flip { .. } | Damage::Set { .. } => assert_ne!(bad, bytes, "{d}"),
        }
    }
}

/// Sixty-four more seeds of 256 cases each run clean.
#[test]
#[ignore = "soak"]
fn sixty_four_seeds_of_256_cases_pass() {
    for seed in 4..68 {
        let r = run_corrupt(seed, TICKS, 256).unwrap_or_else(|f| panic!("{f}"));
        assert_eq!(
            r.refused + r.resim_refused.iter().sum::<usize>() + r.resim_ran,
            256,
            "{r:?}"
        );
        assert_eq!(r.prefabs_refused + r.prefabs_decoded, 256, "{r:?}");
    }
}

fn sample_vox() -> Vec<u8> {
    use std::collections::BTreeMap;
    use svet_assets::encode;
    use svet_assets::vox::{Node, VoxFile, VoxLayer, VoxModel};
    use svet_world::Rot;

    let mut nodes = BTreeMap::new();
    nodes.insert(
        0,
        Node::Transform {
            child: 1,
            translation: [0, 0, 0],
            rot: Rot::IDENTITY,
        },
    );
    nodes.insert(1, Node::Group { children: vec![2] });
    nodes.insert(
        2,
        Node::Transform {
            child: 3,
            translation: [4, -2, 1],
            rot: Rot::Z90,
        },
    );
    nodes.insert(3, Node::Shape { models: vec![0] });
    let mut file = VoxFile {
        models: vec![VoxModel {
            size: [3, 2, 2],
            voxels: vec![[0, 0, 0, 1], [1, 0, 0, 2], [2, 1, 1, 3]],
        }],
        nodes,
        ..VoxFile::default()
    };
    file.layers.insert(
        0,
        VoxLayer {
            name: "main".into(),
            hidden: false,
        },
    );
    encode(&file)
}

fn sample_hrir() -> Vec<u8> {
    let taps: u32 = 4;
    let dirs: [(f32, f32); 4] = [(0.0, 0.0), (90.0, 0.0), (180.0, 0.0), (-90.0, 0.0)];
    let mut out = Vec::new();
    out.extend_from_slice(b"VXEH");
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&48_000u32.to_le_bytes());
    out.extend_from_slice(&taps.to_le_bytes());
    out.extend_from_slice(&(dirs.len() as u32).to_le_bytes());
    for (az, el) in dirs {
        out.extend_from_slice(&az.to_le_bytes());
        out.extend_from_slice(&el.to_le_bytes());
    }
    for _ in 0..(dirs.len() * 2 * taps as usize) {
        out.extend_from_slice(&0.25f32.to_le_bytes());
    }
    out
}

const SAMPLE_RIG: &str = "\
vox body.vox
rate 30
material 1 rock
part root model 0 pivot 4 0 3 detail 2
part arm model 0 parent root at 0 12 0 pivot 3 0 3 detail 2
body ground radius 4 height 26 step 4
clip walk ticks 40 loop stride 16
key 0 arm rot x 30
key 20 arm rot x -30
";

const SAMPLE_VOXTEXT: &str = "\
color a 9 255 160 32
color b 1 90 90 90
model post at 4 -2 0
layer
.b.
bbb
layer
.a.
...
";

const SAMPLE_MATERIALS: &str = "\
material rock
  color #807870
  roughness 0.8
  hardness 2.0
  acoustic 0.3 0.5 0.7
  payload 42
  flags indestructible
material moss
  albedo 0.2 0.5 0.1
  opacity 1.0
";

/// Plan 0148 Phase 2: `.vox`, `.rig`, `.voxtext`, `MaterialFile`, `Hrtf::load` and
/// `svet_net::Message::decode` handle seeded byte damage with zero panics.
#[test]
fn corrupt_decoders_never_panic() {
    use svet_assets::voxtext::VoxText;
    use svet_assets::{MaterialFile, Rig, SceneOptions, Slot, VoxFile, VoxMap, VoxScene};
    use svet_audio::Hrtf;
    use svet_dst::corrupt::{run_corrupt_bytes, run_corrupt_messages};

    let vox_src = sample_vox();
    let hrir_src = sample_hrir();
    assert!(VoxFile::parse(&vox_src).is_ok());
    assert!(Rig::parse(SAMPLE_RIG).is_ok());
    assert!(VoxText::parse(SAMPLE_VOXTEXT).is_ok());
    assert!(MaterialFile::parse(SAMPLE_MATERIALS).is_ok());
    assert!(Hrtf::load(&hrir_src).is_ok());

    let mut vox_map = VoxMap::new();
    vox_map.set(0, Slot::Skip);
    for i in 1..=255u8 {
        vox_map.set(i, Slot::Material(1));
    }

    for seed in 0..4 {
        let cases = 128;
        let checks = [
            (
                "vox",
                run_corrupt_bytes(seed, 1, ".vox", &[&vox_src], cases, |bad| {
                    Ok(match VoxFile::parse(bad) {
                        Err(_) => false,
                        Ok(f) => {
                            let _ = VoxScene::load(&f, &vox_map, SceneOptions::default());
                            true
                        }
                    })
                }),
            ),
            (
                "rig",
                run_corrupt_bytes(seed, 2, ".rig", &[SAMPLE_RIG.as_bytes()], cases, |bad| {
                    Ok(Rig::parse(&String::from_utf8_lossy(bad)).is_ok())
                }),
            ),
            (
                "voxtext",
                run_corrupt_bytes(
                    seed,
                    3,
                    ".voxtext",
                    &[SAMPLE_VOXTEXT.as_bytes()],
                    cases,
                    |bad| Ok(VoxText::parse(&String::from_utf8_lossy(bad)).is_ok()),
                ),
            ),
            (
                "materials",
                run_corrupt_bytes(
                    seed,
                    4,
                    "MaterialFile",
                    &[SAMPLE_MATERIALS.as_bytes()],
                    cases,
                    |bad| {
                        Ok(match MaterialFile::parse(&String::from_utf8_lossy(bad)) {
                            Err(_) => false,
                            Ok(mf) => {
                                let _ = mf.table();
                                true
                            }
                        })
                    },
                ),
            ),
            (
                "hrtf",
                run_corrupt_bytes(seed, 5, "Hrtf::load", &[&hrir_src], cases, |bad| {
                    Ok(Hrtf::load(bad).is_ok())
                }),
            ),
            ("message", run_corrupt_messages(seed, cases)),
        ];
        for (name, res) in checks {
            let (refused, decoded) = res.unwrap_or_else(|f| panic!("{f}"));
            assert_eq!(refused + decoded, cases, "seed {seed} {name}");
            assert!(refused > 0, "seed {seed} {name} never refused");
        }
    }
}
