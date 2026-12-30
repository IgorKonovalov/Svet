//! Phase 1 verification of Notre-Dame stained-glass RLE colour maps, `192` `TRANSLUCENT`
//! glass rows, `<= 256` total scene materials, `PackedClass::Wide` brick packing on multi-hue
//! rose panes, zero opaque emitter flags on glass rows, and chromatic calibration of the
//! West, North and South Roses plus clerestory lancets (`ADR-0132`, `ADR-0131`, `Plan 0179 Phase 1`).

use notre_dame::{
    GLASS_ROW_COUNT, NotreDameSource, RoseKind,
    glass::{PIXEL_LEAD_CAME, RAW_GLASS_ASSETS, rose_plate, rose_plate_for, rose_raw_pixel},
    materials,
    plan::CROSSING_MID_X,
    shot,
    tracery::{ROSE_CENTER_Z, TRANSEPT_ROSE_RADIUS, WEST_ROSE_RADIUS},
};
use svet_world::{
    AIR, ChunkCoord, MAX_MATERIALS, MaterialFlags, WorldSource,
    layout::{Brick, Chunk},
    packed::PackedClass,
};

#[test]
fn glass_palette_fits_256_materials_all_translucent_non_emitting_and_rle_under_128_kib() {
    let table = materials();
    assert!(
        table.len() <= 256,
        "Notre-Dame scene material count {} exceeds 256 ceiling",
        table.len()
    );
    assert!(
        table.len() <= MAX_MATERIALS,
        "Notre-Dame scene material count {} exceeds MAX_MATERIALS ({MAX_MATERIALS})",
        table.len()
    );

    let src = NotreDameSource::standalone(1);
    let rows = src.rows;
    let plate = rose_plate(&rows);
    assert_eq!(plate.radius_vox, TRANSEPT_ROSE_RADIUS);
    assert_eq!(plate.grid_edge, 258);
    assert_eq!(plate.base_material, rows.glass_base);
    let west_plate = rose_plate_for(RoseKind::West, &rows);
    assert_eq!(west_plate.radius_vox, WEST_ROSE_RADIUS);

    // Every one of the 192 stained-glass rows must carry `TRANSLUCENT`, zero `LIQUID`, and
    // zero emission (never an opaque emitter hack!).
    for idx in 0..GLASS_ROW_COUNT {
        let id = rows.glass(idx as u8);
        let m = table.get(id).expect("stained-glass row exists");
        assert!(
            m.flags.contains(MaterialFlags::TRANSLUCENT),
            "row `{}` (id {id}) missing MaterialFlags::TRANSLUCENT",
            m.name
        );
        assert!(
            !m.flags.contains(MaterialFlags::LIQUID),
            "row `{}` (id {id}) must not set MaterialFlags::LIQUID",
            m.name
        );
        assert_eq!(
            m.emission,
            [0.0, 0.0, 0.0],
            "row `{}` (id {id}) must have zero emission (got {:?})",
            m.name,
            m.emission
        );
        assert!(
            m.opacity >= 0.30 && m.opacity <= 0.80,
            "row `{}` opacity {} out of stained-glass range",
            m.name,
            m.opacity
        );
    }

    // Dark lead cames are opaque, non-emitting structural glazing bars.
    let came = table.get(rows.lead_came).expect("nd-lead-came exists");
    assert!(!came.flags.contains(MaterialFlags::TRANSLUCENT));
    assert_eq!(came.emission, [0.0, 0.0, 0.0]);

    // Total committed RLE glass maps under `assets/glass/` must stay strictly `< 128 KiB`.
    let total_rle_bytes: usize = RAW_GLASS_ASSETS.iter().map(|(_, b)| b.len()).sum();
    assert!(
        total_rle_bytes > 4096 && total_rle_bytes < 128 * 1024,
        "total RLE glass assets ({total_rle_bytes} B) must be > 4 KiB and < 128 KiB"
    );

    // `--shot north-rose` and `--shot south-rose` resolve and stand in unobstructed air.
    for name in ["north-rose", "south-rose"] {
        let s = shot(name).unwrap_or_else(|| panic!("missing shot `{name}`"));
        assert_eq!(
            src.material(s.eye),
            AIR,
            "shot `{name}` eye {:?} is obstructed",
            s.eye
        );
    }
}

#[test]
fn rose_windows_pack_wide_bricks_and_preserve_north_cobalt_and_south_ruby_sapphire_chromatics() {
    let table = materials();
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;
    let mut chunk = Chunk::uniform(AIR);

    // 1. Multi-hue rose chunks must produce `PackedClass::Wide` bricks (> 16 distinct materials
    // per 8x8x8 brick) across all three 12.9 m Rose Windows (West, North and South).
    let west_coords: Vec<ChunkCoord> = (-2..=1)
        .flat_map(|cy| (6..=9).map(move |cz| ChunkCoord([0, cy, cz])))
        .collect();
    let north_coords: Vec<ChunkCoord> = (20..=23)
        .flat_map(|cx| (6..=9).map(move |cz| ChunkCoord([cx, 8, cz])))
        .collect();
    let south_coords: Vec<ChunkCoord> = (20..=23)
        .flat_map(|cx| (6..=9).map(move |cz| ChunkCoord([cx, -9, cz])))
        .collect();
    let rose_windows: [(&str, &[ChunkCoord]); 3] = [
        ("West Rose", &west_coords),
        ("North Rose", &north_coords),
        ("South Rose", &south_coords),
    ];
    for (label, coords) in rose_windows {
        let mut wide_bricks = 0usize;
        let mut glass_bricks = 0usize;
        let mut saw_lead_came = false;
        for &coord in coords {
            src.chunk(coord, &mut chunk);
            for brick in chunk.bricks() {
                if let Brick::Full(packed) = brick {
                    if packed.class() == PackedClass::Wide {
                        wide_bricks += 1;
                    }
                    let mut has_glass = false;
                    for i in 0..512 {
                        let m = packed.get(i);
                        if m == rows.lead_came {
                            saw_lead_came = true;
                        }
                        if m >= rows.glass_base && m < rows.glass_base + GLASS_ROW_COUNT as u16 {
                            has_glass = true;
                        }
                    }
                    if has_glass {
                        glass_bricks += 1;
                    }
                }
            }
        }
        assert!(
            wide_bricks >= 6,
            "{label} packed only {wide_bricks} PackedClass::Wide bricks (expected >= 6)"
        );
        assert!(
            glass_bricks >= 64 && saw_lead_came,
            "{label} missing glazed bricks ({glass_bricks}) or dark lead cames ({saw_lead_came})"
        );
    }

    // 2. Clerestory lancet window (`x = 526`, inside the eastern twin lancet of Bay 3,
    // `u_signed = +20`, South clerestory wall `y in -144..=-120`, `z in 450..540`) holds
    // `TRANSLUCENT` stained glass behind limestone bar tracery.
    let mut clerestory_glass = 0usize;
    for y in -144..=-120 {
        for z in 450..540 {
            let m = src.material([526, y, z]);
            if m >= rows.glass_base && m < rows.glass_base + GLASS_ROW_COUNT as u16 {
                clerestory_glass += 1;
            }
        }
    }
    assert!(
        clerestory_glass > 40,
        "Nave clerestory lancet missing stained glass ({clerestory_glass} voxels)"
    );

    // 3. Budget check: across a representative 3 x 5 x 5 South Transept + South Rose slice,
    // `PackedClass::Wide` stays well under `< 3 %` of `Full` bricks (keeps `glass.rs` `< 2 s`).
    let mut total_full = 0usize;
    let mut total_wide = 0usize;
    for cz in 4..9 {
        for cy in -9..-4 {
            for cx in 21..24 {
                src.chunk(ChunkCoord([cx, cy, cz]), &mut chunk);
                for brick in chunk.bricks() {
                    if let Brick::Full(packed) = brick {
                        total_full += 1;
                        if packed.class() == PackedClass::Wide {
                            total_wide += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(
        total_wide > 0 && total_wide * 100 < total_full * 3,
        "PackedClass::Wide ratio {total_wide}/{total_full} must be > 0 and < 3% of Full bricks"
    );

    // 4. Chromatic calibration of decoded plates:
    // - North Rose is overwhelmingly Chartres cobalt/sapphire (mean transmitted B > 3.0 * R)
    // - South Rose carries substantial pure ruby (R > 2.0 * B) AND pure sapphire (B > 2.0 * R)
    //   petals/medallions plus dark lead cames.
    let glass_t = |px: u8| -> [f32; 3] {
        let m = table.get(rows.glass(px)).expect("glass row");
        let dens = 0.25 + m.opacity;
        [
            m.albedo[0].powf(dens),
            m.albedo[1].powf(dens),
            m.albedo[2].powf(dens),
        ]
    };

    let (mut nr, mut nb, mut n_cnt) = (0.0f64, 0.0f64, 0usize);
    let (mut s_ruby, mut s_sapph, mut s_cames) = (0usize, 0usize, 0usize);
    for dv in -129..129 {
        for du in -129..129 {
            let np = rose_raw_pixel(RoseKind::North, du, dv);
            if usize::from(np) < GLASS_ROW_COUNT {
                let t = glass_t(np);
                nr += f64::from(t[0]);
                nb += f64::from(t[2]);
                n_cnt += 1;
            }
            let sp = rose_raw_pixel(RoseKind::South, du, dv);
            if sp == PIXEL_LEAD_CAME {
                s_cames += 1;
            } else if usize::from(sp) < GLASS_ROW_COUNT {
                let t = glass_t(sp);
                if t[0] > 2.0 * t[2] {
                    s_ruby += 1;
                }
                if t[2] > 2.0 * t[0] {
                    s_sapph += 1;
                }
            }
        }
    }
    assert!(
        n_cnt > 40_000 && nb > 3.0 * nr,
        "North Rose transmitted cobalt ratio B/R = {:.2} (n={n_cnt}) must exceed 3.0",
        nb / nr.max(1e-6)
    );
    assert!(
        s_ruby > 15_000 && s_sapph > 15_000 && s_cames > 1000,
        "South Rose must hold rich ruby ({s_ruby}), sapphire ({s_sapph}) and lead cames ({s_cames})"
    );

    // 5. Verify South Rose and North Rose world coordinates actually place glass at y = -518/+518.
    let north_m = src.material([CROSSING_MID_X + 60, 518, ROSE_CENTER_Z + 25]);
    let south_m = src.material([CROSSING_MID_X + 60, -518, ROSE_CENTER_Z + 25]);
    assert!(
        table.flags(north_m).contains(MaterialFlags::TRANSLUCENT) || north_m == rows.lead_came,
        "North Rose center pane missing glass/came (got {north_m})"
    );
    assert!(
        table.flags(south_m).contains(MaterialFlags::TRANSLUCENT) || south_m == rows.lead_came,
        "South Rose center pane missing glass/came (got {south_m})"
    );
}
