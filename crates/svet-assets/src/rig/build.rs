//! Building a parsed [`Rig`] against its `.vox` file into a [`RigModel`].

use std::collections::BTreeMap;
use std::sync::Arc;

use svet_entity::{
    Alternate, Clip, Key, MAX_ALTERNATES, MAX_PARTS, Model, Part, Pose, Track, Variant,
};
use svet_world::{AIR, MaterialId};

use crate::map::{Slot, VoxMap};
use crate::rows::PaletteRows;
use crate::vox::{Node, VoxFile};

use super::{
    Rig, RigBody, RigBodyLine, RigError, RigModel, VoxSource, err, key_rotation, to_world,
};

impl Rig {
    /// Builds the rig against its `.vox` file, every palette entry no `material` line decides
    /// resolved through `rows` (a row added to the table the first time it is seen). See
    /// [`Rig::build_mapped`] for the rest.
    pub fn build(
        &self,
        vox: &VoxFile,
        materials: &dyn Fn(&str) -> Option<MaterialId>,
        rows: &mut PaletteRows<'_>,
    ) -> Result<RigModel, RigError> {
        self.build_mapped(vox, materials, &mut |f, m| rows.resolve(f, m))
    }

    /// The palette map the `material` lines decide: a name through `materials`, `air`, `skip`;
    /// `auto` and every index with no line [`Slot::Unset`]. An unknown name is an error that
    /// names its line.
    pub fn explicit_map(
        &self,
        materials: &dyn Fn(&str) -> Option<MaterialId>,
    ) -> Result<VoxMap, RigError> {
        let mut map = VoxMap::new();
        for m in &self.materials {
            let slot = match m.name.as_str() {
                "auto" => Slot::Unset,
                "air" => Slot::Air,
                "skip" => Slot::Skip,
                n => Slot::Material(
                    materials(n).ok_or_else(|| err(m.line.0, format!("unknown material `{n}`")))?,
                ),
            };
            map.set(m.index, slot);
        }
        Ok(map)
    }

    /// Builds the rig against its `.vox` file: each part's voxels through the palette map
    /// `palette` makes of the `.vox` and [`Rig::explicit_map`]. An unknown material name, a
    /// missing or ambiguous node name, a model index past the file's end, a palette index a
    /// part uses that the map leaves undecided, or a part the model refuses is an error that
    /// names it.
    pub fn build_mapped(
        &self,
        vox: &VoxFile,
        materials: &dyn Fn(&str) -> Option<MaterialId>,
        palette: &mut dyn FnMut(&VoxFile, &VoxMap) -> VoxMap,
    ) -> Result<RigModel, RigError> {
        // A rig built by hand skipped `parse`'s checks.
        self.check_names()?;
        let map = palette(vox, &self.explicit_map(materials)?);
        // Parents before children, file order otherwise.
        let mut order: Vec<usize> = Vec::with_capacity(self.parts.len());
        while order.len() < self.parts.len() {
            for (i, p) in self.parts.iter().enumerate() {
                let ready = p
                    .parent
                    .as_ref()
                    .is_none_or(|n| order.contains(&self.part_index(n).expect("checked")));
                if !order.contains(&i) && ready {
                    order.push(i);
                }
            }
        }
        let new_index = |file_index: usize| order.iter().position(|&j| j == file_index);
        let mut parts = Vec::with_capacity(order.len());
        let mut rest = Vec::with_capacity(order.len());
        for &i in &order {
            let p = &self.parts[i];
            let line = p.line.0;
            let model = self.model_of_source(vox, &p.source, line)?;
            let prefab = map.to_prefab(&vox.models[model]).map_err(|u| {
                err(
                    line,
                    format!(
                        "part `{}` uses palette indices {:?} with no material row (a colour \
                         new since the table was built takes a restart)",
                        p.name, u.0
                    ),
                )
            })?;
            let parent = p.parent.as_ref().map(|n| {
                let fi = self.part_index(n).expect("checked");
                (fi, new_index(fi).expect("ordered first") as u8)
            });
            let parent_detail = parent.map_or(p.detail, |(fi, _)| self.parts[fi].detail);
            parts.push(Part {
                volume: Arc::new(prefab),
                parent: parent.map(|(_, ni)| ni),
                pivot: p.pivot,
                detail: p.detail,
                coarse: 1,
            });
            rest.push(to_world(p.at, parent_detail));
        }
        let mut model = Model::new(parts).map_err(|e| RigError {
            line: None,
            message: format!("the model refuses its parts: {e}"),
        })?;
        let mut variant_names = Vec::with_capacity(self.variants.len());
        if !self.variants.is_empty() {
            let (alternates, built_variants) =
                self.build_variants(vox, &map, materials, &order, &mut variant_names)?;
            model = model
                .with_variants(alternates, built_variants)
                .map_err(|e| RigError {
                    line: None,
                    message: format!("the model refuses its variants: {e}"),
                })?;
        }
        let mut pose = Pose::rest(&model);
        for (pp, t) in pose.parts.iter_mut().zip(rest) {
            pp.t = t;
        }
        // The root part: the first in the model's order.
        let root_detail = order.first().map_or(1, |&i| self.parts[i].detail);
        let world = |v: i32| i64::from(to_world([v, 0, 0], root_detail)[0]);
        let mut clips = Vec::with_capacity(self.clips.len());
        for c in &self.clips {
            let mut tracks: BTreeMap<usize, Vec<Key>> = BTreeMap::new();
            for k in &c.keys {
                let fi = self.part_index(&k.part).expect("checked");
                let p = &self.parts[fi];
                let parent_detail = p.parent.as_ref().map_or(p.detail, |n| {
                    self.parts[self.part_index(n).expect("checked")].detail
                });
                tracks
                    .entry(new_index(fi).expect("ordered"))
                    .or_default()
                    .push(Key {
                        tick: k.tick,
                        t: to_world(k.moved, parent_detail),
                        q: key_rotation(&k.rots),
                        s: k.scale,
                    });
            }
            let tracks = tracks
                .into_iter()
                .map(|(part, keys)| Track {
                    part: part as u8,
                    keys,
                })
                .collect();
            let clip = Clip::new(&model, c.ticks, c.looped, tracks)
                .map_err(|e| err(c.line.0, format!("clip `{}`: {e}", c.name)))?
                .with_stride(world(c.stride) as i32);
            clips.push((c.name.clone(), clip));
        }
        Ok(RigModel {
            model,
            part_names: order.iter().map(|&i| self.parts[i].name.clone()).collect(),
            variant_names,
            rest: pose,
            clips,
            body: self.body.as_ref().map(|b| match *b {
                RigBodyLine::Ground {
                    radius,
                    height,
                    step,
                    ..
                } => {
                    let radius = world(radius);
                    RigBody::Ground {
                        radius,
                        height: world(height),
                        step: step.map_or(radius, world),
                    }
                }
                RigBodyLine::Surface { radius, reach, .. } => {
                    let radius = world(radius);
                    RigBody::Surface {
                        radius,
                        reach: reach.map_or(radius / 2 + 256, world),
                    }
                }
            }),
        })
    }

    /// Builds declared `variant` blocks into deduplicated `Alternate` volumes and `Variant`
    /// recipes in part-order indices.
    fn build_variants(
        &self,
        vox: &VoxFile,
        map: &VoxMap,
        materials: &dyn Fn(&str) -> Option<MaterialId>,
        order: &[usize],
        variant_names: &mut Vec<String>,
    ) -> Result<(Vec<Alternate>, Vec<Variant>), RigError> {
        let new_index = |file_index: usize| order.iter().position(|&j| j == file_index);
        let mut alternates: Vec<Alternate> = Vec::new();
        let mut alt_keys: Vec<(usize, [i32; 3])> = Vec::new();
        let mut built_variants: Vec<Variant> = Vec::with_capacity(self.variants.len());
        for v in &self.variants {
            let mut hidden = 0u32;
            for h in &v.hides {
                let fi = self.part_index(&h.part).expect("checked");
                let ni = new_index(fi).expect("ordered");
                hidden |= 1u32 << ni;
            }
            let mut volume = [0u8; MAX_PARTS];
            for s in &v.swaps {
                let fi = self.part_index(&s.part).expect("checked");
                let ni = new_index(fi).expect("ordered");
                let m_idx = self.model_of_source(vox, &s.source, s.line.0)?;
                let pivot = s.pivot.unwrap_or(self.parts[fi].pivot);
                let alt_slot = if let Some(ai) = alt_keys.iter().position(|&k| k == (m_idx, pivot))
                {
                    (ai + 1) as u8
                } else {
                    if alternates.len() >= MAX_ALTERNATES {
                        return Err(err(
                            s.line.0,
                            format!("more than {MAX_ALTERNATES} alternate volumes in a rig"),
                        ));
                    }
                    let prefab = map.to_prefab(&vox.models[m_idx]).map_err(|u| {
                        err(
                            s.line.0,
                            format!(
                                "swap `{}` uses palette indices {:?} with no material row \
                                     (a colour new since the table was built takes a restart)",
                                s.part, u.0
                            ),
                        )
                    })?;
                    alternates.push(Alternate {
                        volume: Arc::new(prefab),
                        pivot,
                    });
                    alt_keys.push((m_idx, pivot));
                    alternates.len() as u8
                };
                volume[ni] = alt_slot;
            }
            let mut remap: Vec<(MaterialId, MaterialId)> = Vec::with_capacity(v.remaps.len());
            for r in &v.remaps {
                let resolve = |mname: &str| -> Result<MaterialId, RigError> {
                    let id = materials(mname)
                        .ok_or_else(|| err(r.line.0, format!("unknown material `{mname}`")))?;
                    if id == AIR {
                        return Err(err(
                            r.line.0,
                            format!("material `{mname}` resolves to air and cannot be remapped"),
                        ));
                    }
                    Ok(id)
                };
                let from_id = resolve(&r.from)?;
                let to_id = resolve(&r.to)?;
                if from_id == to_id {
                    return Err(err(
                        r.line.0,
                        format!(
                            "materials `{}` and `{}` resolve to the same material id",
                            r.from, r.to
                        ),
                    ));
                }
                if remap.iter().any(|&(f, _)| f == from_id) {
                    return Err(err(
                        r.line.0,
                        format!(
                            "material `{}` remapped twice in variant `{}`",
                            r.from, v.name
                        ),
                    ));
                }
                remap.push((from_id, to_id));
            }
            remap.sort_by_key(|&(from, _)| from);
            built_variants.push(Variant {
                hidden,
                volume,
                remap,
            });
            variant_names.push(v.name.clone());
        }
        Ok((alternates, built_variants))
    }

    /// The index of the model a part or swap source takes its voxels from.
    fn model_of_source(
        &self,
        vox: &VoxFile,
        source: &VoxSource,
        line: usize,
    ) -> Result<usize, RigError> {
        match source {
            VoxSource::Model(i) => {
                let i = *i as usize;
                if i < vox.models.len() {
                    Ok(i)
                } else {
                    Err(err(
                        line,
                        format!("model `{i}` is past the file's {} models", vox.models.len()),
                    ))
                }
            }
            VoxSource::Node(name) => {
                let ids: Vec<u32> = vox
                    .names
                    .iter()
                    .filter(|(_, n)| *n == name)
                    .map(|(&id, _)| id)
                    .collect();
                let id = match ids[..] {
                    [id] => id,
                    [] => return Err(err(line, format!("no `.vox` node is named `{name}`"))),
                    _ => {
                        return Err(err(
                            line,
                            format!(
                                "{} `.vox` nodes are named `{name}`; use `model <index>`",
                                ids.len()
                            ),
                        ));
                    }
                };
                let shape = match vox.nodes.get(&id) {
                    Some(Node::Transform { child, .. }) => vox.nodes.get(child),
                    other => other,
                };
                match shape {
                    Some(Node::Shape { models }) if !models.is_empty() => {
                        let m = models[0] as usize;
                        if m < vox.models.len() {
                            Ok(m)
                        } else {
                            Err(err(
                                line,
                                format!("node `{name}` names a missing model {m}"),
                            ))
                        }
                    }
                    _ => Err(err(
                        line,
                        format!("node `{name}` does not hold a shape; use `model <index>`"),
                    )),
                }
            }
        }
    }
}
