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

/// Plan 0086 Phase 25 (the 86d window's state): the key light's visibility mean holds 256
/// frames by default and the sky's 64, each its own cap.
#[test]
fn the_key_mean_holds_256_frames_by_default() {
    let l = super::Lighting::default();
    assert_eq!((l.key_history, l.sky_history), (256, 64));
    assert_eq!(super::DEFAULT_KEY_HISTORY, 256);
}

/// The default's second word of switches holds the entities' sun walk (bit 14) alone.
#[test]
fn the_default_second_word_holds_the_sun_walk() {
    use super::{LIGHTING2_ENTITY_SUN, Lighting};
    let d = Lighting::default();
    assert_eq!(d.flags2(), LIGHTING2_ENTITY_SUN);
}

/// The far field's reading hooks each set their own bit of the second word alone, free of
/// every `Lighting` bit there and of the first word's hooks; the default sets none.
#[test]
fn the_far_hooks_set_their_own_second_word_bits() {
    use super::{
        LIGHTING2_HOOK_FAR_LIT, LIGHTING2_HOOK_FAR_MATERIAL, LIGHTING2_HOOK_FAR_NORMAL_UP,
        LIGHTING2_HOOK_FAR_WINDOW_UP, LightHooks, Lighting,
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
    let all = Lighting::default();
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
