//! The species of the tall and giant classes (`--woods sizes`, `--woods biomes`): rows of
//! seeded ranges delegated to `apps/flora` — multi-leader broadleaf scaffolds with flat
//! [`Tips::Plates`] shelves and dorsal-ridged [`Drape::dorsal_roots`] ([`Form::Scaffold`]),
//! whorled conifer skeletons with flat needle pads ([`Form::Whorled`], Plan 0188), and gnarled
//! pine scaffolds with 3D needle tufts ([`Form::PineScaffold`]), mixing ecological
//! [`flora::Habit`] life stages and disturbance forms across variants (ADR-0141, Plan 0199).

use flora::broadleaf::{BroadleafOverrides, BroadleafRecipe, grow_broadleaf, scaffold_and_tips};
use flora::conifer::{
    ConiferKind, ConiferOverrides, ConiferRecipe, PineSpec as FloraPineSpec, WhorledSpec,
    grow_conifer_recipe,
};
use flora::{BarkDetail as FloraBarkDetail, Habit, dir16};
use svet_world::grow::{
    ConiferSettings, Crowns, NeedlePads, PineScaffoldSettings, PineTufts, Skeleton, Tips, conifer,
};
use svet_world::hash::{hash3, mix64};
use svet_world::plant::{Drape, Item};
use svet_world::{FIXED_ONE, MaterialId};

mod rows;

pub use rows::*;

/// Species-level multi-leader broadleaf scaffold, foliage plate and dorsal root parameters
/// (ADR-0141, Plan 0199).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BroadleafSpec {
    pub split_from_q8: u8,
    pub leaders: (u8, u8),
    pub boughs_per_leader: u8,
    pub fork_depth: u8,
    pub lift_q8: i16,
    pub plate_flat_q8: u8,
    pub plate_radius_xy: u32,
    pub plate_thickness_z: u32,
    pub plate_roughness: u8,
    pub root_spokes: u8,
    pub root_crest: u8,
    pub root_shoulder: u8,
}

/// Species-level whorled conifer grammar and flat needle-pad parameters (Plan 0188).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConiferSpec {
    pub branches_per_whorl: (u8, u8),
    pub droop_q8: i32,
    pub upturn_q8: i32,
    pub profile_exp_q8: u16,
    pub twig_pairs: u8,
    pub pipe_tip: i64,
    pub pad_radius_xy: u32,
    pub pad_thickness_z: u32,
    pub pad_droop_outer: i8,
    pub pad_roughness: u8,
}

/// Species-level gnarled pine scaffold and billowing tuft-cloud parameters (Plan 0188).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PineSpec {
    pub dead_stubs: u8,
    pub trunk_crook: u8,
    pub wind_bias_q8: u16,
    pub base_pitch_q8: i32,
    pub top_pitch_q8: i32,
    pub profile_exp_q8: u16,
    pub forks: u8,
    pub fork_leader: bool,
    pub pipe_tip: i64,
    pub tuft_radius_xy: u32,
    pub tuft_thickness_z: u32,
    pub tuft_roughness: u8,
}

/// Trunk collar flare, exposed outer bark scar / birch-eye and concentric sapwood / heartwood
/// specification for a species row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarkDetail {
    pub collar_flare_q8: u16,
    pub collar_span: u8,
    pub scar_material: Option<MaterialId>,
    pub scar_density_q8: u8,
    pub sapwood: Option<MaterialId>,
    pub heartwood: Option<MaterialId>,
    pub heart_q8: u8,
    pub bleached_bark: Option<MaterialId>,
}

impl BarkDetail {
    fn to_flora(self) -> FloraBarkDetail {
        FloraBarkDetail {
            collar_flare_q8: self.collar_flare_q8,
            collar_span: self.collar_span,
            scar_material: self.scar_material,
            scar_density_q8: self.scar_density_q8,
            sapwood: self.sapwood,
            heartwood: self.heartwood,
            heart_q8: self.heart_q8,
            bleached_bark: self.bleached_bark,
        }
    }
}

/// A crown's form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Multi-leader broadleaf scaffold (`grow::scaffold` + `Tips::Plates` + dorsal roots).
    Scaffold(BroadleafSpec),
    /// Whorled conifer skeleton with feathery `Tips::Pads` needle sprays.
    Whorled(ConiferSpec),
    /// Gnarled crooked pine scaffold with bare lower stubs and `Tips::Tufts` needle clouds.
    PineScaffold(PineSpec),
}

/// A size class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Tall,
    Giant,
}

/// A species row (module docs). Ranges are inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: &'static str,
    pub class: Class,
    pub form: Form,
    /// The top of the crown's envelope (or leader height) over the root, in voxels.
    pub height: (u32, u32),
    /// The crown's widest radius, in voxels.
    pub radius: (u32, u32),
    /// Leaders (scaffold), whorls (whorled conifer) or limbs (pine scaffold).
    pub parts: (u32, u32),
    /// Where the crown starts, in 256ths of the height.
    pub crown_from: u32,
    /// The largest lean of the crown's centre (or leader apex) off the trunk's base, in degrees.
    pub lean: u32,
    /// The trunk's largest radius at the root, in voxels.
    pub cap: (u32, u32),
    pub leaves: [MaterialId; 3],
    pub bark: MaterialId,
    /// Branch collar flares, bark scars / birch eyes and concentric interior wood anatomy.
    pub detail: BarkDetail,
    /// A dorsal root drape's radius range, or none.
    pub roots: Option<(u32, u32)>,
    /// The footing's depth ([`svet_world::plant::Item::with_footing`]).
    pub footing: u8,
    pub variants: usize,
    /// Ecological [`Habit`] assigned per variant (`v = 0` is always `Habit::Natural`).
    pub habits: &'static [Habit],
    pub weight: u16,
}

impl Row {
    /// Ecological [`Habit`] of variant `v` (`Habit::Natural` if `v == 0`).
    pub fn habit(&self, v: usize) -> Habit {
        self.habits
            .get(v % self.habits.len().max(1))
            .copied()
            .unwrap_or(Habit::Natural)
    }

    fn broadleaf_recipe(&self, spec: BroadleafSpec) -> BroadleafRecipe {
        BroadleafRecipe {
            name: self.name,
            height: self.height,
            radius: self.radius,
            split_from_q8: spec.split_from_q8,
            leaders: spec.leaders,
            boughs_per_leader: spec.boughs_per_leader,
            fork_depth: spec.fork_depth,
            lift_q8: spec.lift_q8,
            plate_flat_q8: spec.plate_flat_q8,
            lean_deg: self.lean,
            trunk_cap: self.cap,
            plate_radius_xy: spec.plate_radius_xy,
            plate_thickness_z: spec.plate_thickness_z,
            plate_roughness: spec.plate_roughness,
            roots: self.roots,
            root_spokes: spec.root_spokes,
            root_crest: spec.root_crest,
            root_shoulder: spec.root_shoulder,
            footing: self.footing,
            weight: self.weight,
            leaves: self.leaves,
            bark: self.bark,
            detail: self.detail.to_flora(),
        }
    }

    fn conifer_recipe(&self) -> ConiferRecipe {
        let kind = match self.form {
            Form::Whorled(spec) => ConiferKind::Whorled(WhorledSpec {
                branches_per_whorl: spec.branches_per_whorl,
                droop_q8: spec.droop_q8,
                upturn_q8: spec.upturn_q8,
                profile_exp_q8: spec.profile_exp_q8,
                twig_pairs: spec.twig_pairs,
                pipe_tip: spec.pipe_tip,
                pad_radius_xy: spec.pad_radius_xy,
                pad_thickness_z: spec.pad_thickness_z,
                pad_droop_outer: spec.pad_droop_outer,
                pad_roughness: spec.pad_roughness,
            }),
            Form::PineScaffold(spec) => ConiferKind::Pine(FloraPineSpec {
                dead_stubs: spec.dead_stubs,
                trunk_crook: spec.trunk_crook,
                wind_bias_q8: spec.wind_bias_q8,
                base_pitch_q8: spec.base_pitch_q8,
                top_pitch_q8: spec.top_pitch_q8,
                profile_exp_q8: spec.profile_exp_q8,
                forks: spec.forks,
                fork_leader: spec.fork_leader,
                pipe_tip: spec.pipe_tip,
                tuft_radius_xy: spec.tuft_radius_xy,
                tuft_thickness_z: spec.tuft_thickness_z,
                tuft_roughness: spec.tuft_roughness,
            }),
            Form::Scaffold(_) => unreachable!("broadleaves use broadleaf_recipe"),
        };
        ConiferRecipe {
            name: self.name,
            kind,
            height: self.height,
            radius: self.radius,
            parts: self.parts,
            crown_from_q8: self.crown_from,
            lean_deg: self.lean,
            trunk_cap: self.cap,
            footing: self.footing,
            weight: self.weight,
            leaves: self.leaves,
            bark: self.bark,
            detail: self.detail.to_flora(),
        }
    }
}

/// The rows of `class`, with their indices in [`ROWS`].
pub fn rows_of(class: Class) -> impl Iterator<Item = (usize, &'static Row)> {
    ROWS.iter()
        .enumerate()
        .filter(move |(_, r)| r.class == class)
}

const ROW_SALT: u64 = 0x5BEC_0000_0000_0001;
const ROOT_SALT: u64 = 0x5BEC_0000_0000_0003;

/// What a variant draws from its row's ranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub height: u32,
    pub radius: u32,
    pub parts: u32,
    /// The crown's centre (or leader apex) off the trunk's base, in voxels.
    pub lean: [i32; 2],
    /// The trunk's cap (fixed point).
    pub cap: i64,
    pub roots: Option<u32>,
    /// The variant's own seed.
    pub seed: u64,
}

/// Variant `v` of row `index` for `seed`: each range drawn from its own hash.
pub fn draw(seed: u64, index: usize, v: usize) -> Drawn {
    let row = &ROWS[index];
    let s = mix64(seed ^ ROW_SALT ^ ((index as u64) << 32) ^ v as u64);
    let h = |k: i32| hash3(s, [k, 0, 0]);
    let pick = |k: i32, (lo, hi): (u32, u32)| lo + (h(k) % u64::from(hi - lo + 1)) as u32;
    let height = pick(0, row.height);
    let radius = pick(1, row.radius);
    let parts = pick(2, row.parts);
    let deg = pick(3, (0, row.lean));
    let crown_h = height * (256 - row.crown_from) / 256;
    let off = ((height - crown_h / 2) * deg * 1745 / 100_000) as i32;
    let d = dir16(h(4));
    let lean = [d[0] * off / 1000, d[1] * off / 1000];
    let cap = i64::from(pick(6, row.cap)) * FIXED_ONE;
    let roots = row.roots.map(|r| pick(7, r));
    Drawn {
        height,
        radius,
        parts,
        lean,
        cap,
        roots,
        seed: s,
    }
}

/// Every species row now uses direct procedural scaffolds (`grow::scaffold`, `grow_conifer`,
/// `grow_pine_scaffold`) and skips legacy space-colonised cluster tables (`None`).
pub fn clusters(_seed: u64, _index: usize) -> Option<Crowns> {
    None
}

/// Variant `v` of row `index`'s skeleton and tips (`Form::Scaffold` uses `row.habit(v)`) for
/// direct inspection / collar comparison tests.
pub fn skeleton(seed: u64, index: usize, v: usize, _crowns: Option<&Crowns>) -> (Skeleton, Tips) {
    let row = &ROWS[index];
    let d = draw(seed, index, v);
    match row.form {
        Form::Scaffold(spec) => {
            let recipe = row.broadleaf_recipe(spec);
            let s = mix64(seed ^ ROW_SALT ^ ((index as u64) << 32) ^ v as u64);
            scaffold_and_tips(&recipe, s, row.habit(v), BroadleafOverrides::default())
        }
        Form::Whorled(spec) => {
            let max_len = ((i64::from(d.radius) * 108 + 99) / 100).max(2);
            let max_droop = if spec.droop_q8 > 0 {
                (i64::from(spec.droop_q8) * max_len * 144 + 65_535) / 65_536
            } else {
                0
            };
            let bough_r = (spec.pipe_tip.max(FIXED_ONE) / FIXED_ONE + 1).max(2);
            let pad_drop = i64::from(spec.pad_droop_outer.max(0));
            let floor = (i64::from(row.footing) + max_droop + pad_drop + bough_r + 2) as u32;
            let crown_start = (d.height * row.crown_from / 256).max(floor);
            let spire_h = (spec.pad_thickness_z.max(1) + 1).clamp(3, 5);
            let cfg = ConiferSettings {
                root: [0, 0, 0],
                height: d.height.saturating_sub(spire_h),
                crown_start,
                base_radius: d.radius,
                whorls: d.parts.max(1),
                branches_per_whorl: spec.branches_per_whorl,
                droop_q8: spec.droop_q8,
                upturn_q8: spec.upturn_q8,
                profile_exp_q8: spec.profile_exp_q8,
                leader_lean: d.lean,
                twig_pairs: spec.twig_pairs,
                trunk_cap: d.cap,
                pipe_tip: spec.pipe_tip,
            };
            let skel = conifer::grow_conifer(d.seed, cfg);
            let tips = Tips::Pads(NeedlePads {
                seed: d.seed,
                radius_xy: spec.pad_radius_xy,
                thickness_z: spec.pad_thickness_z,
                droop_outer: spec.pad_droop_outer,
                roughness: spec.pad_roughness,
                palette: row.leaves,
            });
            (skel, tips)
        }
        Form::PineScaffold(spec) => {
            let base_straight = u32::from(row.footing) + 3;
            let min_crown = base_straight + u32::from(spec.dead_stubs > 0) * 6 + 6;
            let crown_start = (d.height * row.crown_from / 256).max(min_crown);
            let top_pad = spec.tuft_thickness_z + (d.radius / 12).max(2);
            let cfg = PineScaffoldSettings {
                root: [0, 0, 0],
                height: d.height.saturating_sub(top_pad),
                crown_start,
                base_radius: d.radius,
                limbs: d.parts.max(4),
                dead_stubs: spec.dead_stubs,
                trunk_crook: spec.trunk_crook,
                lean: d.lean,
                wind_bias_q8: spec.wind_bias_q8,
                base_pitch_q8: spec.base_pitch_q8,
                top_pitch_q8: spec.top_pitch_q8,
                profile_exp_q8: spec.profile_exp_q8,
                forks: spec.forks,
                fork_leader: spec.fork_leader,
                base_straight,
                trunk_cap: d.cap,
                pipe_tip: spec.pipe_tip,
            };
            let skel = conifer::grow_pine_scaffold(d.seed, cfg);
            let tips = Tips::Tufts(PineTufts {
                seed: d.seed,
                radius_xy: spec.tuft_radius_xy,
                thickness_z: spec.tuft_thickness_z,
                roughness: spec.tuft_roughness,
                min_z: (crown_start.saturating_sub(1)) as i32,
                palette: row.leaves,
            });
            (skel, tips)
        }
    }
}

/// Seeded per-crown leaf-palette shade remaps for a species' `[l0, l1, l2]` palette.
pub fn crown_remaps(leaves: [MaterialId; 3]) -> Vec<Vec<(MaterialId, MaterialId)>> {
    flora::crown_remaps(leaves)
}

/// Variant `v` of row `index` for `seed` as an [`Item`], built through `apps/flora` with its
/// assigned ecological [`Habit`], porous far copies, footing, leaf remaps, `WoodDetail`
/// anatomy and dorsal-ridged surface roots.
pub fn grow(seed: u64, index: usize, v: usize, _crowns: Option<&Crowns>) -> Item {
    let row = &ROWS[index];
    let s = mix64(seed ^ ROW_SALT ^ ((index as u64) << 32) ^ v as u64);
    let habit = row.habit(v);
    match row.form {
        Form::Scaffold(spec) => {
            let recipe = row.broadleaf_recipe(spec);
            grow_broadleaf(&recipe, s, habit, BroadleafOverrides::default()).item
        }
        Form::Whorled(_) | Form::PineScaffold(_) => {
            let recipe = row.conifer_recipe();
            let mut item = grow_conifer_recipe(&recipe, s, habit, ConiferOverrides::default()).item;
            if let Some(rr) = row.roots
                && habit != Habit::Uprooted
            {
                let rad = rr.0 + (hash3(s, [7, 0, 0]) % u64::from(rr.1 - rr.0 + 1)) as u32;
                let bark = if habit == Habit::DeadSnag {
                    row.detail.bleached_bark.unwrap_or(row.bark)
                } else {
                    row.bark
                };
                item = item.with_drape(Drape::dorsal_roots(s ^ ROOT_SALT, rad, 5, bark, 3, 2, 2));
            }
            item
        }
    }
}

/// [`grow`] for one variant on its own.
pub fn grow_row(seed: u64, index: usize, v: usize) -> Item {
    grow(seed, index, v, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variant draws inside its row's ranges, and two variants of a row differ.
    #[test]
    fn variants_draw_inside_their_ranges() {
        for (i, row) in ROWS.iter().enumerate() {
            let drawn: Vec<Drawn> = (0..row.variants).map(|v| draw(1, i, v)).collect();
            for d in &drawn {
                assert!((row.height.0..=row.height.1).contains(&d.height), "{d:?}");
                assert!((row.radius.0..=row.radius.1).contains(&d.radius), "{d:?}");
                assert!((row.parts.0..=row.parts.1).contains(&d.parts), "{d:?}");
                let cap = d.cap / FIXED_ONE;
                assert!((i64::from(row.cap.0)..=i64::from(row.cap.1)).contains(&cap));
                let off2 = i64::from(d.lean[0]).pow(2) + i64::from(d.lean[1]).pow(2);
                let max_off = i64::from(d.height) * i64::from(row.lean) * 18 / 1000 + 2;
                assert!(off2 <= max_off * max_off, "{d:?}");
            }
            assert!(
                drawn
                    .windows(2)
                    .any(|w| (w[0].height, w[0].radius) != (w[1].height, w[1].radius)),
                "{}",
                row.name
            );
        }
    }

    /// Every row skips legacy space-colonised cluster tables (`clusters` returns `None`) and
    /// carries `Habit::Natural` at variant 0 plus mixed ecological habits across its variants.
    #[test]
    fn clusters_are_retired_and_rows_mix_habits() {
        for (i, row) in ROWS.iter().enumerate() {
            assert!(
                clusters(1, i).is_none(),
                "{} skips legacy clusters",
                row.name
            );
            assert_eq!(
                row.habit(0),
                Habit::Natural,
                "{} v0 must be Natural",
                row.name
            );
            let distinct: std::collections::BTreeSet<_> =
                (0..row.variants).map(|v| row.habit(v).index()).collect();
            assert!(
                distinct.len() >= 3,
                "{} must mix >= 3 ecological habits, got {distinct:?}",
                row.name
            );
        }
    }

    /// Every species row's seeded per-crown leaf-palette shade remaps stay strictly inside its
    /// own leaf palette and never remap its bark.
    #[test]
    fn crown_shade_remaps_stay_inside_species_leaf_palette() {
        for row in &ROWS {
            let remaps = crown_remaps(row.leaves);
            assert_eq!(remaps.len(), 4, "{} remaps", row.name);
            for (k, remap) in remaps.iter().enumerate() {
                assert!(!remap.is_empty(), "{} remap {k}", row.name);
                for &(from, to) in remap {
                    assert!(row.leaves.contains(&from), "{} from {from}", row.name);
                    assert!(row.leaves.contains(&to), "{} to {to}", row.name);
                    assert_ne!(from, row.bark);
                    assert_ne!(to, row.bark);
                    assert!(crate::outdoor::is_leaf(to));
                }
            }
        }
        for i in [1usize, 5, 9, 11] {
            let item = grow_row(1, i, 0);
            assert_eq!(item.remaps.len(), 4, "{} attached remaps", ROWS[i].name);
        }
    }
}
