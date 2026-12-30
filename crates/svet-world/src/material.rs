//! The material table: one row per `MaterialId`, read by edits (flags), the renderer (albedo,
//! roughness, emission) and the consumer (the opaque payload).

/// A voxel's material. 0 is air.
pub type MaterialId = u16;

/// The air material: empty space.
pub const AIR: MaterialId = 0;

/// Maximum rows a world's [`MaterialTable`] can hold, air included (ADR-0125):
/// `GpuWorld` reserves a fixed slab of this many rows (`4096 * 64 B = 256 KiB`) once at
/// creation so runtime imports append rows without reallocating bindings.
pub const MAX_MATERIALS: usize = 4096;

/// Per-material behaviour bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct MaterialFlags(pub u32);

impl MaterialFlags {
    /// `Carve` leaves voxels of this material in place.
    pub const INDESTRUCTIBLE: Self = Self(1);
    /// The renderer's opaque walk passes through voxels of this material and composites them
    /// at `Material::opacity`; every other reader (collision, the coarse grid, collapse, the
    /// raycast) treats them as solid. The class is an append-only table property (`ADR-0125`):
    /// `WorldWriter::append_materials` may append new rows at runtime, while existing rows
    /// `0..len` and their `TRANSLUCENT` flag remain immutable for the world's life.
    pub const TRANSLUCENT: Self = Self(2);
    /// Optical liquid surface: analytic wave normals, Snell refraction, Fresnel reflection
    /// and metric Beer-Lambert depth absorption (ADR-0029). Always paired with
    /// [`MaterialFlags::TRANSLUCENT`] so the opaque walk treats liquid voxels as air and the
    /// translucent pass detects the liquid boundary.
    pub const LIQUID: Self = Self(4);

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

/// Metric optical properties of a [`MaterialFlags::LIQUID`] material row (ADR-0029).
///
/// Coefficients are in metres (`m^-1`) so the same row renders identically at any
/// [`World::voxel_size`](crate::World::voxel_size).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiquidOptics {
    /// Beer-Lambert extinction per metre (`m^-1`) per linear RGB channel.
    pub absorption_m: [f32; 3],
    /// Isotropic in-scatter per metre (`m^-1`), tinted by `albedo` and the chunk water tint.
    pub scattering_m: f32,
    /// Index of refraction relative to air (water: `1.333`).
    pub ior: f32,
    /// Multiplier on per-frame wave amplitude (`0.0` for mirror-still liquid).
    pub wave_scale: f32,
}

impl Default for LiquidOptics {
    /// Clear water defaults: `ior = 1.333`, `absorption_m = [0.45, 0.06, 0.02]`,
    /// `scattering_m = 0.04`, `wave_scale = 1.0`.
    fn default() -> Self {
        Self {
            absorption_m: [0.45, 0.06, 0.02],
            scattering_m: 0.04,
            ior: 1.333,
            wave_scale: 1.0,
        }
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
    /// The renderer's surface roughness (`0.0..=1.0`, default `1.0`).
    pub roughness: f32,
    /// Metallic factor (`0.0..=1.0`, default `0.0`: `0.0` dielectric, `1.0` conductor; ADR-0128).
    pub metallic: f32,
    /// Emitted light, RGB, read by the renderer.
    pub emission: [f32; 3],
    /// Integer surface indentation resistance read by contact restitution and impact gouging
    /// (ADR-0144); default `200`.
    pub hardness: u16,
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
    /// Integer mass per solid voxel read by static dead weight and rigid-body dynamics
    /// (ADR-0127, ADR-0144); default `1000`.
    pub density: u16,
    /// Coulomb friction coefficient in `1/256` units (`0..=255`); default `128` (`0.5`).
    pub friction: u8,
    /// Coefficient of restitution in `1/256` units (`0..=255`) below compressive yield
    /// (ADR-0144); default `12` (earth `0..2`, stone `4..10`, timber `18..28`, metal `36..56`).
    pub restitution: u8,
    /// Integer compressive bearing, arch-thrust and impact-crushing capacity in `10 kPa` units
    /// (ADR-0144); default `1000`.
    pub compressive_strength: u16,
    /// Integer tensile bending, arch-opening, hinge and shaft-buckling capacity in `10 kPa`
    /// units (ADR-0144); default `250`.
    pub tensile_strength: u16,
    /// Material id spawned as rubble/debris when voxels of this row break; [`AIR`] means none.
    pub debris: MaterialId,
    /// Metric optical properties when [`MaterialFlags::LIQUID`] is set; `None` for non-liquid
    /// rows (ADR-0029).
    pub liquid: Option<LiquidOptics>,
}

impl Material {
    /// A grey, rough, non-emissive row with no flags, opacity 1 and default integer constitutive
    /// mechanics (`density = 1000`, `hardness = 200`, `friction = 128`, `restitution = 12`,
    /// `compressive_strength = 1000`, `tensile_strength = 250`, `debris = AIR`).
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            albedo: [0.5; 3],
            roughness: 1.0,
            metallic: 0.0,
            emission: [0.0; 3],
            hardness: 200,
            flags: MaterialFlags::empty(),
            acoustic: [0.0; 3],
            payload: 0,
            opacity: 1.0,
            density: 1000,
            friction: 128,
            restitution: 12,
            compressive_strength: 1000,
            tensile_strength: 250,
            debris: AIR,
            liquid: None,
        }
    }

    /// A liquid row with [`MaterialFlags::TRANSLUCENT`] and [`MaterialFlags::LIQUID`] set and
    /// metric `optics` (ADR-0029).
    pub fn liquid(name: impl Into<String>, optics: LiquidOptics) -> Self {
        Self {
            flags: MaterialFlags::TRANSLUCENT | MaterialFlags::LIQUID,
            liquid: Some(optics),
            ..Self::named(name)
        }
    }

    /// Whether the row is `TRANSLUCENT`.
    pub fn is_translucent(&self) -> bool {
        self.flags.contains(MaterialFlags::TRANSLUCENT)
    }

    /// Whether the row is `LIQUID`.
    pub fn is_liquid(&self) -> bool {
        self.flags.contains(MaterialFlags::LIQUID)
    }

    /// Fixed byte payload of one format-4 encoded material row excluding its UTF-8 name bytes:
    /// `name_len` (`u32`) + 12 `f32` bit words (`albedo`, `roughness`, `emission`, `hardness`,
    /// `acoustic`, `opacity`) + `flags` (`u32`) + `payload` (`u64`) = 64 bytes.
    pub(crate) const ENCODED_FIXED_BYTES_V4: usize = 4 + 12 * 4 + 4 + 8;

    /// Physics bytes appended per material row in format 5 (`density: u16`, `friction: u8`,
    /// `restitution: u8`, `strength: u16`, `debris: u16`) = 8 bytes.
    pub(crate) const ENCODED_PHYSICS_BYTES: usize = 2 + 1 + 1 + 2 + 2;

    /// Fixed byte payload of one format-5 encoded material row excluding its UTF-8 name bytes
    /// and optional [`LiquidOptics`] words: 64 + 8 = 72 bytes.
    pub(crate) const ENCODED_FIXED_BYTES_V5: usize =
        Self::ENCODED_FIXED_BYTES_V4 + Self::ENCODED_PHYSICS_BYTES;

    /// Metallic bytes appended per material row in format 6 (`metallic: f32` bits, ADR-0128)
    /// = 4 bytes.
    pub(crate) const ENCODED_METALLIC_BYTES: usize = 4;

    /// Fixed byte payload of one format-6 encoded material row excluding its UTF-8 name bytes
    /// and optional [`LiquidOptics`] words: 72 + 4 = 76 bytes.
    pub(crate) const ENCODED_FIXED_BYTES_V6: usize =
        Self::ENCODED_FIXED_BYTES_V5 + Self::ENCODED_METALLIC_BYTES;

    /// Constitutive bytes appended per material row in format 7 (`tensile_strength: u16`,
    /// ADR-0144) = 2 bytes.
    pub(crate) const ENCODED_CONSTITUTIVE_BYTES: usize = 2;

    /// Fixed byte payload of one format-7 encoded material row excluding its UTF-8 name bytes
    /// and optional [`LiquidOptics`] words: 76 + 2 = 78 bytes.
    pub(crate) const ENCODED_FIXED_BYTES: usize =
        Self::ENCODED_FIXED_BYTES_V6 + Self::ENCODED_CONSTITUTIVE_BYTES;

    /// Additional bytes appended for a `LIQUID` row: 6 `f32` bit words (`absorption_m`,
    /// `scattering_m`, `ior`, `wave_scale`) = 24 bytes.
    pub(crate) const ENCODED_LIQUID_BYTES: usize = 6 * 4;

    /// Encoded byte length of this row in a format-7 [`crate::LogFile`].
    pub(crate) fn encoded_len(&self) -> usize {
        Self::ENCODED_FIXED_BYTES
            + self.name.len()
            + if self.is_liquid() {
                Self::ENCODED_LIQUID_BYTES
            } else {
                0
            }
    }

    /// Appends this row to `out` in format-7 layout with bit-exact `f32::to_bits` encoding for
    /// optical/acoustic fields and integer constitutive mechanics (ADR-0125, ADR-0127, ADR-0128,
    /// ADR-0144). `LIQUID` rows include the 6 metric [`LiquidOptics`] words before the physics
    /// tail (`density`, `friction`, `restitution`, `compressive_strength`, `debris`), `metallic`
    /// and `tensile_strength`; `hardness: u16` occupies the V4 hardness word as a `u32`.
    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        let mut w = crate::wire::Writer::new(out);
        let name = self.name.as_bytes();
        let len = u32::try_from(name.len()).expect("material name fits u32");
        w.u32(len);
        w.bytes(name);
        for c in self.albedo {
            w.u32(c.to_bits());
        }
        w.u32(self.roughness.to_bits());
        for c in self.emission {
            w.u32(c.to_bits());
        }
        w.u32(u32::from(self.hardness));
        w.u32(self.flags.0);
        for c in self.acoustic {
            w.u32(c.to_bits());
        }
        w.u64(self.payload);
        w.u32(self.opacity.to_bits());
        if self.is_liquid() {
            let opt = self.liquid.unwrap_or_default();
            for c in opt.absorption_m {
                w.u32(c.to_bits());
            }
            w.u32(opt.scattering_m.to_bits());
            w.u32(opt.ior.to_bits());
            w.u32(opt.wave_scale.to_bits());
        }
        w.u16(self.density);
        w.u8(self.friction);
        w.u8(self.restitution);
        w.u16(self.compressive_strength);
        w.u16(self.debris);
        w.u32(self.metallic.to_bits());
        w.u16(self.tensile_strength);
    }

    /// Reads one material row written under log `format` (`4`, `5`, `6`, or `>= 7`). Formats
    /// `4..=6` ignore their unused legacy float `hardness` word (`defaults.hardness = 200`);
    /// format 4 defaults all physics fields and `metallic = 0.0`; formats 5 and 6 read scalar
    /// strength into `compressive_strength` with deterministic `tensile_strength =
    /// compressive_strength / 4` (and format 5 defaults `metallic = 0.0`).
    pub(crate) fn decode_format(
        r: &mut crate::wire::Reader<'_>,
        format: u32,
    ) -> Result<Self, crate::wire::WireError> {
        r.begin();
        let at = r.entry();
        let invalid = || crate::wire::WireError::InvalidMaterial { at };
        let non_neg = |v: f32| -> Result<f32, crate::wire::WireError> {
            if !v.is_finite() || v < 0.0 {
                return Err(invalid());
            }
            Ok(if v == 0.0 { 0.0 } else { v })
        };
        let unit = |v: f32| -> Result<f32, crate::wire::WireError> {
            if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                return Err(invalid());
            }
            Ok(if v == 0.0 { 0.0 } else { v })
        };
        let min_one = |v: f32| -> Result<f32, crate::wire::WireError> {
            if !v.is_finite() || v < 1.0 {
                return Err(invalid());
            }
            Ok(v)
        };
        let name_len = r.u32()? as usize;
        let name_bytes = r.take(name_len)?;
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| invalid())?
            .to_owned();
        let albedo = [
            non_neg(f32::from_bits(r.u32()?))?,
            non_neg(f32::from_bits(r.u32()?))?,
            non_neg(f32::from_bits(r.u32()?))?,
        ];
        let roughness = unit(f32::from_bits(r.u32()?))?;
        let emission = [
            non_neg(f32::from_bits(r.u32()?))?,
            non_neg(f32::from_bits(r.u32()?))?,
            non_neg(f32::from_bits(r.u32()?))?,
        ];
        let hardness_word = r.u32()?;
        let flags = MaterialFlags(r.u32()?);
        const ALL_FLAGS: u32 = MaterialFlags::INDESTRUCTIBLE.0
            | MaterialFlags::TRANSLUCENT.0
            | MaterialFlags::LIQUID.0;
        if flags.0 & !ALL_FLAGS != 0
            || (flags.contains(MaterialFlags::LIQUID)
                && !flags.contains(MaterialFlags::TRANSLUCENT))
        {
            return Err(invalid());
        }
        let acoustic = [
            unit(f32::from_bits(r.u32()?))?,
            unit(f32::from_bits(r.u32()?))?,
            unit(f32::from_bits(r.u32()?))?,
        ];
        let payload = r.u64()?;
        let opacity = unit(f32::from_bits(r.u32()?))?;
        let liquid = if flags.contains(MaterialFlags::LIQUID) {
            Some(LiquidOptics {
                absorption_m: [
                    non_neg(f32::from_bits(r.u32()?))?,
                    non_neg(f32::from_bits(r.u32()?))?,
                    non_neg(f32::from_bits(r.u32()?))?,
                ],
                scattering_m: non_neg(f32::from_bits(r.u32()?))?,
                ior: min_one(f32::from_bits(r.u32()?))?,
                wave_scale: non_neg(f32::from_bits(r.u32()?))?,
            })
        } else {
            None
        };
        let defaults = Self::named(name);
        let hardness = if format >= 7 {
            u16::try_from(hardness_word).map_err(|_| invalid())?
        } else {
            defaults.hardness
        };
        let (density, friction, restitution, compressive_strength, debris) = if format >= 5 {
            (r.u16()?, r.u8()?, r.u8()?, r.u16()?, r.u16()?)
        } else {
            (
                defaults.density,
                defaults.friction,
                defaults.restitution,
                defaults.compressive_strength,
                defaults.debris,
            )
        };
        let metallic = if format >= 6 {
            let v = f32::from_bits(r.u32()?);
            if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                return Err(crate::wire::WireError::InvalidMaterial { at });
            }
            if v == 0.0 { 0.0 } else { v }
        } else {
            0.0
        };
        let tensile_strength = if format >= 7 {
            r.u16()?
        } else if format >= 5 {
            compressive_strength / 4
        } else {
            defaults.tensile_strength
        };
        Ok(Self {
            albedo,
            roughness,
            metallic,
            emission,
            hardness,
            flags,
            acoustic,
            payload,
            opacity,
            density,
            friction,
            restitution,
            compressive_strength,
            tensile_strength,
            debris,
            liquid,
            ..defaults
        })
    }
}

/// Rows indexed by `MaterialId`. Row 0 is always air.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialTable {
    rows: Vec<Material>,
    has_liquid: bool,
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
            has_liquid: false,
        }
    }

    /// Appends a row and returns its id.
    ///
    /// # Panics
    /// If the table already holds `u16::MAX + 1` rows.
    pub fn push(&mut self, m: Material) -> MaterialId {
        let id = MaterialId::try_from(self.rows.len()).expect("material table is full");
        self.has_liquid |= m.is_liquid();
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

    /// Whether voxels of `id` render as an optical liquid surface (ADR-0029).
    pub fn is_liquid(&self, id: MaterialId) -> bool {
        self.flags(id).contains(MaterialFlags::LIQUID)
    }

    /// Whether any row in the table carries [`MaterialFlags::LIQUID`] (ADR-0029).
    /// Cached on push so dry worlds skip liquid checks at zero cost.
    pub fn has_liquid(&self) -> bool {
        self.has_liquid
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

    /// This world with voxels `meters` on an edge.
    ///
    /// # Panics
    ///
    /// If `meters` is not finite and positive.
    pub fn with_voxel_size(mut self, meters: f32) -> Self {
        assert!(
            meters.is_finite() && meters > 0.0,
            "a voxel size of {meters} m"
        );
        self.scale = WorldScale(meters);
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

    #[test]
    fn material_liquid_sets_translucent_and_liquid_and_logfile_round_trips() {
        let optics = LiquidOptics {
            absorption_m: [0.45, 0.06, 0.02],
            scattering_m: 0.04,
            ior: 1.333,
            wave_scale: 0.75,
        };
        let water = Material::liquid("water", optics);
        assert_eq!(
            water.flags,
            MaterialFlags::TRANSLUCENT | MaterialFlags::LIQUID
        );
        assert!(water.is_translucent());
        assert!(water.is_liquid());
        assert_eq!(water.liquid, Some(optics));

        let rock = Material::named("rock");
        assert!(!rock.is_liquid());
        assert_eq!(rock.liquid, None);
        assert_eq!(
            rock.encoded_len(),
            Material::ENCODED_FIXED_BYTES + "rock".len()
        );
        assert_eq!(
            water.encoded_len(),
            Material::ENCODED_FIXED_BYTES + "water".len() + Material::ENCODED_LIQUID_BYTES
        );

        let extent = crate::ChunkExtent::new([0, 0, 0], [1, 1, 1]);
        let dry_log = crate::LogFile {
            seed: 42,
            source_version: 1,
            extent,
            ops: crate::OpLog::new(),
            inputs: crate::InputLog::new(),
            prefabs: crate::PrefabRegistry::new(),
            materials: vec![rock.clone()],
        };
        let dry_bytes = dry_log.encode();
        assert_eq!(dry_bytes.len(), dry_log.header_len());
        let dry_back = crate::LogFile::decode(&dry_bytes).expect("dry log decodes");
        assert_eq!(dry_back.materials, vec![rock.clone()]);

        let wet_log = crate::LogFile {
            materials: vec![rock.clone(), water.clone()],
            ..dry_log
        };
        let wet_bytes = wet_log.encode();
        assert_eq!(wet_bytes.len(), wet_log.header_len());
        // Non-liquid row bytes at the start of the material list match the dry log byte-for-byte.
        let mat_count_off = dry_bytes.len() - rock.encoded_len() - 4;
        assert_eq!(
            &dry_bytes[mat_count_off + 4..mat_count_off + 4 + rock.encoded_len()],
            &wet_bytes[mat_count_off + 4..mat_count_off + 4 + rock.encoded_len()]
        );
        let wet_back = crate::LogFile::decode(&wet_bytes).expect("wet log decodes");
        assert_eq!(wet_back.materials, vec![rock, water]);
    }

    #[test]
    fn decode_format_rejects_non_finite_out_of_range_and_bad_flags() {
        use crate::wire::{Reader, WireError};

        let encode_one = |m: &Material| {
            let mut out = Vec::new();
            m.encode(&mut out);
            out
        };
        let valid_dry = Material::named("stone");
        let valid_wet = Material::liquid("water", LiquidOptics::default());
        assert_eq!(
            Material::decode_format(&mut Reader::new(&encode_one(&valid_dry)), 7).unwrap(),
            valid_dry
        );
        assert_eq!(
            Material::decode_format(&mut Reader::new(&encode_one(&valid_wet)), 7).unwrap(),
            valid_wet
        );

        let bad_cases = [
            Material {
                albedo: [f32::NAN, 0.5, 0.5],
                ..valid_dry.clone()
            },
            Material {
                albedo: [-0.01, 0.5, 0.5],
                ..valid_dry.clone()
            },
            Material {
                roughness: 1.5,
                ..valid_dry.clone()
            },
            Material {
                emission: [0.0, f32::INFINITY, 0.0],
                ..valid_dry.clone()
            },
            Material {
                flags: MaterialFlags(8),
                ..valid_dry.clone()
            },
            Material {
                flags: MaterialFlags::LIQUID,
                liquid: Some(LiquidOptics::default()),
                ..valid_dry.clone()
            },
            Material {
                acoustic: [0.2, 1.1, 0.0],
                ..valid_dry.clone()
            },
            Material {
                opacity: -0.1,
                ..valid_dry.clone()
            },
            Material {
                liquid: Some(LiquidOptics {
                    ior: 0.9,
                    ..LiquidOptics::default()
                }),
                ..valid_wet.clone()
            },
            Material {
                liquid: Some(LiquidOptics {
                    absorption_m: [0.1, -0.01, 0.1],
                    ..LiquidOptics::default()
                }),
                ..valid_wet.clone()
            },
            Material {
                liquid: Some(LiquidOptics {
                    scattering_m: f32::NEG_INFINITY,
                    ..LiquidOptics::default()
                }),
                ..valid_wet.clone()
            },
            Material {
                liquid: Some(LiquidOptics {
                    wave_scale: -1.0,
                    ..LiquidOptics::default()
                }),
                ..valid_wet
            },
        ];
        for (i, bad) in bad_cases.iter().enumerate() {
            let bytes = encode_one(bad);
            let err = Material::decode_format(&mut Reader::new(&bytes), 7).unwrap_err();
            assert_eq!(err, WireError::InvalidMaterial { at: 0 }, "case {i}");
        }
    }
}
