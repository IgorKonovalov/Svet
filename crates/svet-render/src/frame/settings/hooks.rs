//! The light passes' reading hooks: switches that take a term or a test out of the frame.

use super::*;

/// The light passes' reading hooks ([`LightStoreMut::set_light_hooks`]): switches that take a term or a
/// test out of the frame to attribute what the image does to it. All off by default; each is
/// a uniform branch on a `Params::lighting` bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LightHooks {
    /// The light pass adds no key light sample.
    pub key_off: bool,
    /// The temporal pass's history test drops its material and normal tests.
    pub any_history: bool,
    /// The far normal's stair rules are off: the history test and the key and sky rays'
    /// origins as at a near hit.
    pub no_stair: bool,
    /// The sky rays run at every hit, a face with a fresh baked sky visibility too, and the
    /// sky term there is the visibility pair's.
    pub sky_ray_always: bool,
    /// The visibility pair's firefly clamp is off.
    pub no_clamp: bool,
    /// A sky ray that ends without a hit (its cap, an absent chunk, the window's face) has
    /// reached the sky, with no column-map test, in the light pass and the bake: the rule
    /// before ADR-0070's amendment of 2026-11-18.
    pub sky_end_is_sky: bool,
    /// The key light's shadow ray runs along the disc's centre: no jitter over the sun's disc.
    pub key_no_jitter: bool,
    /// The no-record prior's arm B: a face with no record and no fresh own summary holds the
    /// column's answer with no sky ray, until its bake (arm A, the default, casts the ray seeded
    /// from the column).
    pub column_prior: bool,
    /// A no-ray sky value's change shows at once: no fade.
    pub no_fade: bool,
    /// A young pixel's pair means are pooled with its neighbours' by age: the age-weighted
    /// pool (off by default).
    pub pool: bool,
    /// A reset pair seeded from a stale record (a ring face casting the sky ray) counts 16
    /// samples (the fade's frames) instead of 8.
    pub seed_stale_f: bool,
    /// A clip level's hit takes the normal +z (the far field's split, ADR-0028).
    pub far_normal_up: bool,
    /// The key light's visibility at a clip level's hit is 1 where the key light reaches it.
    pub far_lit: bool,
    /// A clip level's hit takes material 1.
    pub far_material: bool,
    /// A near walk's hit whose far normal weighs in (`walk.wgsl` `far_normal_weight` over 0)
    /// takes the normal +z: the window's half of the normal held (`far_normal_up` the clip's).
    pub far_window_up: bool,
    /// The band's normal stays per voxel with a surface cells' store in the mirror (ADR-0114):
    /// the 27-count gradient's blend, the before arm of the cells' read. Without a store the
    /// band is per voxel either way.
    pub band_voxel: bool,
    /// Under the cells a band hit whose brick holds no written tile (none given, or not yet
    /// baked) takes the normal `-(1, 1, 1) / sqrt 3`, which no cell or face gives: its pixels
    /// counted from the hit buffer.
    pub band_unwritten: bool,
    /// A key light the store lit with no ray (the no-ray far estimate, a far record's lit
    /// value) passes around the temporal pass's direct mean (Plan 0033's rule D): the pixel
    /// shows this frame's direct part and key, no history.
    pub key_pass: bool,
}

impl LightHooks {
    /// The hooks' `Params::lighting2` bits.
    pub(crate) fn bits2(self) -> u32 {
        [
            (self.far_normal_up, LIGHTING2_HOOK_FAR_NORMAL_UP),
            (self.far_lit, LIGHTING2_HOOK_FAR_LIT),
            (self.far_material, LIGHTING2_HOOK_FAR_MATERIAL),
            (self.far_window_up, LIGHTING2_HOOK_FAR_WINDOW_UP),
            (self.band_unwritten, LIGHTING2_HOOK_UNWRITTEN),
            (self.key_pass, LIGHTING2_HOOK_KEY_PASS),
        ]
        .into_iter()
        .filter(|&(on, _)| on)
        .fold(0, |b, (_, bit)| b | bit)
    }

    /// The hooks' `Params::lighting` bits.
    pub(crate) fn bits(self) -> u32 {
        (if self.key_off {
            LIGHTING_HOOK_KEY_OFF
        } else {
            0
        }) | if self.any_history {
            LIGHTING_HOOK_ANY_HISTORY
        } else {
            0
        } | if self.no_stair {
            LIGHTING_HOOK_NO_STAIR
        } else {
            0
        } | if self.sky_ray_always {
            LIGHTING_HOOK_SKY_RAY_ALWAYS
        } else {
            0
        } | if self.no_clamp {
            LIGHTING_HOOK_NO_CLAMP
        } else {
            0
        } | if self.sky_end_is_sky {
            LIGHTING_HOOK_SKY_END_IS_SKY
        } else {
            0
        } | if self.key_no_jitter {
            LIGHTING_HOOK_KEY_NO_JITTER
        } else {
            0
        } | if self.column_prior {
            LIGHTING_HOOK_COLUMN_PRIOR
        } else {
            0
        } | if self.no_fade {
            LIGHTING_HOOK_NO_FADE
        } else {
            0
        } | if self.pool { LIGHTING_HOOK_POOL } else { 0 }
            | if self.seed_stale_f {
                LIGHTING_HOOK_SEED_STALE_F
            } else {
                0
            }
    }
}
