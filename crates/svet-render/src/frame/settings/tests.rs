//! The frame settings' tests: the scale, the sky term's defaults and the key light's bits.

use super::RenderScale;

#[test]
fn the_internal_size_rounds_the_output_over_the_scale() {
    assert_eq!(RenderScale::One.internal([2530, 1378]), [2530, 1378]);
    assert_eq!(RenderScale::OneHalf.internal([2530, 1378]), [1687, 919]);
    assert_eq!(RenderScale::Two.internal([385, 1]), [193, 1]);
    for s in RenderScale::ALL {
        assert_eq!(RenderScale::from_name(s.name()), Some(s));
    }
}

/// Plan 0086 Phase 17: the sky term reads the smoothed normal by default, with no bounce.
#[test]
fn the_sky_term_defaults_to_the_smoothed_normal() {
    let l = super::Lighting::default();
    assert_eq!(
        (l.sky_normal, l.sky_bounce),
        (super::SkyNormal::Smoothed, 0.0)
    );
}

/// Plan 0095 Phases 2 and 4: `key_far ray` sets no key bit whatever the mix, so its lighting
/// bits are the frame's before the channel (Phase 2's, to the bit); `baked` sets the far
/// estimate's bit, `column` the horizon's beside it, and `step` its own beside either; every
/// value round-trips through its name.
#[test]
fn the_key_far_ray_sets_no_key_bit() {
    use super::{
        KeyFar, KeyFarMix, LIGHTING_KEY_BAKED, LIGHTING_KEY_COLUMN, LIGHTING_KEY_STEP, Lighting,
    };
    let keys = LIGHTING_KEY_BAKED | LIGHTING_KEY_STEP | LIGHTING_KEY_COLUMN;
    let at = |key_far, key_far_mix| {
        Lighting {
            key_far,
            key_far_mix,
            ..Lighting::default()
        }
        .flags()
    };
    let ray = at(KeyFar::Ray, KeyFarMix::Blend);
    assert_eq!(ray & keys, 0);
    assert_eq!(at(KeyFar::Ray, KeyFarMix::Step), ray);
    assert_eq!(
        at(KeyFar::Baked, KeyFarMix::Blend),
        ray | LIGHTING_KEY_BAKED
    );
    assert_eq!(
        at(KeyFar::Baked, KeyFarMix::Step),
        ray | LIGHTING_KEY_BAKED | LIGHTING_KEY_STEP
    );
    assert_eq!(
        at(KeyFar::Column, KeyFarMix::Blend),
        ray | LIGHTING_KEY_BAKED | LIGHTING_KEY_COLUMN
    );
    assert_eq!(at(KeyFar::Column, KeyFarMix::Step), ray | keys);
    assert_eq!(
        (Lighting::default().key_far, Lighting::default().key_far_mix),
        (KeyFar::Column, KeyFarMix::Step)
    );
    assert_eq!(KeyFar::ALL.map(KeyFar::name), ["baked", "column", "ray"]);
    for k in KeyFar::ALL {
        assert_eq!(KeyFar::from_name(k.name()), Some(k));
    }
}

/// Plan 0086 Phase 25 (the 86d window's state): the key light's visibility mean holds 256
/// frames by default and the sky's 64, each its own cap.
#[test]
fn the_key_mean_holds_256_frames_by_default() {
    let l = super::Lighting::default();
    assert_eq!((l.key_history, l.sky_history), (256, 64));
    assert_eq!(super::DEFAULT_KEY_HISTORY, 256);
}

/// The default's second word of switches holds the default no-record arm (`parents`, index 1,
/// at bits 7 to 9), its hold (`held`, bit 10) and the entities' sun walk (bit 14) alone.
#[test]
fn the_default_second_word_holds_the_no_record_arm_and_the_sun_walk() {
    use super::{
        LIGHTING2_ENTITY_SUN, LIGHTING2_NO_RECORD_HELD, LIGHTING2_NO_RECORD_SHIFT, Lighting,
    };
    let d = Lighting::default();
    let arm = (1 << LIGHTING2_NO_RECORD_SHIFT) | LIGHTING2_NO_RECORD_HELD;
    assert_eq!(d.flags2(), arm | LIGHTING2_ENTITY_SUN);
}

/// The far field's reading hooks each set their own bit of the second word alone, free of
/// every `Lighting` bit there and of the first word's hooks; the default sets none.
#[test]
fn the_far_hooks_set_their_own_second_word_bits() {
    use super::{
        KeyCover, LIGHTING2_HOOK_FAR_LIT, LIGHTING2_HOOK_FAR_MATERIAL,
        LIGHTING2_HOOK_FAR_NORMAL_UP, LIGHTING2_HOOK_FAR_WINDOW_UP, LightHooks, Lighting,
    };
    let d = LightHooks::default();
    assert_eq!(d.bits2(), 0);
    let one = [
        LightHooks {
            far_normal_up: true,
            ..d
        },
        LightHooks { far_lit: true, ..d },
        LightHooks {
            far_material: true,
            ..d
        },
        LightHooks {
            far_window_up: true,
            ..d
        },
    ];
    assert_eq!(
        one.map(LightHooks::bits2),
        [
            LIGHTING2_HOOK_FAR_NORMAL_UP,
            LIGHTING2_HOOK_FAR_LIT,
            LIGHTING2_HOOK_FAR_MATERIAL,
            LIGHTING2_HOOK_FAR_WINDOW_UP,
        ]
    );
    for h in one {
        assert_eq!(h.bits(), 0);
    }
    let all = Lighting {
        key_cover: KeyCover::Ray,
        ..Lighting::default()
    };
    assert_eq!(
        all.flags2() & one.map(LightHooks::bits2).iter().fold(0, |a, b| a | b),
        0
    );
}

/// Plan 0140 Phase 4: `Lighting::entity_sun_shadow` is `hard` by default, which sets
/// `Params::lighting2`'s bit 14 alone; `off` clears it; neither touches the first word; the
/// names round-trip and `next` cycles off, hard.
#[test]
fn the_entity_sun_shadow_arms_set_their_bits() {
    use super::{EntitySunShadow, Lighting};
    let d = Lighting::default();
    assert_eq!(d.entity_sun_shadow, EntitySunShadow::Hard);
    let bits = EntitySunShadow::ALL.map(|entity_sun_shadow| {
        let l = Lighting {
            entity_sun_shadow,
            ..d
        };
        assert_eq!(l.flags(), d.flags());
        l.flags2() & (1 << 14 | 1 << 15)
    });
    assert_eq!(bits, [0, 1 << 14]);
    assert_eq!(
        EntitySunShadow::ALL.map(EntitySunShadow::name),
        ["off", "hard"]
    );
    for k in EntitySunShadow::ALL {
        assert_eq!(EntitySunShadow::from_name(k.name()), Some(k));
    }
    assert_eq!(EntitySunShadow::Off.next(), EntitySunShadow::Hard);
    assert_eq!(EntitySunShadow::Hard.next(), EntitySunShadow::Off);
}

/// Plan 0100 Phase 6: `key_cover` is `off` by default, which sets no bit; `ray` sets its bit
/// alone, and neither touches the first word; the names round-trip and `next` cycles; the
/// withdrawn `ray-record` and `record` are no names.
#[test]
fn the_key_cover_off_sets_no_bit() {
    use super::{KeyCover, LIGHTING2_KEY_COVER_RAY, Lighting};
    let d = Lighting::default();
    assert_eq!(d.key_cover, KeyCover::Off);
    let bits = KeyCover::ALL.map(|key_cover| {
        let l = Lighting { key_cover, ..d };
        assert_eq!(l.flags(), d.flags());
        l.flags2() ^ d.flags2()
    });
    assert_eq!(bits, [0, LIGHTING2_KEY_COVER_RAY]);
    assert_eq!(KeyCover::ALL.map(KeyCover::name), ["off", "ray"]);
    assert_eq!(KeyCover::from_name("ray-record"), None);
    assert_eq!(KeyCover::from_name("record"), None);
    for k in KeyCover::ALL {
        assert_eq!(KeyCover::from_name(k.name()), Some(k));
    }
    assert_eq!(
        KeyCover::ALL.map(KeyCover::next),
        [KeyCover::Ray, KeyCover::Off]
    );
}
