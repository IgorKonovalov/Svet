//! Golden images of the bloom (ADR-0096) on the software adapter (lavapipe): the showcase's
//! hall at the floor profile (the floor form, 3 levels) and the rich profile (the rich form, 5
//! levels), the threshold, knee and strength at their defaults. `SVET_BLESS=1` rewrites them.

mod support;

use support::showcase::*;
use support::*;
use svet_render::{Profile, RenderSettings};

/// The hall in `p`, or in `p` with the bloom off.
fn bloom_hall(p: Profile, bloom: bool) -> Option<Vec<u8>> {
    let table = flythrough::showcase_materials();
    let mut s = RenderSettings::profile(p);
    if !bloom {
        s.bloom_levels = 0;
    }
    showcase_hall_with(&table, SHOWCASE_FRAMES, Some(s), &[]).map(|(img, _)| img)
}

/// `bloom_floor_hall.png`: the hall at the floor profile, its bloom at 3 levels, held to the
/// goldens' floor (0.1 % of pixels over 2/255), and differing from the same view with the bloom
/// off in more than that share, so the glow reached the frame.
#[test]
#[ignore = "soak"]
fn bloom_floor_hall_golden() {
    let Some(img) = bloom_hall(Profile::Floor, true) else {
        return;
    };
    assert_eq!(RenderSettings::profile(Profile::Floor).bloom_levels, 3);
    assert_golden("bloom_floor_hall.png", &img);
    let off = bloom_hall(Profile::Floor, false).expect("the adapter rendered once");
    let f = fraction_differing(&img, &off, 2);
    println!(
        "bloom_floor_hall.png: {:.4} % of pixels differ from the hall with the bloom off by more than 2/255",
        f * 100.0
    );
    assert!(f > 0.001, "{:.4} % differ from the bloom off", f * 100.0);
}

/// `bloom_rich_hall.png`: the hall at the rich profile, its bloom at 5 levels, held to the
/// goldens' floor, and differing from the floor profile's image in more than 0.1 % of pixels by
/// more than 2/255: the rich form's wider halo is visible (Rich also draws the colour's AO
/// ramp, which needs colour rows this view does not set).
#[test]
#[ignore = "soak"]
fn bloom_rich_hall_golden() {
    let Some(img) = bloom_hall(Profile::Rich, true) else {
        return;
    };
    assert_eq!(RenderSettings::profile(Profile::Rich).bloom_levels, 5);
    assert_golden("bloom_rich_hall.png", &img);
    let floor = bloom_hall(Profile::Floor, true).expect("the adapter rendered once");
    let f = fraction_differing(&img, &floor, 2);
    println!(
        "bloom_rich_hall.png: {:.4} % of pixels differ from the floor's by more than 2/255",
        f * 100.0
    );
    assert!(f > 0.001, "{:.4} % differ from the floor", f * 100.0);
}
