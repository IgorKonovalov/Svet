//! The palette-to-material map: what each of a `.vox` file's 256 palette indices becomes in a
//! prefab.

use svet_world::{AIR, MaterialId, Prefab};

use crate::vox::VoxModel;

/// What one palette index becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Slot {
    /// Not decided; a model that uses the index cannot be converted.
    #[default]
    Unset,
    /// The voxel is written as air.
    Air,
    /// The voxel is written as this material.
    Material(MaterialId),
    /// The voxel is not written: its mask bit is clear and a stamp leaves the world alone.
    Skip,
}

/// One [`Slot`] per palette index. Index 0 is every cell the model lists no voxel for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VoxMap([Slot; 256]);

impl Default for VoxMap {
    fn default() -> Self {
        Self::new()
    }
}

/// The palette indices a model uses that the map leaves [`Slot::Unset`], ascending and
/// deduplicated.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unmapped(pub Vec<u8>);

impl std::fmt::Display for Unmapped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "palette indices with no mapping: {:?}", self.0)
    }
}

impl std::error::Error for Unmapped {}

impl VoxMap {
    /// Index 0 (empty cells) as [`Slot::Air`], every other index [`Slot::Unset`].
    pub fn new() -> Self {
        let mut s = [Slot::Unset; 256];
        s[0] = Slot::Air;
        Self(s)
    }

    /// Sets palette index `index` to `slot`.
    pub fn set(&mut self, index: u8, slot: Slot) -> &mut Self {
        self.0[usize::from(index)] = slot;
        self
    }

    /// The slot of palette index `index`.
    pub fn get(&self, index: u8) -> Slot {
        self.0[usize::from(index)]
    }

    /// The model as a prefab of the same size, x fastest. A cell no voxel names is index 0;
    /// where the model lists one cell twice, the later entry wins; a voxel outside the size
    /// (which [`crate::VoxFile::parse`] never yields) is ignored. Fails with every
    /// [`Slot::Unset`] index the model uses (index 0 counts when some cell is empty).
    pub fn to_prefab(&self, model: &VoxModel) -> Result<Prefab, Unmapped> {
        if model.size.contains(&0) {
            return Ok(Prefab::new(model.size, Vec::new(), None));
        }
        let s = model.size.map(|v| v as usize);
        let n = s[0].saturating_mul(s[1]).saturating_mul(s[2]);
        // Sparse brick-indexed path avoids allocating dense 50 MiB arrays for large sparse models
        // (e.g., 256^3 with a handful of voxels).
        if n > 65_536 && model.voxels.len().saturating_mul(8) < n {
            return self.to_prefab_sparse(model);
        }
        let mut index = vec![0u8; n];
        for &[x, y, z, i] in &model.voxels {
            if (0..3).any(|k| u32::from([x, y, z][k]) >= model.size[k]) {
                continue;
            }
            let at = usize::from(x) + s[0] * (usize::from(y) + s[1] * usize::from(z));
            index[at] = i;
        }
        let mut used = [false; 256];
        for &i in &index {
            used[usize::from(i)] = true;
        }
        let unset: Vec<u8> = (0..=255u8)
            .filter(|&i| used[usize::from(i)] && self.get(i) == Slot::Unset)
            .collect();
        if !unset.is_empty() {
            return Err(Unmapped(unset));
        }
        let mut voxels = vec![AIR; n];
        let mut mask = vec![0u64; n.div_ceil(64)];
        for (k, &i) in index.iter().enumerate() {
            let m = match self.get(i) {
                Slot::Air => AIR,
                Slot::Material(m) => m,
                Slot::Skip | Slot::Unset => continue,
            };
            voxels[k] = m;
            mask[k / 64] |= 1 << (k % 64);
        }
        Ok(Prefab::new(model.size, voxels, Some(mask)))
    }

    fn to_prefab_sparse(&self, model: &VoxModel) -> Result<Prefab, Unmapped> {
        use std::collections::BTreeMap;
        use svet_world::grow::SparseBricks;

        let mut by_pos: BTreeMap<[u8; 3], u8> = BTreeMap::new();
        for &[x, y, z, i] in &model.voxels {
            if (0..3).any(|k| u32::from([x, y, z][k]) >= model.size[k]) {
                continue;
            }
            by_pos.insert([x, y, z], i);
        }
        let mut used = [false; 256];
        let total_cells = model.size.iter().map(|&v| u64::from(v)).product::<u64>();
        if (by_pos.len() as u64) < total_cells {
            used[0] = true;
        }
        for &i in by_pos.values() {
            used[usize::from(i)] = true;
        }
        let unset: Vec<u8> = (0..=255u8)
            .filter(|&i| used[usize::from(i)] && self.get(i) == Slot::Unset)
            .collect();
        if !unset.is_empty() {
            return Err(Unmapped(unset));
        }
        match self.get(0) {
            Slot::Skip => {
                let mut cells = SparseBricks::new([0, 0, 0], model.size);
                for (&[x, y, z], &i) in &by_pos {
                    let m = match self.get(i) {
                        Slot::Air => AIR,
                        Slot::Material(m) => m,
                        Slot::Skip | Slot::Unset => continue,
                    };
                    cells.set([i32::from(x), i32::from(y), i32::from(z)], m);
                }
                Ok(cells.prefab([0, 0, 0], model.size))
            }
            Slot::Air | Slot::Material(_) => {
                let default_mat = match self.get(0) {
                    Slot::Air => AIR,
                    Slot::Material(m) => m,
                    _ => unreachable!(),
                };
                // Prefab::from_fn visits brick by brick; for sparse models where empty cells
                // write a uniform default, map via `by_pos` without dense 50 MiB intermediate.
                Ok(Prefab::from_fn(model.size, |[x, y, z]| {
                    let (Ok(kx), Ok(ky), Ok(kz)) =
                        (u8::try_from(x), u8::try_from(y), u8::try_from(z))
                    else {
                        return Some(default_mat);
                    };
                    let key = [kx, ky, kz];
                    match by_pos.get(&key).copied() {
                        None => Some(default_mat),
                        Some(i) => match self.get(i) {
                            Slot::Air => Some(AIR),
                            Slot::Material(m) => Some(m),
                            Slot::Skip | Slot::Unset => None,
                        },
                    }
                }))
            }
            Slot::Unset => unreachable!("checked above"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_to_prefab_does_not_alias_coords_past_255() {
        let model = VoxModel {
            size: [301, 16, 16],
            voxels: vec![[44, 0, 0, 1]],
        };
        let mut map = VoxMap::new();
        map.set(0, Slot::Air);
        map.set(1, Slot::Material(7));
        let prefab = map.to_prefab(&model).unwrap();
        assert_eq!(prefab.get([44, 0, 0]), Some(7));
        assert_eq!(prefab.get([300, 0, 0]), Some(AIR));
    }
}
