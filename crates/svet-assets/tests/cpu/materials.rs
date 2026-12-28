//! The material table file (ADR-0065): the fly-through's file against the showcase's rows,
//! the castle's file, the canonical round trip, and errors that name their lines.

use svet_assets::{MaterialFile, srgb_to_linear};
use svet_world::{Material, MaterialFlags};

fn flythrough_file() -> String {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/flythrough/assets/materials.txt"
    );
    std::fs::read_to_string(p).expect("the fly-through's materials.txt reads")
}

fn castle_file() -> String {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/castle/assets/materials.txt"
    );
    std::fs::read_to_string(p).expect("the castle's materials.txt reads")
}

/// The file's first seven rows as the fly-through writes them in Rust (`scene.rs`): the
/// cave's four rows with the ore emissive, then the showcase's crystal, amethyst and ember.
fn showcase_rows() -> Vec<Material> {
    let row = |name: &str, albedo: [f32; 3], roughness: f32, emission: [f32; 3]| Material {
        albedo,
        roughness,
        emission,
        ..Material::named(name)
    };
    vec![
        Material {
            hardness: 580,
            density: 2450,
            friction: 184,
            restitution: 8,
            compressive_strength: 2600,
            tensile_strength: 190,
            debris: 4,
            ..row("rock", [0.42, 0.38, 0.34], 1.0, [0.0; 3])
        },
        row("ore", [0.72, 0.45, 0.20], 1.0, [1.6, 0.9, 0.35]),
        Material {
            flags: MaterialFlags::INDESTRUCTIBLE,
            ..row("shell", [0.12, 0.12, 0.14], 1.0, [0.0; 3])
        },
        Material {
            hardness: 300,
            density: 2100,
            friction: 198,
            restitution: 4,
            compressive_strength: 1350,
            tensile_strength: 100,
            debris: 4,
            ..row("rubble", [0.36, 0.33, 0.30], 1.0, [0.0; 3])
        },
        row("crystal", [0.35, 0.75, 0.85], 0.16, [0.14, 0.64, 0.8]),
        row("amethyst", [0.45, 0.25, 0.60], 0.16, [0.3, 0.1, 0.55]),
        row("ember", [0.60, 0.22, 0.10], 0.55, [1.0, 0.12, 0.03]),
    ]
}

/// Plan 0083 Phase 2 done-when 1: the fly-through's `materials.txt` holds the cave's and the
/// showcase's first rows row for row (id, name, every field) as its first seven, has unique
/// non-empty names including the core scene anchor rows, and `canonical` / `of_table` round-trip.
#[test]
fn a_table_file_round_trips() {
    let file = MaterialFile::parse(&flythrough_file()).expect("parses");
    let want = showcase_rows();
    for (i, w) in want.iter().enumerate() {
        assert_eq!(&file.rows[i], w, "row {}", i + 1);
        assert_eq!(file.row(&w.name).map(|(id, _)| id), Some(i as u16 + 1));
    }
    let table = file.table();
    assert_eq!(table.len(), 1 + file.rows.len());
    assert_eq!(table.get(5).unwrap().name, "crystal");
    let mut seen = std::collections::HashSet::with_capacity(file.rows.len());
    for row in &file.rows {
        assert!(!row.name.is_empty(), "material row name must be non-empty");
        assert!(
            seen.insert(row.name.as_str()),
            "duplicate material row `{}`",
            row.name
        );
    }
    for anchor in [
        "grass",
        "soil",
        "bark",
        "leaf",
        "showcase rock",
        "showcase ore",
        "ore dim",
        "ore beacon",
        "walker",
        "walker eye",
        "scots pine leaf 1",
        "blue spruce leaf 3",
    ] {
        assert!(
            file.row(anchor).is_some(),
            "expected anchor material `{anchor}` in fly-through materials.txt"
        );
    }
    let text = file.canonical();
    assert_eq!(MaterialFile::parse(&text).unwrap(), file);
    assert_eq!(MaterialFile::of_table(&table), file);
    // The castle's rows live in its own file, read the same way.
    let castle = MaterialFile::parse(&castle_file()).expect("the castle's file parses");
    let glass = castle.row("castle glass").unwrap().1;
    assert!(glass.flags.contains(MaterialFlags::TRANSLUCENT));
    assert_eq!(glass.emission, [0.0; 3]);
    assert_eq!(MaterialFile::parse(&castle.canonical()).unwrap(), castle);
}

/// Every field and flag, written and read back; `color` decodes sRGB exactly.
#[test]
fn every_field_reads() {
    let text = "\
material a b  # a comment
  color #808080   # mid grey
  roughness 0.25
  metallic 0.75
  emission 1 2 3
  opacity 0.5
  hardness 450
  acoustic 0.1 0.6 0
  payload 18446744073709551615
  density 2500
  friction 200
  restitution 64
  compressive_strength 4000
  tensile_strength 900
  debris 4
  flags indestructible translucent
material plain
";
    let file = MaterialFile::parse(text).unwrap();
    let a = &file.rows[0];
    assert_eq!(a.name, "a b");
    assert_eq!(a.albedo, [srgb_to_linear(128); 3]);
    assert_eq!(
        (a.roughness, a.metallic, a.emission, a.opacity, a.hardness),
        (0.25, 0.75, [1.0, 2.0, 3.0], 0.5, 450)
    );
    assert_eq!(a.acoustic, [0.1, 0.6, 0.0]);
    assert_eq!(a.payload, u64::MAX);
    assert_eq!(
        (
            a.density,
            a.friction,
            a.restitution,
            a.compressive_strength,
            a.tensile_strength,
            a.debris
        ),
        (2500, 200, 64, 4000, 900, 4)
    );
    assert_eq!(a.flags, MaterialFlags(3));
    assert_eq!(file.rows[1], Material::named("plain"));
    assert_eq!(MaterialFile::parse(&file.canonical()).unwrap(), file);
}

/// Plan 0083 Phase 2 done-when 2: a bad line names itself.
#[test]
fn a_bad_line_names_itself() {
    let fails = |t: &str| MaterialFile::parse(t).unwrap_err();
    let e = fails("material rock\n  roughness 1\n  color #12\n");
    assert_eq!(e.line, 3);
    assert!(e.message.contains("6 hex digits"), "{e}");
    assert!(e.to_string().starts_with("materials line 3: "), "{e}");
    let e = fails("material rock\n  flags glow\n");
    assert_eq!(e.line, 2);
    assert!(e.message.contains("`glow`"), "{e}");
    let e = fails("material rock\nmaterial ore\nmaterial rock\n");
    assert_eq!(e.line, 3);
    assert!(
        e.message.contains("`rock`") && e.message.contains("twice"),
        "{e}"
    );
    let e = fails("  albedo 1 1 1\n");
    assert_eq!(e.line, 1);
    let e = fails("material rock\n  albedo 1 1\n");
    assert_eq!(e.line, 2);
    let e = fails("material rock\n  shiny 1\n");
    assert!(e.message.contains("`shiny`"), "{e}");
    let e = fails("material rock\n  roughness x\n");
    assert!(e.message.contains("`x`"), "{e}");
    let e = fails("material\n");
    assert_eq!(e.line, 1);
    let e = fails("material rock\n  friction 300\n");
    assert_eq!(e.line, 2);
    assert!(e.message.contains("`300`"), "{e}");
    let e = fails("material rock\n  density -5\n");
    assert_eq!(e.line, 2);
    assert!(e.message.contains("`-5`"), "{e}");
    let e = fails("material rock\n  debris 1 2\n");
    assert_eq!(e.line, 2);
    assert!(e.message.contains("`debris`"), "{e}");
}

/// Plan 0148 Phase 2 / Plan 0191 Phase 4: `MaterialFile::parse` refuses files with more than
/// `MAX_MATERIALS - 1` (4,095) non-air rows so `MaterialTable::push` never panics at the 4,096
/// table slab cap.
#[test]
fn material_file_refuses_more_than_max_materials_rows() {
    use std::fmt::Write as _;
    let max_non_air = svet_world::MAX_MATERIALS - 1;
    let mut text = String::with_capacity((max_non_air + 1) * 16);
    for i in 0..max_non_air {
        let _ = writeln!(text, "material m{i}");
    }
    assert_eq!(MaterialFile::parse(&text).unwrap().rows.len(), max_non_air);
    let _ = writeln!(text, "material m{max_non_air}");
    let err = MaterialFile::parse(&text).unwrap_err();
    assert_eq!(err.line, max_non_air + 1);
    assert!(err.message.contains(&max_non_air.to_string()), "{err}");
}

#[test]
fn liquid_keywords_and_ruins_water_round_trip() {
    use svet_world::LiquidOptics;
    let text = "\
material clear pond
  color #2f5f7a
  flags liquid
  ior 1.333
  absorption 0.45 0.06 0.02
  scattering 0.04
  wave_scale 0.5
";
    let file = MaterialFile::parse(text).expect("liquid material parses");
    let (_, water) = file.row("clear pond").expect("clear pond row");
    assert_eq!(
        water.flags,
        MaterialFlags::TRANSLUCENT | MaterialFlags::LIQUID
    );
    assert_eq!(
        water.liquid,
        Some(LiquidOptics {
            absorption_m: [0.45, 0.06, 0.02],
            scattering_m: 0.04,
            ior: 1.333,
            wave_scale: 0.5,
        })
    );
    assert_eq!(MaterialFile::parse(&file.canonical()).unwrap(), file);

    let ruins_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/ruins/assets/materials.txt"
    );
    let ruins_text = std::fs::read_to_string(ruins_path).expect("ruins materials.txt reads");
    let ruins = MaterialFile::parse(&ruins_text).expect("ruins materials.txt parses");
    let (_, rw) = ruins.row("water").expect("ruins water row");
    assert!(rw.is_translucent());
    assert!(rw.is_liquid());
    assert_eq!(rw.liquid, Some(LiquidOptics::default()));
    assert_eq!(MaterialFile::parse(&ruins.canonical()).unwrap(), ruins);

    let bad_ior = MaterialFile::parse("material w\n  ior 0.5\n").unwrap_err();
    assert_eq!(bad_ior.line, 2);
}

#[test]
fn metallic_validation_and_vox_metal_mapping() {
    use svet_assets::vox::VoxMaterialKind;
    use svet_assets::{DEFAULT_EMISSION_FACTOR, VoxFile, palette_row};

    let hi = MaterialFile::parse("material g\n  metallic 1.2\n").unwrap_err();
    assert_eq!(hi.line, 2);
    assert!(hi.message.contains("0..=1"), "{hi}");
    let lo = MaterialFile::parse("material g\n  metallic -0.1\n").unwrap_err();
    assert_eq!(lo.line, 2);
    let nz = MaterialFile::parse("material g\n  metallic -0.0\n").expect("-0.0 parses");
    assert_eq!(nz.row("g").unwrap().1.metallic.to_bits(), 0.0_f32.to_bits());

    let mut vox = VoxFile::default();
    vox.palette[1] = [240, 195, 70, 255];
    vox.materials[1].kind = VoxMaterialKind::Metal { rough: 0.2 };
    vox.palette[2] = [180, 180, 180, 255];
    vox.materials[2].kind = VoxMaterialKind::Diffuse;

    let gold = palette_row(&vox, 1, DEFAULT_EMISSION_FACTOR);
    assert_eq!(gold.metallic, 1.0);
    assert_eq!(gold.roughness, 0.2);

    let matte = palette_row(&vox, 2, DEFAULT_EMISSION_FACTOR);
    assert_eq!(matte.metallic, 0.0);
    assert_eq!(matte.roughness, 1.0);
}
