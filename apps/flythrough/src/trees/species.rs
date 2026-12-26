//! The species of the tall and giant classes (`--woods sizes`): rows of seeded ranges on
//! `svet_world::grow` — whorled conifer skeletons with flat needle pads ([`Form::Whorled`]:
//! `grow_conifer` + [`Tips::Pads`], Plan 0188) for spruces, firs and lodgepole pines, gnarled
//! pine scaffolds with 3D needle tufts ([`Form::PineScaffold`]: `grow_pine_scaffold` +
//! [`Tips::Tufts`]) for mature Scots, giant and scrub pines, and space-colonised scaffolds
//! (`Union`, `Shell`, `Revolved`, [`Tips::Crowns`]) for broadleaves and columnar trees, with
//! [`WoodDetail`] branch collars and exposed outer trunk bark scars / birch eyes.
//!
//! **A row** names a form, ranges for the height, the crown's radius, the lobe or whorl count,
//! the lean and the tropism, a palette of three leaf rows and a bark row, and either conifer
//! whorl parameters or scaffold/cluster colonisation parameters. **A variant** `v` draws each
//! range from a hash of the seed, the row and `v`, so two variants of one row differ in height,
//! girth, lobes/whorls and lean.
//!
//! Integer throughout: directions use a 16-step table, leans a small-angle product.

use std::sync::Arc;

use svet_world::grow::{
    Cluster, ConiferSettings, Crowns, Ellipsoid, Envelope, GrowSettings, NeedlePads,
    PineScaffoldSettings, PineTufts, Pipe, Revolved, Shell, Skeleton, TipBlobs, Tips, Union,
    WoodDetail, colonize, conifer, rasterize, rasterize_with,
};
use svet_world::hash::{hash3, mix64};
use svet_world::{FIXED_ONE, MaterialId, fixed::FIXED_HALF, plant::Item};

use super::CANOPY_RULE;

mod rows;

pub use rows::*;

/// Species-level whorled conifer grammar and flat needle-pad parameters (Plan 0188).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConiferSpec {
    /// Inclusive branch count per whorl.
    pub branches_per_whorl: (u8, u8),
    /// Mid-bough downward sweep in `1/256`ths of bough length (negative ascends).
    pub droop_q8: i32,
    /// Outer-tip upward curl in `1/256`ths of bough length.
    pub upturn_q8: i32,
    /// Crown taper exponent in `1/256`ths (`256` = cone, `< 200` = flat/dome pine).
    pub profile_exp_q8: u16,
    /// Lateral herringbone sub-bough pairs per primary bough.
    pub twig_pairs: u8,
    /// Pipe-model tip radius in fixed point.
    pub pipe_tip: i64,
    /// Horizontal needle-pad reach, in voxels.
    pub pad_radius_xy: u32,
    /// Flat needle-pad shelf thickness, in voxels (`1..=3`).
    pub pad_thickness_z: u32,
    /// Outer rim feather drop, in voxels.
    pub pad_droop_outer: i8,
    /// Tufted needle silhouette jitter (`0..=255`).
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
}

impl BarkDetail {
    fn with_seed(self, seed: u64) -> WoodDetail {
        WoodDetail {
            collar_flare_q8: self.collar_flare_q8,
            collar_span: self.collar_span,
            scar_material: self.scar_material,
            scar_density_q8: self.scar_density_q8,
            sapwood: self.sapwood,
            heartwood: self.heartwood,
            heart_q8: self.heart_q8,
            open_ends: false,
            seed,
        }
    }
}

/// A crown's form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A `Union` of ellipsoid lobes in a `Shell` (broadleaves).
    Lobed,
    /// A narrow `Revolved` spindle (columnar poplars/aspens).
    Columnar,
    /// A procedural whorled conifer skeleton with feathery `Tips::Pads` needle sprays.
    Whorled(ConiferSpec),
    /// A gnarled crooked pine scaffold with bare lower stubs and `Tips::Tufts` needle clouds.
    PineScaffold(PineSpec),
}

/// A size class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Tall,
    Giant,
}

/// The colonisation of a broadleaf/columnar row's scaffold or its clusters (lengths in voxels,
/// the step in fixed point).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colonize {
    pub points: u32,
    pub influence: u32,
    pub kill: u32,
    pub step: i64,
    pub rounds: u32,
}

const NO_COLONIZE: Colonize = Colonize {
    points: 0,
    influence: 1,
    kill: 1,
    step: FIXED_ONE,
    rounds: 0,
};

impl Colonize {
    fn params(self, tropism: [i64; 3]) -> GrowSettings {
        GrowSettings {
            root: [0, 0, 0],
            points: self.points,
            influence: self.influence,
            kill: self.kill,
            step: self.step,
            rounds: self.rounds,
            tropism,
        }
    }
}

/// A species row (module docs). Ranges are inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: &'static str,
    pub class: Class,
    pub form: Form,
    /// The top of the crown's envelope (or leader height for conifers) over the root, in voxels.
    pub height: (u32, u32),
    /// The crown's widest radius, in voxels.
    pub radius: (u32, u32),
    /// Lobes (a lobed crown) or whorls (a whorled conifer); unused by a columnar one.
    pub parts: (u32, u32),
    /// Where the crown starts, in 256ths of the height.
    pub crown_from: u32,
    /// The core a `Shell` leaves empty, in 256ths of the crown (0: none).
    pub core: u16,
    /// The largest lean of the crown's centre (or leader apex) off the trunk's base, in degrees.
    pub lean: u32,
    /// The tropism's z, in 1024ths of a pull (negative bends down).
    pub tropism: (i32, i32),
    /// The trunk's largest radius at the root, in voxels.
    pub cap: (u32, u32),
    pub scaffold: Colonize,
    /// A cluster's crown: an ellipsoid of these radii over its root, its colonisation, and its
    /// tip blobs' radii (broadleaf/columnar rows).
    pub cluster: [u32; 3],
    pub cluster_grow: Colonize,
    pub blob: [u32; 3],
    /// Cluster variants grown per seed (each leaved in palette row `i % 3`; 0 for conifers).
    pub clusters: usize,
    pub leaves: [MaterialId; 3],
    pub bark: MaterialId,
    /// Branch collar flares and outer trunk bark scars / birch eyes.
    pub detail: BarkDetail,
    /// A root drape's radius range, or none.
    pub roots: Option<(u32, u32)>,
    /// The footing's depth ([`svet_world::plant::Item::with_footing`]).
    pub footing: u8,
    pub variants: usize,
    pub weight: u16,
}

/// The rows of `class`, with their indices in [`ROWS`].
pub fn rows_of(class: Class) -> impl Iterator<Item = (usize, &'static Row)> {
    ROWS.iter()
        .enumerate()
        .filter(move |(_, r)| r.class == class)
}

const ROW_SALT: u64 = 0x5BEC_0000_0000_0001;
const CLUSTER_SALT: u64 = 0x5BEC_0000_0000_0002;
const ROOT_SALT: u64 = 0x5BEC_0000_0000_0003;

/// cos and sin of `k` sixteenths of a turn, in thousandths.
const COS16: [i32; 16] = [
    1000, 924, 707, 383, 0, -383, -707, -924, -1000, -924, -707, -383, 0, 383, 707, 924,
];

fn dir16(k: u64) -> [i32; 2] {
    let k = (k % 16) as usize;
    [COS16[k], COS16[(k + 12) % 16]]
}

/// What a variant draws from its row's ranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub height: u32,
    pub radius: u32,
    pub parts: u32,
    /// The crown's centre (or leader apex) off the trunk's base, in voxels.
    pub lean: [i32; 2],
    /// The tropism's z (fixed point).
    pub tropism: i64,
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
    // A small-angle lean: the offset is the crown's mid height times the angle in radians
    // (17.45 thousandths a degree).
    let off = ((height - crown_h / 2) * deg * 1745 / 100_000) as i32;
    let d = dir16(h(4));
    let lean = [d[0] * off / 1000, d[1] * off / 1000];
    let (tlo, thi) = row.tropism;
    let t = tlo + (h(5) % (thi - tlo + 1) as u64) as i32;
    let cap = i64::from(pick(6, row.cap)) * FIXED_ONE;
    let roots = row.roots.map(|r| pick(7, r));
    Drawn {
        height,
        radius,
        parts,
        lean,
        tropism: i64::from(t) * FIXED_ONE / 1024,
        cap,
        roots,
        seed: s,
    }
}

/// Whether `row` is a weeping species whose tip clusters hang downward from branch tips.
fn is_weeping(row: &Row) -> bool {
    row.tropism.1 <= -200
}

/// The crown envelope of a space-colonised `row` (`Form::Lobed` or `Form::Columnar`) as `d`
/// draws it.
pub fn envelope(row: &Row, d: &Drawn) -> Box<dyn Envelope> {
    let top = if is_weeping(row) {
        d.height as i32 - row.blob[2] as i32
    } else {
        d.height as i32 - 2 * row.cluster[2] as i32
    };
    let from = (d.height * row.crown_from / 256) as i32;
    let r = d.radius as i32;
    let [ox, oy] = d.lean;
    match row.form {
        Form::Lobed => {
            let rz = if row.crown_from > 0 {
                ((top - from).max(8) / 2).min(r * 3 / 4).max(6)
            } else {
                r * 3 / 4
            };
            let cz = top - rz;
            let lobes: Vec<Box<dyn Envelope>> = (0..d.parts)
                .map(|i| {
                    let a = dir16(u64::from(i) * 16 / u64::from(d.parts) + (d.seed & 3));
                    let ring = r * 3 / 8;
                    let lz = hash3(d.seed, [i as i32, 1, 0]) % (rz as u64 / 3 + 1);
                    Box::new(Ellipsoid {
                        center: [
                            ox + a[0] * ring / 1000,
                            oy + a[1] * ring / 1000,
                            cz - rz / 6 + lz as i32,
                        ],
                        radii: [r * 5 / 8, r * 5 / 8, rz * 3 / 4].map(|v| v.max(4) as u32),
                    }) as Box<dyn Envelope>
                })
                .chain(std::iter::once(Box::new(Ellipsoid {
                    center: [ox, oy, cz],
                    radii: [r * 3 / 4, r * 3 / 4, rz].map(|v| v.max(4) as u32),
                }) as Box<dyn Envelope>))
                .collect();
            Box::new(Shell {
                outer: Union(lobes),
                core: row.core,
            })
        }
        Form::Columnar => {
            let radii = [6, 10, 10, 9, 7, 3].map(|k| (r * k / 10) as u16).to_vec();
            Box::new(Revolved {
                base: [ox, oy, from],
                height: (top - from).max(8) as u32,
                radii,
            })
        }
        Form::Whorled(_) | Form::PineScaffold(_) => {
            unreachable!("conifers use conifer::grow_conifer / grow_pine_scaffold directly")
        }
    }
}

/// Row `index`'s cluster variants for `seed`, or `None` for procedural conifers (`Form::Whorled`,
/// `Form::PineScaffold`) which stamp [`Tips::Pads`] / [`Tips::Tufts`] directly.
pub fn clusters(seed: u64, index: usize) -> Option<Crowns> {
    let row = &ROWS[index];
    if matches!(row.form, Form::Whorled(_) | Form::PineScaffold(_)) || row.clusters == 0 {
        return None;
    }
    let list = (0..row.clusters)
        .map(|i| {
            let s = mix64(seed ^ CLUSTER_SALT ^ ((index as u64) << 32) ^ i as u64);
            let [rx, ry, rz] = row.cluster;
            let (center_z, tropism) = if is_weeping(row) {
                (-(rz as i32 + 1), [0, 0, -FIXED_HALF])
            } else {
                (rz as i32 + 1, [0; 3])
            };
            let env = Ellipsoid {
                center: [0, 0, center_z],
                radii: [rx, ry, rz],
            };
            let mut skel = colonize(s, &env, row.cluster_grow.params(tropism));
            skel.radii(Pipe { tip: FIXED_HALF });
            let radius = skel.nodes[0].radius;
            let tips = TipBlobs {
                seed: s,
                radii: row.blob,
                roughness: 48,
                material: row.leaves[i % 3],
            };
            Cluster {
                grown: rasterize(&skel, row.bark, Some(tips)),
                radius,
            }
        })
        .collect();
    Some(Crowns::new(mix64(seed ^ CLUSTER_SALT ^ index as u64), list))
}

/// Variant `v` of row `index`'s skeleton (radii set, trunk capped) and its tips: whorled
/// conifers ([`Form::Whorled`]) carry [`Tips::Pads`], gnarled pine scaffolds
/// ([`Form::PineScaffold`]) carry [`Tips::Tufts`], and broadleaf/columnar scaffolds carry
/// [`Tips::Crowns`].
pub fn skeleton(seed: u64, index: usize, v: usize, crowns: Option<&Crowns>) -> (Skeleton, Tips) {
    let row = &ROWS[index];
    let d = draw(seed, index, v);
    if let Form::Whorled(spec) = row.form {
        // Keep the lowest whorl's drooping boughs and needle pads strictly above the trunk
        // footing (`z >= anchor[2] + row.footing`): peak bough droop `f_droop <= 144 / 256`
        // over max branch length (`108 %` of `d.radius`), plus outer pad drop and bough girth.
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
        return (skel, tips);
    }
    if let Form::PineScaffold(spec) = row.form {
        let base_straight = u32::from(row.footing) + 3;
        let min_crown = base_straight + u32::from(spec.dead_stubs > 0) * 6 + 6;
        let crown_start = (d.height * row.crown_from / 256).max(min_crown);
        let lean = if spec.wind_bias_q8 > 0 {
            let min_lean = (d.height / 5).max(12) as i32;
            let len2 = i64::from(d.lean[0]).pow(2) + i64::from(d.lean[1]).pow(2);
            if len2 < i64::from(min_lean).pow(2) {
                let wd = dir16(hash3(d.seed, [9, 0, 0]));
                [wd[0] * min_lean / 1000, wd[1] * min_lean / 1000]
            } else {
                d.lean
            }
        } else {
            d.lean
        };
        let top_pad = spec.tuft_thickness_z + (d.radius / 12).max(2);
        let cfg = PineScaffoldSettings {
            root: [0, 0, 0],
            height: d.height.saturating_sub(top_pad),
            crown_start,
            base_radius: d.radius,
            limbs: d.parts.max(4),
            dead_stubs: spec.dead_stubs,
            trunk_crook: spec.trunk_crook,
            lean,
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
        return (skel, tips);
    }
    let env = envelope(row, &d);
    let mut skel = colonize(d.seed, env.as_ref(), row.scaffold.params([0, 0, d.tropism]));
    let mut c = crowns
        .expect("broadleaf/columnar row needs clusters")
        .clone();
    c.seed = d.seed;
    let tips = Tips::Crowns(c);
    skel.radii_by(|i| tips.tip_radius(i, FIXED_HALF));
    skel.cap_root(d.cap);
    (skel, tips)
}

/// Seeded per-crown leaf-palette shade remaps for a species' `[l0, l1, l2]` palette (Plan 0159
/// Phase 2): cyclic and light/deep shade shifts strictly within the row's own leaf rows.
pub fn crown_remaps(leaves: [MaterialId; 3]) -> Vec<Vec<(MaterialId, MaterialId)>> {
    let [l0, l1, l2] = leaves;
    vec![
        vec![(l0, l1), (l1, l2), (l2, l0)],
        vec![(l0, l2), (l1, l0), (l2, l1)],
        vec![(l0, l1), (l2, l0)],
        vec![(l0, l2), (l1, l0)],
    ]
}

/// Variant `v` of row `index` for `seed` as an item: its far copies, its footing, its
/// seeded per-crown leaf-palette shade remaps, its `WoodDetail` branch collars / bark scars,
/// and its roots when the row has them.
pub fn grow(seed: u64, index: usize, v: usize, crowns: Option<&Crowns>) -> Item {
    let row = &ROWS[index];
    let d = draw(seed, index, v);
    let (skel, tips) = skeleton(seed, index, v, crowns);
    let g = rasterize_with(&skel, row.bark, &tips, row.detail.with_seed(d.seed));
    let item = Item::new(Arc::new(g.prefab), g.root, row.weight)
        .with_far(CANOPY_RULE)
        .with_footing(row.footing)
        .with_remaps(crown_remaps(row.leaves));
    match d.roots {
        // The roots' colonisation scaled with the drape, Plan 0116's broadleaf's at radius 20.
        Some(r) => item.with_drape(super::grown::roots(
            d.seed ^ ROOT_SALT,
            r,
            i64::from(r) * FIXED_ONE / 20,
            row.bark,
        )),
        None => item,
    }
}

/// [`grow`] with row `index`'s clusters grown here (when needed): one variant on its own.
pub fn grow_row(seed: u64, index: usize, v: usize) -> Item {
    let c = clusters(seed, index);
    grow(seed, index, v, c.as_ref())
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
                // Small-angle upper bound for the row's lean (`17.45 / 1000` rad/deg + rounding).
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

    /// Every broadleaf/columnar row's clusters are leaved in its palette (`i % 3` for cluster
    /// `i`) on its bark; procedural conifers (`Form::Whorled`, `Form::PineScaffold`) skip cluster
    /// building (`clusters` returns `None`).
    #[test]
    fn clusters_wear_the_palette() {
        for (i, row) in ROWS.iter().enumerate() {
            let c = clusters(1, i);
            if matches!(row.form, Form::Whorled(_) | Form::PineScaffold(_)) {
                assert!(
                    c.is_none(),
                    "{} should skip space-colonised clusters",
                    row.name
                );
                continue;
            }
            let c = c.expect("broadleaf/columnar row has clusters");
            for v in 0..c.len() as u32 {
                let (p, _) = c.turned(v, 0);
                let s = p.size().map(|x| x as i32);
                let mut seen = Vec::new();
                for z in 0..s[2] {
                    for y in 0..s[1] {
                        for x in 0..s[0] {
                            if let Some(m) = p.get([x, y, z])
                                && !seen.contains(&m)
                            {
                                seen.push(m);
                            }
                        }
                    }
                }
                seen.sort_unstable();
                let mut want = vec![row.bark, row.leaves[v as usize % 3]];
                want.sort_unstable();
                assert_eq!(seen, want, "{} cluster {v}", row.name);
            }
        }
    }

    /// Every species row's seeded per-crown leaf-palette shade remaps map strictly within its
    /// own leaf palette and never remap its bark, and `grow_row` attaches them to built items.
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
