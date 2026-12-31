//! The light passes' reading hooks: white-box test switches (`feature = "test-support"`) that
//! take a term or a test out of the frame.

use super::*;

/// The light passes' reading hooks ([`LightStoreMut::set_light_hooks`]): white-box test switches
/// that take a term or a test out of the frame to attribute what the image does to it. All off by
/// default; compiled out of default release shaders (`ENABLE_LIGHT_HOOKS == false`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LightHooks {
    /// The light pass adds no key light sample.
    pub key_off: bool,
    /// The light pass casts no live sky rays and `temporal.wgsl` skips far-record sky horizon
    /// terms (for white-box term-isolation tests; Plan 0158 Phase 2).
    pub sky_rays_off: bool,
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
    /// The key light's shadow ray runs along the disc's centre: no jitter over the sun's disc.
    pub key_no_jitter: bool,
    /// A no-ray sky value's change shows at once: no fade.
    pub no_fade: bool,
    /// A clip level's hit takes the normal +z (the far field's split, ADR-0028).
    pub far_normal_up: bool,
    /// The key light's visibility at a clip level's hit is 1 where the key light reaches it.
    pub far_lit: bool,
    /// A clip level's hit takes material 1.
    pub far_material: bool,
    /// A near walk's hit whose far normal weighs in (`mirror.wgsl` `far_normal_weight` over 0)
    /// takes the normal +z: the window's half of the normal held (`far_normal_up` the clip's).
    pub far_window_up: bool,
}

impl LightHooks {
    /// The hooks' `Params::lighting2` bits.
    pub(crate) fn bits2(self) -> u32 {
        [
            (self.far_normal_up, LIGHTING2_HOOK_FAR_NORMAL_UP),
            (self.far_lit, LIGHTING2_HOOK_FAR_LIT),
            (self.far_material, LIGHTING2_HOOK_FAR_MATERIAL),
            (self.far_window_up, LIGHTING2_HOOK_FAR_WINDOW_UP),
        ]
        .into_iter()
        .filter(|&(on, _)| on)
        .fold(0, |b, (_, bit)| b | bit)
    }

    /// The hooks' `Params::lighting` bits.
    pub(crate) fn bits(self) -> u32 {
        [
            (self.key_off, LIGHTING_HOOK_KEY_OFF),
            (self.sky_rays_off, LIGHTING_HOOK_SKY_RAYS_OFF),
            (self.any_history, LIGHTING_HOOK_ANY_HISTORY),
            (self.no_stair, LIGHTING_HOOK_NO_STAIR),
            (self.sky_ray_always, LIGHTING_HOOK_SKY_RAY_ALWAYS),
            (self.no_clamp, LIGHTING_HOOK_NO_CLAMP),
            (self.key_no_jitter, LIGHTING_HOOK_KEY_NO_JITTER),
            (self.no_fade, LIGHTING_HOOK_NO_FADE),
        ]
        .into_iter()
        .filter(|&(on, _)| on)
        .fold(0, |b, (_, bit)| b | bit)
    }
}
