//! Phase 2 verification of Notre-Dame bespoke `.vox` sculptures, `16` verdigris-copper
//! *flèche* apostles/evangelists, chimera gallery gargoyles, Cavaillé-Coll Grand Organ,
//! choir stalls, high altar *Pietà*, and candlelit chandeliers/votives (`ADR-0132`,
//! `Plan 0179 Phase 2`).

use std::collections::BTreeSet;
use std::sync::Arc;

use notre_dame::{
    NotreDameSource, RAW_PREFAB_ASSETS, materials,
    plan::{APSE_CY, CROSSING_MID_X},
    shot,
};
use svet_assets::VoxFile;
use svet_world::{AIR, MAX_MATERIALS, Prefab, Rot, VoxelCoord};

fn unique_ptrs(placements: &[(Arc<Prefab>, VoxelCoord, Rot)]) -> usize {
    let set: BTreeSet<usize> = placements
        .iter()
        .map(|(p, _, _)| Arc::as_ptr(p) as usize)
        .collect();
    set.len()
}

#[test]
fn vox_prefabs_under_5_mib_shared_arc_reuse_under_16_mib_ram_and_shots_in_air() {
    // 1. Committed `.vox` assets total strictly `< 5 MiB` and every file parses cleanly.
    let mut total_vox_bytes = 0usize;
    for (name, bytes) in RAW_PREFAB_ASSETS {
        assert!(!bytes.is_empty(), "prefab asset `{name}` must not be empty");
        let parsed = VoxFile::parse(bytes)
            .unwrap_or_else(|e| panic!("prefab asset `{name}` failed VoxFile::parse: {e}"));
        assert!(
            !parsed.models.is_empty() && !parsed.models[0].voxels.is_empty(),
            "prefab asset `{name}` has no voxels"
        );
        total_vox_bytes += bytes.len();
    }
    assert!(
        total_vox_bytes < 5 * 1024 * 1024,
        "total committed .vox prefab bytes ({total_vox_bytes} B) exceeded 5 MiB budget"
    );

    // 2. Material table stays `<= 256` (`<= MAX_MATERIALS`).
    let table = materials();
    assert!(
        table.len() <= 256 && table.len() <= MAX_MATERIALS,
        "material count {} exceeds 256 ceiling",
        table.len()
    );

    // 3. Shared `Arc<Prefab>` reuse across repeated sculptures & furnishings + `< 16 MiB` RAM.
    let src = NotreDameSource::standalone(1);
    let m = src.sculpture_manifest();

    assert_eq!(m.portal_tympana.len(), 3);
    assert_eq!(unique_ptrs(&m.portal_tympana), 2);

    assert_eq!(m.gallery_of_kings.len(), 28);
    assert_eq!(
        unique_ptrs(&m.gallery_of_kings),
        2,
        "28 Galerie des Rois statues must reuse shared Arc<Prefab>s"
    );

    assert_eq!(m.fleche_apostles.len(), 16);
    assert_eq!(
        unique_ptrs(&m.fleche_apostles),
        2,
        "16 fleche apostles/evangelists must reuse shared Arc<Prefab>s"
    );

    assert_eq!(m.chimeras.len(), 12);
    assert_eq!(
        unique_ptrs(&m.chimeras),
        2,
        "12 Chimera Gallery gargoyles/stryx must reuse shared Arc<Prefab>s"
    );

    assert_eq!(m.organ.len(), 1);
    assert_eq!(m.choir_stalls.len(), 10);
    assert_eq!(
        unique_ptrs(&m.choir_stalls),
        1,
        "10 choir stalls must share 1 Arc<Prefab> with Rot"
    );
    assert_eq!(m.high_altar.len(), 1);
    assert_eq!(m.chandeliers.len(), 12);
    assert_eq!(
        unique_ptrs(&m.chandeliers),
        1,
        "12 candlelit chandeliers must share 1 Arc<Prefab>"
    );
    assert_eq!(m.votives.len(), 6);
    assert_eq!(
        unique_ptrs(&m.votives),
        1,
        "6 votive stands must share 1 Arc<Prefab>"
    );

    let runtime_ram = m.library.total_ram_bytes();
    assert!(
        runtime_ram > 0 && runtime_ram < 16 * 1024 * 1024,
        "runtime Prefab RAM ({runtime_ram} B) must be < 16 MiB"
    );

    // 4. Phase 2 shots (`organ`, `chimeras`, `choir`) resolve and stand in unobstructed AIR.
    for name in ["organ", "chimeras", "choir"] {
        let s = shot(name).unwrap_or_else(|| panic!("missing shot `{name}`"));
        assert_eq!(
            src.material(s.eye),
            AIR,
            "shot `{name}` eye {:?} sits inside solid voxel",
            s.eye
        );
    }
}

#[test]
fn fleche_16_statues_carry_metallic_verdigris_and_choir_candles_emit_warm_light() {
    let table = materials();
    let src = NotreDameSource::standalone(1);
    let rows = src.rows;
    let m = src.sculpture_manifest();

    // 1. Verdigris rows are genuine metallic conductors (`metallic >= 0.80`), and all `16`
    // *fleche* apostle/evangelist placements stamp verdigris-copper voxels in world space.
    let verd = table.get(rows.verdigris).expect("nd-verdigris row");
    let verd_dark = table
        .get(rows.verdigris_dark)
        .expect("nd-verdigris-dark row");
    assert!(
        verd.metallic >= 0.80 && verd_dark.metallic >= 0.80,
        "verdigris rows must be metallic (got {}, {})",
        verd.metallic,
        verd_dark.metallic
    );
    for (idx, (prefab, origin, rot)) in m.fleche_apostles.iter().enumerate() {
        let sz = rot.apply_size(prefab.size());
        let mut verd_hits = 0usize;
        for dz in (0..sz[2] as i32).step_by(2) {
            for dy in (0..sz[1] as i32).step_by(2) {
                for dx in (0..sz[0] as i32).step_by(2) {
                    let mat = src.material([origin.0[0] + dx, origin.0[1] + dy, origin.0[2] + dz]);
                    if mat == rows.verdigris || mat == rows.verdigris_dark {
                        verd_hits += 1;
                    }
                }
            }
        }
        assert!(
            verd_hits >= 20,
            "fleche statue #{idx} at {:?} missing metallic verdigris voxels (hits={verd_hits})",
            origin.0
        );
        // Verify statue stands on the crossing spire pedestal zone around (1416, 0).
        assert!((origin.0[0] - CROSSING_MID_X).abs() < 80);
    }

    // 2. Cavaille-Coll organ carries metallic tin-lead show pipes and sits below the West Rose.
    let pipe_row = table.get(rows.organ_pipe).expect("nd-organ-pipe row");
    assert!(pipe_row.metallic >= 0.90);
    let mut organ_pipes = 0usize;
    for y in (-100..=100).step_by(4) {
        for z in (260..370).step_by(4) {
            for x in (80..100).step_by(2) {
                if src.material([x, y, z]) == rows.organ_pipe {
                    organ_pipes += 1;
                }
            }
        }
    }
    assert!(
        organ_pipes >= 20,
        "Cavaille-Coll organ missing metallic show pipes (hits={organ_pipes})"
    );

    // 3. Emissive wax-flame rows (`nd-candle-flame`) have warm golden emission (`R > G > B > 0`)
    // and illuminate the Choir via suspended chandeliers, votive racks and High Altar candles.
    let flame = table.get(rows.candle_flame).expect("nd-candle-flame row");
    assert!(
        flame.emission[0] > 8.0
            && flame.emission[0] > flame.emission[1]
            && flame.emission[1] > flame.emission[2]
            && flame.emission[2] > 0.0,
        "nd-candle-flame must emit warm golden light (got {:?})",
        flame.emission
    );

    let count_flames = |placements: &[(Arc<Prefab>, VoxelCoord, Rot)]| -> usize {
        let mut flames = 0usize;
        for (prefab, origin, rot) in placements {
            let sz = rot.apply_size(prefab.size());
            for dz in 0..sz[2] as i32 {
                for dy in 0..sz[1] as i32 {
                    for dx in 0..sz[0] as i32 {
                        if src.material([origin.0[0] + dx, origin.0[1] + dy, origin.0[2] + dz])
                            == rows.candle_flame
                        {
                            flames += 1;
                        }
                    }
                }
            }
        }
        flames
    };

    let chandelier_flames = count_flames(&m.chandeliers);
    let votive_flames = count_flames(&m.votives);
    let altar_flames = count_flames(&m.high_altar);
    assert!(
        chandelier_flames >= 96,
        "12 chandeliers should carry >= 96 candle flame voxels (got {chandelier_flames})"
    );
    assert!(
        votive_flames >= 36,
        "6 votive stands should carry >= 36 candle flame voxels (got {votive_flames})"
    );
    assert!(
        altar_flames >= 12,
        "High Altar candlesticks should carry >= 12 candle flame voxels (got {altar_flames})"
    );

    // Verify white marble Pieta and carved oak choir stalls stand inside the Choir/Apse sanctuary.
    let mut marble_hits = 0usize;
    for x in (2140..2204).step_by(4) {
        for y in (APSE_CY - 40..=APSE_CY + 40).step_by(4) {
            for z in (12..68).step_by(4) {
                if src.material([x, y, z]) == rows.marble {
                    marble_hits += 1;
                }
            }
        }
    }
    assert!(
        marble_hits >= 40,
        "High Altar & marble Pieta missing in Apse sanctuary (hits={marble_hits})"
    );
}
