//! `--path`'s scene rules for the outdoor paths: the hills' and the hills' castle's.

use crate::cli::parse_args_from;
use crate::test_support::argv;

/// `--path outdoor` needs the outdoor source with the `outside` spawn and the sparse trees
/// (the voxels the path is laid around); `--sun` and `--time` are free.
/// Every refusal names the flags it needs; another scene's path stays refused outdoors.
#[test]
fn the_outdoor_path_needs_its_scene_and_leaves_the_sun_free() {
    let needs = "--path outdoor flies the outdoor scene; it needs --source outdoor --spawn \
                 outside --trees sparse";
    let a = parse_args_from(argv(&[
        "--source", "outdoor", "--spawn", "outside", "--trees", "sparse", "--sun", "10,180",
        "--path", "outdoor",
    ]))
    .expect("the scene's flags parse");
    assert_eq!(a.path.map(|p| p.name), Some("outdoor"));
    let a = parse_args_from(argv(&[
        "--source", "outdoor", "--path", "outdoor", "--time", "12:00",
    ]))
    .expect("the defaults and a clock parse");
    assert_eq!(a.path.map(|p| p.name), Some("outdoor"));
    for refused in [
        &["--path", "outdoor"][..],
        &["--source", "cave", "--path", "outdoor"],
        &[
            "--source", "outdoor", "--trees", "forest", "--path", "outdoor",
        ],
        &[
            "--source", "outdoor", "--spawn", "forest", "--path", "outdoor",
        ],
    ] {
        assert_eq!(
            parse_args_from(argv(refused)).err().as_deref(),
            Some(needs),
            "{refused:?}"
        );
    }
    assert_eq!(
        parse_args_from(argv(&["--source", "outdoor", "--path", "cave"]))
            .err()
            .as_deref(),
        Some("--path cave flies the cave scene; it needs --source cave")
    );
}

/// `--path woods` needs the outdoor source at the `edge` spawn with the grown trees of the
/// biomes at the sparse density (the voxels the path is laid around); the sun and the
/// entities are free. The outdoor path stays refused in the woods, and the woods' path on the
/// hills at the forest's density or among another form's trees.
#[test]
fn the_woods_path_needs_its_trees_and_leaves_the_sun_and_the_entities_free() {
    let needs = "--path woods flies the woods scene; it needs --source outdoor --spawn edge \
                 --trees sparse --tree-form grown --woods biomes";
    let woods = [
        "--source",
        "outdoor",
        "--spawn",
        "edge",
        "--trees",
        "sparse",
        "--tree-form",
        "grown",
        "--woods",
        "biomes",
    ];
    let with = |more: &[&'static str]| [&woods[..], more].concat();
    for ok in [
        with(&["--path", "woods"]),
        with(&["--sun", "35,215", "--path", "woods"]),
        with(&[
            "--time",
            "9:00",
            "--entities",
            "6",
            "--entities-walk",
            "on",
            "--path",
            "woods",
        ]),
    ] {
        let a = parse_args_from(argv(&ok)).unwrap_or_else(|e| panic!("{ok:?}: {e}"));
        assert_eq!(a.path.map(|p| p.name), Some("woods"));
    }
    let scene: Vec<&str> = crate::path::Scene::Woods.flags().to_vec();
    let a = parse_args_from(argv(&[&scene[..], &["--path", "woods"]].concat()))
        .expect("the scene's flags parse");
    // The tester's scene places no entity.
    assert_eq!((a.entities, a.entities_walk), (0, false));
    for refused in [
        vec!["--source", "outdoor", "--spawn", "edge", "--path", "woods"],
        vec![
            "--source",
            "outdoor",
            "--spawn",
            "edge",
            "--trees",
            "sparse",
            "--tree-form",
            "grown",
            "--woods",
            "sizes",
            "--path",
            "woods",
        ],
        vec![
            "--source",
            "outdoor",
            "--spawn",
            "edge",
            "--trees",
            "forest",
            "--tree-form",
            "grown",
            "--woods",
            "biomes",
            "--path",
            "woods",
        ],
        vec![
            "--source",
            "outdoor",
            "--spawn",
            "vista",
            "--trees",
            "sparse",
            "--tree-form",
            "grown",
            "--woods",
            "biomes",
            "--path",
            "woods",
        ],
    ] {
        assert_eq!(
            parse_args_from(argv(&refused)).err().as_deref(),
            Some(needs),
            "{refused:?}"
        );
    }
    assert_eq!(
        parse_args_from(argv(&with(&["--path", "outdoor"])))
            .err()
            .as_deref(),
        Some(
            "--path outdoor flies the outdoor scene; it needs --source outdoor --spawn outside \
             --trees sparse"
        )
    );
}

/// `--path castle-sun` needs the castle on the hills with the default sparse trees (the bank around the cleared box keeps them); `--time` is free. The hall's castle path
/// stays refused on the hills, and the hills' castle path in the hall.
#[test]
fn the_castle_sun_path_needs_the_hills_castle_and_leaves_the_time_free() {
    let needs = "--path castle-sun flies the castle-sun scene; it needs --source outdoor --castle";
    for ok in [
        &[
            "--source",
            "outdoor",
            "--castle",
            "--time",
            "12:00",
            "--path",
            "castle-sun",
        ][..],
        &[
            "--source",
            "outdoor",
            "--castle",
            "--time",
            "18:30",
            "--path",
            "castle-sun",
        ],
        &["--source", "outdoor", "--castle", "--path", "castle-sun"],
    ] {
        let a = parse_args_from(argv(ok)).unwrap_or_else(|e| panic!("{ok:?}: {e}"));
        assert_eq!(a.path.map(|p| p.name), Some("castle-sun"));
    }
    for refused in [
        &["--castle", "--path", "castle-sun"][..],
        &["--source", "outdoor", "--path", "castle-sun"],
        &[
            "--source",
            "outdoor",
            "--castle",
            "--trees",
            "forest",
            "--path",
            "castle-sun",
        ],
    ] {
        assert_eq!(
            parse_args_from(argv(refused)).err().as_deref(),
            Some(needs),
            "{refused:?}"
        );
    }
    assert_eq!(
        parse_args_from(argv(&[
            "--source", "outdoor", "--castle", "--path", "castle"
        ]))
        .err()
        .as_deref(),
        Some("--path castle flies the castle scene; it needs --castle")
    );
}
