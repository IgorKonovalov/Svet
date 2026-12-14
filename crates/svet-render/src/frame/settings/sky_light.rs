//! The sky's light at a hit: the key light's penumbra, where its far visibility comes from and
//! how that joins the ray, and the normal the baked sky term reads by.

/// How the key light's shadow ray makes its penumbra (Plan 0086 Phase 7's spike).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Penumbra {
    /// One ray toward a uniform point of the body's disc a pixel and frame: the penumbra is the
    /// mean over frames and pixels. The default.
    #[default]
    Disc,
    /// One ray toward the body's centre that keeps, along its walk, the smallest ratio of the
    /// distance from the ray to a solid 2^3 block beside it (probed two voxels across the ray's
    /// dominant axis, about every two voxels through cells of a brick's edge or less) to
    /// `t tan r`, `r` the body's angular radius: the visibility is that ratio clamped to 1, 0
    /// where the ray hits. The same every frame; a penumbra on the lit side of the edge only.
    Approach,
}

named_enum!(Penumbra {
    Disc => "disc",
    Approach => "approach",
});

/// Where the key light's visibility comes from where a voxel is small on screen (ADR-0079).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyFar {
    /// The far estimate at a cube face: the store's baked key visibility where its cell holds
    /// a fresh one (`KEY_BAKED`, not `SKY_STALE`), read bilinear, else the column map's horizon
    /// toward the sun softened by the disc's radius. Where the far normal's weight is 1 (at and
    /// over one half under [`KeyFarMix::Step`]) the estimate with no key ray and no screen
    /// history, a switch of its source (the record's landing, a re-bake) riding one fade;
    /// between the band's ends the ray's running mean and the estimate by [`KeyFarMix`]; and a
    /// reset key mean seeded from the estimate. Anywhere else the ray. The one setting the
    /// bake draws key rays and re-keys under a moving sun for (`bake::bake_key_of`); switched
    /// on, every block waits for a key-only re-bake.
    Baked,
    /// As [`KeyFar::Baked`] with the column map's horizon at every far face, record or not.
    /// The default (ADR-0082).
    #[default]
    Column,
}

named_enum!(KeyFar {
    Baked => "baked",
    Column => "column",
});

/// How [`KeyFar::Baked`] joins the ray's mean and the store's value inside the far normal's
/// band.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyFarMix {
    /// `mix(mean, store, w)`, `w` the far normal's weight.
    Blend,
    /// The store's value where `w` is at least one half, else the mean. The default
    /// (ADR-0082).
    #[default]
    Step,
}

named_enum!(KeyFarMix {
    Blend => "blend",
    Step => "step",
});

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

/// The source that adds the key light back on a cube face where the column horizon reads under
/// 1 (Plan 0100 Phase 6, ADR-0084): the shown visibility is the larger of the horizon and the
/// source, so a source only adds. Entities are as without it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyCover {
    /// The horizon alone (ADR-0082's picture). The default.
    #[default]
    Off,
    /// Near (the far normal's weight under one half), one ray from the face's centre toward the
    /// key light's disc centre, times its transmittance, cast every frame with no random number
    /// and shown with no mean; under [`crate::settings::Penumbra::Approach`] its closest-approach score.
    /// Its length is `key_cap`'s. Past the half, the horizon alone.
    Ray,
}

named_enum!(KeyCover {
    Off => "off",
    Ray => "ray",
});

impl KeyCover {
    /// The value after this one in [`KeyCover::ALL`], the first after the last.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&k| k == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// An entity's shadow from the key light on a world cube face whose key visibility the far
/// estimate answers (ADR-0117, Plan 0140): the light pass walks the entities alone from the
/// face toward the key light's disc centre, with no world march, no random number and no
/// history, and the result multiplies the face's shown key visibility in the same frame.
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

/// The sky visibility a cube face shows while its own cell holds no sky record and its chunk's
/// own summary holds none (ADR-0103; Plan 0124 Phase 3's arms). A face whose chunk's summary is
/// stale (a dig's job queued) keeps the ray, under every arm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoRecordSky {
    /// The column test at the hit lifted into the face's air: 1 above its column's top of
    /// solid, else 0.
    Binary,
    /// The first that holds the direction baked under a sky: the level-1 parent's record, the
    /// level-2 parent's; else the graded horizon: over `HORIZON_AZIMUTHS` (8) azimuths the
    /// column map's horizon, the cosine-weighted share about the face's normal of the
    /// directions above it and above the horizontal, the bake's estimator (`pair.wgsl`'s
    /// `horizon_sky`). The default.
    #[default]
    Parents,
}

named_enum!(NoRecordSky {
    Binary => "binary",
    Parents => "parents",
});

impl NoRecordSky {
    /// The value after this one in [`NoRecordSky::ALL`], the first after the last.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&k| k == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// The graded horizon's azimuths (ADR-0103; Plan 0124's guess).
pub(crate) const HORIZON_AZIMUTHS: u32 = 8;

/// What a no-record face does with its [`NoRecordSky`] value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoRecordHold {
    /// The value shown with no sky ray, until the face's record lands. The default.
    #[default]
    Held,
    /// The sky ray cast, its reset pair seeded from the value at the column's seed weight (with
    /// [`NoRecordSky::Binary`], the picture before the arms).
    Seeded,
}

named_enum!(NoRecordHold {
    Held => "held",
    Seeded => "seeded",
});

impl NoRecordHold {
    /// The value after this one in [`NoRecordHold::ALL`], the first after the last.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&k| k == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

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

/// `Params::lighting2` bit (ADR-0114): the mirror holds the surface cells' store and the band
/// reads it (no [`super::LightHooks::band_voxel`]): a window hit whose far normal weighs in
/// mixes toward the cells' normal (`surface.wgsl`), and the light passes take a record normal
/// off its face's in place of the 27-count gradient (`walk.wgsl` `light_normal`).
pub(crate) const LIGHTING2_BAND_CELLS: u32 = 1 << 15;

/// `Params::lighting2` bit, a reading hook ([`super::LightHooks::band_unwritten`]): under the
/// cells a band hit whose brick holds no written tile takes the normal `-(1, 1, 1) / sqrt 3`.
pub(crate) const LIGHTING2_HOOK_UNWRITTEN: u32 = 1 << 16;

/// `Params::lighting2` bit, a reading hook ([`super::LightHooks::key_pass`]): a key the store
/// lit (no ray: the no-ray branch's far estimate, a far record's lit value) passes around the
/// direct part's mean.
pub(crate) const LIGHTING2_HOOK_KEY_PASS: u32 = 1 << 17;

// `Params::lighting2` bits 0 (`1`), 4 (`1 << 4`), 6 (`1 << 6`), 11 (`1 << 11`) and 12 (`1 << 12`) are free: no setting
// sets them and no shader reads them. They are not reused for another meaning, so a bit keeps its number.

/// `Params::lighting2` bit ([`KeyCover::Ray`]): near a cube face the
/// horizon reads under 1 at, the light pass casts one ray from the face's centre toward the key
/// light's disc centre and the shown visibility is the larger of the two.
pub(crate) const LIGHTING2_KEY_COVER_RAY: u32 = 1 << 5;

/// `Params::lighting2` bits 7 to 9: the [`NoRecordSky`] arm's index in its `ALL`, shifted by
/// this.
pub(crate) const LIGHTING2_NO_RECORD_SHIFT: u32 = 7;

/// `Params::lighting2` bit ([`NoRecordHold::Held`]): a no-record face shows its arm's value with
/// no sky ray.
pub(crate) const LIGHTING2_NO_RECORD_HELD: u32 = 1 << 10;

/// `Params::lighting2` bit ([`EntitySunShadow::Hard`]): the light pass walks the entities
/// toward the key light at a cube face the far estimate answers.
pub(crate) const LIGHTING2_ENTITY_SUN: u32 = 1 << 14;

impl super::Lighting {
    /// The bits of `Params::lighting2`.
    pub fn flags2(&self) -> u32 {
        (match self.key_cover {
            KeyCover::Off => 0,
            KeyCover::Ray => LIGHTING2_KEY_COVER_RAY,
        }) | (self.no_record_sky as u32) << LIGHTING2_NO_RECORD_SHIFT
            | if self.no_record_hold == NoRecordHold::Held {
                LIGHTING2_NO_RECORD_HELD
            } else {
                0
            }
            | match self.entity_sun_shadow {
                EntitySunShadow::Off => 0,
                EntitySunShadow::Hard => LIGHTING2_ENTITY_SUN,
            }
    }
}
