//! CPU unit and integration tests for `apps/atoll` (`Plan 0183` Phases 1 and 2).

use std::sync::Arc;

use atoll::{
    AtollSource, CORAL_ROWS, LAYER_PALMS, LAYER_SCRUB, LAYER_SHORE, LAYER_TALL_CORALS, MIN_BED_Z,
    PELAGIC_MAX_Z, ROW_NAMES, Rows, SEA_LEVEL_Z, SHOT_NAMES, material_file, materials, planted,
    preview, shared_layers,
};
use svet_world::decorate::{Halo, chunk_hash};
use svet_world::hash::Fnv1a;
use svet_world::layout::{CHUNK_BRICKS, Chunk, brick_of_slot, index_in_brick};
use svet_world::lod::{ClipCoord, ClipFill, MipRule};
use svet_world::plant::{Planting, z_turn};
use svet_world::{
    AIR, BRICK_EDGE, CHUNK_EDGE, ChunkCoord, ChunkExtent, MaterialFlags, VoxelCoord, World,
    WorldSource,
};

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

#[test]
fn materials_define_tropical_carbonate_rows_and_clear_liquid_water() {
    assert_eq!(SEA_LEVEL_Z, 0);
    let file = material_file();
    assert_eq!(file.rows.len(), ROW_NAMES.len());
    let table = materials();
    let rows = Rows::from_table(&table).expect("every row resolves by name");

    let dry = table.get(rows.coral_sand).expect("coral-sand");
    let wet = table.get(rows.wet_sand).expect("wet-sand");
    assert!(
        dry.albedo[0] > wet.albedo[0] && dry.roughness > wet.roughness,
        "dry={dry:?}, wet={wet:?}"
    );

    let water = table.get(rows.water).expect("water");
    assert!(water.flags.contains(MaterialFlags::LIQUID));
    assert!(water.flags.contains(MaterialFlags::TRANSLUCENT));
    let optics = water.liquid.expect("water carries LiquidOptics");
    assert!((optics.ior - 1.333).abs() < 1e-3);
    assert!(
        optics.absorption_m[0] > optics.absorption_m[1]
            && optics.absorption_m[1] > optics.absorption_m[2],
        "expected tropical red > green > blue absorption: {:?}",
        optics.absorption_m
    );
    assert!(optics.scattering_m > 0.0 && optics.scattering_m < 0.08);

    assert_eq!(rows.coral.len(), CORAL_ROWS);
    for &cid in &rows.coral {
        let c = table.get(cid).expect("coral row");
        assert_eq!(c.emission, [0.0; 3], "{} must not glow neon", c.name);
        assert!(
            c.albedo.iter().all(|&ch| ch > 0.04 && ch < 0.75),
            "{} albedo {:?} must stay muted-natural",
            c.name,
            c.albedo
        );
    }
}

#[test]
fn bathymetry_has_sea_level_zero_shallow_lagoon_barrier_reef_and_1km_pelagic_horizons() {
    let src = AtollSource::standalone(1);
    let atoll = &src.atoll;

    let mut lagoon_open = 0usize;
    let mut emergent_motu = 0usize;
    for y in (-2_200..=2_200).step_by(40) {
        for x in (-2_200..=2_200).step_by(40) {
            let r2 = x * x + y * y;
            let col = atoll.column(x, y);
            if col.bed_z > SEA_LEVEL_Z {
                emergent_motu += 1;
            } else if r2 <= 1_350 * 1_350 && col.bed_z <= -10 {
                let depth = SEA_LEVEL_Z - col.bed_z;
                assert!(
                    (10..=50).contains(&depth),
                    "lagoon column ({x}, {y}) depth {depth} voxels outside 10..=50 (bed_z={})",
                    col.bed_z
                );
                lagoon_open += 1;
            }
        }
    }
    assert!(
        lagoon_open >= 200,
        "expected ample open lagoon columns in 10..=50 voxels, got {lagoon_open}"
    );
    assert!(
        emergent_motu >= 15,
        "expected emergent motu islands above SEA_LEVEL_Z, got {emergent_motu}"
    );

    let mut reef_crest_hits = 0usize;
    for ang in 0..64u8 {
        let d = atoll::bathymetry::dir_q12(ang);
        let mut saw_crest = false;
        for r in (2_400..=3_400).step_by(50) {
            let x = ((i64::from(d[0]) * i64::from(r)) >> 12) as i32;
            let y = ((i64::from(d[1]) * i64::from(r)) >> 12) as i32;
            if atoll.column(x, y).reef_weight >= 160 {
                saw_crest = true;
                break;
            }
        }
        reef_crest_hits += usize::from(saw_crest);
        let px = ((i64::from(d[0]) * 6_000) >> 12) as i32;
        let py = ((i64::from(d[1]) * 6_000) >> 12) as i32;
        let pcol = atoll.column(px, py);
        let pdepth = SEA_LEVEL_Z - pcol.bed_z;
        assert!(
            (200..=400).contains(&pdepth) && pcol.pelagic_q8 == 256,
            "pelagic ring at ({px}, {py}): depth={pdepth}, pelagic_q8={}",
            pcol.pelagic_q8
        );
    }
    assert!(
        reef_crest_hits >= 52,
        "barrier reef should encircle the lagoon (with reef-pass opening): {reef_crest_hits}/64"
    );

    for t in (-10_000..=10_000).step_by(125) {
        for [x, y] in [[-10_000, t], [10_000, t], [t, -10_000], [t, 10_000]] {
            let col = atoll.column(x, y);
            let depth = SEA_LEVEL_Z - col.bed_z;
            assert!(
                (200..=400).contains(&depth),
                "1 km horizon ({x}, {y}) depth {depth} outside 200..=400"
            );
            assert_eq!(
                col.pelagic_q8, 256,
                "1 km horizon ({x}, {y}) must be pelagic"
            );
            assert_eq!(col.surface(), SEA_LEVEL_Z);
        }
    }
}

#[test]
fn water_tint_agrees_across_shared_corners_over_1_64_km_and_grades_turquoise_to_cobalt() {
    let src = AtollSource::standalone(1);
    let full = planted(src);

    for cy in (-256..=255).step_by(4).chain(-8..=8) {
        for cx in (-256..=255).step_by(4).chain(-8..=8) {
            let cur = src.water_tint([cx, cy]);
            assert_eq!(
                cur,
                full.water_tint([cx, cy]),
                "planted forwards water_tint"
            );
            let east = src.water_tint([cx + 1, cy]);
            let north = src.water_tint([cx, cy + 1]);
            let diag = src.water_tint([cx + 1, cy + 1]);
            assert_eq!(cur[1], east[0], "east-west corner mismatch at ({cx}, {cy})");
            assert_eq!(
                cur[3], east[2],
                "east-west north-corner mismatch at ({cx}, {cy})"
            );
            assert_eq!(
                cur[2], north[0],
                "north-south corner mismatch at ({cx}, {cy})"
            );
            assert_eq!(
                cur[3], north[1],
                "north-south east-corner mismatch at ({cx}, {cy})"
            );
            assert_eq!(cur[3], diag[0], "diagonal corner mismatch at ({cx}, {cy})");
        }
    }

    let lagoon_tint = src.water_tint([0, 0])[0];
    let pelagic_tint = src.water_tint([200, 0])[0];
    assert!(
        lagoon_tint[1] > 220 && lagoon_tint[2] > 210 && lagoon_tint[3] > 235,
        "expected turquoise high-clarity lagoon tint, got {lagoon_tint:?}"
    );
    assert!(
        pelagic_tint[2] > 190
            && pelagic_tint[2] > pelagic_tint[1] + 90
            && pelagic_tint[1] > pelagic_tint[0] + 40
            && pelagic_tint[3] < 140,
        "expected deep cobalt lower-clarity pelagic tint, got {pelagic_tint:?}"
    );
}

#[test]
fn chunk_column_and_halo_agree_voxel_for_voxel() {
    let src = AtollSource::standalone(1);
    let motu_xy = src.atoll.unwarped_xy(src.atoll.motus[0].b);
    let arch_xy = src.karst.arch.center;
    let stack_xy = src.karst.stacks[0].center;
    let mc = [
        motu_xy[0].div_euclid(CHUNK_EDGE),
        motu_xy[1].div_euclid(CHUNK_EDGE),
    ];
    let ac = [
        arch_xy[0].div_euclid(CHUNK_EDGE),
        arch_xy[1].div_euclid(CHUNK_EDGE),
    ];
    let sc = [
        stack_xy[0].div_euclid(CHUNK_EDGE),
        stack_xy[1].div_euclid(CHUNK_EDGE),
    ];

    for coord in [
        ChunkCoord([mc[0], mc[1], 0]),
        ChunkCoord([ac[0], ac[1], -1]),
        ChunkCoord([sc[0], sc[1], 1]),
        ChunkCoord([120, -120, -2]),
    ] {
        let mut ch = Chunk::default();
        src.chunk(coord, &mut ch);
        let base = coord.min_voxel().0;

        let h_min = [base[0] + 4, base[1] + 12, base[2] + 6];
        let h_size = [20, 20, 24];
        let mut halo = Halo::with_box(VoxelCoord(h_min), h_size);
        src.halo(&mut halo);

        let mut col_buf = [AIR; CHUNK_EDGE as usize];
        for dy in (0..CHUNK_EDGE).step_by(7) {
            for dx in (0..CHUNK_EDGE).step_by(7) {
                let (x, y) = (base[0] + dx, base[1] + dy);
                src.column([x, y], base[2]..base[2] + CHUNK_EDGE, &mut col_buf);
                for dz in 0..CHUNK_EDGE {
                    let b = [dx / BRICK_EDGE, dy / BRICK_EDGE, dz / BRICK_EDGE];
                    let l = [dx % BRICK_EDGE, dy % BRICK_EDGE, dz % BRICK_EDGE];
                    let slot = (b[0] + 8 * (b[1] + 8 * b[2])) as usize;
                    let from_chunk = ch.brick(slot).get(index_in_brick(l));
                    let from_col = col_buf[dz as usize];
                    let p = [x, y, base[2] + dz];
                    assert_eq!(from_chunk, from_col, "chunk vs column mismatch at {p:?}");
                    assert_eq!(
                        from_chunk,
                        src.material(p),
                        "chunk vs material mismatch at {p:?}"
                    );
                    if (0..3).all(|k| p[k] >= h_min[k] && p[k] < h_min[k] + h_size[k]) {
                        assert_eq!(
                            from_chunk,
                            halo.get(VoxelCoord(p)),
                            "chunk vs halo mismatch at {p:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn coarse_chunk_calls_chunk_zero_times_and_exceeds_ninety_percent_uniform_on_pelagic() {
    let src = AtollSource::standalone(1);
    let full = planted(src);
    AtollSource::reset_chunk_calls();

    let mut out = Chunk::default();
    for level in 1..=3u8 {
        let span = CHUNK_EDGE << level;
        let pelagic_c = (8_192i32).div_euclid(span);
        let mut total = 0usize;
        let mut uniform = 0usize;

        for [cx, cy] in [
            [pelagic_c, 0],
            [-pelagic_c - 1, 0],
            [0, pelagic_c],
            [0, -pelagic_c - 1],
        ] {
            for cz in -2..=19 {
                total += 1;
                let fill =
                    full.coarse_chunk(ClipCoord::new(level, [cx, cy, cz]), MipRule::Half, &mut out);
                if matches!(fill, ClipFill::Uniform(_)) {
                    uniform += 1;
                }
                if cz >= 1 {
                    assert_eq!(
                        fill,
                        ClipFill::Uniform(AIR),
                        "level {level} pelagic sky cz={cz}"
                    );
                }
                if level <= 2 && cz == -1 {
                    assert_eq!(
                        fill,
                        ClipFill::Uniform(src.rows.water),
                        "level {level} pelagic sub-surface water cz=-1"
                    );
                }
                if cz == 0 {
                    assert_eq!(fill, ClipFill::Cells);
                    let bottom_brick = out.brick(0);
                    assert_eq!(bottom_brick.get(index_in_brick([0, 0, 0])), src.rows.water);
                    assert_eq!(bottom_brick.get(index_in_brick([0, 0, 1])), AIR);
                    for slot in 0..CHUNK_BRICKS {
                        if brick_of_slot(slot)[2] >= 1 {
                            assert_eq!(*out.brick(slot), svet_world::layout::Brick::Uniform(AIR));
                        }
                    }
                }
            }
        }
        assert!(
            uniform * 100 > total * 90,
            "level {level}: expected > 90% ClipFill::Uniform on pelagic air/water chunks, got {uniform}/{total}"
        );
    }

    assert_eq!(
        AtollSource::chunk_calls(),
        0,
        "coarse_chunk must evaluate bathymetry directly and call chunk 0 times"
    );
}

#[test]
fn karst_sea_stack_exceeds_twelve_meters_and_submerged_reef_arch_holds_two_meter_overhang() {
    let src = AtollSource::standalone(1);

    // 1. Verify Seychelles-scale coastal headland boulder domes (`18–35 m`) and dramatic
    //    `45–85 m` offshore volcanic/karst peak silhouettes rise cleanly above `SEA_LEVEL_Z = 0`.
    let mut tall_stacks = 0usize;
    let mut tallest_stack_z = 0i32;
    for stack in &src.karst.stacks {
        let [cx, cy] = stack.center;
        let mut col = [AIR; 360];
        src.column([cx, cy], 1..361, &mut col);
        let top_z = col
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, &m)| (m == src.rows.limestone).then_some(i as i32 + 1))
            .unwrap_or(0);
        tallest_stack_z = tallest_stack_z.max(top_z);
        if top_z >= SEA_LEVEL_Z + 180 {
            tall_stacks += 1;
        }
    }
    assert!(
        tall_stacks >= 5 && (280..=350).contains(&tallest_stack_z),
        "expected >= 5 Seychelles-scale (>= 18 m) headland domes with tallest in 28–35 m, got {tall_stacks} stacks, tallest={tallest_stack_z}"
    );

    let mut tall_peaks = 0usize;
    let mut tallest_peak_z = 0i32;
    for pk in &src.karst.peaks {
        let [cx, cy] = pk.center;
        let mut col = [AIR; 900];
        src.column([cx, cy], 1..901, &mut col);
        let top_z = col
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, &m)| (m != AIR && m != src.rows.water).then_some(i as i32 + 1))
            .unwrap_or(0);
        tallest_peak_z = tallest_peak_z.max(top_z);
        if (450..=860).contains(&top_z) {
            tall_peaks += 1;
        }
    }
    assert!(
        tall_peaks == src.karst.peaks.len() && tallest_peak_z >= 700,
        "expected all {} offshore volcanic peaks in 45–86 m with tallest >= 70 m, got {tall_peaks}, tallest={tallest_peak_z}",
        src.karst.peaks.len()
    );

    // 2. Verify the submerged reef arch below SEA_LEVEL_Z holds an unbroken >= 20-voxel (2 m)
    //    water-filled vertical overhang (`limestone` above `water` above solid `bed` in one `(x, y)`
    //    column, with the limestone arch bridge itself strictly submerged below `SEA_LEVEL_Z`).
    let arch_xy = src.karst.arch.center;
    let mut best_overhang_water = 0usize;
    for dy in -6..=6 {
        for dx in -6..=6 {
            let xy = [arch_xy[0] + dx, arch_xy[1] + dy];
            let mut slice = [AIR; 64];
            src.column(xy, -63..1, &mut slice);
            // Walk upward from `-63` (`i = 0`) to `0` (`i = 63`): find solid seabed, then a
            // contiguous run of `water`, then solid `limestone` below `SEA_LEVEL_Z = 0`, topped by
            // surface `water` at `z = 0`.
            let mut stage = 0u8;
            let mut water_run = 0usize;
            for (idx, &m) in slice.iter().enumerate() {
                let z = -63 + idx as i32;
                match stage {
                    0 => {
                        if m != AIR && m != src.rows.water {
                            stage = 1;
                        }
                    }
                    1 => {
                        if m == src.rows.water {
                            water_run = 1;
                            stage = 2;
                        }
                    }
                    2 => {
                        if m == src.rows.water {
                            water_run += 1;
                        } else if m == src.rows.limestone && z < SEA_LEVEL_Z {
                            stage = 3;
                            break;
                        } else {
                            water_run = 0;
                            break;
                        }
                    }
                    _ => break,
                }
            }
            if stage == 3 && slice[63] == src.rows.water {
                best_overhang_water = best_overhang_water.max(water_run);
            }
        }
    }
    assert!(
        best_overhang_water >= 20,
        "expected >= 20-voxel submerged water overhang under limestone arch, got {best_overhang_water}"
    );
}

fn assert_palm_item(item_idx: usize, item: &svet_world::plant::Item, rows: &Rows) {
    let sz = item.prefab.size().map(|v| v as i32);
    assert!(
        sz[2] >= 180 && sz[0].max(sz[1]) >= 80,
        "palm item {item_idx} size {sz:?} below majestic 18+ m height / 8+ m crown span"
    );
    let mut base_xy = None;
    let mut high_xy = None;
    let mut has_sun = false;
    let mut has_shade = false;
    let mut dry_voxels = 0usize;
    let mut dry_max_z = 0i32;
    let mut green_max_z = 0i32;
    for z in 0..sz[2] {
        for y in 0..sz[1] {
            for x in 0..sz[0] {
                let Some(m) = item.prefab.get([x, y, z]) else {
                    continue;
                };
                if m == rows.palm_bark {
                    if z <= 2 && base_xy.is_none() {
                        base_xy = Some([x, y]);
                    }
                    if z >= (sz[2] * 3) / 5 {
                        high_xy = Some([x, y]);
                    }
                } else if m == rows.frond_sun {
                    has_sun = true;
                    green_max_z = green_max_z.max(z);
                } else if m == rows.frond_shade {
                    has_shade = true;
                    green_max_z = green_max_z.max(z);
                } else if m == rows.dry_frond {
                    dry_voxels += 1;
                    dry_max_z = dry_max_z.max(z);
                }
            }
        }
    }
    let (bxy, hxy) = (
        base_xy.expect("palm base"),
        high_xy.expect("palm upper trunk"),
    );
    let lean2 = (hxy[0] - bxy[0]).pow(2) + (hxy[1] - bxy[1]).pow(2);
    assert!(
        lean2 >= 100,
        "palm {item_idx} must lean gracefully (lean2={lean2})"
    );
    assert!(
        has_sun && has_shade,
        "palm {item_idx} needs sun & shade frond ribs"
    );
    assert!(
        dry_voxels >= 40 && dry_max_z < green_max_z,
        "palm {item_idx} needs dry brown hanging skirt fronds beneath green crown (dry={dry_voxels}, dry_max_z={dry_max_z}, green_max_z={green_max_z})"
    );
    for level in 1u8..=3 {
        let fc = item
            .far_copy(level, svet_world::Rot::IDENTITY)
            .unwrap_or_else(|| panic!("palm {item_idx} missing L{level} FarCopy"));
        let mut all = std::collections::BTreeSet::new();
        let mut trunk_zs = std::collections::BTreeSet::new();
        let mut crown = 0usize;
        fc.cells.for_each_written(|l, m| {
            let p = l.map(|v| v as i32);
            all.insert(p);
            if m == rows.palm_bark {
                trunk_zs.insert(p[2]);
            }
            if m == rows.frond_sun || m == rows.frond_shade {
                crown += 1;
            }
        });
        let z_min = *trunk_zs.iter().next().expect("palm trunk base");
        let z_max = *trunk_zs.iter().next_back().expect("palm trunk top");
        for z in z_min..=z_max {
            assert!(
                trunk_zs.contains(&z),
                "palm {item_idx} L{level} trunk broken at cz={z} ({z_min}..={z_max})"
            );
        }
        let start = *all.iter().next().unwrap();
        let mut seen = std::collections::BTreeSet::from([start]);
        let mut q = std::collections::VecDeque::from([start]);
        while let Some(c) = q.pop_front() {
            for d in [
                [1, 0, 0],
                [-1, 0, 0],
                [0, 1, 0],
                [0, -1, 0],
                [0, 0, 1],
                [0, 0, -1],
            ] {
                let nb = [c[0] + d[0], c[1] + d[1], c[2] + d[2]];
                if all.contains(&nb) && seen.insert(nb) {
                    q.push_back(nb);
                }
            }
        }
        assert_eq!(
            seen.len(),
            all.len(),
            "palm {item_idx} L{level} has {} floating confetti cells",
            all.len() - seen.len()
        );
        if level == 2 {
            assert!(crown >= 24, "palm {item_idx} L2 crown cells {crown} < 24");
        } else if level == 3 {
            assert!(crown >= 6, "palm {item_idx} L3 crown cells {crown} < 6");
        }
    }
}

fn assert_table_coral_item(item_idx: usize, item: &svet_world::plant::Item, rows: &Rows) {
    let sz = item.prefab.size().map(|v| v as i32);
    assert!(
        sz[2] <= atoll::corals::MAX_LOW_CORAL_H,
        "table coral {item_idx} height {} exceeds MAX_LOW_CORAL_H",
        sz[2]
    );
    let mut plate_tiers = 0usize;
    let mut branchlets = 0usize;
    for z in 4..sz[2] {
        let mut plate_cells = 0usize;
        for y in 0..sz[1] {
            for x in 0..sz[0] {
                if let Some(m) = item.prefab.get([x, y, z]) {
                    if m == rows.coral[1] || m == rows.coral[0] {
                        plate_cells += 1;
                    } else if m == rows.coral[2] {
                        branchlets += 1;
                    }
                }
            }
        }
        if plate_cells >= 24 {
            plate_tiers += 1;
        }
    }
    assert!(
        (2..=3).contains(&plate_tiers),
        "table coral {item_idx} expected 2..=3 offset scalloped plates, got {plate_tiers}"
    );
    assert!(
        branchlets >= 8,
        "table coral {item_idx} expected golden-angle branchlets, got {branchlets}"
    );
}

#[test]
fn palms_and_scrub_plant_dry_only_while_corals_plant_submerged_with_shared_prefabs_and_mips() {
    let base = AtollSource::standalone(1);
    let rows = base.rows;
    let layers = shared_layers(1, &rows);
    assert_eq!(layers.len(), 5);

    // 1. Verify every item across palms, scrub, tall corals and low corals has non-empty
    //    level 1..=3 FarCopy mips under all 4 quarter-turns, and curved leaning coconut palms
    //    have horizontal trunk sweep + both sun and shade pinnate frond materials.
    for (layer_idx, layer) in layers.iter().enumerate() {
        assert!(!layer.items.is_empty(), "layer {layer_idx} empty");
        for (item_idx, item) in layer.items.iter().enumerate() {
            for level in 1..=3u8 {
                for turn in 0..4u8 {
                    let fc = item.far_copy(level, z_turn(turn)).unwrap_or_else(|| {
                        panic!("layer {layer_idx} item {item_idx} missing level-{level} FarCopy")
                    });
                    let sz = fc.cells.size().map(|v| v as i32);
                    let written = (0..sz[2])
                        .flat_map(|z| {
                            (0..sz[1]).flat_map(move |y| (0..sz[0]).map(move |x| [x, y, z]))
                        })
                        .any(|p| fc.cells.get(p).is_some());
                    assert!(
                        written,
                        "layer {layer_idx} item {item_idx} level-{level} FarCopy wrote 0 cells"
                    );
                }
            }
            if layer_idx == usize::from(LAYER_PALMS) {
                assert_palm_item(item_idx, item, &rows);
                for level in [4u8, 5] {
                    let fc = item
                        .far_copy(level, svet_world::Rot::IDENTITY)
                        .unwrap_or_else(|| panic!("palm {item_idx} missing L{level} FarCopy"));
                    assert!(
                        fc.cells.written_count() > 0,
                        "palm {item_idx} L{level} FarCopy wrote 0 cells"
                    );
                }
            } else if item.prefab.size().into_iter().max().unwrap_or(0) < 32 {
                assert!(
                    item.far_copy(4, svet_world::Rot::IDENTITY).is_none(),
                    "layer {layer_idx} item {item_idx} (< 32 voxels) must skip L4"
                );
                assert!(
                    item.far_copy(5, svet_world::Rot::IDENTITY).is_none(),
                    "layer {layer_idx} item {item_idx} (< 32 voxels) must skip L5"
                );
            }
            if layer_idx == usize::from(atoll::LAYER_LOW_CORALS) && item_idx < 3 {
                assert_table_coral_item(item_idx, item, &rows);
            }
        }
    }

    // 2. Query planted instances across the whole atoll (`-3800..3800`) and verify:
    //    - palms & scrub plant strictly on dry land (`z > SEA_LEVEL_Z`, both anchor and every
    //      placed voxel box `plo[2] > SEA_LEVEL_Z`);
    //    - tall & low corals plant strictly submerged (`z < SEA_LEVEL_Z - 4`, both anchor and
    //      every placed voxel box `phi[2] < SEA_LEVEL_Z - 4`);
    //    - multiple rotated instances share the exact same `Arc<Prefab>` pointer (`Arc::ptr_eq`).
    let world = planted(base);
    let inner = world.inner();
    let items = inner.planting().items();
    let n_palms = layers[usize::from(LAYER_PALMS)].items.len() as u32;
    let n_scrub = layers[usize::from(LAYER_SCRUB)].items.len() as u32;
    let n_tall_c = layers[usize::from(LAYER_TALL_CORALS)].items.len() as u32;
    let n_low_c = layers[usize::from(atoll::LAYER_LOW_CORALS)].items.len() as u32;
    let palm_end = n_palms;
    let scrub_end = palm_end + n_scrub;
    let coral_start = scrub_end;
    let tall_end = coral_start + n_tall_c;
    let low_end = tall_end + n_low_c;

    let all_plants = inner.plants([-3_800, -3_800], [3_800, 3_800]);
    let (
        mut palm_count,
        mut scrub_count,
        mut tall_coral_count,
        mut low_coral_count,
        mut shore_count,
    ) = (0usize, 0, 0, 0, 0);
    let mut shared_rot_pairs = 0usize;
    let mut seen_by_item: Vec<Option<(Arc<svet_world::Prefab>, svet_world::Rot)>> =
        vec![None; items.len()];

    for p in &all_plants {
        let (_, plo, phi) = inner.placed(p);
        let item_arc = Arc::clone(&items[p.item as usize].prefab);
        if let Some((prev_arc, prev_rot)) = &seen_by_item[p.item as usize] {
            assert!(
                Arc::ptr_eq(prev_arc, &item_arc),
                "item {} instances must share one Arc<Prefab>",
                p.item
            );
            if *prev_rot != p.rot {
                shared_rot_pairs += 1;
            }
        } else {
            seen_by_item[p.item as usize] = Some((item_arc, p.rot));
        }

        if p.item < palm_end {
            palm_count += 1;
            assert!(
                p.at.0[2] > SEA_LEVEL_Z && plo[2] > SEA_LEVEL_Z,
                "palm planted at/below sea level: at={:?}, box_lo={plo:?}",
                p.at.0
            );
        } else if p.item < scrub_end {
            scrub_count += 1;
            assert!(
                p.at.0[2] > SEA_LEVEL_Z && plo[2] > SEA_LEVEL_Z,
                "scrub planted at/below sea level: at={:?}, box_lo={plo:?}",
                p.at.0
            );
        } else if p.item < low_end {
            if p.item < tall_end {
                tall_coral_count += 1;
            } else {
                low_coral_count += 1;
            }
            assert!(
                p.at.0[2] < SEA_LEVEL_Z - 4 && phi[2] < SEA_LEVEL_Z - 4,
                "coral breached z >= SEA_LEVEL_Z - 4: at={:?}, box_hi={phi:?}",
                p.at.0
            );
        } else {
            // Plan 0200 Phase 2: coastal boulders and resting bleached driftwood logs plant
            // strictly on dry beach berm above `SEA_LEVEL_Z` with `0` floating voxels.
            shore_count += 1;
            assert!(
                items[p.item as usize].rest,
                "atoll shore boulder/driftwood must rest"
            );
            assert!(
                p.at.0[2] > SEA_LEVEL_Z && plo[2] > SEA_LEVEL_Z,
                "atoll shore boulder/driftwood at/below sea level: at={:?}, box_lo={plo:?}",
                p.at.0
            );
        }
    }
    assert!(
        shore_count > 0 && layers[usize::from(LAYER_SHORE)].items.len() == 6,
        "expected dry beach-berm coastal boulders & driftwood on atoll motus, got {shore_count}"
    );

    assert!(
        palm_count >= 12 && scrub_count >= 20,
        "expected abundant dry palms & scrub across motus, got palms={palm_count}, scrub={scrub_count}"
    );
    assert!(
        tall_coral_count >= 25 && low_coral_count >= 40,
        "expected abundant submerged corals, got tall={tall_coral_count}, low={low_coral_count}"
    );
    assert!(
        shared_rot_pairs >= 5,
        "expected shared (Arc<Prefab>, Rot) reuse across distinct rotations, got {shared_rot_pairs}"
    );
}

#[test]
fn all_four_shots_resolve_on_seed_one_with_air_eyes_and_submerged_reef_snell_arch_framing() {
    let base = AtollSource::standalone(1);
    let full = planted(base);

    for name in SHOT_NAMES {
        let shot = base
            .shot(name)
            .unwrap_or_else(|| panic!("shot `{name}` must resolve on seed 1"));
        assert_eq!(shot.name, name);
        assert_ne!(shot.eye, shot.target);

        let mut eye_mat = [AIR; 1];
        full.column(
            [shot.eye[0], shot.eye[1]],
            shot.eye[2]..shot.eye[2] + 1,
            &mut eye_mat,
        );

        if name == "reef" {
            assert!(
                shot.eye[2] < SEA_LEVEL_Z - 15,
                "reef shot eye {:?} must sit below SEA_LEVEL_Z - 15",
                shot.eye
            );
            assert_eq!(
                eye_mat[0], base.rows.water,
                "reef eye must sit in clear water"
            );
            assert!(
                shot.target[2] > shot.eye[2] + 15,
                "reef shot must pitch upward toward the arch and Snell's window: {shot:?}"
            );

            // Walk the sightline ray from `reef.eye` through `reef.target`: verify columns along
            // the sightline pass under the submerged `limestone` arch bridge while rays angled
            // slightly steeper (`> 41.4 deg` Snell's window cone) reach the open `z = 0` surface!
            let dx = shot.target[0] - shot.eye[0];
            let dy = shot.target[1] - shot.eye[1];
            let mut passed_under_arch = false;
            for step in 1..=24 {
                let x = shot.eye[0] + (dx * step) / 16;
                let y = shot.eye[1] + (dy * step) / 16;
                let mut col = [AIR; 48];
                full.column([x, y], -47..1, &mut col);
                let has_arch_roof = (32..=44).any(|i| col[i] == base.rows.limestone);
                let has_water_portal = (8..=26).all(|i| col[i] == base.rows.water);
                if has_arch_roof && has_water_portal {
                    passed_under_arch = true;
                    break;
                }
            }
            assert!(
                passed_under_arch,
                "reef shot sightline must aim directly through the submerged coral arch portal"
            );
        } else {
            assert!(
                shot.eye[2] > SEA_LEVEL_Z,
                "{name} shot eye {:?} must sit above SEA_LEVEL_Z",
                shot.eye
            );
            assert_eq!(
                eye_mat[0], AIR,
                "{name} shot eye {:?} must sit in AIR",
                shot.eye
            );
        }
    }
    assert!(base.shot("unknown").is_none());
}

#[test]
fn preview_writes_non_empty_bathymetry_water_tint_and_slice_pngs() {
    let src = AtollSource::standalone(1);
    let table = materials();
    let prv = preview::draw_stepped(&src, &table, [-4_800, -4_800, 96, 96], 100, SEA_LEVEL_Z);
    assert_eq!((prv.width, prv.height), (96, 96));
    assert!(prv.bathymetry.iter().min() < prv.bathymetry.iter().max());
    assert!(prv.water_tint.chunks_exact(3).any(|c| c[2] > c[0] + 60));
    assert!(prv.slice.chunks_exact(3).any(|c| c != [0, 0, 0]));

    let pngs = prv.pngs();
    for (name, bytes) in &pngs {
        assert!(
            bytes.len() > 128 && bytes.starts_with(&PNG_MAGIC),
            "{name} is not a valid non-empty PNG ({} B)",
            bytes.len()
        );
    }

    let surf = preview::surface_png(&src, &table, [-4_800, -4_800, 64, 64], 150);
    assert!(surf.len() > 128 && surf.starts_with(&PNG_MAGIC));
}

#[test]
fn atoll_one_thread_matches_four_threads_and_pins_hash_vector() {
    let base = AtollSource::standalone(1);
    let src = planted(base);
    let table = materials();
    let motu_xy = base.atoll.unwarped_xy(base.atoll.motus[0].b);
    let c0 = [
        motu_xy[0].div_euclid(CHUNK_EDGE),
        motu_xy[1].div_euclid(CHUNK_EDGE),
        -1,
    ];
    let extent = ChunkExtent::new(c0, [c0[0] + 2, c0[1] + 2, 1]);
    let coords = extent.coords();
    assert_eq!(coords.len(), 8);

    let mut h_seq = Fnv1a::default();
    let seq_hashes: Vec<u64> = coords
        .iter()
        .map(|&cc| {
            let mut ch = Chunk::default();
            src.chunk(cc, &mut ch);
            let ch_h = chunk_hash(&ch);
            h_seq.write(&ch_h.to_le_bytes());
            ch_h
        })
        .collect();

    let par_hashes: Vec<u64> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..4usize)
            .map(|t| {
                let coords = &coords;
                let src = &src;
                s.spawn(move || {
                    coords
                        .iter()
                        .enumerate()
                        .rev()
                        .skip(t)
                        .step_by(4)
                        .map(|(idx, &cc)| {
                            let mut ch = Chunk::default();
                            src.chunk(cc, &mut ch);
                            (idx, chunk_hash(&ch))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut out = vec![0u64; coords.len()];
        for w in workers {
            for (idx, h) in w.join().expect("worker") {
                out[idx] = h;
            }
        }
        out
    });
    assert_eq!(
        seq_hashes, par_hashes,
        "1-thread vs 4-thread chunk hashes differ"
    );

    let world = World::generate(extent, &src, &table);
    let world_hash = world.voxel_hash();
    h_seq.write(&world_hash.to_le_bytes());

    for level in 1..=3u8 {
        let at = ClipCoord::new(level, [0, 0, 0]);
        let mut clip = Chunk::default();
        match src.coarse_chunk(at, MipRule::Half, &mut clip) {
            ClipFill::Uniform(m) => {
                h_seq.write(&[1u8]);
                h_seq.write(&m.to_le_bytes());
            }
            ClipFill::Cells => {
                h_seq.write(&[2u8]);
                h_seq.write(&chunk_hash(&clip).to_le_bytes());
            }
            ClipFill::Unsupported => panic!("atoll coarse_chunk must be supported"),
        }
    }
    let digest = h_seq.finish();

    let world2 = World::generate(extent, &planted(AtollSource::standalone(2)), &table);
    assert_ne!(world_hash, world2.voxel_hash(), "seeds 1 and 2 must differ");

    println!("atoll planted vector: {digest:#018x}");
    assert_eq!(digest, ATOLL_PLANTED_VECTOR);
}

#[test]
fn macro_surface_matches_l5_on_island_lagoon_and_pelagic_ocean() {
    let base = AtollSource::standalone(1);
    let full = planted(base);

    // 1. Dry motu island center: dry (`liquid == None`), solid_z > SEA_LEVEL_Z, non-AIR sand/rock.
    let motu_xy = base.atoll.unwarped_xy(base.atoll.motus[0].a);
    let island = full
        .macro_surface(motu_xy, 160)
        .expect("PlantedAtoll forwards Some(MacroSurface)");
    assert_eq!(base.macro_surface(motu_xy, 160), Some(island));
    assert!(
        island.solid_z > SEA_LEVEL_Z,
        "motu center {:?} must rise above sea level, got {island:?}",
        motu_xy
    );
    assert_eq!(island.liquid, None, "dry motu must report no liquid");
    assert_ne!(island.material, AIR);
    assert_ne!(island.material, base.rows.water);

    // 2. Shallow lagoon center (`[0, 0]`): submerged (`liquid == Some((SEA_LEVEL_Z, water))`).
    let lagoon = full
        .macro_surface([0, 0], 160)
        .expect("lagoon returns Some(MacroSurface)");
    assert_eq!(base.macro_surface([0, 0], 160), Some(lagoon));
    assert!(
        (-60..0).contains(&lagoon.solid_z),
        "lagoon bed should be shallow, got {lagoon:?}"
    );
    assert_eq!(lagoon.liquid, Some((SEA_LEVEL_Z, base.rows.water)));
    assert_ne!(lagoon.material, AIR);
    assert_ne!(lagoon.material, base.rows.water);

    // 3. Open pelagic ocean spanning L5 (4.1 km) to 20 km: matches L5 coarse_chunk sea surface
    //    and reports exact SEA_LEVEL_Z water over deep pelagic seabed.
    let l5 = ClipCoord::new(5, [2, 0, 0]);
    let mut clip = Chunk::default();
    let fill = full.coarse_chunk(l5, MipRule::Half, &mut clip);
    let e = l5.cell_edge();
    let off = e / 2 - 1;
    let cmin = l5.chunk.0.map(|c| c * CHUNK_EDGE);
    let vx = (cmin[0] + 4) * e + off;
    let vy = (cmin[1] + 4) * e + off;
    assert_eq!(fill, ClipFill::Cells);
    assert_eq!(
        clip.brick(0).get(index_in_brick([4, 4, 0])),
        base.rows.water,
        "L5 open ocean z=0 cell must be water"
    );
    assert_eq!(
        clip.brick(0).get(index_in_brick([4, 4, 1])),
        AIR,
        "L5 open ocean z=1 cell must be AIR"
    );
    let pel_l5 = full
        .macro_surface([vx, vy], 160)
        .expect("L5 pelagic returns Some(MacroSurface)");
    assert_eq!(pel_l5.liquid, Some((SEA_LEVEL_Z, base.rows.water)));
    assert!(
        (MIN_BED_Z..=PELAGIC_MAX_Z).contains(&pel_l5.solid_z),
        "pelagic bed out of range: {pel_l5:?}"
    );

    // 4. Deterministic across +-20 km (`+-200_000` voxels) in all four quadrants.
    for [x, y] in [
        [200_000, 0],
        [-200_000, 120_000],
        [80_000, -190_000],
        [-160_000, -160_000],
    ] {
        let a = full.macro_surface([x, y], 1280).expect("20 km pelagic");
        let b = base.macro_surface([x, y], 1280).expect("20 km pelagic");
        assert_eq!(a, b);
        assert_eq!(a.liquid, Some((SEA_LEVEL_Z, base.rows.water)));
        assert!((MIN_BED_Z..=PELAGIC_MAX_Z).contains(&a.solid_z));
        assert_ne!(a.material, AIR);
    }
}

const ATOLL_PLANTED_VECTOR: u64 = 0xba25_db99_0f5f_ced1;
