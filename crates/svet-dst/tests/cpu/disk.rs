//! The simulated disk: seeds 0 to 3 of 128 streamed steps over a disk that fails 5 % of its
//! writes, renames and reads and tears a file at the crash keep every edited chunk's bytes or
//! report a spill error for it, and leave no durable file that decodes to another chunk; a
//! planted disk that keeps truncated files without an error is caught by the trailer and
//! reported for its chunk.

use svet_dst::ShapeSpec;
use svet_dst::disk::{Faults, file_coord, run, run_schedule};
use svet_dst::stream_steps::{Schedule, StreamStep};
use svet_world::{ChunkCoord, Mode, StreamError, persist::SpillError};

const STEPS: usize = 128;

macro_rules! seeds {
    ($($name:ident = $seed:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                let s = run($seed, STEPS, Faults::GATE).unwrap_or_else(|e| panic!("{e}"));
                assert!(s.edits_applied > 0, "{s:?}");
                assert!(s.counts.writes > 0, "{s:?}");
                assert!(s.compared > 0, "{s:?}");
                // The crash cuts a file short of its trailer.
                assert!(s.cut.is_some() && s.corrupt_files >= 1, "{s:?}");
            }
        )*
    };
}

seeds!(seed_0 = 0, seed_1 = 1, seed_2 = 2, seed_3 = 3);

/// A fill at the origin chunk, then the focus two chunks away and back: the edited chunk
/// spills, and the planted disk keeps half of its file. The trailer refuses the file, the
/// streamer reports it for the origin, and the chunk stays out.
#[test]
fn a_kept_truncated_file_is_caught_by_the_trailer() {
    let fill = StreamStep::Edit {
        shape: ShapeSpec::Box {
            min: [5, 5, 5],
            max: [37, 37, 37],
        },
        mode: Mode::Fill(2),
    };
    let x = |d| StreamStep::Focus([d, 0, 0]);
    let steps = vec![
        StreamStep::Settle,
        fill,
        x(1),
        x(1),
        StreamStep::Settle,
        x(-1),
        x(-1),
        StreamStep::Settle,
    ];
    let schedule = Schedule {
        seed: 5,
        world: Schedule::generate(5, 1).world,
        steps,
    };
    let planted = Faults {
        keep_truncated: true,
        ..Faults::default()
    };
    let s = run_schedule(&schedule, planted).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.edits_applied, 1, "{s:?}");
    assert!(
        s.errors.contains(&StreamError::Spill {
            coord: ChunkCoord([0, 0, 0]),
            kind: SpillError::Corrupt
        }),
        "{s:?}"
    );
    // The fault is the disk's, not the schedule's: the same steps on a sound disk restore.
    let sound = run_schedule(&schedule, Faults::default()).unwrap();
    assert!(sound.errors.is_empty(), "{sound:?}");
    assert!(sound.compared > s.compared, "{sound:?} {s:?}");
}

#[test]
fn a_file_name_gives_its_chunk() {
    let p = std::path::Path::new("/sim/spill/chunk_-3_0_12_7.vxs.tmp");
    assert_eq!(file_coord(p), Some(ChunkCoord([-3, 0, 12])));
}

/// Seeds 4 to 203 of 128 steps, over which every fault fires.
#[test]
#[ignore = "soak"]
fn two_hundred_seeds_pass() {
    let mut c = svet_dst::disk::DiskCounts::default();
    for seed in 4..204 {
        let s = run(seed, STEPS, Faults::GATE).unwrap_or_else(|e| panic!("{e}"));
        c.failed_writes += s.counts.failed_writes;
        c.failed_renames += s.counts.failed_renames;
        c.failed_reads += s.counts.failed_reads;
    }
    assert!(
        c.failed_writes > 0 && c.failed_renames > 0 && c.failed_reads > 0,
        "{c:?}"
    );
}
