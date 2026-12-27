//! Ecological [`Habit`] pre-grow recipe transforms (ADR-0141, Plan 0199).
//!
//! One species definition produces seven distinct ecological life-stage / disturbance forms
//! via pure integer scaling and skeleton transforms, without duplicating species recipes.

use std::sync::Arc;

use svet_world::fixed::{FIXED_ONE, isqrt};
use svet_world::grow::scaffold::uproot_skeleton;
use svet_world::grow::{
    ConiferSettings, NeedlePads, PineScaffoldSettings, PineTufts, PlateClusters, ScaffoldSettings,
    Skeleton, Tips, WoodDetail, rasterize_with,
};
use svet_world::hash::{hash3, mix64};
use svet_world::plant::Item;
use svet_world::{MaterialId, Prefab};

use crate::{CANOPY_RULE, dir256, lowest_z};

const HABIT_SALT: u64 = 0x4A81_7000_0000_0001;
const LOP_SALT: u64 = 0x4A81_7000_0000_0002;

/// Ecological growth / disturbance habit applied to a species recipe (ADR-0141, Plan 0199).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Habit {
    /// Healthy prime-adult baseline form.
    #[default]
    Natural,
    /// Young sapling (`0.63x` height, `0.38x` bole, steeper upward lift, fewer fork orders).
    Sapling,
    /// Old-growth ancient form (`1.43x` bole, `1.36x` crook, heavy dorsal root flare, wider crown).
    Ancient,
    /// Alpine/coastal windswept form (strong directional lean, leeward crown bias, windward stubs).
    Windswept,
    /// Standing dead snag (`0` leaves, silver-bleached bark, ~50% lopped limbs with open wood ends).
    DeadSnag,
    /// Storm-damaged survivor (windward lean, `0.62x` foliage, directional snapped upper boughs).
    StormBroken,
    /// Fallen windthrow (`~75 deg` tilted trunk + 17-spoke radial root-plate disc, ground-clamped).
    Uprooted,
}

impl Habit {
    /// All seven ecological habits in canonical order.
    pub const ALL: [Self; 7] = [
        Self::Natural,
        Self::Sapling,
        Self::Ancient,
        Self::Windswept,
        Self::DeadSnag,
        Self::StormBroken,
        Self::Uprooted,
    ];

    /// Stable wire / UI name for this habit.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Natural => "natural",
            Self::Sapling => "sapling",
            Self::Ancient => "ancient",
            Self::Windswept => "windswept",
            Self::DeadSnag => "dead-snag",
            Self::StormBroken => "storm-broken",
            Self::Uprooted => "uprooted",
        }
    }

    /// Parses a habit name (case-insensitive, accepts `-` or `_`).
    pub fn from_name(s: &str) -> Option<Self> {
        let lower = s.trim().to_ascii_lowercase().replace('_', "-");
        Self::ALL.into_iter().find(|h| h.name() == lower)
    }

    /// Zero-based index in [`Habit::ALL`].
    pub const fn index(self) -> usize {
        match self {
            Self::Natural => 0,
            Self::Sapling => 1,
            Self::Ancient => 2,
            Self::Windswept => 3,
            Self::DeadSnag => 4,
            Self::StormBroken => 5,
            Self::Uprooted => 6,
        }
    }

    /// Looks up a habit by its index in [`Habit::ALL`].
    pub const fn from_index(i: usize) -> Option<Self> {
        if i < Self::ALL.len() {
            Some(Self::ALL[i])
        } else {
            None
        }
    }

    /// Deterministic salt mixed into recipe seeds so distinct habits never collide.
    #[inline]
    pub const fn salt(self) -> u64 {
        (self.index() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }
}

/// Deterministic prevailing wind / fall azimuth (`0..=255`) derived from `seed`.
pub fn wind_dir(seed: u64) -> u8 {
    (hash3(mix64(seed ^ HABIT_SALT), [1, 0, 0]) & 0xFF) as u8
}

/// Integer `x * num / 256` clamped to `>= min_val`.
#[inline]
pub fn scale_u32_q8(x: u32, num: u32, min_val: u32) -> u32 {
    ((u64::from(x) * u64::from(num) + 128) / 256).max(u64::from(min_val)) as u32
}

/// Integer `x * num / 256` clamped to `>= min_val`.
#[inline]
pub fn scale_i64_q8(x: i64, num: i64, min_val: i64) -> i64 {
    ((i128::from(x) * i128::from(num) + 128) / 256).max(i128::from(min_val)) as i64
}

/// Non-linear horizontal spread factor in Q8 (`256 = 1.0`) for height ratio `ratio_q8`
/// (`256 = baseline`): approximates `ratio^-0.5` via exact integer square root so shorter
/// saplings keep compact spreads while tall trees do not explode laterally.
pub fn spread_response_q8(ratio_q8: u32) -> u32 {
    let r = u128::from(ratio_q8.clamp(64, 768));
    // `256 * sqrt(256 / r) = 256 * 16 * 256 / isqrt(r * 65536)`
    let den = isqrt(r * 65_536).max(1);
    ((256u128 * 16 * 256) / den).clamp(128, 420) as u32
}

/// Transformed broadleaf scaffold, plate clusters, bark and dorsal-root parameters for `habit`.
pub struct BroadleafHabit {
    /// Adjusted scaffold settings.
    pub scaffold: ScaffoldSettings,
    /// Adjusted foliage plates (`None` for [`Habit::DeadSnag`]).
    pub plates: Option<PlateClusters>,
    /// Active bark material (bleached on [`Habit::DeadSnag`]).
    pub bark: MaterialId,
    /// Adjusted wood anatomy (`open_ends: true` on `DeadSnag` / `StormBroken`).
    pub detail: WoodDetail,
    /// Adjusted dorsal root radius (`None` on `Uprooted` or unrooted species).
    pub root_radius: Option<u32>,
    /// Extra dorsal crest height at the root collar.
    pub root_crest: u8,
    /// Horizontal dorsal root shoulder width.
    pub root_shoulder: u8,
}

/// Applies `habit` to baseline broadleaf scaffold, plate, bark and root parameters.
#[allow(
    clippy::too_many_arguments,
    reason = "broadleaf habit transform takes scaffold, plates, bark, bleached bark, detail and roots"
)]
pub fn transform_broadleaf(
    habit: Habit,
    seed: u64,
    mut cfg: ScaffoldSettings,
    plates: Option<PlateClusters>,
    mut bark: MaterialId,
    bleached_bark: MaterialId,
    mut detail: WoodDetail,
    mut root_radius: Option<u32>,
    mut root_crest: u8,
    mut root_shoulder: u8,
) -> BroadleafHabit {
    let wdir = wind_dir(seed);
    let [wx, wy] = dir256(i32::from(wdir));
    let mut plates = plates;
    match habit {
        Habit::Natural => {}
        Habit::Sapling => {
            cfg.height = scale_u32_q8(cfg.height, 161, 24);
            cfg.radius = scale_u32_q8(cfg.radius, 174, 8);
            cfg.trunk_cap = scale_i64_q8(cfg.trunk_cap, 97, FIXED_ONE);
            cfg.fork_depth = cfg.fork_depth.saturating_sub(1).max(1);
            cfg.leaders = cfg.leaders.min(3);
            cfg.lift_q8 = cfg.lift_q8.saturating_add(56);
            root_radius = root_radius.map(|r| scale_u32_q8(r, 102, 6));
            root_crest = root_crest.saturating_sub(2).max(1);
            root_shoulder = root_shoulder.min(1);
        }
        Habit::Ancient => {
            cfg.trunk_cap = scale_i64_q8(cfg.trunk_cap, 366, 2 * FIXED_ONE);
            cfg.radius = scale_u32_q8(cfg.radius, 292, 12);
            cfg.lean = [
                (cfg.lean[0] * 348 / 256).clamp(-48, 48),
                (cfg.lean[1] * 348 / 256).clamp(-48, 48),
            ];
            if let Some(p) = &mut plates {
                p.radius_xy = scale_u32_q8(p.radius_xy, 216, 3);
            }
            root_radius = root_radius.map(|r| scale_u32_q8(r, 346, 10));
            root_crest = root_crest.saturating_add(2).min(6);
            root_shoulder = root_shoulder.saturating_add(1).min(3);
        }
        Habit::Windswept => {
            let push = (i64::from(cfg.height) * 23 / 100).max(8);
            cfg.lean[0] += (-wx * push / crate::TRIG_ONE) as i32;
            cfg.lean[1] += (-wy * push / crate::TRIG_ONE) as i32;
            cfg.lift_q8 = (i32::from(cfg.lift_q8) * 174 / 256) as i16;
            cfg.storm_dir_q8 = Some(wdir);
            cfg.lop_mask_q8 = 44;
        }
        Habit::DeadSnag => {
            plates = None;
            bark = bleached_bark;
            cfg.fork_depth = cfg.fork_depth.min(1);
            cfg.lean = [cfg.lean[0] * 332 / 256, cfg.lean[1] * 332 / 256];
            cfg.lop_mask_q8 = 136;
            detail.open_tip_ends = true;
            detail.scar_density_q8 = detail.scar_density_q8.saturating_add(16);
        }
        Habit::StormBroken => {
            let push = (i64::from(cfg.height) * 19 / 100).max(6);
            cfg.lean[0] += (-wx * push / crate::TRIG_ONE) as i32;
            cfg.lean[1] += (-wy * push / crate::TRIG_ONE) as i32;
            cfg.lift_q8 = cfg.lift_q8.saturating_sub(36);
            cfg.storm_dir_q8 = Some(wdir);
            cfg.lop_mask_q8 = 112;
            if let Some(p) = &mut plates {
                p.radius_xy = scale_u32_q8(p.radius_xy, 160, 2);
            }
            detail.open_tip_ends = true;
        }
        Habit::Uprooted => {
            root_radius = None;
            if let Some(p) = &mut plates {
                p.radius_xy = scale_u32_q8(p.radius_xy, 200, 2);
            }
        }
    }
    BroadleafHabit {
        scaffold: cfg,
        plates,
        bark,
        detail,
        root_radius,
        root_crest,
        root_shoulder,
    }
}

/// Applies `habit` to a whorled conifer's settings, needle pads and wood anatomy.
pub fn transform_conifer(
    habit: Habit,
    seed: u64,
    mut cfg: ConiferSettings,
    mut pads: Option<NeedlePads>,
    mut bark: MaterialId,
    bleached_bark: MaterialId,
    mut detail: WoodDetail,
) -> (ConiferSettings, Option<NeedlePads>, MaterialId, WoodDetail) {
    let wdir = wind_dir(seed);
    let [wx, wy] = dir256(i32::from(wdir));
    match habit {
        Habit::Natural => {}
        Habit::Sapling => {
            cfg.height = scale_u32_q8(cfg.height, 161, 28);
            cfg.crown_start = scale_u32_q8(cfg.crown_start, 148, 6).min(cfg.height / 2);
            cfg.base_radius = scale_u32_q8(cfg.base_radius, 174, 8);
            cfg.whorls = scale_u32_q8(cfg.whorls, 176, 4);
            cfg.trunk_cap = scale_i64_q8(cfg.trunk_cap, 97, FIXED_ONE);
            cfg.twig_pairs = cfg.twig_pairs.saturating_sub(1).max(1);
        }
        Habit::Ancient => {
            cfg.trunk_cap = scale_i64_q8(cfg.trunk_cap, 366, 2 * FIXED_ONE);
            cfg.base_radius = scale_u32_q8(cfg.base_radius, 292, 12);
            cfg.droop_q8 += 24;
        }
        Habit::Windswept => {
            let push = (i64::from(cfg.height) * 23 / 100).max(10);
            cfg.leader_lean[0] += (-wx * push / crate::TRIG_ONE) as i32;
            cfg.leader_lean[1] += (-wy * push / crate::TRIG_ONE) as i32;
            cfg.droop_q8 += 18;
            cfg.upturn_q8 = cfg.upturn_q8 * 174 / 256;
        }
        Habit::DeadSnag => {
            pads = None;
            bark = bleached_bark;
            cfg.twig_pairs = 0;
            cfg.whorls = (cfg.whorls / 2).max(4);
            detail.open_tip_ends = true;
        }
        Habit::StormBroken => {
            let push = (i64::from(cfg.height) * 19 / 100).max(8);
            cfg.leader_lean[0] += (-wx * push / crate::TRIG_ONE) as i32;
            cfg.leader_lean[1] += (-wy * push / crate::TRIG_ONE) as i32;
            cfg.height = scale_u32_q8(cfg.height, 212, 24);
            cfg.droop_q8 += 32;
            if let Some(p) = &mut pads {
                p.radius_xy = scale_u32_q8(p.radius_xy, 160, 2);
            }
            detail.open_tip_ends = true;
        }
        Habit::Uprooted => {
            if let Some(p) = &mut pads {
                p.radius_xy = scale_u32_q8(p.radius_xy, 200, 2);
            }
        }
    }
    (cfg, pads, bark, detail)
}

/// Applies `habit` to a gnarled pine scaffold's settings, 3D tufts and wood anatomy.
pub fn transform_pine(
    habit: Habit,
    seed: u64,
    mut cfg: PineScaffoldSettings,
    mut tufts: Option<PineTufts>,
    mut bark: MaterialId,
    bleached_bark: MaterialId,
    mut detail: WoodDetail,
) -> (
    PineScaffoldSettings,
    Option<PineTufts>,
    MaterialId,
    WoodDetail,
) {
    let wdir = wind_dir(seed);
    let [wx, wy] = dir256(i32::from(wdir));
    match habit {
        Habit::Natural => {}
        Habit::Sapling => {
            cfg.height = scale_u32_q8(cfg.height, 161, 28);
            cfg.crown_start = scale_u32_q8(cfg.crown_start, 152, 8).min(cfg.height * 2 / 3);
            cfg.base_radius = scale_u32_q8(cfg.base_radius, 174, 10);
            cfg.trunk_cap = scale_i64_q8(cfg.trunk_cap, 97, FIXED_ONE);
            cfg.forks = cfg.forks.saturating_sub(1).max(1);
            cfg.dead_stubs = 0;
        }
        Habit::Ancient => {
            cfg.trunk_cap = scale_i64_q8(cfg.trunk_cap, 366, 2 * FIXED_ONE);
            cfg.base_radius = scale_u32_q8(cfg.base_radius, 292, 12);
            cfg.trunk_crook = cfg.trunk_crook.saturating_mul(4).saturating_div(3).max(4);
            cfg.dead_stubs = cfg.dead_stubs.saturating_add(2);
        }
        Habit::Windswept => {
            let push = (i64::from(cfg.height) * 23 / 100).max(10);
            cfg.lean[0] += (-wx * push / crate::TRIG_ONE) as i32;
            cfg.lean[1] += (-wy * push / crate::TRIG_ONE) as i32;
            cfg.wind_bias_q8 = cfg.wind_bias_q8.max(196);
            cfg.top_pitch_q8 = cfg.top_pitch_q8 * 174 / 256;
        }
        Habit::DeadSnag => {
            tufts = None;
            bark = bleached_bark;
            cfg.forks = 0;
            cfg.trunk_crook = cfg.trunk_crook.saturating_mul(4).saturating_div(3);
            detail.open_tip_ends = true;
        }
        Habit::StormBroken => {
            let push = (i64::from(cfg.height) * 19 / 100).max(8);
            cfg.lean[0] += (-wx * push / crate::TRIG_ONE) as i32;
            cfg.lean[1] += (-wy * push / crate::TRIG_ONE) as i32;
            cfg.wind_bias_q8 = cfg.wind_bias_q8.max(168);
            cfg.base_pitch_q8 -= 24;
            if let Some(t) = &mut tufts {
                t.radius_xy = scale_u32_q8(t.radius_xy, 160, 2);
            }
            detail.open_tip_ends = true;
        }
        Habit::Uprooted => {
            if let Some(t) = &mut tufts {
                t.radius_xy = scale_u32_q8(t.radius_xy, 200, 2);
            }
        }
    }
    (cfg, tufts, bark, detail)
}

/// Deterministic post-grow limb lopping for conifer/pine [`Habit::DeadSnag`] and
/// [`Habit::StormBroken`]: prunes outer boughs and thickens snapped stub ends (`>= 2.5` voxels)
/// so `WoodDetail { open_ends: true, .. }` exposes concentric heartwood/sapwood rings.
pub fn lop_skeleton(skel: &Skeleton, seed: u64, habit: Habit) -> Skeleton {
    if !matches!(habit, Habit::DeadSnag | Habit::StormBroken) || skel.nodes.len() <= 2 {
        return skel.clone();
    }
    let s = mix64(seed ^ LOP_SALT ^ habit.salt());
    let wdir = dir256(i32::from(wind_dir(seed)));
    let root = skel.nodes[0].pos.0;
    let max_z = skel
        .nodes
        .iter()
        .map(|n| n.pos.0[2])
        .max()
        .unwrap_or(root[2]);
    let snap_ceil = if habit == Habit::DeadSnag {
        root[2] + (max_z - root[2]) * 78 / 100
    } else {
        root[2] + (max_z - root[2]) * 86 / 100
    };
    let mut keep = vec![false; skel.nodes.len()];
    let mut snapped = vec![false; skel.nodes.len()];
    keep[0] = true;
    for i in 1..skel.nodes.len() {
        let Some(p) = skel.nodes[i].parent else {
            continue;
        };
        if !keep[p as usize] {
            continue;
        }
        let pos = skel.nodes[i].pos.0;
        let dx = pos[0] - root[0];
        let dy = pos[1] - root[1];
        let h = hash3(s, [i as i32, p as i32, 0]);
        let too_high = pos[2] > snap_ceil;
        let windward = dx * wdir[0] + dy * wdir[1] > 0;
        let drop_chance = match habit {
            Habit::DeadSnag => 112u64,
            Habit::StormBroken if windward => 128,
            Habit::StormBroken => 36,
            _ => 0,
        };
        if too_high || ((dx.abs() + dy.abs()) > 4 * FIXED_ONE && (h & 0xFF) < drop_chance) {
            snapped[p as usize] = true;
            continue;
        }
        keep[i] = true;
    }
    let mut remap = vec![u32::MAX; skel.nodes.len()];
    let mut nodes = Vec::with_capacity(skel.nodes.len());
    for (i, n) in skel.nodes.iter().enumerate() {
        if !keep[i] {
            continue;
        }
        let new_idx = nodes.len() as u32;
        remap[i] = new_idx;
        let mut node = *n;
        node.parent = n.parent.map(|p| remap[p as usize]);
        if snapped[i] {
            node.radius = node.radius.max(5 * FIXED_ONE / 2);
        }
        nodes.push(node);
    }
    Skeleton {
        nodes,
        end: skel.end,
        rounds: skel.rounds,
    }
}

/// Topples `skel` into a resting [`Habit::Uprooted`] windthrow item with a 17-spoke root-plate
/// disc and ground-clamped limbs (`z >= 0`), rasterised and anchored at `lowest_z - 1`.
#[allow(
    clippy::too_many_arguments,
    reason = "uprooted windthrow item needs skeleton, seed, root plate radius, bark, tips, detail, weight and far flag"
)]
pub fn build_uprooted_item(
    skel: &Skeleton,
    seed: u64,
    plate_radius: u32,
    bark: MaterialId,
    tips: &Tips,
    detail: WoodDetail,
    weight: u16,
    with_far: bool,
) -> (Prefab, [i32; 3], Item, u64) {
    let dir = wind_dir(seed);
    let uprooted = uproot_skeleton(skel, seed, dir, 53, 0, plate_radius);
    let skel_hash = uprooted.hash();
    let g = rasterize_with(&uprooted, bark, tips, detail);
    let low = lowest_z(&g.prefab);
    let anchor = [g.root[0], g.root[1], low - 1];
    // Restrict resting downward support strictly to basal wood/root-plate contact columns near
    // the ground (`z < anchor[2] + 4`), never overhanging branches or foliage crowns.
    let fill_mats = crate::wood_fill_materials(bark, &detail);
    let mut item = Item::new(Arc::new(g.prefab.clone()), anchor, weight)
        .resting()
        .with_footing(4)
        .with_fill_materials(fill_mats);
    if with_far {
        item = item.with_far(CANOPY_RULE);
    }
    (g.prefab, anchor, item, skel_hash)
}
