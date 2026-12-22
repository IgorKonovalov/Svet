//! `--still-at`, `--still-dir` and `--eye`: the frames a run writes, where, under what name,
//! and the camera's start on every source.

use crate::cli::parse_args_from;
use crate::run::still::still_stem;
use crate::setup::start_camera;
use crate::test_support::argv;
use std::path::Path;
use svet_world::VoxelCoord;

/// `--still-at` takes comma-separated frames and `--still-dir` a directory; unset, the
/// directory is `target/stills`; a word that is not a frame is refused.
#[test]
fn still_at_and_still_dir_parse() {
    let a = parse_args_from(argv(&["--still-at", "1,63", "--still-dir", "out/s"])).unwrap();
    assert_eq!(a.still.at, vec![1, 63]);
    assert_eq!(a.still.dir(), Path::new("out/s"));
    let a = parse_args_from(argv(&["--still-at", "5"])).unwrap();
    assert_eq!(a.still.at, vec![5]);
    assert_eq!(a.still.dir(), Path::new("target/stills"));
    assert!(!a.still.any(), "--still-at needs no --headless or --frames");
    let a = parse_args_from(argv(&[])).unwrap();
    assert!(a.still.at.is_empty() && a.still.dir.is_none());
    assert!(parse_args_from(argv(&["--still-at", "1,x"])).is_err());
    assert!(parse_args_from(argv(&["--still-at"])).is_err());
    let help = crate::cli::help();
    assert!(help.contains("--still-at F,..") && help.contains("--still-dir DIR"));
    assert!(help.contains("--eye X,Y,Z,YAW,PITCH"));
}

/// Under `--frames 64` the run draws frames 0 to 63: `--still-at 63` parses, `--still-at 64`
/// (alone or after a frame in range) is refused naming both flags; `--still-dir` without
/// `--still-at` is refused.
#[test]
fn a_still_past_the_last_frame_is_refused() {
    let ok = [
        "--headless",
        "--source",
        "showcase",
        "--frames",
        "64",
        "--still-at",
        "63",
    ];
    assert_eq!(parse_args_from(argv(&ok)).unwrap().still.at, vec![63]);
    for at in ["64", "10,64"] {
        let e = parse_args_from(argv(&["--frames", "64", "--still-at", at]))
            .err()
            .expect("refused");
        assert_eq!(
            e,
            "--still-at 64 is past the run's last frame: --frames 64 draws frames 0 to 63"
        );
    }
    let e = parse_args_from(argv(&["--still-dir", "d"]))
        .err()
        .expect("refused");
    assert_eq!(
        e,
        "--still-dir places --still-at's files; it needs --still-at"
    );
}

/// `--eye 100,100,40,90,-10` starts the camera at that point, facing 90 degrees and 10 down,
/// on the showcase (in place of its shot), the cave, the castle (in place of its shot) and
/// the room; unset, the showcase starts at its shot.
#[test]
fn eye_places_the_camera_on_every_source() {
    let eye = ["--eye", "100,100,40,90,-10"];
    for source in [
        &["--source", "showcase"][..],
        &["--source", "cave"],
        &["--castle", "--castle-shot", "nave"],
        &["--room", "4"],
        &["--level"],
    ] {
        let mut v = source.to_vec();
        v.extend_from_slice(&eye);
        let a = parse_args_from(argv(&v)).unwrap_or_else(|e| panic!("{v:?}: {e}"));
        assert_eq!(a.eye, Some([100.0, 100.0, 40.0, 90.0, -10.0]), "{v:?}");
        let cam = start_camera(&a, VoxelCoord([0, 0, 0]));
        assert_eq!(
            <[f32; 3]>::from(cam.position),
            [100.0, 100.0, 40.0],
            "{v:?}"
        );
        assert_eq!(cam.yaw, 90f32.to_radians(), "{v:?}");
        assert_eq!(cam.pitch, (-10f32).to_radians(), "{v:?}");
    }
    let a = parse_args_from(argv(&["--source", "showcase"])).unwrap();
    let cam = start_camera(&a, VoxelCoord([0, 0, 0]));
    assert_eq!(cam.position, crate::setup::shot_camera(&a.shot).position);
}

/// `--path` drives the camera: with `--eye` it is refused naming both.
#[test]
fn eye_with_a_path_is_refused() {
    for v in [
        &["--source", "cave", "--path", "cave", "--eye", "1,2,3,4,5"][..],
        &[
            "--source",
            "showcase",
            "--path",
            "showcase",
            "--eye",
            "1,2,3,4,5",
        ],
    ] {
        assert_eq!(
            parse_args_from(argv(v)).err().as_deref(),
            Some("--path drives the camera; it does not take --eye"),
            "{v:?}"
        );
    }
}

/// The still's file stem names the scene: the showcase's shot, the outdoor start's clock, the
/// castle's shot, the cave.
#[test]
fn the_still_stem_names_the_scene() {
    let stem = |v: &[&str]| still_stem(&parse_args_from(argv(v)).unwrap());
    assert_eq!(stem(&["--source", "showcase"]), "showcase-hall");
    assert_eq!(
        stem(&["--source", "showcase", "--shot", "chasm"]),
        "showcase-chasm"
    );
    assert_eq!(
        stem(&["--source", "outdoor", "--time", "15:00"]),
        "outdoor-15-00"
    );
    assert_eq!(
        stem(&["--source", "outdoor", "--time", "07:05"]),
        "outdoor-07-05"
    );
    assert_eq!(stem(&["--castle", "--castle-shot", "nave"]), "castle-nave");
    assert_eq!(stem(&["--source", "cave"]), "cave");
    assert_eq!(stem(&["--room", "4"]), "room-40", "the edge in voxels");
}

/// A source switch drops `--eye` (the first source's pose) and counts `--still-at`'s frames on
/// from the frames drawn, as `--switch-at`'s are.
#[test]
fn a_switch_drops_the_eye_and_counts_the_stills_on() {
    let a = parse_args_from(argv(&[
        "--source",
        "cave",
        "--eye",
        "1,2,3,4,5",
        "--still-at",
        "5,20,40",
    ]))
    .unwrap();
    let next = crate::run::switch::switched_args(&a, 20).expect("the next source parses");
    assert_eq!(next.eye, None);
    assert_eq!(next.still.at, vec![0, 20]);
}

/// `--settled-start` parses with `--headless` and is off unset; without `--headless` it is
/// refused naming both flags.
#[test]
fn settled_start_needs_a_headless_run() {
    let a = parse_args_from(argv(&[
        "--headless",
        "--source",
        "outdoor",
        "--settled-start",
    ]))
    .unwrap();
    assert!(a.still.settled);
    assert!(
        !parse_args_from(argv(&["--headless"]))
            .unwrap()
            .still
            .settled
    );
    for v in [
        &["--settled-start"][..],
        &["--source", "outdoor", "--frames", "4", "--settled-start"],
    ] {
        assert_eq!(
            parse_args_from(argv(v)).err().as_deref(),
            Some("--settled-start waits before a headless run's frame 0: it needs --headless"),
            "{v:?}"
        );
    }
    assert!(crate::cli::help().contains("--settled-start"));
}

/// `--take DIR` (ADR-0120): refuses missing `--headless`, missing `--path`, `--path-mode tour`,
/// `--still-at`, `--still` and `--tester` naming the flag each needs or refuses; sets
/// `--settled-start`, `--settle-far` when the far field is on (leaving it off without one),
/// `--pre-roll-stepped`, and defaults `--report` to `DIR`.
#[test]
fn take_refusals_and_implied_flags() {
    let parse = |v: &[&str]| parse_args_from(argv(v));
    let cases: &[(&[&str], &str)] = &[
        (
            &[
                "--source", "showcase", "--path", "showcase", "--take", "out",
            ],
            "--headless",
        ),
        (
            &["--headless", "--source", "showcase", "--take", "out"],
            "--path",
        ),
        (
            &[
                "--headless",
                "--source",
                "showcase",
                "--path",
                "showcase",
                "--path-mode",
                "tour",
                "--take",
                "out",
            ],
            "--path-mode tour",
        ),
        (
            &[
                "--headless",
                "--source",
                "showcase",
                "--path",
                "showcase",
                "--still-at",
                "0",
                "--take",
                "out",
            ],
            "--still-at",
        ),
        (
            &[
                "--headless",
                "--source",
                "showcase",
                "--path",
                "showcase",
                "--frames",
                "4",
                "--still",
                "a.ppm",
                "--take",
                "out",
            ],
            "--still",
        ),
        (
            &[
                "--headless",
                "--source",
                "showcase",
                "--path",
                "showcase",
                "--tester",
                "--take",
                "out",
            ],
            "--tester",
        ),
    ];
    for &(v, want) in cases {
        let e = parse(v).err().unwrap_or_else(|| panic!("refused: {v:?}"));
        assert!(e.contains(want), "{v:?}: `{e}` does not name `{want}`");
    }

    // Showcase has no far field: --take sets settled + pre_roll_stepped, leaves settle_far off.
    let sc = parse(&[
        "--headless",
        "--source",
        "showcase",
        "--path",
        "showcase",
        "--frames",
        "6",
        "--take",
        "out/sc",
    ])
    .expect("showcase take parses");
    assert_eq!(sc.still.take.as_deref(), Some(Path::new("out/sc")));
    assert!(sc.still.settled);
    assert!(!sc.settle_far);
    assert!(sc.loading.pre_roll_stepped);
    assert_eq!(sc.report.as_deref(), Some(Path::new("out/sc")));

    // Ruins has far field on by default: --take also sets settle_far.
    let ru = parse(&[
        "--headless",
        "--source",
        "ruins",
        "--path",
        "ruins",
        "--take",
        "out/ru",
    ])
    .expect("ruins take parses");
    assert!(ru.far_draw);
    assert!(ru.still.settled);
    assert!(ru.settle_far);
    assert!(ru.loading.pre_roll_stepped);

    // With --far-field off on ruins, --take leaves settle_far off.
    let ru_off = parse(&[
        "--headless",
        "--source",
        "ruins",
        "--path",
        "ruins",
        "--far-field",
        "off",
        "--take",
        "out/ru-off",
        "--report",
        "out/rep",
    ])
    .expect("ruins far-off take parses");
    assert!(!ru_off.far_draw);
    assert!(!ru_off.settle_far);
    assert_eq!(ru_off.report.as_deref(), Some(Path::new("out/rep")));
    assert!(crate::cli::help().contains("--take DIR"));
}

/// Offline take timing (ADR-0120): frame 600 samples at exact `10.0` s with no summed `f32`
/// drift, and an 8.0 s path takes exactly 481 frames (`0..=480`).
#[test]
fn take_timing_is_exact_and_inclusive() {
    use crate::path::{CameraPath, Drive, Keyframe, PathMode, PathPlayer, Scene, key};
    static EIGHT_S: [Keyframe; 2] = [
        key(0.0, [0.0, 0.0, 0.0], 0.0, 0.0),
        key(8.0, [80.0, 0.0, 0.0], 90.0, 0.0),
    ];
    static PATH: CameraPath = CameraPath {
        name: "eight-s",
        scene: Scene::Showcase,
        keys: &EIGHT_S,
    };
    assert_eq!(CameraPath::take_time_s(0), 0.0);
    assert_eq!(CameraPath::take_time_s(600), 10.0);
    assert_eq!(PATH.take_frames(), 481);

    let mut player = PathPlayer::new(&PATH, PathMode::Bench);
    let first = player.step_take(0).expect("frame 0");
    assert_eq!(first.eye, [0.0, 0.0, 0.0]);
    let last = player.step_take(480).expect("frame 480");
    assert_eq!(last.eye, [80.0, 0.0, 0.0]);
    assert_eq!(player.clock_s, 8.0);
    assert_eq!(player.step_take(481), None);
    assert_eq!(player.drive, Drive::Done);
    assert!(player.ended());
}
