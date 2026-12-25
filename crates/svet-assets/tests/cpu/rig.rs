//! The `.rig` file: the sample rig built against a three-node `.vox`, the degree table, errors
//! with their lines, the canonical round trip and seeded garbage.

use svet_assets::{
    PaletteRows, Rig, RigError, Slot, VoxFile, VoxMap, VoxModel, VoxText, encode, rig::RigBody,
};
use svet_entity::{EntitySet, Quat, sample};
use svet_world::hash::Fnv1a;
use svet_world::{AIR, Fixed3, Material, MaterialId, MaterialTable};

const SAMPLE: &str = "\
# illustrative
vox walker.vox
rate 30                              # ticks per second, for viewers
material 9 glow_amber                # palette index -> a material name
part torso node torso pivot 4 0 3 detail 2
part head  node head  parent torso at 0 12 0  pivot 3 0 3 detail 2
part leg_l node leg   parent torso at -2 0 0  pivot 1.5 8 1.5 detail 2
body ground radius 4 height 26 step 4
clip walk ticks 40 loop stride 16
key 0  leg_l rot x 30
key 20 leg_l rot x -30
key 40 leg_l rot x 30
";

const GLOW: MaterialId = 7;

/// The `material` lines' map alone: no palette rows, every other index undecided.
fn no_palette(_: &VoxFile, explicit: &VoxMap) -> VoxMap {
    explicit.clone()
}

fn lookup(name: &str) -> Option<MaterialId> {
    (name == "glow_amber").then_some(GLOW)
}

/// A solid block of palette index 9, as voxtext rows.
fn block(name: &str, size: [usize; 3]) -> String {
    let mut s = format!("model {name}\n");
    for _ in 0..size[2] {
        s.push_str("layer\n");
        for _ in 0..size[1] {
            s.push_str(&"g".repeat(size[0]));
            s.push('\n');
        }
    }
    s
}

/// Three named nodes: torso 8 x 12 x 6, head 6 x 6 x 6, leg 3 x 8 x 3, all palette index 9.
fn three_node_vox() -> VoxFile {
    let text = format!(
        "color g 9 255 160 32\n{}{}{}",
        block("torso", [8, 12, 6]),
        block("head", [6, 6, 6]),
        block("leg", [3, 8, 3])
    );
    let vt = VoxText::parse(&text).unwrap();
    VoxFile::parse(&encode(&vt.to_vox_file())).unwrap()
}

fn within_one(got: Quat, want: [i16; 4]) {
    for k in 0..4 {
        assert!(
            (i32::from(got.0[k]) - i32::from(want[k])).abs() <= 1,
            "{got:?}, want {want:?} within 1"
        );
    }
}

#[test]
fn the_sample_rig_builds_its_model_and_clips() {
    let rig = Rig::parse(SAMPLE).unwrap();
    assert_eq!((rig.vox.as_str(), rig.rate), ("walker.vox", 30));
    let built = rig
        .build_mapped(&three_node_vox(), &lookup, &mut no_palette)
        .unwrap();
    let parts = built.model.parts();
    assert_eq!(parts.len(), 3);
    assert_eq!(built.part_names, ["torso", "head", "leg_l"]);
    assert_eq!(parts[0].parent, None);
    assert_eq!(parts[1].parent, Some(0), "head hangs from torso");
    assert_eq!(parts[2].parent, Some(0));
    assert_eq!(parts[2].pivot, [384, 2048, 384]);
    assert_eq!(parts[0].pivot, [1024, 0, 768]);
    assert!(parts.iter().all(|p| p.detail == 2));
    assert_eq!(parts[0].volume.size(), [8, 12, 6]);
    assert_eq!(parts[2].volume.size(), [3, 8, 3]);
    // Palette index 9 is the material the lookup gives for glow_amber.
    assert_eq!(parts[1].volume.get([0, 0, 0]), Some(GLOW));
    assert_eq!(parts[2].volume.get([2, 7, 2]), Some(GLOW));
    // The rest layout in 1/256 world voxel: model voxels at the parent's detail 2.
    assert_eq!(built.rest.parts[0].t, [0; 3]);
    assert_eq!(built.rest.parts[1].t, [0, 12 * 128, 0]);
    assert_eq!(built.rest.parts[2].t, [-2 * 128, 0, 0]);
    assert_eq!(built.clips.len(), 1);
    let (name, clip) = &built.clips[0];
    assert_eq!(name, "walk");
    assert_eq!((clip.length(), clip.looped()), (40, true));
    assert_eq!(clip.tracks().len(), 1);
    let track = &clip.tracks()[0];
    assert_eq!(track.part, 2);
    assert_eq!(
        track.keys.iter().map(|k| k.tick).collect::<Vec<_>>(),
        [0, 20, 40]
    );
    within_one(track.keys[1].q, [15826, -4240, 0, 0]);
    // Sampled with the rest pose: the leg keeps its rest place and swings through zero.
    let mid = sample(&built.model, &built.rest, clip, 10);
    assert_eq!(mid.parts[2].t, [-256, 0, 0]);
    within_one(mid.parts[2].q, [16384, 0, 0, 0]);
    assert_eq!(mid.parts[1], built.rest.parts[1]);
    assert!(rig.warnings().is_empty(), "{:?}", rig.warnings());
}

#[test]
fn thirty_degrees_about_x_is_the_table_value() {
    let rig =
        Rig::parse("vox a.vox\npart p model 0 pivot 0 0 0\nclip c ticks 1\nkey 0 p rot x 30\n")
            .unwrap();
    let q = svet_assets::rig::key_rotation(&rig.clips[0].keys[0].rots);
    within_one(q, [15826, 4240, 0, 0]);
    assert_eq!(q, Quat([15826, 4240, 0, 0]), "the table value exactly");
    // Two turns compose in the order written: 90 about x then 90 about y is r_x * r_y.
    let two = svet_assets::rig::key_rotation(&[
        (svet_assets::rig::Axis::X, 90),
        (svet_assets::rig::Axis::Y, 90),
    ]);
    within_one(two, [8192, 8192, 8192, 8192]);
    let other = svet_assets::rig::key_rotation(&[
        (svet_assets::rig::Axis::Y, 90),
        (svet_assets::rig::Axis::X, 90),
    ]);
    within_one(other, [8192, 8192, 8192, -8192]);
}

fn fails(text: &str) -> RigError {
    let e = Rig::parse(text).unwrap_err();
    println!("{e}");
    e
}

#[test]
fn errors_name_their_line() {
    let head = "vox a.vox\npart torso model 0 pivot 0 0 0\nclip c ticks 10\n";
    // An unknown part in a key, line 5.
    let e = fails(&format!("{head}key 0 torso\nkey 0 leg_r rot x 3\n"));
    assert_eq!(e.line, Some(5));
    assert!(e.message.contains("`leg_r`"), "{e}");
    // A length of 0.3, line 2.
    let e = fails("vox a.vox\npart torso model 0 pivot 0 0.3 0\n");
    assert_eq!(e.line, Some(2));
    assert!(e.message.contains("`0.3`"), "{e}");
    // A fractional degree, line 4.
    let e = fails(&format!("{head}key 0 torso rot x 30.5\n"));
    assert_eq!(e.line, Some(4));
    assert!(e.message.contains("`30.5`"), "{e}");
    // A parent cycle, blamed on line 4, the part that closes it.
    let e = fails(
        "vox a.vox\npart a model 0 parent c pivot 0 0 0\npart b model 0 parent a pivot 0 0 0\n\
         part c model 0 parent b pivot 0 0 0\n",
    );
    assert_eq!(e.line, Some(4));
    assert!(
        e.message.contains("`b`") && e.message.contains("cycle"),
        "{e}"
    );
    // A part that is its own parent.
    let e = fails("vox a.vox\n\npart a model 0 parent a pivot 0 0 0\n");
    assert_eq!(e.line, Some(3));
    assert!(e.message.contains("`a`"), "{e}");
    // A Display that leads with the line, as a viewer's banner shows it.
    assert!(e.to_string().starts_with("rig line 3: "), "{e}");
    // Two `body` lines, the second blamed.
    let e = fails(&format!(
        "{head}body surface radius 12
body ground radius 4 height 26
"
    ));
    assert_eq!(e.line, Some(5));
    assert!(e.message.contains("`body`"), "{e}");
    // A body of an unknown kind.
    let e = fails(&format!(
        "{head}body flying radius 4
"
    ));
    assert_eq!(e.line, Some(4));
    assert!(e.message.contains("`flying`"), "{e}");
    // A stride that is not a multiple of 1/256.
    let e = fails(
        "vox a.vox
part torso model 0 pivot 0 0 0
clip c ticks 10 loop stride 0.3
",
    );
    assert_eq!(e.line, Some(3));
    assert!(e.message.contains("`0.3`"), "{e}");
}

/// The rig text without its `body` line and with its clip's stride dropped.
fn bodiless() -> String {
    SAMPLE
        .lines()
        .filter(|l| !l.starts_with("body"))
        .map(|l| l.replace(" stride 16", "") + "\n")
        .collect()
}

#[test]
fn a_ground_body_builds_in_world_units() {
    let vox = three_node_vox();
    // The root, torso, is at detail 2: two model voxels to a world voxel.
    let built = Rig::parse(SAMPLE)
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap();
    assert_eq!(
        built.body,
        Some(RigBody::Ground {
            radius: 512,
            height: 3328,
            step: 512
        })
    );
    let defaults = bodiless().replace("clip walk", "body ground radius 4 height 26\nclip walk");
    let built = Rig::parse(&defaults)
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap();
    assert_eq!(
        built.body,
        Some(RigBody::Ground {
            radius: 512,
            height: 3328,
            step: 512
        })
    );
    let surface = bodiless().replace("clip walk", "body surface radius 12\nclip walk");
    let built = Rig::parse(&surface)
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap();
    assert_eq!(
        built.body,
        Some(RigBody::Surface {
            radius: 1536,
            reach: 1024
        })
    );
    let built = Rig::parse(&bodiless())
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap();
    assert_eq!(built.body, None);
}

#[test]
fn a_stride_lands_on_the_clip() {
    let vox = three_node_vox();
    let built = Rig::parse(SAMPLE)
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap();
    assert_eq!(built.clips[0].1.stride(), 2048);
    let built = Rig::parse(&bodiless())
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap();
    assert_eq!(built.clips[0].1.stride(), 0);
}

#[test]
fn build_errors_name_what_is_missing() {
    let vox = three_node_vox();
    let e = Rig::parse("vox a.vox\nmaterial 9 lava\npart t node torso pivot 0 0 0\n")
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap_err();
    assert_eq!(e.line, Some(2));
    assert!(e.message.contains("`lava`"), "{e}");
    let e = Rig::parse("vox a.vox\nmaterial 9 glow_amber\npart t node tail pivot 0 0 0\n")
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap_err();
    assert!(e.message.contains("`tail`"), "{e}");
    let e = Rig::parse("vox a.vox\npart t node torso pivot 0 0 0\n")
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap_err();
    assert!(e.message.contains("[9]"), "an unmapped index is named: {e}");
    let e = Rig::parse("vox a.vox\nmaterial 9 glow_amber\npart t model 3 pivot 0 0 0\n")
        .unwrap()
        .build_mapped(&vox, &lookup, &mut no_palette)
        .unwrap_err();
    assert!(e.message.contains("`3`"), "{e}");
}

#[test]
fn a_far_key_pair_warns() {
    let rig = Rig::parse(
        "vox a.vox\npart p model 0 pivot 0 0 0\nclip c ticks 9\nkey 0 p\nkey 9 p rot y 120\n",
    )
    .unwrap();
    let w = rig.warnings();
    assert_eq!(w.len(), 1);
    assert!(w[0].contains("`p`") && w[0].contains("90 degrees"), "{w:?}");
}

#[test]
fn a_rig_round_trips() {
    let first = Rig::parse(SAMPLE).unwrap();
    let text = first.write();
    println!("{text}");
    assert!(
        text.contains("body ground radius 4 height 26 step 4\n"),
        "{text}"
    );
    assert!(
        text.contains("clip walk ticks 40 loop stride 16\n"),
        "{text}"
    );
    assert_eq!(Rig::parse(&text).unwrap(), first);
    let surface =
        Rig::parse(&bodiless().replace("clip walk", "body surface radius 12 reach 3\nclip walk"))
            .unwrap();
    assert!(surface.write().contains("body surface radius 12 reach 3\n"));
    assert_eq!(Rig::parse(&surface.write()).unwrap(), surface);
    // Lengths, moves and several turns survive too.
    let other = "vox m.vox\nrate 24\npart a model 1 at 0.5 -0.00390625 3 pivot 1 2 3.75 detail 4\n\
                 part b node x parent a pivot 0 0 0\nclip one ticks 7\n\
                 key 0 b rot z -45 rot x 3600 move 1.25 0 -2\nkey 7 a\n";
    let first = Rig::parse(other).unwrap();
    assert_eq!(first.parts[0].at, [128, -1, 768]);
    assert_eq!(Rig::parse(&first.write()).unwrap(), first);
    assert_eq!(first.write(), Rig::parse(&first.write()).unwrap().write());
}

/// SplitMix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const WORDS: &[&str] = &[
    "vox",
    "rate",
    "material",
    "part",
    "node",
    "model",
    "parent",
    "at",
    "pivot",
    "detail",
    "clip",
    "ticks",
    "loop",
    "key",
    "rot",
    "move",
    "scale",
    "x",
    "y",
    "z",
    "torso",
    "head",
    "leg_l",
    "0",
    "0.25",
    "1",
    "2",
    "4",
    "4.25",
    "9",
    "30",
    "-30",
    "1.5",
    "0.3",
    "-0.5",
    "99999999999",
    "#",
    "\n",
    " ",
    "\t",
    "glow_amber",
    "walk",
    "40",
    "\u{e9}",
    "4294967296",
    "body",
    "ground",
    "surface",
    "radius",
    "height",
    "step",
    "reach",
    "stride",
    "variant",
    "hide",
    "swap",
    "remap",
];

#[test]
fn the_parser_never_panics() {
    let vox = three_node_vox();
    let mut rng = Rng(0x0063_0002);
    let (mut ok, mut built) = (0, 0);
    let mut check = |text: &str| {
        if let Ok(rig) = Rig::parse(text) {
            ok += 1;
            let _ = rig.write();
            let _ = rig.warnings();
            if rig.build_mapped(&vox, &lookup, &mut no_palette).is_ok() {
                built += 1;
            }
        }
    };
    for _ in 0..10_000 {
        let n = rng.below(64);
        let mut bytes = Vec::new();
        for _ in 0..n {
            if rng.below(4) == 0 {
                bytes.push(rng.next() as u8);
            } else {
                bytes.extend_from_slice(WORDS[rng.below(WORDS.len())].as_bytes());
                bytes.push(if rng.below(3) == 0 { b'\n' } else { b' ' });
            }
        }
        check(&String::from_utf8_lossy(&bytes));
    }
    for end in 0..=SAMPLE.len() {
        check(&SAMPLE[..end]);
    }
    println!("ok {ok}, built {built}");
}

/// Plan 0083 Phase 1 done-when 3: `material 7 glow_amber` over a `.vox` whose index 7 is
/// `#ff0000` maps 7 to the table's `glow_amber` row and adds no `vox #ff0000` row; `material 8
/// air` writes air; a rig with no `material` lines builds with every used index mapped to its
/// palette row.
#[test]
fn a_material_line_wins_over_the_palette() {
    // Entry k is [k, 255 - k, k / 2]: all distinct, and none of the three below.
    let mut palette: [[u8; 4]; 256] =
        std::array::from_fn(|k| [k as u8, 255 - k as u8, (k / 2) as u8, 255]);
    palette[7] = [0xff, 0, 0, 0xff];
    palette[8] = [0, 0xff, 0, 0xff];
    palette[9] = [0, 0, 0xff, 0xff];
    // One model: x 0 is index 7, x 1 index 8, x 2 index 9.
    let vox = VoxFile {
        models: vec![VoxModel {
            size: [3, 1, 1],
            voxels: vec![[0, 0, 0, 7], [1, 0, 0, 8], [2, 0, 0, 9]],
        }],
        palette,
        ..VoxFile::default()
    };
    let base: MaterialTable = [
        "rock",
        "ore",
        "shell",
        "rubble",
        "plank",
        "nail",
        "glow_amber",
    ]
    .map(Material::named)
    .into_iter()
    .collect();
    let glow = 7;
    assert_eq!(base.get(glow).unwrap().name, "glow_amber");
    let by_name = |t: &MaterialTable, n: &str| -> Option<MaterialId> {
        t.rows()
            .iter()
            .position(|m| m.name == n)
            .map(|i| i as MaterialId)
    };

    let mut table = base.clone();
    let names = table.clone();
    let lookup = |n: &str| by_name(&names, n);
    let rig = Rig::parse(
        "vox a.vox\nmaterial 7 glow_amber\nmaterial 8 air\npart p model 0 pivot 0 0 0\n",
    )
    .unwrap();
    let built = {
        let mut rows = PaletteRows::new(&mut table, 0.3);
        rig.build(&vox, &lookup, &mut rows).unwrap()
    };
    let part = &built.model.parts()[0].volume;
    assert_eq!(part.get([0, 0, 0]), Some(glow), "the material line's row");
    assert_eq!(part.get([1, 0, 0]), Some(AIR), "`material 8 air`");
    let blue = by_name(&table, "vox #0000ff").expect("index 9's palette row");
    assert_eq!(part.get([2, 0, 0]), Some(blue));
    assert_eq!(by_name(&table, "vox #ff0000"), None, "index 7 adds no row");
    assert_eq!(by_name(&table, "vox #00ff00"), None, "index 8 adds no row");
    // Only the one used unmapped index (9) adds a row; unused palette slots stay unallocated.
    assert_eq!(table.len(), base.len() + 1);

    // No `material` lines: every used index takes its palette row.
    let mut table = base.clone();
    let rig = Rig::parse("vox a.vox\npart p model 0 pivot 0 0 0\n").unwrap();
    let built = {
        let mut rows = PaletteRows::new(&mut table, 0.3);
        rig.build(&vox, &|_| None, &mut rows).unwrap()
    };
    let part = &built.model.parts()[0].volume;
    for (x, name) in [(0, "vox #ff0000"), (1, "vox #00ff00"), (2, "vox #0000ff")] {
        let id = by_name(&table, name).expect(name);
        assert_eq!(part.get([x, 0, 0]), Some(id), "{name}");
    }
    // `skip` leaves the voxel unwritten; `auto` is the palette row.
    let mut table = base.clone();
    let rig =
        Rig::parse("vox a.vox\nmaterial 7 skip\nmaterial 8 auto\npart p model 0 pivot 0 0 0\n")
            .unwrap();
    let built = {
        let mut rows = PaletteRows::new(&mut table, 0.3);
        rig.build(&vox, &|_| None, &mut rows).unwrap()
    };
    let part = &built.model.parts()[0].volume;
    assert_eq!(part.get([0, 0, 0]), None);
    assert_eq!(part.get([1, 0, 0]), by_name(&table, "vox #00ff00"));
    let _ = Slot::Unset;
}

/// Plan 0148 Phase 2 / Plan 0163 Phase 1: `Rig::parse` checks `MAX_PARTS = 32` before
/// `check_names` runs O(P^3) parent-cycle walks.
#[test]
fn rig_parse_refuses_more_than_max_parts_before_graph_walk() {
    use std::fmt::Write as _;
    let mut text = String::from("vox a.vox\n");
    // 500 cyclic parts: rejected on part 33 during parse, never reaching O(P^3) walk.
    for i in 0..500 {
        let parent = (i + 1) % 500;
        let _ = writeln!(text, "part p{i} model 0 parent p{parent} pivot 0 0 0");
    }
    let err = Rig::parse(&text).unwrap_err();
    assert_eq!(err.line, Some(34), "rejected on 33rd part (line 34): {err}");
    assert!(err.message.contains("32"), "{err}");
}

/// Plan 0163 Phase 1: a 28-part `.rig` model loads, animates and raycasts deterministically.
const TWENTY_EIGHT_PART_RIG_HASH: u64 = 0xbf2b_64c4_a780_7b35;

#[test]
fn twenty_eight_part_rig_loads_animates_and_raycasts_deterministically() {
    use std::fmt::Write as _;
    let vox = three_node_vox();
    let mut text = String::from("vox walker.vox\nrate 30\nmaterial 9 glow_amber\n");
    text.push_str("part p0 node torso pivot 4 6 3 detail 2\n");
    for i in 1..28usize {
        let parent = match i {
            1..=3 => i - 1,
            _ => i % 4,
        };
        let node = ["torso", "head", "leg"][i % 3];
        let ax = ((i as i32 % 5) - 2) * 4;
        let ay = (((i as i32 / 5) % 5) - 2) * 4;
        let az = (i as i32 / 9) * 4;
        let _ = writeln!(
            text,
            "part p{i} node {node} parent p{parent} at {ax} {ay} {az} pivot 1.5 1.5 1.5 detail 2"
        );
    }
    text.push_str("clip dance ticks 20 loop\n");
    for i in (0..28usize).step_by(3) {
        let deg = ((i as i32 % 4) + 1) * 15;
        let _ = writeln!(text, "key 0 p{i} rot z {deg}");
        let _ = writeln!(text, "key 10 p{i} rot z -{deg} rot x 20");
        let _ = writeln!(text, "key 20 p{i} rot z {deg}");
    }
    let rig = Rig::parse(&text).unwrap();
    assert_eq!(rig.parts.len(), 28);
    let built = rig.build_mapped(&vox, &lookup, &mut no_palette).unwrap();
    assert_eq!(built.model.parts().len(), 28);
    let model = std::sync::Arc::new(built.model);
    let (_, clip) = &built.clips[0];
    let mut set = EntitySet::new();
    let id = set.insert(model.clone(), built.rest.clone()).unwrap();

    let mut h = Fnv1a::default();
    let mut hits = 0usize;
    for tick in [0u64, 5, 10, 15] {
        let mut pose = sample(&model, &built.rest, clip, tick);
        pose.root = Fixed3([64 * 256, 64 * 256, 32 * 256]);
        set.set_pose(id, pose).unwrap();
        let (_, resolved) = set.get(id).unwrap();
        let composed = resolved.compose(&model).unwrap();
        // Cast a ray toward every part's world pivot so all 28 parts are exercised.
        for p in 0..28usize {
            let target = composed.part_point(p, model.parts()[p].pivot).unwrap().0;
            let origin = Fixed3([target[0] - 32 * 256, target[1], target[2]]);
            let hit = set.raycast(origin, [256, 0, 0], 64 * 256);
            match hit {
                Some(e) => {
                    hits += 1;
                    h.write(&[1, e.part]);
                    h.write(&e.voxel);
                    h.write(&e.t.to_le_bytes());
                }
                None => h.write(&[0]),
            }
        }
    }
    println!("28-part rig: hits {hits}, hash {:#018x}", h.finish());
    assert!(
        hits >= 80,
        "expected >= 80 hits across 112 rays, got {hits}"
    );
    assert_eq!(h.finish(), TWENTY_EIGHT_PART_RIG_HASH);
}

/// Plan 0082 Phase 3: `.rig` `key ... scale u` (uniform) and `key ... scale x y z` (3-axis)
/// parse, build into `Key::s`, round-trip canonically through `Rig::write`, and reject
/// non-`1/256`, out-of-range (`< 0.25` / `> 4.0`), 2-component, missing or duplicate `scale`
/// values with exact `line` diagnostics.
#[test]
fn scale_keys_parse_build_round_trip_and_diagnose_errors() {
    let text = "\
vox walker.vox
rate 30
material 9 glow_amber
part torso node torso pivot 4 0 3 detail 2
part head node head parent torso at 0 12 0 pivot 3 0 3 detail 2
clip bounce ticks 20 loop
key 0 torso scale 1.25 1.25 0.625
key 5 torso rot z 15 scale 1.5 move 0 0 1
key 10 torso scale 0.25 4 1
key 15 torso scale 1
key 20 torso move 0 0 0.5 scale 1.25 1.25 0.625 rot x -10
";
    let rig = Rig::parse(text).unwrap();
    let keys = &rig.clips[0].keys;
    assert_eq!(keys[0].scale, [320, 320, 160]);
    assert_eq!(keys[1].scale, [384, 384, 384]);
    assert_eq!(keys[1].moved, [0, 0, 256]);
    assert_eq!(keys[1].rots, [(svet_assets::rig::Axis::Z, 15)]);
    assert_eq!(keys[2].scale, [64, 1024, 256]);
    assert_eq!(keys[3].scale, [256, 256, 256]);
    assert_eq!(keys[4].scale, [320, 320, 160]);
    assert_eq!(keys[4].moved, [0, 0, 128]);
    assert_eq!(keys[4].rots, [(svet_assets::rig::Axis::X, -10)]);

    // Canonical write emits uniform form, 3-axis form, and omits SCALE_ONE, and round-trips identically.
    let written = rig.write();
    assert!(
        written.contains("key 0 torso scale 1.25 1.25 0.625\n"),
        "{written}"
    );
    assert!(
        written.contains("key 5 torso rot z 15 move 0 0 1 scale 1.5\n"),
        "{written}"
    );
    assert!(
        written.contains("key 10 torso scale 0.25 4 1\n"),
        "{written}"
    );
    assert!(
        written.contains("key 15 torso\n"),
        "SCALE_ONE omitted: {written}"
    );
    assert_eq!(Rig::parse(&written).unwrap(), rig);
    assert_eq!(Rig::parse(&written).unwrap().write(), written);

    // Built clip carries exact fixed-point Key::s values.
    let built = rig
        .build_mapped(&three_node_vox(), &lookup, &mut no_palette)
        .unwrap();
    let clip = &built.clips[0].1;
    let tr = &clip.tracks()[0];
    assert_eq!(tr.keys[0].s, [320, 320, 160]);
    assert_eq!(tr.keys[1].s, [384, 384, 384]);
    assert_eq!(tr.keys[2].s, [64, 1024, 256]);
    assert_eq!(tr.keys[3].s, [256, 256, 256]);
    assert_eq!(tr.keys[4].s, [320, 320, 160]);

    // Diagnostics with exact line numbers and offending tokens.
    let head = "vox a.vox\npart p model 0 pivot 0 0 0\nclip c ticks 10\n";
    for (bad_key, want_tok) in [
        ("key 0 p scale 0.3", "`0.3`"),
        ("key 0 p scale 1 0.3 1", "`0.3`"),
        ("key 0 p scale 0.125", "`0.125`"),
        ("key 0 p scale 0", "`0`"),
        ("key 0 p scale -1", "`-1`"),
        ("key 0 p scale 4.25", "`4.25`"),
        ("key 0 p scale 1 1 4.00390625", "`4.00390625`"),
        ("key 0 p scale 1.25 0.5", "`0.5`"),
        ("key 0 p scale", "`scale`"),
        ("key 0 p scale 1.5 scale 2", "`scale`"),
    ] {
        let e = fails(&format!("{head}{bad_key}\n"));
        assert_eq!(e.line, Some(4), "{bad_key} -> {e}");
        assert!(
            e.message.contains(want_tok),
            "{bad_key}: expected {want_tok} in `{e}`"
        );
    }
}

/// Plan 0085 Phase 1: `.rig` `variant` blocks (`hide`, `swap` with/without `pivot`, `remap`)
/// parse, build into `Model` variants, round-trip canonically through `Rig::write`, and report
/// line-accurate errors on every invalid form.
#[test]
fn variant_blocks_parse_build_round_trip_and_diagnose_errors() {
    const CHARRED: MaterialId = 11;
    const DULL: MaterialId = 12;
    let lookup_v = |name: &str| match name {
        "glow_amber" => Some(GLOW),
        "charred" => Some(CHARRED),
        "dull" => Some(DULL),
        _ => None,
    };
    let text = "\
vox walker.vox
rate 30
material 9 glow_amber
part torso node torso pivot 4 0 3 detail 2
part head node head parent torso at 0 12 0 pivot 3 0 3 detail 2
part leg_l node leg parent torso at -2 0 0 pivot 1.5 8 1.5 detail 2
variant damaged
hide head
swap leg_l node head pivot 3 4 3
remap glow_amber charred
variant dead
swap leg_l node head pivot 3 4 3
remap glow_amber dull
clip walk ticks 40 loop
key 0 leg_l rot x 30
";
    let rig = Rig::parse(text).unwrap();
    assert_eq!(rig.variants.len(), 2);
    assert_eq!(rig.variants[0].name, "damaged");
    assert_eq!(rig.variants[0].hides.len(), 1);
    assert_eq!(rig.variants[0].swaps.len(), 1);
    assert_eq!(rig.variants[0].swaps[0].pivot, Some([768, 1024, 768]));
    assert_eq!(rig.variants[0].remaps.len(), 1);

    // Canonical write round-trips cleanly.
    let written = rig.write();
    assert!(written.contains("variant damaged\n"), "{written}");
    assert!(written.contains("hide head\n"), "{written}");
    assert!(
        written.contains("swap leg_l node head pivot 3 4 3\n"),
        "{written}"
    );
    assert!(written.contains("remap glow_amber charred\n"), "{written}");
    assert_eq!(Rig::parse(&written).unwrap(), rig);
    assert_eq!(Rig::parse(&written).unwrap().write(), written);

    // Build against three_node_vox: identical swaps across damaged & dead share one Alternate.
    let built = rig
        .build_mapped(&three_node_vox(), &lookup_v, &mut no_palette)
        .unwrap();
    assert_eq!(built.variant_names, ["damaged", "dead"]);
    assert_eq!(built.variant_index("base"), Some(0));
    assert_eq!(built.variant_index("damaged"), Some(1));
    assert_eq!(built.variant_index("dead"), Some(2));
    assert_eq!(built.variant_name(0), Some("base"));
    assert_eq!(built.variant_name(1), Some("damaged"));
    assert_eq!(built.variant_name(2), Some("dead"));
    assert_eq!(built.model.alternates().len(), 1, "deduped identical swap");
    assert_eq!(built.model.variants().len(), 2);
    assert!(built.model.part_hidden(1, 1), "head hidden in damaged");
    assert!(!built.model.part_hidden(1, 2), "head visible in dead");
    assert_eq!(built.model.part_alternate(2, 1), Some(1));
    assert_eq!(built.model.part_alternate(2, 2), Some(1));
    assert_eq!(built.model.remap_material(1, GLOW), CHARRED);
    assert_eq!(built.model.remap_material(2, GLOW), DULL);

    // Swap without explicit `pivot` inherits the part's own pivot.
    let no_piv = "\
vox walker.vox
material 9 glow_amber
part torso node torso pivot 4 0 3 detail 2
part leg_l node leg parent torso at -2 0 0 pivot 1.5 8 1.5 detail 2
variant v1
swap leg_l node head
";
    let r_np = Rig::parse(no_piv).unwrap();
    assert_eq!(r_np.variants[0].swaps[0].pivot, None);
    let b_np = r_np
        .build_mapped(&three_node_vox(), &lookup_v, &mut no_palette)
        .unwrap();
    assert_eq!(b_np.model.alternates()[0].pivot, [384, 2048, 384]);

    // Line-accurate parse error diagnostics.
    let head = "vox a.vox\npart torso model 0 pivot 0 0 0\n";
    for (body, line, want_tok) in [
        ("variant base\n", 3, "`base`"),
        ("variant v1\nvariant v1\n", 4, "`v1`"),
        ("hide torso\n", 3, "`hide`"),
        ("swap torso model 0\n", 3, "`swap`"),
        ("remap glow_amber charred\n", 3, "`remap`"),
        ("variant v1\nhide missing\n", 4, "`missing`"),
        ("variant v1\nhide torso\nhide torso\n", 5, "`torso`"),
        ("variant v1\nhide torso\nswap torso model 0\n", 5, "`torso`"),
        ("variant v1\nswap torso model 0\nhide torso\n", 5, "`torso`"),
        ("variant v1\nswap torso\n", 4, "`torso`"),
        ("variant v1\nswap torso bogus 1\n", 4, "`bogus`"),
        ("variant v1\nswap torso model 0 pivot 0 0.3 0\n", 4, "`0.3`"),
        (
            "variant v1\nremap glow_amber glow_amber\n",
            4,
            "`glow_amber`",
        ),
        (
            "variant v1\nremap glow_amber charred\nremap glow_amber dull\n",
            5,
            "`glow_amber`",
        ),
    ] {
        let e = fails(&format!("{head}{body}"));
        assert_eq!(e.line, Some(line), "{body} -> {e}");
        assert!(
            e.message.contains(want_tok),
            "{body}: expected {want_tok} in `{e}`"
        );
    }

    // Build-time line-accurate errors: unknown material in remap, missing node in swap.
    let bad_remap = Rig::parse(
        "vox walker.vox\nmaterial 9 glow_amber\npart torso node torso pivot 0 0 0\nvariant v1\nremap glow_amber nope\n",
    )
    .unwrap();
    let e = bad_remap
        .build_mapped(&three_node_vox(), &lookup_v, &mut no_palette)
        .unwrap_err();
    assert_eq!(e.line, Some(5));
    assert!(e.message.contains("`nope`"), "{e}");

    let bad_swap = Rig::parse(
        "vox walker.vox\nmaterial 9 glow_amber\npart torso node torso pivot 0 0 0\nvariant v1\nswap torso node phantom\n",
    )
    .unwrap();
    let e = bad_swap
        .build_mapped(&three_node_vox(), &lookup_v, &mut no_palette)
        .unwrap_err();
    assert_eq!(e.line, Some(5));
    assert!(e.message.contains("`phantom`"), "{e}");
}
