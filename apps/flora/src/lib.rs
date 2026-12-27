//! Shared deterministic integer flora recipes, ecological [`habit::Habit`] transforms,
//! palm/coral builders and the plinth-grid [`specimens::SpecimensSource`] (ADR-0141, Plan 0199).
//!
//! Pure integer / fixed-point math (`0` floating point, `0` `HashMap`, `0` wall clock):
//! bit-identical across Linux, Windows and macOS.

pub mod broadleaf;
pub mod conifer;
pub mod coral;
pub mod driftwood;
pub mod fungi;
pub mod habit;
pub mod palm;
pub mod rocks;
pub mod specimens;
pub mod undergrowth;

pub use habit::Habit;
pub use specimens::{
    CATALOG, KnobDef, KnobKind, LIFECYCLE_STAGES, SHOT_NAMES, STAGE_ORIGIN, STAGE_PLINTH_HALF,
    SpecimenKind, SpecimenParams, SpecimenPreset, SpecimenResult, SpecimenShot, SpecimenStats,
    SpecimensSource, StudioView, build_plinth_prefab, grow_specimen, grow_specimen_stage,
    preset_by_id, shot, specimen_plinth_half,
};

use std::sync::Arc;

use svet_world::grow::WoodDetail;
use svet_world::lod::MipRule;
use svet_world::plant::Item;
use svet_world::{MaterialId, Prefab};

/// Canopy far-copy mip rule: [`MipRule::Porous`] with `FarCopy`'s L2/L3 crown retention floor.
pub const CANOPY_RULE: MipRule = MipRule::Porous;

/// Fixed-point trigonometric unit (`4096 = 1.0`).
pub const TRIG_ONE: i64 = 4096;

/// First-quadrant cosine table for `256` angular steps (`0..=64` = `0..=90 deg`), scaled by
/// [`TRIG_ONE`].
const COS_Q12: [i32; 65] = [
    4096, 4095, 4091, 4085, 4076, 4065, 4052, 4036, 4017, 3996, 3973, 3948, 3920, 3889, 3857, 3822,
    3784, 3745, 3703, 3659, 3612, 3564, 3513, 3461, 3406, 3349, 3290, 3229, 3166, 3102, 3035, 2967,
    2896, 2824, 2751, 2675, 2598, 2520, 2440, 2359, 2276, 2191, 2106, 2019, 1931, 1842, 1751, 1660,
    1567, 1474, 1380, 1285, 1189, 1092, 995, 897, 799, 700, 601, 501, 401, 301, 201, 101, 0,
];

/// `(cos, sin)` in `[-4096, 4096]` for `angle` in `1/256`ths of a full turn.
#[inline]
pub fn dir256(angle: i32) -> [i64; 2] {
    let a = angle.rem_euclid(256) as usize;
    let cos = match a {
        0..=64 => COS_Q12[a],
        65..=128 => -COS_Q12[128 - a],
        129..=192 => -COS_Q12[a - 128],
        _ => COS_Q12[256 - a],
    };
    let s = (a + 192) & 255;
    let sin = match s {
        0..=64 => COS_Q12[s],
        65..=128 => -COS_Q12[128 - s],
        129..=192 => -COS_Q12[s - 128],
        _ => COS_Q12[256 - s],
    };
    [i64::from(cos), i64::from(sin)]
}

/// `(cos, sin)` in `[-4096, 4096]` for `angle` in `1/64`ths of a full turn.
#[inline]
pub fn dir64(angle: u8) -> [i32; 2] {
    let [c, s] = dir256(i32::from(angle & 63) * 4);
    [c as i32, s as i32]
}

/// `(cos, sin)` in `[-1000, 1000]` for `k` sixteenths of a turn.
#[inline]
pub fn dir16(k: u64) -> [i32; 2] {
    let [c, s] = dir256(((k & 15) as i32) * 16);
    [(c * 1000 / TRIG_ONE) as i32, (s * 1000 / TRIG_ONE) as i32]
}

/// Uniform deterministic draw in inclusive `[lo, hi]` from hash `h`.
#[inline]
pub fn pick_range(h: u64, lo: i64, hi: i64) -> i64 {
    if hi <= lo {
        return lo;
    }
    lo + (h % (hi - lo + 1) as u64) as i64
}

/// Seeded per-crown leaf-palette shade remaps for a species' `[l0, l1, l2]` leaf palette.
pub fn crown_remaps(leaves: [MaterialId; 3]) -> Vec<Vec<(MaterialId, MaterialId)>> {
    let [l0, l1, l2] = leaves;
    vec![
        vec![(l0, l1), (l1, l2), (l2, l0)],
        vec![(l0, l2), (l1, l0), (l2, l1)],
        vec![(l0, l1), (l2, l0)],
        vec![(l0, l2), (l1, l0)],
    ]
}

/// Lowest written local Z coordinate in `prefab` (`0` if empty).
pub fn lowest_z(prefab: &Prefab) -> i32 {
    let mut lo = i32::MAX;
    prefab.for_each_written(|l, _| {
        lo = lo.min(l[2] as i32);
    });
    if lo == i32::MAX { 0 } else { lo }
}

/// Wraps a rasterised prefab into a standard footed [`Item`] with porous L1..L3 far copies.
pub fn footing_item(prefab: Prefab, anchor: [i32; 3], weight: u16, footing: u8) -> Item {
    let item = Item::new(Arc::new(prefab), anchor, weight).with_far(CANOPY_RULE);
    if footing > 0 {
        item.with_footing(footing)
    } else {
        item
    }
}

/// Basal structural wood/bark material set permitted to extrude downward footing/resting
/// columns (strictly excludes leaves, needles and fronds so overhanging crowns never drape
/// curtain walls down slopes or plinth edges).
pub(crate) fn wood_fill_materials(bark: MaterialId, detail: &WoodDetail) -> Vec<MaterialId> {
    let mut mats = vec![bark];
    for m in [detail.scar_material, detail.sapwood, detail.heartwood]
        .into_iter()
        .flatten()
    {
        if !mats.contains(&m) {
            mats.push(m);
        }
    }
    mats
}

/// Bark, collar, scar and concentric interior wood anatomy specification (Plan 0194).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarkDetail {
    /// Branch-junction radius flare in `1/256`ths (`0` = off).
    pub collar_flare_q8: u16,
    /// Distance along the child limb over which the collar tapers, in voxels.
    pub collar_span: u8,
    /// Optional bark scar / birch-eye material on exposed outer trunk faces.
    pub scar_material: Option<MaterialId>,
    /// Exposed outer trunk scar density in `1/256`ths.
    pub scar_density_q8: u8,
    /// Optional concentric sapwood material inside the outer bark layer.
    pub sapwood: Option<MaterialId>,
    /// Optional concentric heartwood core material.
    pub heartwood: Option<MaterialId>,
    /// Heartwood radius ratio in `1/256`ths of segment radius.
    pub heart_q8: u8,
    /// Bleached silver-grey bark material used by [`Habit::DeadSnag`].
    pub bleached_bark: Option<MaterialId>,
}

impl BarkDetail {
    /// Converts into [`WoodDetail`] for `rasterize_with`.
    pub fn wood_detail(self, seed: u64, open_ends: bool) -> WoodDetail {
        WoodDetail {
            collar_flare_q8: self.collar_flare_q8,
            collar_span: self.collar_span,
            scar_material: self.scar_material,
            scar_density_q8: self.scar_density_q8,
            sapwood: self.sapwood,
            heartwood: self.heartwood,
            heart_q8: self.heart_q8,
            open_ends,
            open_tip_ends: false,
            seed,
        }
    }
}

/// Consumer-supplied material IDs for the [`SpecimensSource`] studio and shared catalog presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloraPalette {
    /// Studio ground turf material.
    pub studio_ground: MaterialId,
    /// Raised plinth stone material.
    pub plinth_stone: MaterialId,
    /// Plinth recessed label glyph ink material.
    pub label_ink: MaterialId,
    /// Standard brown bark.
    pub bark: MaterialId,
    /// Dark conifer/scar bark.
    pub bark_dark: MaterialId,
    /// Pale birch / bleached snag bark.
    pub bark_pale: MaterialId,
    /// Silver-grey oak / snag bark.
    pub bark_gray: MaterialId,
    /// Reddish pine bark.
    pub bark_red: MaterialId,
    /// Broadleaf sapwood.
    pub sapwood: MaterialId,
    /// Broadleaf heartwood.
    pub heartwood: MaterialId,
    /// Conifer sapwood.
    pub conifer_sapwood: MaterialId,
    /// Conifer heartwood.
    pub conifer_heartwood: MaterialId,
    /// Oak 3-shade leaf palette (`[mid, sunlit, shade]`).
    pub oak_leaves: [MaterialId; 3],
    /// Beech / tall broadleaf 3-shade leaf palette.
    pub beech_leaves: [MaterialId; 3],
    /// Birch 3-shade leaf palette.
    pub birch_leaves: [MaterialId; 3],
    /// Willow 3-shade leaf palette.
    pub willow_leaves: [MaterialId; 3],
    /// Columnar poplar 3-shade leaf palette.
    pub columnar_leaves: [MaterialId; 3],
    /// Giant broadleaf 3-shade leaf palette.
    pub giant_broad_leaves: [MaterialId; 3],
    /// Spruce 3-shade needle palette.
    pub spruce_leaves: [MaterialId; 3],
    /// Blue spruce 3-shade needle palette.
    pub blue_spruce_leaves: [MaterialId; 3],
    /// Scots pine 3-shade needle palette.
    pub pine_leaves: [MaterialId; 3],
    /// Lodgepole pine 3-shade needle palette.
    pub slim_pine_leaves: [MaterialId; 3],
    /// Scrub / pinyon pine 3-shade needle palette.
    pub scrub_pine_leaves: [MaterialId; 3],
    /// Giant conifer 3-shade needle palette.
    pub giant_conifer_leaves: [MaterialId; 3],
    /// Palm ringed bark.
    pub palm_bark: MaterialId,
    /// Palm sunlit frond green.
    pub frond_sun: MaterialId,
    /// Palm shaded frond green.
    pub frond_shade: MaterialId,
    /// Dry hanging dead palm skirt frond (brown/tan).
    pub dry_frond: MaterialId,
    /// Coastal littoral scrub foliage.
    pub coastal_scrub: MaterialId,
    /// Coral carbonate limestone base.
    pub limestone: MaterialId,
    /// Five coral / sponge rows (`[ochre, rose, lavender, olive, sponge_amber]`).
    pub coral: [MaterialId; 5],
    /// Woodland fern rachis/stem row.
    pub fern_stem: MaterialId,
    /// Woodland fern pinna/frond green row.
    pub fern_frond: MaterialId,
    /// Sedge / tussock grass blade row.
    pub tussock_blade: MaterialId,
    /// Sedge / tussock central seed plume row.
    pub tussock_plume: MaterialId,
    /// Low alpine / coastal cushion foliage row.
    pub cushion_foliage: MaterialId,
    /// Sparse alpine flower bloom fleck on cushion tops.
    pub cushion_bloom: MaterialId,
    /// Primary boulder / erratic / scree stone row.
    pub stone_primary: MaterialId,
    /// Secondary bedded stratum / clast stone row.
    pub stone_band: MaterialId,
    /// Damp woodland / outcrop top-face moss row.
    pub moss: MaterialId,
    /// Sun-bleached weathered shoreline driftwood outer wood.
    pub driftwood_outer: MaterialId,
    /// Pale exposed inner heartwood at snapped driftwood ends.
    pub driftwood_inner: MaterialId,
    /// Woodland toadstool warm cap row.
    pub fungus_cap_red: MaterialId,
    /// Landmark giant-mushroom violet/indigo cap row.
    pub fungus_cap_violet: MaterialId,
    /// Distinct underside gill lamellae / pore row.
    pub fungus_gill: MaterialId,
    /// Pale fibrous mushroom stalk / stipe row.
    pub fungus_stalk: MaterialId,
    /// Shelf bracket woody top row.
    pub fungus_bracket: MaterialId,
    /// Coral / antler club warm amber row.
    pub fungus_coral: MaterialId,
    /// Goblet / elf cup bowl row.
    pub fungus_cup: MaterialId,
    /// Night-emissive bioluminescent cap / gill spot row.
    pub fungus_glow: MaterialId,
}

impl FloraPalette {
    /// Deterministic placeholder palette (`1..=78`) for standalone headless unit tests.
    pub const fn test_palette() -> Self {
        Self {
            studio_ground: 1,
            plinth_stone: 2,
            label_ink: 3,
            bark: 4,
            bark_dark: 5,
            bark_pale: 6,
            bark_gray: 7,
            bark_red: 8,
            sapwood: 9,
            heartwood: 10,
            conifer_sapwood: 11,
            conifer_heartwood: 12,
            oak_leaves: [13, 14, 15],
            beech_leaves: [16, 17, 18],
            birch_leaves: [19, 20, 21],
            willow_leaves: [22, 23, 24],
            columnar_leaves: [25, 26, 27],
            giant_broad_leaves: [28, 29, 30],
            spruce_leaves: [31, 32, 33],
            blue_spruce_leaves: [34, 35, 36],
            pine_leaves: [37, 38, 39],
            slim_pine_leaves: [40, 41, 42],
            scrub_pine_leaves: [43, 44, 45],
            giant_conifer_leaves: [46, 47, 48],
            palm_bark: 49,
            frond_sun: 50,
            frond_shade: 51,
            dry_frond: 52,
            coastal_scrub: 53,
            limestone: 54,
            coral: [55, 56, 57, 58, 59],
            fern_stem: 60,
            fern_frond: 61,
            tussock_blade: 62,
            tussock_plume: 63,
            cushion_foliage: 64,
            cushion_bloom: 65,
            stone_primary: 66,
            stone_band: 67,
            moss: 68,
            driftwood_outer: 69,
            driftwood_inner: 70,
            fungus_cap_red: 71,
            fungus_cap_violet: 72,
            fungus_gill: 73,
            fungus_stalk: 74,
            fungus_bracket: 75,
            fungus_coral: 76,
            fungus_cup: 77,
            fungus_glow: 78,
        }
    }
}
