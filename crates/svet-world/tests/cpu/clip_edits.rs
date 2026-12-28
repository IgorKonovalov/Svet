//! Edits fold into the far field (ADR-0028): an edit's touched chunks, passed to
//! `Streamer::note_edits`, have their mips built under the far field's rule into the overlay,
//! which rewrites the resident clip chunks over them at every level and is written into a clip
//! chunk generated again after its eviction, from RAM or from a spill file.

use crate::support;

use std::path::PathBuf;
use std::sync::Arc;
use svet_world::lod::ClipResidency;
use svet_world::lod::{ChunkMips, ClipChunk, ClipCoord, MipRule};
use svet_world::persist::PersistConfig;
use svet_world::stream::Residency;

use support::*;
use svet_world::*;

const ORIGIN: ChunkCoord = ChunkCoord([0, 0, 0]);

/// `r_full` 2 (`r_lod` the same), `h` 1, clip levels 1 to 3 at `r_clip` 4, `h` 1, under `rule`.
fn config(rule: MipRule, persist: PersistConfig) -> StreamConfig {
    StreamConfig {
        residency: Residency {
            r_full: 2,
            r_lod: 2,
            hysteresis: 1,
            clip: Some(ClipResidency {
                levels: 3,
                r_clip: 4,
                r_clip_inner: None,
                hysteresis: 1,
                rule,
            }),
        },
        workers: 4,
        persist,
    }
}

fn at_chunk(c: [i32; 3]) -> VoxelCoord {
    VoxelCoord(c.map(|v| v * CHUNK_EDGE))
}

/// A fresh directory under the system temp dir, named from the test and the process.
struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> Self {
        let p = std::env::temp_dir().join(format!("svet-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A world of `UniformSource(3)` streamed around chunk (0, 0, 0) and settled, the radius-10
/// sphere carved at voxel (32, 32, 32) and its touched chunks noted, settled again. Returns
/// the streamer and the poll's events after the note.
fn carved(
    writer: &mut WorldWriter,
    res: &mut svet_world::Residency,
    rule: MipRule,
    persist: PersistConfig,
) -> (Streamer, StreamEvents) {
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), config(rule, persist));
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(res);
    assert_eq!(s.stats().resident_clip, [257, 257, 257, 0, 0]);
    let r = writer
        .apply(&EditOp::sphere(
            center_of_voxel([32, 32, 32]),
            10 * FIXED_ONE,
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(r.changed_from, [(3, 4169)]);
    assert_eq!(r.touched, [ORIGIN]);
    s.note_edits(&world, &r.touched);
    let ev = s.wait_idle(res);
    (s, ev)
}

/// The air cells of the level-`level` clip chunk (0, 0, 0), each asserted inside full chunk
/// (0, 0, 0)'s footprint (cells `[0, 64 >> level)` on each axis); every other cell is 3.
fn air_cells(world: &World, level: u8) -> usize {
    let at = ClipCoord::new(level, [0, 0, 0]);
    let clip = world.clip(at).expect("resident");
    let foot = 64 >> level;
    let mut air = 0;
    for i in 0..64 * 64 * 64 {
        let c = [i % 64, i / 64 % 64, i / 4096];
        match clip.cell(c) {
            AIR => {
                assert!(
                    c.iter().all(|&v| v < foot),
                    "{at:?}: air cell {c:?} outside"
                );
                air += 1;
            }
            m => assert_eq!(m, 3, "{at:?} cell {c:?}"),
        }
    }
    air
}

/// Plan 0033 Phase 5: the carve's 4169 voxels leave 492 air cells at level 1, 53 at level 2
/// and 7 at level 3 under `Half`, all over chunk (0, 0, 0). The poll names
/// the three patched clip chunks, and the overlay holds one entry.
#[test]
fn a_carve_folds_into_every_level() {
    let (rule, want) = (MipRule::Half, [492, 53, 7]);
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let (s, ev) = carved(&mut writer, &mut res, rule, PersistConfig::default());
    let got = [1, 2, 3].map(|level| air_cells(&world, level));
    println!("{rule:?}: air cells at levels 1 to 3 {got:?}");
    assert_eq!(got, want, "{rule:?}");
    assert_eq!(
        ev.clip_patched,
        [1, 2, 3].map(|level| ClipCoord::new(level, [0, 0, 0])),
        "{rule:?}"
    );
    assert!(ev.clip_loaded.is_empty(), "{rule:?}");
    let st = s.stats();
    assert_eq!(st.overlay_entries, 1, "{rule:?}");
    assert!(st.overlay_bytes > 0, "{rule:?}");
    // The overlay is the full chunk's mips under the rule, written in place.
    let chunk = world.store().get(ORIGIN).unwrap();
    let mips = ChunkMips::build_with(&chunk.read().unwrap(), rule);
    for level in 1..=3u8 {
        let clip = world.clip(ClipCoord::new(level, [0, 0, 0])).unwrap();
        let foot = 64 >> level;
        for i in 0..foot * foot * foot {
            let c = [i % foot, i / foot % foot, i / (foot * foot)];
            assert_eq!(
                clip.cell(c),
                mips.cell(usize::from(level), c),
                "{rule:?} level {level}"
            );
        }
    }
}

/// Plan 0033 Phase 5: after the focus moves until full chunk (0, 0, 0) and the clip chunks
/// (0, 0, 0) of levels 1 to 3 are evicted (the focus 60 chunks away in +x: level 3's focus
/// chunk 7 is past its keep radius 5), and back until they are generated again, each
/// regenerated clip chunk equals the patched one (`ClipChunk` equality: every brick and dirty
/// bit), under `Half`, with the edited chunk held in RAM and with a RAM cap of 0 and a
/// spill directory. Away, the overlay keeps its entry.
#[test]
fn a_regenerated_clip_chunk_equals_the_patched_one() {
    let dir = TempDir::new("clip-edits-regen");
    let rule = MipRule::Half;
    for spill in [false, true] {
        let what = format!("{rule:?}, spill {spill}");
        let persist = if spill {
            PersistConfig {
                ram_cap_bytes: 0,
                spill_dir: Some(dir.0.clone()),
                world_key: 7,
            }
        } else {
            PersistConfig::default()
        };
        let (mut writer, mut res) = resident_writer(World::new(&test_table()));
        let world = Arc::clone(writer.world());
        let (mut s, _) = carved(&mut writer, &mut res, rule, persist);
        let ats = [1, 2, 3].map(|level| ClipCoord::new(level, [0, 0, 0]));
        let patched = ats.map(|at| world.clip(at).unwrap());
        assert!(patched.iter().all(|c| matches!(**c, ClipChunk::Cells(_))));

        s.update(&[at_chunk([60, 0, 0])]);
        let ev = s.wait_idle(&mut res);
        for at in ats {
            assert!(world.clip(at).is_none(), "{what}: {at:?} resident");
            assert!(ev.clip_evicted.contains(&at), "{what}: {at:?}");
        }
        assert!(!world.store().contains(ORIGIN), "{what}");
        assert!(s.is_persisted(ORIGIN), "{what}");
        let st = s.stats();
        assert_eq!(st.overlay_entries, 1, "{what}");
        if spill {
            assert_eq!(
                (st.spilled_chunks, st.persisted_ram_chunks),
                (1, 0),
                "{what}"
            );
        } else {
            assert_eq!(
                (st.spilled_chunks, st.persisted_ram_chunks),
                (0, 1),
                "{what}"
            );
        }

        s.update(&[at_chunk([0, 0, 0])]);
        let ev = s.wait_idle(&mut res);
        assert!(ev.clip_patched.is_empty(), "{what}");
        for (at, before) in ats.iter().zip(&patched) {
            assert!(
                ev.clip_loaded.contains(at),
                "{what}: {at:?} not regenerated"
            );
            assert_eq!(*world.clip(*at).unwrap(), **before, "{what}: {at:?}");
        }
        assert_eq!(world.material_at([32, 32, 32]), Some(AIR), "{what}");
    }
}

/// With no edit noted the overlay stays empty and no clip chunk is patched; a note on a chunk
/// not in the store, or without a far field, queues nothing.
#[test]
fn no_edit_leaves_the_overlay_empty() {
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(
        Arc::new(UniformSource(3)),
        config(MipRule::Half, PersistConfig::default()),
    );
    s.update(&[at_chunk([0, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.clip_patched.is_empty());
    s.note_edits(&world, &[ChunkCoord([40, 0, 0])]);
    let ev = s.wait_idle(&mut res);
    assert!(ev.is_empty());
    assert_eq!((s.stats().overlay_entries, s.stats().overlay_bytes), (0, 0));

    let mut cfg = config(MipRule::Half, PersistConfig::default());
    cfg.residency.clip = None;
    let (world, mut res) = resident(World::new(&test_table()));
    let mut s = Streamer::new(Arc::new(UniformSource(3)), cfg);
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);
    s.note_edits(&world, &[ORIGIN]);
    assert!(s.wait_idle(&mut res).is_empty());
    assert_eq!(s.stats().overlay_entries, 0);
}

/// Edits noted back to back, each before the last one's build is polled: the clip cells over
/// the chunk end as its final state's mips, whatever order the builds finish in.
#[test]
fn the_newest_build_wins() {
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let (mut s, _) = carved(
        &mut writer,
        &mut res,
        MipRule::Half,
        PersistConfig::default(),
    );
    for z in [12, 20, 44, 52] {
        let r = writer
            .apply(&EditOp::sphere(
                center_of_voxel([32, 32, z]),
                6 * FIXED_ONE,
                Mode::Carve,
            ))
            .unwrap();
        s.note_edits(&world, &r.touched);
    }
    s.wait_idle(&mut res);
    let chunk = world.store().get(ORIGIN).unwrap();
    let mips = ChunkMips::build_with(&chunk.read().unwrap(), MipRule::Half);
    let clip = world.clip(ClipCoord::new(1, [0, 0, 0])).unwrap();
    for i in 0..32 * 32 * 32 {
        let c = [i % 32, i / 32 % 32, i / 1024];
        assert_eq!(clip.cell(c), mips.cell(1, c), "cell {c:?}");
    }
    assert_eq!(s.stats().overlay_entries, 1);
}

/// Plan 0201 Phase 1: a carve in full chunk (0, 0, 0) folds across all 5 clip levels (including
/// sub-brick 4^3 cells at L4 and 2^3 cells at L5) identically to `ChunkMips`, and survives
/// eviction + regeneration.
#[test]
fn a_carve_folds_into_five_levels() {
    let mut cfg = config(MipRule::Half, PersistConfig::default());
    cfg.residency.clip = Some(ClipResidency {
        levels: 5,
        r_clip: 2,
        r_clip_inner: None,
        hysteresis: 1,
        rule: MipRule::Half,
    });
    let (mut writer, mut res) = resident_writer(World::new(&test_table()));
    let world = Arc::clone(writer.world());
    let mut s = Streamer::new(Arc::new(UniformSource(3)), cfg);
    s.update(&[at_chunk([0, 0, 0])]);
    s.wait_idle(&mut res);
    // Carve an entire 64^3 chunk of solid material 3 to air so every level 1..=5 has air cells
    // in its footprint (32^3, 16^3, 8^3, 4^3, 2^3).
    let r = writer
        .apply(&EditOp::box_(
            Fixed3([0, 0, 0]),
            Fixed3([i64::from(CHUNK_EDGE) * FIXED_ONE; 3]),
            Mode::Carve,
        ))
        .unwrap();
    assert_eq!(r.touched, [ORIGIN]);
    s.note_edits(&world, &r.touched);
    let ev = s.wait_idle(&mut res);
    assert_eq!(
        ev.clip_patched,
        [1, 2, 3, 4, 5].map(|level| ClipCoord::new(level, [0, 0, 0]))
    );
    let chunk = world.store().get(ORIGIN).unwrap();
    let mips = ChunkMips::build_with(&chunk.read().unwrap(), MipRule::Half);
    for level in 1..=5u8 {
        let foot = 64 >> level;
        let expected_air = (foot * foot * foot) as usize;
        assert_eq!(air_cells(&world, level), expected_air, "level {level}");
        let clip = world.clip(ClipCoord::new(level, [0, 0, 0])).unwrap();
        for i in 0..foot * foot * foot {
            let c = [i % foot, i / foot % foot, i / (foot * foot)];
            assert_eq!(clip.cell(c), mips.cell(usize::from(level), c), "L{level}");
        }
    }
}
