//! Pure integer unit tests for [`CrystalCaveSource`], whole glowing + whole transparent
//! same-hue prism pairing, interlocking multi-beam Naica sprays, basal rosettes, and bare rock.

use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::{AIR, BRICK_EDGE, CHUNK_EDGE, MaterialId, WorldSource};

use crate::cave::ROCK;
use crate::showcase::{AMETHYST, CRYSTAL};

use super::habits::build_rosette;
use super::prism::{FacetSpec, Prism};
use super::{
    AMETHYST_SHEATH, CRYSTAL_HUES, CRYSTAL_SHEATH, CRYSTAL_SHEATHS, CrystalCaveSource,
    is_crystal_core, is_crystal_material, is_crystal_sheath, sheath_of,
};

#[test]
fn whole_glowing_and_whole_translucent_prisms_stay_pure_per_prism() {
    let spec = FacetSpec::new(6, 1750, 84, 520, 0, 0);
    let glowing = Prism::new([0, 0, 0], [0, 0, 80], spec, CRYSTAL);
    let glass = Prism::translucent([0, 0, 0], [0, 0, 80], spec, CRYSTAL);

    // Axis centerline, flanks and chisel tip are 100% pure per prism (no coaxial core/sheath).
    assert_eq!(glowing.eval_at([0, 0, 30]), Some(CRYSTAL));
    assert_eq!(glowing.eval_at([0, 5, 30]), Some(CRYSTAL));
    assert_eq!(glowing.eval_at([3, 0, 30]), Some(CRYSTAL));
    assert_eq!(glass.eval_at([0, 0, 30]), Some(CRYSTAL_SHEATH));
    assert_eq!(glass.eval_at([0, 5, 30]), Some(CRYSTAL_SHEATH));
    assert_eq!(glass.eval_at([3, 0, 30]), Some(CRYSTAL_SHEATH));

    let (mut g_hits, mut t_hits) = (0usize, 0usize);
    for z in 68..=79 {
        for y in -6..=6 {
            for x in -6..=6 {
                if let Some(m) = glowing.eval_at([x, y, z]) {
                    assert_eq!(m, CRYSTAL, "glowing prism must stay 100% glowing");
                    g_hits += 1;
                }
                if let Some(m) = glass.eval_at([x, y, z]) {
                    assert_eq!(m, CRYSTAL_SHEATH, "translucent prism must stay 100% glass");
                    t_hits += 1;
                }
            }
        }
    }
    assert!(g_hits > 20 && g_hits == t_hits, "matched faceted tips");

    // A rosette of hue `AMETHYST` pairs ~40% whole glowing + ~60% whole translucent blades of
    // the exact same hue (`AMETHYST` and `AMETHYST_SHEATH`, zero mismatched hues).
    let mut ros = Vec::new();
    build_rosette([0, 0, 0], [0, 0, 1], AMETHYST, 1, [1, 2, 3], 42, &mut ros);
    let glowing_n = ros.iter().filter(|p| p.mat == AMETHYST).count();
    let glass_n = ros.iter().filter(|p| p.mat == AMETHYST_SHEATH).count();
    let rock_n = ros.iter().filter(|p| p.mat == ROCK).count();
    assert_eq!(glowing_n + glass_n + rock_n, ros.len());
    assert!(
        glowing_n >= 4 && glass_n >= 6,
        "glow={glowing_n} glass={glass_n}"
    );
}

#[test]
fn chunk_matches_material_and_populates_all_seven_cores_and_sheaths() {
    let src = CrystalCaveSource::new(1);
    let mut counts = [0u64; 24];
    // Span atrium + 128-voxel macro-cell boundary (`cx = 0..=3`, `x = 0..256`).
    for coord in svet_world::ChunkExtent::new([0, -1, -1], [4, 2, 2]).coords() {
        let mut chunk = Chunk::default();
        src.chunk(coord, &mut chunk);
        let base = coord.min_voxel().0;
        for slot in 0..CHUNK_BRICKS {
            let bm = brick_of_slot(slot);
            let br = chunk.brick(slot);
            for idx in 0..512 {
                counts[usize::from(br.get(idx))] += 1;
            }
            if slot % 16 == 0 {
                for off in [[0, 0, 0], [3, 5, 2], [7, 7, 7]] {
                    let p = [0, 1, 2].map(|k| base[k] + bm[k] * BRICK_EDGE + off[k]);
                    let idx = (off[2] * 64 + off[1] * 8 + off[0]) as usize;
                    assert_eq!(br.get(idx), src.material(p), "mismatch at {p:?}");
                }
            }
        }
    }
    for &h in &CRYSTAL_HUES {
        assert!(counts[usize::from(h)] > 0, "missing crystal core hue {h}");
    }
    for &sh in &CRYSTAL_SHEATHS {
        assert!(
            counts[usize::from(sh)] > 0,
            "missing crystal sheath hue {sh}"
        );
    }
}

#[test]
fn naica_habits_span_multi_beam_sprays_rosettes_and_bare_rock_without_lone_sticks() {
    let src = CrystalCaveSource::new(1);
    let (mut short_rosette, mut mega_beams, mut spray_cells) = (0usize, 0usize, 0usize);
    let (mut bare_cavern_chunks, mut mixed_cavern_chunks) = (0usize, 0usize);
    let mut seen_cores = [false; 24];
    let mut seen_sheaths = [false; 24];

    // Check every macro cell in a wide procedural band: zero isolated single mega-beams, and
    // every spray pairs whole glowing and whole translucent beams of the exact same hue.
    for mz in -2..=2 {
        for my in -2..=2 {
            for mx in 2..=10 {
                let mut cell_prisms = Vec::new();
                src.mega_cell_prisms([mx, my, mz], &mut cell_prisms);
                let cell_megas: Vec<&Prism> = cell_prisms
                    .iter()
                    .filter(|p| p.mat != ROCK && p.len_vox >= 60)
                    .collect();
                assert!(
                    cell_megas.is_empty() || cell_megas.len() >= 2,
                    "isolated single mega-beam in macro cell [{mx}, {my}, {mz}]: {}",
                    cell_megas.len()
                );
                if cell_megas.len() >= 2 {
                    spray_cells += 1;
                    let glow_beam = cell_megas
                        .iter()
                        .find(|p| is_crystal_core(p.mat))
                        .expect("spray has >= 1 whole glowing mega-beam");
                    let expected_glass = sheath_of(glow_beam.mat);
                    assert!(
                        cell_megas.iter().any(|p| p.mat == expected_glass),
                        "spray in [{mx}, {my}, {mz}] missing same-hue translucent twin {expected_glass}"
                    );
                    for pr in &cell_prisms {
                        if pr.mat != ROCK {
                            assert!(
                                pr.mat == glow_beam.mat || pr.mat == expected_glass,
                                "spray in [{mx}, {my}, {mz}] mixed hue {} with {}",
                                pr.mat,
                                glow_beam.mat
                            );
                        }
                    }
                    let cell_roots = cell_prisms
                        .iter()
                        .filter(|p| p.mat != ROCK && p.len_vox < 45)
                        .count();
                    assert!(
                        cell_roots >= 12,
                        "mega-beam spray in [{mx}, {my}, {mz}] lacks basal rosettes: {cell_roots}"
                    );
                }
            }
        }
    }
    assert!(
        spray_cells >= 4,
        "expected >= 4 interlocking multi-beam cathedral cells, got {spray_cells}"
    );

    // Sample 16x4x3 procedural chunks across multiple veins (`cx = 4..=19`).
    for coord in svet_world::ChunkExtent::new([4, -2, -1], [20, 2, 2]).coords() {
        let base = coord.min_voxel().0;
        let hi = base.map(|v| v + CHUNK_EDGE - 1);
        for pr in src.prisms_overlapping(base, hi) {
            if pr.mat != ROCK {
                short_rosette += usize::from(pr.len_vox < 25);
                mega_beams += usize::from(pr.len_vox >= 60);
            }
        }
        let mut chunk = Chunk::default();
        src.chunk(coord, &mut chunk);
        let (mut has_air, mut has_rock, mut has_crystal) = (false, false, false);
        let mut note = |m: MaterialId| {
            has_air |= m == AIR;
            has_rock |= m == ROCK;
            has_crystal |= is_crystal_material(m);
            if is_crystal_core(m) {
                seen_cores[usize::from(m)] = true;
            }
            if is_crystal_sheath(m) {
                seen_sheaths[usize::from(m)] = true;
            }
        };
        for b in chunk.bricks() {
            match b {
                Brick::Uniform(m) => note(*m),
                Brick::Full(p) => p.palette().into_iter().for_each(&mut note),
            }
        }
        if has_air && has_rock {
            mixed_cavern_chunks += 1;
            bare_cavern_chunks += usize::from(!has_crystal);
        }
    }

    assert!(
        short_rosette >= 15,
        "short rosette prisms (< 2.5 m): {short_rosette}"
    );
    assert!(mega_beams >= 6, "mega-beams (>= 6 m): {mega_beams}");
    assert!(
        mixed_cavern_chunks >= 20 && bare_cavern_chunks >= mixed_cavern_chunks / 4,
        "bare cavern chunks: {bare_cavern_chunks}/{mixed_cavern_chunks}"
    );
    for &h in &CRYSTAL_HUES {
        assert!(seen_cores[usize::from(h)], "missing procedural core {h}");
    }
    for &sh in &CRYSTAL_SHEATHS {
        assert!(
            seen_sheaths[usize::from(sh)],
            "missing procedural sheath {sh}"
        );
    }
}
