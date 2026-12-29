//! Pure integer unit tests for [`CrystalCaveSource`], faceted sheath-over-core prisms,
//! interlocking multi-beam Naica sprays, basal cauliflower rosettes, and bare rock stretches.

use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::{AIR, BRICK_EDGE, CHUNK_EDGE, MaterialId, WorldSource};

use crate::cave::ROCK;
use crate::showcase::CRYSTAL;

use super::prism::{FacetSpec, Prism};
use super::{
    CRYSTAL_HUES, CRYSTAL_SHEATH, CRYSTAL_SHEATHS, CrystalCaveSource, is_crystal_material,
};

#[test]
fn prism_wraps_glowing_core_in_translucent_sheath_with_pure_translucent_tip() {
    let pr = Prism::new(
        [0, 0, 0],
        [0, 0, 80],
        FacetSpec::new(6, 1750, 84, 520, 0, 0),
        CRYSTAL,
    );
    // Axis centerline at mid-height (`z = 30`) is glowing inner core.
    assert_eq!(pr.eval_at([0, 0, 30]), Some(CRYSTAL));
    // Faceted outer flanks along both wide (`u = +y`) and thin (`v = -x`) axes are paired
    // translucent sheath.
    assert_eq!(pr.eval_at([0, 5, 30]), Some(CRYSTAL_SHEATH));
    assert_eq!(pr.eval_at([3, 0, 30]), Some(CRYSTAL_SHEATH));
    // Chisel tip (`z = 70..78`, last ~15%) has translucent sheath and zero core voxels.
    let mut tip_sheath = 0usize;
    let mut tip_core = 0usize;
    for z in 68..=79 {
        for y in -6..=6 {
            for x in -6..=6 {
                match pr.eval_at([x, y, z]) {
                    Some(m) if m == CRYSTAL_SHEATH => tip_sheath += 1,
                    Some(m) if m == CRYSTAL => tip_core += 1,
                    _ => {}
                }
            }
        }
    }
    assert!(tip_sheath > 20, "expected translucent tip sheath voxels");
    assert_eq!(tip_core, 0, "prism tip must be pure translucent crystal");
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

    // Check every macro cell in a wide procedural band: zero isolated single mega-beams!
    for mz in -2..=2 {
        for my in -2..=2 {
            for mx in 2..=10 {
                let mut cell_prisms = Vec::new();
                src.mega_cell_prisms([mx, my, mz], &mut cell_prisms);
                let cell_megas = cell_prisms
                    .iter()
                    .filter(|p| p.mat != ROCK && p.len_vox >= 60)
                    .count();
                assert!(
                    cell_megas == 0 || cell_megas >= 2,
                    "isolated single mega-beam in macro cell [{mx}, {my}, {mz}]: {cell_megas}"
                );
                if cell_megas >= 2 {
                    spray_cells += 1;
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
            if usize::from(m) < seen_cores.len() {
                seen_cores[usize::from(m)] = true;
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
