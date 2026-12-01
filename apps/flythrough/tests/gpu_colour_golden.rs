//! Golden images of the voxels' colour (ADR-0090) on the software adapter (lavapipe): the
//! showcase's hall with the fly-through's colour rows, at the floor and the rich profile.
//! `SVET_BLESS=1` rewrites them.

mod support;

use flythrough::cli::RunMode;
use support::showcase::*;
use support::*;
use svet_render::Profile;

/// The hall in `p` with the fly-through's showcase colour rows (`flythrough::colour_preset`:
/// the speckle at 0.1 on every row, the drift's brightness at 0.5 with its hue turn, the AO
/// ramp's dark, mid and bright colours from each row's albedo).
fn colour_hall(p: Profile) -> Option<Vec<u8>> {
    let table = flythrough::showcase_materials();
    let rows = flythrough::colour_preset(RunMode::Showcase, &table);
    assert!(!rows.is_empty(), "the showcase has colour rows");
    showcase_hall(&table, SHOWCASE_FRAMES, Some(p), &rows).map(|(img, _)| img)
}

/// `colour_floor_hall.png`: the hall at the floor profile with its colour rows (the speckle
/// and the drift), held to the goldens' floor (0.1 % of pixels over 2/255), and differing from
/// the same view with no colour rows in more than that share, so the layers reached the frame.
#[test]
#[ignore = "soak"]
fn colour_floor_hall_golden() {
    let Some(img) = colour_hall(Profile::Floor) else {
        return;
    };
    assert_golden("colour_floor_hall.png", &img);
    let table = flythrough::showcase_materials();
    let (plain, _) = showcase_hall(&table, SHOWCASE_FRAMES, Some(Profile::Floor), &[])
        .expect("the adapter rendered once");
    let f = fraction_differing(&img, &plain, 2);
    println!(
        "colour_floor_hall.png: {:.4} % of pixels differ from the hall with no colour rows by more than 2/255",
        f * 100.0
    );
    assert!(f > 0.001, "{:.4} % differ from no colour", f * 100.0);
}

/// `colour_rich_hall.png`: the hall at the rich profile with its colour rows, held to the
/// goldens' floor, and differing from the floor profile's image in more than 0.1 % of pixels
/// by more than 2/255: Rich differs from Floor by the AO ramp alone
/// (`RenderSettings::RICH_FIELDS`), so the ramp is visible.
#[test]
#[ignore = "soak"]
fn colour_rich_hall_golden() {
    let Some(img) = colour_hall(Profile::Rich) else {
        return;
    };
    assert_golden("colour_rich_hall.png", &img);
    let floor = colour_hall(Profile::Floor).expect("the adapter rendered once");
    let f = fraction_differing(&img, &floor, 2);
    println!(
        "colour_rich_hall.png: {:.4} % of pixels differ from the floor's by more than 2/255",
        f * 100.0
    );
    assert!(f > 0.001, "{:.4} % differ from the floor", f * 100.0);
}
