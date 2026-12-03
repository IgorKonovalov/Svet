//! The material table: one row per `MaterialId`, read by edits (flags), the renderer (albedo,
//! roughness, emission) and the consumer (the opaque payload).

/// A voxel's material. 0 is air.
pub type MaterialId = u16;

/// The air material: empty space.
pub const AIR: MaterialId = 0;

/// Per-material behaviour bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct MaterialFlags(pub u32);

impl MaterialFlags {
    /// `Carve` leaves voxels of this material in place.
    pub const INDESTRUCTIBLE: Self = Self(1);
    /// The renderer's opaque walk passes through voxels of this material and composites them
    /// at `Material::opacity`; every other reader (collision, the coarse grid, collapse, the
    /// raycast) treats them as solid. The class is a table property, fixed for the world's
    /// life: `World::materials` hands out a shared reference and nothing mutates the table
    /// after `World::generate`.
    pub const TRANSLUCENT: Self = Self(2);
    /// Under the renderer's opt-in field look, voxels of this material are drawn as cubes with
    /// face normals instead of on the smooth field surface; absent, that look draws them
    /// smooth. The renderer's default look draws every material as cubes, so there the flag
    /// changes nothing. A render property of the row, as `opacity` is: no edit,
    /// query, collision, coarse grid, collapse, raycast or audio path reads it. Fixed for the
    /// world's life, as `TRANSLUCENT` is. No effect on a `TRANSLUCENT` row, whose voxels the
    /// renderer's translucent walk draws.
    pub const CRISP: Self = Self(4);

    /// No flag set.
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Whether every flag of `other` is set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for MaterialFlags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// One row of the material table. Only `flags` affects edits; the rest is carried for the
/// renderer and the consumer. `payload` is opaque to the engine.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// The row's name.
    pub name: String,
    /// The renderer's base colour, linear RGB.
    pub albedo: [f32; 3],
    /// The renderer's surface roughness.
    pub roughness: f32,
    /// Emitted light, RGB, read by the renderer.
    pub emission: [f32; 3],
    /// Carried for the consumer; nothing in the engine reads it.
    pub hardness: f32,
    /// Behaviour bits; the only field edits read.
    pub flags: MaterialFlags,
    /// The acoustic triple `[A, T, R]`. `A` is absorption per metre of path: a sound crossing
    /// the material keeps `(1 - A)` of its amplitude per metre, and a reflection off its face
    /// keeps `(1 - A)`. `T` is transmission, the amplitude factor of entering the material,
    /// applied once per run of it along a path. `R`, resonance, is unused. A row of zeros
    /// (transmission 0) blocks sound completely. The `svet-audio` crate's `acoustics` module
    /// applies it; nothing in this crate reads it.
    pub acoustic: [f32; 3],
    /// Opaque to the engine; the consumer interprets it.
    pub payload: u64,
    /// The alpha the renderer composites a `TRANSLUCENT` voxel at, in `[0, 1]`; ignored
    /// without the flag.
    pub opacity: f32,
}

impl Material {
    /// A grey, rough, non-emissive row with no flags and opacity 1.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            albedo: [0.5; 3],
            roughness: 1.0,
            emission: [0.0; 3],
            hardness: 1.0,
            flags: MaterialFlags::empty(),
            acoustic: [0.0; 3],
            payload: 0,
            opacity: 1.0,
        }
    }

    /// Whether the row is `TRANSLUCENT`.
    pub fn is_translucent(&self) -> bool {
        self.flags.contains(MaterialFlags::TRANSLUCENT)
    }
}

/// Rows indexed by `MaterialId`. Row 0 is always air.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialTable {
    rows: Vec<Material>,
}

impl Default for MaterialTable {
    fn default() -> Self {
        Self::new()
    }
}

impl MaterialTable {
    /// A table holding only the air row.
    pub fn new() -> Self {
        Self {
            rows: vec![Material::named("air")],
        }
    }

    /// Appends a row and returns its id.
    ///
    /// # Panics
    /// If the table already holds `u16::MAX + 1` rows.
    pub fn push(&mut self, m: Material) -> MaterialId {
        let id = MaterialId::try_from(self.rows.len()).expect("material table is full");
        self.rows.push(m);
        id
    }

    /// The row of `id`, if the table holds it.
    pub fn get(&self, id: MaterialId) -> Option<&Material> {
        self.rows.get(usize::from(id))
    }

    /// Rows, air included.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the table holds no row.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Every row, indexed by `MaterialId`.
    pub fn rows(&self) -> &[Material] {
        &self.rows
    }

    /// Flags of `id`; an id with no row has none.
    pub fn flags(&self, id: MaterialId) -> MaterialFlags {
        self.get(id).map_or(MaterialFlags::empty(), |m| m.flags)
    }

    /// Whether `Carve` leaves voxels of `id` in place.
    pub fn is_indestructible(&self, id: MaterialId) -> bool {
        self.flags(id).contains(MaterialFlags::INDESTRUCTIBLE)
    }

    /// Whether the renderer composites voxels of `id` instead of stopping at them.
    pub fn is_translucent(&self, id: MaterialId) -> bool {
        self.flags(id).contains(MaterialFlags::TRANSLUCENT)
    }

    /// Whether the field look draws voxels of `id` as cubes ([`MaterialFlags::CRISP`]); an id
    /// with no row is not crisp.
    pub fn is_crisp(&self, id: MaterialId) -> bool {
        self.flags(id).contains(MaterialFlags::CRISP)
    }
}

/// A table of the air row followed by the collected rows, numbered from 1 in iteration order,
/// as successive [`MaterialTable::push`]es number them.
impl FromIterator<Material> for MaterialTable {
    fn from_iter<I: IntoIterator<Item = Material>>(rows: I) -> Self {
        let mut t = Self::new();
        for m in rows {
            t.push(m);
        }
        t
    }
}

/// The edge of one voxel in metres, beside the material table: a property of the world that
/// the renderer's lamp and the audio's distances read through [`World::voxel_size`]. Lives here
/// because this file may hold floats; no edit, query, hash or log reads it, so the same ops
/// give the same voxels and results at any scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WorldScale(f32);

impl WorldScale {
    /// 10 cm voxels.
    pub(crate) const DEFAULT: Self = Self(crate::World::DEFAULT_VOXEL_SIZE);
}

impl crate::World {
    /// The edge of one voxel in metres a world has unless [`World::with_voxel_size`] sets
    /// another: 0.1 (10 cm).
    ///
    /// [`World::with_voxel_size`]: crate::World::with_voxel_size
    pub const DEFAULT_VOXEL_SIZE: f32 = 0.1;

    /// The edge of one voxel in metres: 0.1 (10 cm) unless set by
    /// [`World::with_voxel_size`](crate::World::with_voxel_size). A consumer that turns voxels
    /// into metres (a lamp's offset, a sound's distance) reads it here rather than assuming
    /// 0.1. No edit, query, hash or log reads it.
    pub fn voxel_size(&self) -> f32 {
        self.scale.0
    }

    /// This world with voxels `metres` on an edge.
    ///
    /// # Panics
    ///
    /// If `metres` is not finite and positive.
    pub fn with_voxel_size(mut self, metres: f32) -> Self {
        assert!(
            metres.is_finite() && metres > 0.0,
            "a voxel size of {metres} m"
        );
        self.scale = WorldScale(metres);
        self
    }
}

impl crate::Fixed3 {
    /// This position in voxels as `f32`, for a renderer, a sound or a print: each axis over
    /// [`FIXED_ONE`](crate::FIXED_ONE). Outside every deterministic path: no edit, query, hash
    /// or log reads it. Lives here, beside the voxel size, because this file may hold floats.
    pub fn to_voxels_f32(self) -> [f32; 3] {
        self.0.map(|c| c as f32 / crate::FIXED_ONE as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_collected_table_numbers_its_rows_from_one() {
        let collected: MaterialTable = ["rock", "ore"].map(Material::named).into_iter().collect();
        let mut pushed = MaterialTable::new();
        assert_eq!(pushed.push(Material::named("rock")), 1);
        assert_eq!(pushed.push(Material::named("ore")), 2);
        assert_eq!(collected.len(), 3);
        assert_eq!(collected.get(1).map(|m| m.name.as_str()), Some("rock"));
        assert_eq!(collected.get(2).map(|m| m.name.as_str()), Some("ore"));
        assert_eq!(collected, pushed);
    }
}
