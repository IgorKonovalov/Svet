//! The sky's light at a hit: the normal the baked sky term reads by, entity sun shadows, and
//! `Params::lighting2` bits.

/// The normal a cube face's baked sky term (ADR-0070) reads its visibilities by (Plan 0086
/// Phase 13's arms).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkyNormal {
    /// The shading normal: the face's own direction near, the far normal's blend far.
    Face,
    /// The 27-count gradient's normal `g` at every distance: the face's term is the mix over
    /// the directions `g` leans toward, `2a + (g_a > 0)` weighted `g_a^2`, of each direction's
    /// baked visibility times the sky's irradiance above the horizon about it, over the
    /// directions whose visibility is held; a tread and a riser of a one-voxel stair read the
    /// slope's blend. The surface and the key light keep the face normal; a face whose sky
    /// rays were cast (no fresh bake) keeps the shading normal. The default.
    #[default]
    Smoothed,
}

named_enum!(SkyNormal {
    Face => "face",
    Smoothed => "smoothed",
});

/// An entity's shadow from the key light on a world cube face (ADR-0117, ADR-0122): the light
/// pass walks the entities alone from the face toward the key light's disc centre, with no random
/// number and no history, and the result multiplies the face's shown key visibility in the same
/// frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EntitySunShadow {
    /// No walk: an entity casts no key shadow on a world face. The switch for a slow adapter.
    Off,
    /// The centre ray's silhouette: 0 where the ray meets an entity voxel, else 1. The
    /// default in every profile.
    #[default]
    Hard,
}

named_enum!(EntitySunShadow {
    Off => "off",
    Hard => "hard",
});

impl EntitySunShadow {
    /// The value after this one in [`EntitySunShadow::ALL`], the first after the last.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&k| k == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// How optical liquid surfaces compute their Fresnel reflection (ADR-0029).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WaterReflection {
    /// No surface reflection (pure refracted transmission and absorption).
    Off,
    /// Analytic sky-view LUT plus footprint-spread sun/moon glint (`0` extra rays, `Portable`).
    Sky,
    /// One coarse-escalated near/far world ray shaded from `bake::Store`, `sky_e`, column-gated
    /// key light and sky/glint fallback (`Floor`, `Performance`, `High`).
    #[default]
    CoarseTrace,
    /// One full-resolution near/far world ray with exact 3D key shadow and sky/glint fallback
    /// (`Rich`).
    FullTrace,
}

named_enum!(WaterReflection {
    Off => "off",
    Sky => "sky",
    CoarseTrace => "coarse",
    FullTrace => "full",
});

impl WaterReflection {
    /// The value after this one in [`WaterReflection::ALL`], wrapping.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&k| k == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// `Params::lighting2` bit shift for [`WaterReflection`] (2 bits: `0 = Off`, `1 = Sky`,
/// `2 = CoarseTrace`, `3 = FullTrace`, ADR-0029).
pub(crate) const LIGHTING2_WATER_REFL_SHIFT: u32 = 17;
pub(crate) const WATER_REFL_OFF: u32 = WaterReflection::Off as u32;
pub(crate) const WATER_REFL_SKY: u32 = WaterReflection::Sky as u32;
pub(crate) const WATER_REFL_COARSE: u32 = WaterReflection::CoarseTrace as u32;
pub(crate) const WATER_REFL_FULL: u32 = WaterReflection::FullTrace as u32;

/// The graded horizon's azimuths (ADR-0103; Plan 0124's guess).
pub(crate) const HORIZON_AZIMUTHS: u32 = 8;

/// `Params::lighting2` bit, a reading hook ([`super::LightHooks::far_normal_up`]): a clip level's
/// hit (ADR-0028) takes the normal +z and the face of the z axis, whatever its cell's face.
pub(crate) const LIGHTING2_HOOK_FAR_NORMAL_UP: u32 = 1 << 1;

/// `Params::lighting2` bit, a reading hook ([`super::LightHooks::far_lit`]): the key light's
/// visibility sample at a clip level's hit is 1 wherever the key light reaches the face.
pub(crate) const LIGHTING2_HOOK_FAR_LIT: u32 = 1 << 2;

/// `Params::lighting2` bit, a reading hook ([`super::LightHooks::far_material`]): a clip level's
/// hit takes material 1, whatever its cell's.
pub(crate) const LIGHTING2_HOOK_FAR_MATERIAL: u32 = 1 << 3;

/// `Params::lighting2` bit, a reading hook ([`super::LightHooks::far_window_up`]): a near walk's
/// hit where the far normal weighs in takes the normal +z.
pub(crate) const LIGHTING2_HOOK_FAR_WINDOW_UP: u32 = 1 << 13;

// `Params::lighting2` bits 0 (`1`), 4 to 12 (`1 << 4` to `1 << 12`) are free: no setting sets
// them and no shader reads them. They are not reused for another meaning, so a bit keeps its
// number.

/// `Params::lighting2` bit ([`EntitySunShadow::Hard`]): the light pass walks the entities
/// toward the key light at a cube face.
pub(crate) const LIGHTING2_ENTITY_SUN: u32 = 1 << 14;

/// `Params::lighting2` bit (`Profile::Portable`, ADR-0122): `sun_half.wgsl` traces 3D sun
/// visibility at half internal resolution and `shade.wgsl` upsamples it bilaterally.
pub(crate) const LIGHTING2_SUN_HALF_RES: u32 = 1 << 15;

/// `Params::lighting2` bit (ADR-0029): the mirrored world holds a `LIQUID` material row, so
/// `hit.wgsl`, `liquid.wgsl` and `composite.wgsl` run the optical liquid path.
pub(crate) const LIGHTING2_LIQUID: u32 = 1 << 16;

impl super::Lighting {
    /// The bits of `Params::lighting2`.
    pub fn flags2(&self) -> u32 {
        match self.entity_sun_shadow {
            EntitySunShadow::Off => 0,
            EntitySunShadow::Hard => LIGHTING2_ENTITY_SUN,
        }
    }
}
