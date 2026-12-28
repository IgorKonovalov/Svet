//! `.vox` structures placed in the cave (Plan 0083): `--vox PATH[@x,y,z][*k]` loads a
//! MagicaVoxel scene, its palette resolved to rows before the world is generated (ADR-0065),
//! and places it through a `StampedSource` over the cave, its box carved clear first unless
//! `--vox-clear off`. The library is `assets/structures/<name>/<name>.vox` ([`library`]),
//! placed from the belt as logged stamps ([`ops`]); [`words`] are its rows in the chooser
//! and the belt.

pub mod library;
pub mod staged;
pub mod words;

pub use library::*;
pub use staged::*;

use std::path::{Path, PathBuf};

use svet_assets::{
    PaletteRows, SceneOptions, Slot, VoxFile, VoxMap, VoxScene, VoxText, resolve_existing,
    vox::{VoxMaterial, VoxMaterialKind, decode_frame},
};
use svet_world::{
    AIR, CHUNK_EDGE, ChunkCoord, MaterialId, MaterialTable, StampedSource, VoxelCoord, WorldSource,
    decorate::Halo, layout::Brick, layout::Chunk, lod::ClipCoord, lod::ClipFill, lod::MipRule,
};

/// The structures library in the source tree; a run reads `structures/` in
/// [`crate::assets::root`] ([`dir_of`]), this folder in a dev build.
pub const LIBRARY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/structures");

/// Voxels of clear air around a structure's box on its sides and above it: 1 m.
pub const CLEAR_MARGIN: i32 = 10;

/// How far ahead of the spawn, along +x (the start camera's heading), a structure's box
/// starts, and how far below the spawn its base lies, in voxels.
pub const AHEAD: i32 = 30;
pub const BELOW: i32 = 16;

/// `--vox`'s value: the file, where its box's minimum corner goes (`None`: ahead of the
/// spawn) and its scale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxArg {
    pub path: PathBuf,
    pub at: Option<[i32; 3]>,
    pub scale: u32,
}

impl VoxArg {
    /// Parses `PATH[@x,y,z][*k]`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let (rest, scale) = match text.rsplit_once('*') {
            Some((r, k)) => {
                let k: u32 = k
                    .parse()
                    .map_err(|_| format!("`*{k}`: a scale is a whole number from 1 to 4"))?;
                if !(1..=svet_assets::vox::MAX_SCALE).contains(&k) {
                    return Err(format!(
                        "scale {k} is outside 1..={}",
                        svet_assets::vox::MAX_SCALE
                    ));
                }
                (r, k)
            }
            None => (text, 1),
        };
        let (path, at) = match rest.rsplit_once('@') {
            Some((p, at)) => {
                let v: Vec<i32> = at
                    .split(',')
                    .map(|c| {
                        c.trim()
                            .parse()
                            .map_err(|_| format!("`@{at}`: three integers"))
                    })
                    .collect::<Result<_, _>>()?;
                let [x, y, z] = v[..] else {
                    return Err(format!("`@{at}`: three integers x,y,z"));
                };
                (p, Some([x, y, z]))
            }
            None => (rest, None),
        };
        if path.is_empty() {
            return Err("a path".into());
        }
        Ok(Self {
            path: path.into(),
            at,
            scale,
        })
    }
}

/// The `.vox` at `path`, parsed.
pub fn read(path: &Path) -> Result<VoxFile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    VoxFile::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// A structure's own decisions before its palette: index 0 (the empty cells) leaves the world
/// alone.
fn explicit() -> VoxMap {
    let mut m = VoxMap::new();
    m.set(0, Slot::Skip);
    m
}

/// Like [`explicit`], also skipping palette indices that no voxel in `file` references so
/// runtime imports only append material rows actually used by the model (ADR-0125).
fn used_explicit(file: &VoxFile) -> VoxMap {
    let mut used = [false; 256];
    for model in &file.models {
        for &[_, _, _, idx] in &model.voxels {
            used[usize::from(idx)] = true;
        }
    }
    let mut m = explicit();
    for idx in 1..=255u8 {
        if !used[usize::from(idx)] {
            m.set(idx, Slot::Skip);
        }
    }
    m
}

/// Adds a row to `table` for each palette entry of `file` (ADR-0065): the rows added.
pub fn add_rows(file: &VoxFile, table: &mut MaterialTable) -> usize {
    let mut rows = PaletteRows::new(table, svet_assets::DEFAULT_EMISSION_FACTOR);
    rows.resolve(file, &explicit());
    rows.added()
}

/// Returns only the new `Material` rows that `file`'s used voxels need beyond `table`
/// (deduplicating against existing rows via [`PaletteRows`], ADR-0125) without mutating `table`.
pub fn missing_rows(file: &VoxFile, table: &MaterialTable) -> Vec<svet_world::Material> {
    let base_len = table.len();
    let mut scratch = table.clone();
    let mut rows = PaletteRows::new(&mut scratch, svet_assets::DEFAULT_EMISSION_FACTOR);
    rows.resolve(file, &used_explicit(file));
    scratch.rows()[base_len..].to_vec()
}

/// `file`'s scene at `scale`, each palette entry mapped to its row in `table` (added by
/// [`add_rows`] or [`missing_rows`]).
pub fn scene(file: &VoxFile, table: &MaterialTable, scale: u32) -> Result<VoxScene, String> {
    let map = resolve_existing(table, file, &used_explicit(file));
    VoxScene::load(
        file,
        &map,
        SceneOptions {
            scale,
            ..SceneOptions::default()
        },
    )
    .map_err(|e| e.to_string())
}

/// The offset that puts `scene`'s box with its minimum corner at `at`, or, with none, ahead of
/// `spawn` along +x by [`AHEAD`], centred on it in y, its base [`BELOW`] under it.
pub fn offset(scene: &VoxScene, spawn: VoxelCoord, at: Option<[i32; 3]>) -> [i32; 3] {
    let (lo, _) = scene.bounds;
    let size = scene.size().map(|v| v as i32);
    let s = spawn.0;
    let want = at.unwrap_or([s[0] + AHEAD, s[1] - size[1] / 2, s[2] - BELOW]);
    [0, 1, 2].map(|k| want[k] - lo[k])
}

/// A source whose voxels in an inclusive box are air, and in a second inclusive box (`fill`,
/// when given) one material, `base`'s elsewhere. With a `bank`, the cleared box's sides lean
/// back at one voxel up for one in: a voxel `d` in from the box's nearest side and `h` over
/// its floor is cleared only when `h >= bank - d`, so ground standing over the floor at the
/// box's edge is left as a slope down to it rather than cut as a cliff.
#[derive(Clone, Debug)]
pub struct ClearedSource<S> {
    pub base: S,
    pub lo: [i32; 3],
    pub hi: [i32; 3],
    pub fill: Option<([i32; 3], [i32; 3], MaterialId)>,
    pub bank: i32,
}

/// `out`'s voxels of chunk `coord` inside the inclusive box `lo..=hi` set to `m`; with a
/// `bank`, only those [`ClearedSource`]'s slope clears.
fn paint(
    coord: ChunkCoord,
    out: &mut Chunk,
    (lo, hi): ([i32; 3], [i32; 3]),
    m: MaterialId,
    bank: i32,
) {
    let (box_lo, box_hi) = (lo, hi);
    let cleared = move |p: [i32; 3]| {
        let d = (p[0] - box_lo[0])
            .min(box_hi[0] - p[0])
            .min(p[1] - box_lo[1])
            .min(box_hi[1] - p[1]);
        p[2] - box_lo[2] >= bank - d
    };
    let c = coord.min_voxel().0;
    let lo = [0, 1, 2].map(|k| lo[k].max(c[k]));
    let hi = [0, 1, 2].map(|k| hi[k].min(c[k] + 63));
    if (0..3).any(|k| lo[k] > hi[k]) {
        return;
    }
    for slot in 0..svet_world::layout::CHUNK_BRICKS {
        let b = svet_world::layout::brick_of_slot(slot);
        let bmin = [0, 1, 2].map(|k| c[k] + b[k] * 8);
        let inside = |p: [i32; 3]| (0..3).all(|k| lo[k] <= p[k] && p[k] <= hi[k]);
        if (0..3).any(|k| bmin[k] + 7 < lo[k] || bmin[k] > hi[k]) {
            continue;
        }
        let old = out.brick(slot).clone();
        let brick = Brick::from_fn(|l| {
            let p = [0, 1, 2].map(|k| bmin[k] + l[k]);
            if inside(p) && cleared(p) {
                m
            } else {
                old.get(svet_world::layout::index_in_brick(l))
            }
        });
        out.set_brick(slot, brick);
    }
}

/// Whether `box_lo..=box_hi` is non-empty and meets `vlo..=vhi`.
#[inline]
fn box_meets(box_lo: [i32; 3], box_hi: [i32; 3], vlo: [i64; 3], vhi: [i64; 3]) -> bool {
    (0..3).all(|k| {
        let lo = i64::from(box_lo[k]);
        let hi = i64::from(box_hi[k]);
        lo <= hi && lo <= vhi[k] && hi >= vlo[k]
    })
}

/// Whether coarse cell `g` (edge `e = 2^level`, tested at its centre voxel `g * e + e / 2`)
/// lies inside `lo..=hi` and clears `bank`'s slope.
#[inline]
fn coarse_inside(g: [i64; 3], e: i64, lo: [i32; 3], hi: [i32; 3], bank: i32) -> bool {
    let p = [0, 1, 2].map(|k| g[k] * e + e / 2);
    let lo = lo.map(i64::from);
    let hi = hi.map(i64::from);
    if (0..3).any(|k| p[k] < lo[k] || p[k] > hi[k]) {
        return false;
    }
    if bank <= 0 {
        return true;
    }
    let d = (p[0] - lo[0])
        .min(hi[0] - p[0])
        .min(p[1] - lo[1])
        .min(hi[1] - p[1]);
    p[2] - lo[2] >= i64::from(bank) - d
}

/// Paints `out`'s coarse cells of clip chunk `at` inside `lo..=hi` (and clearing `bank`) to `m`.
fn paint_coarse_chunk(
    at: ClipCoord,
    out: &mut Chunk,
    (lo, hi): ([i32; 3], [i32; 3]),
    m: MaterialId,
    bank: i32,
) {
    if (0..3).any(|k| lo[k] > hi[k]) {
        return;
    }
    let e = i64::from(at.cell_edge());
    let cbase = at.chunk.0.map(|c| i64::from(c) * i64::from(CHUNK_EDGE));
    let glo = lo.map(|v| i64::from(v).div_euclid(e));
    let ghi = hi.map(|v| i64::from(v).div_euclid(e));
    let alo = [0, 1, 2].map(|k| glo[k].max(cbase[k]));
    let ahi = [0, 1, 2].map(|k| ghi[k].min(cbase[k] + i64::from(CHUNK_EDGE) - 1));
    if (0..3).any(|k| alo[k] > ahi[k]) {
        return;
    }
    let blo = [0, 1, 2].map(|k| (alo[k] - cbase[k]) / 8);
    let bhi = [0, 1, 2].map(|k| (ahi[k] - cbase[k]) / 8);
    let lo64 = lo.map(i64::from);
    let hi64 = hi.map(i64::from);
    for bz in blo[2]..=bhi[2] {
        for by in blo[1]..=bhi[1] {
            for bx in blo[0]..=bhi[0] {
                let bmin = [cbase[0] + bx * 8, cbase[1] + by * 8, cbase[2] + bz * 8];
                let slot = svet_world::layout::brick_slot([bx as i32, by as i32, bz as i32]);
                // Whole brick inside the unbanked interior collapses to one uniform word.
                let min_p = bmin.map(|c| c * e + e / 2);
                let max_p = bmin.map(|c| (c + 7) * e + e / 2);
                let all_inside = (0..3).all(|k| min_p[k] >= lo64[k] && max_p[k] <= hi64[k])
                    && (bank <= 0 || min_p[2] - lo64[2] >= i64::from(bank));
                if all_inside {
                    out.set_brick(slot, Brick::Uniform(m));
                    continue;
                }
                let old = out.brick(slot).clone();
                let brick = Brick::from_fn(|l| {
                    let g = [0, 1, 2].map(|k| bmin[k] + i64::from(l[k]));
                    if coarse_inside(g, e, lo, hi, bank) {
                        m
                    } else {
                        old.get(svet_world::layout::index_in_brick(l))
                    }
                });
                out.set_brick(slot, brick);
            }
        }
    }
}

/// Paints `out`'s coarse cells at `at.level` inside `lo..=hi` (and clearing `bank`) to `m`.
fn paint_coarse_halo(
    at: ClipCoord,
    out: &mut Halo,
    (lo, hi): ([i32; 3], [i32; 3]),
    m: MaterialId,
    bank: i32,
) {
    if (0..3).any(|k| lo[k] > hi[k]) {
        return;
    }
    let e = i64::from(at.cell_edge());
    let cmin = out.min().0.map(i64::from);
    let size = out.size().map(i64::from);
    let glo = lo.map(|v| i64::from(v).div_euclid(e));
    let ghi = hi.map(|v| i64::from(v).div_euclid(e));
    let alo = [0, 1, 2].map(|k| glo[k].max(cmin[k]));
    let ahi = [0, 1, 2].map(|k| ghi[k].min(cmin[k] + size[k] - 1));
    if (0..3).any(|k| alo[k] > ahi[k]) {
        return;
    }
    for gz in alo[2]..=ahi[2] {
        for gy in alo[1]..=ahi[1] {
            for gx in alo[0]..=ahi[0] {
                if coarse_inside([gx, gy, gz], e, lo, hi, bank) {
                    out.set(VoxelCoord([gx as i32, gy as i32, gz as i32]), m);
                }
            }
        }
    }
}

impl<S: WorldSource> WorldSource for ClearedSource<S> {
    fn macro_surface(&self, xy: [i32; 2], cell_voxels: i32) -> Option<svet_world::MacroSurface> {
        self.base.macro_surface(xy, cell_voxels)
    }

    fn water_tint(&self, chunk_xy: [i32; 2]) -> [[u8; 4]; 4] {
        self.base.water_tint(chunk_xy)
    }

    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        self.base.chunk(coord, out);
        paint(coord, out, (self.lo, self.hi), AIR, self.bank);
        if let Some((lo, hi, m)) = self.fill {
            paint(coord, out, (lo, hi), m, 0);
        }
    }

    fn coarse_chunk(&self, at: ClipCoord, rule: MipRule, out: &mut Chunk) -> ClipFill {
        let e = i64::from(at.cell_edge());
        let cmin = at.chunk.0.map(|c| i64::from(c) * i64::from(CHUNK_EDGE));
        let vlo = cmin.map(|c| c * e);
        let vhi = cmin.map(|c| (c + i64::from(CHUNK_EDGE)) * e - 1);
        let hits_clear = box_meets(self.lo, self.hi, vlo, vhi);
        let hits_fill = self
            .fill
            .is_some_and(|(lo, hi, _)| box_meets(lo, hi, vlo, vhi));
        if !hits_clear && !hits_fill {
            return self.base.coarse_chunk(at, rule, out);
        }
        let fill = self.base.coarse_chunk(at, rule, out);
        if fill == ClipFill::Unsupported {
            return ClipFill::Unsupported;
        }
        if let ClipFill::Uniform(m) = fill {
            *out = Chunk::uniform(m);
        }
        if hits_clear {
            paint_coarse_chunk(at, out, (self.lo, self.hi), AIR, self.bank);
        }
        if let Some((lo, hi, m)) = self.fill
            && hits_fill
        {
            paint_coarse_chunk(at, out, (lo, hi), m, 0);
        }
        match out.brick(0) {
            &Brick::Uniform(m) if out.bricks().iter().all(|b| *b == Brick::Uniform(m)) => {
                ClipFill::Uniform(m)
            }
            _ => ClipFill::Cells,
        }
    }

    fn coarse_halo(&self, at: ClipCoord, rule: MipRule, out: &mut Halo) -> ClipFill {
        let size = out.size();
        if size.contains(&0) {
            return self.base.coarse_halo(at, rule, out);
        }
        let e = i64::from(at.cell_edge());
        let cmin = out.min().0.map(i64::from);
        let vlo = cmin.map(|c| c * e);
        let vhi = [0, 1, 2].map(|k| (cmin[k] + i64::from(size[k])) * e - 1);
        let hits_clear = box_meets(self.lo, self.hi, vlo, vhi);
        let hits_fill = self
            .fill
            .is_some_and(|(lo, hi, _)| box_meets(lo, hi, vlo, vhi));
        if !hits_clear && !hits_fill {
            return self.base.coarse_halo(at, rule, out);
        }
        let fill = self.base.coarse_halo(at, rule, out);
        if fill == ClipFill::Unsupported {
            return ClipFill::Unsupported;
        }
        if let ClipFill::Uniform(m) = fill {
            out.fill(m);
        }
        if hits_clear {
            paint_coarse_halo(at, out, (self.lo, self.hi), AIR, self.bank);
        }
        if let Some((lo, hi, m)) = self.fill
            && hits_fill
        {
            paint_coarse_halo(at, out, (lo, hi), m, 0);
        }
        let min = out.min().0;
        let first = out.get(VoxelCoord(min));
        for z in 0..size[2] {
            for y in 0..size[1] {
                for x in 0..size[0] {
                    if out.get(VoxelCoord([min[0] + x, min[1] + y, min[2] + z])) != first {
                        return ClipFill::Cells;
                    }
                }
            }
        }
        ClipFill::Uniform(first)
    }
}

/// The inclusive box [`source`] carves for `scene` turned `quarters` quarter turns and moved
/// by `offset` ([`VoxScene::placed_at`]): the turned box with [`CLEAR_MARGIN`] on its sides
/// and above. `None` for a scene with no placement.
pub fn clear_box(scene: &VoxScene, offset: [i32; 3], quarters: u8) -> Option<([i32; 3], [i32; 3])> {
    if scene.placements.is_empty() {
        return None;
    }
    let (lo, hi) = scene.turned_bounds(quarters);
    let m = CLEAR_MARGIN;
    let lo = [lo[0] - m, lo[1] - m, lo[2]];
    let hi = [hi[0] + m, hi[1] + m, hi[2] + m];
    Some((
        [0, 1, 2].map(|k| lo[k] + offset[k]),
        [0, 1, 2].map(|k| hi[k] + offset[k]),
    ))
}

/// A scene as ops ([`ops`]): `--vox-op`'s, submitted on the run's first tick, and a belt
/// placement's, submitted at the click.
#[derive(Clone, Debug)]
pub struct VoxOps {
    /// The prefabs the stamps name, the air box's first when there is one, registered on the
    /// server and the client.
    pub prefabs: Vec<std::sync::Arc<svet_world::Prefab>>,
    /// The air box's stamp when clear is on, then one stamp per placement.
    pub ops: Vec<svet_world::Op>,
}

/// `scene` turned `quarters` quarter turns and moved by `offset` as ops: when `clear`, a stamp
/// of written air the size of [`clear_box`] at its corner (a stamp, not a carve: a stamp past
/// residency finishes as the chunks arrive, ADR-0066), then a stamp per placement in order,
/// as [`source`] writes them.
pub fn ops(scene: &VoxScene, offset: [i32; 3], quarters: u8, clear: bool) -> VoxOps {
    use svet_world::{Op, Prefab, Rot, VoxelCoord};
    let mut ops = Vec::new();
    let mut prefabs = Vec::new();
    if clear && let Some((lo, hi)) = clear_box(scene, offset, quarters) {
        let size = [0, 1, 2].map(|k| (hi[k] - lo[k] + 1) as u32);
        let air = std::sync::Arc::new(Prefab::uniform(size, AIR));
        ops.push(Op::Stamp {
            prefab: air.id(),
            origin: VoxelCoord(lo),
            rot: Rot::IDENTITY,
            policy: svet_world::StampPolicy::Overwrite,
            region: None,
        });
        prefabs.push(air);
    }
    for (p, o, r) in scene.placed_at(offset, quarters) {
        ops.push(Op::Stamp {
            prefab: p.id(),
            origin: o,
            rot: r,
            policy: svet_world::StampPolicy::Overwrite,
            region: None,
        });
    }
    prefabs.extend(scene.prefabs.iter().cloned());
    VoxOps { prefabs, ops }
}

/// `scene` moved by `offset` over `base`, its box (with [`CLEAR_MARGIN`] on its sides and
/// above) carved to air first when `clear`.
pub fn source<S: WorldSource>(
    base: S,
    scene: &VoxScene,
    offset: [i32; 3],
    clear: bool,
) -> StampedSource<ClearedSource<S>> {
    // An empty box when nothing is carved.
    let (lo, hi) = clear_box(scene, offset, 0)
        .filter(|_| clear)
        .unwrap_or(([1, 1, 1], [0, 0, 0]));
    StampedSource::new(
        ClearedSource {
            base,
            lo,
            hi,
            fill: None,
            bank: 0,
        },
        scene.placed_at(offset, 0),
    )
}

/// The chapel's glass and lamp palette indices in `chapel.voxtext`.
pub const CHAPEL_GLASS: u8 = 3;
pub const CHAPEL_LAMP: u8 = 4;

/// The `_r` byte of the chapel's mirrored transept: y negated, a reflection.
pub const CHAPEL_MIRROR: u8 = 4 | 32;

/// `chapel.vox` from `chapel.voxtext`: the text's models (nave, transept, tower, scaffold),
/// the glass entry `_glass` and the lamp entry `_emit`, the transept placed again through a
/// reflected frame on the nave's other side, and the scaffold on a hidden layer `scaffold`.
pub fn chapel_vox(voxtext: &str) -> Result<VoxFile, String> {
    let vt = VoxText::parse(voxtext).map_err(|e| e.to_string())?;
    let mut file = vt.to_vox_file();
    file.materials[usize::from(CHAPEL_GLASS)] = VoxMaterial {
        kind: VoxMaterialKind::Glass {
            trans: 0.6,
            rough: 0.1,
        },
    };
    file.materials[usize::from(CHAPEL_LAMP)] = VoxMaterial {
        kind: VoxMaterialKind::Emit { emit: 1.0, flux: 1 },
    };
    // `to_vox_file` writes model k under transform 2 + 2k over shape 3 + 2k, under group 1.
    let (nave, transept, tower, scaffold) = (2, 2 + 2, 2 + 2 * 2, 2 + 2 * 3);
    let Some(svet_assets::vox::Node::Transform { translation, .. }) =
        file.nodes.get(&transept).cloned()
    else {
        return Err("the chapel has no transept".into());
    };
    let mirror = 2 + 2 * file.models.len() as u32;
    let (rot, _) = decode_frame(CHAPEL_MIRROR).map_err(|e| e.to_string())?;
    file.nodes.insert(
        mirror,
        svet_assets::vox::Node::Transform {
            child: transept + 1,
            translation: [translation[0], -translation[1], translation[2]],
            rot,
        },
    );
    file.reflected.insert(mirror, CHAPEL_MIRROR);
    file.names.insert(mirror, "transept mirrored".into());
    if let Some(svet_assets::vox::Node::Group { children }) = file.nodes.get_mut(&1) {
        children.push(mirror);
    }
    // Multi-layer construction stages (ADR-0067, Plan 0084 Phase 3):
    // 0: nave (default transform layer), 1: transepts (north + mirrored south),
    // 2: tower, 3: scaffold (hidden).
    let _ = nave;
    file.node_layers.insert(transept, 1);
    file.node_layers.insert(mirror, 1);
    file.node_layers.insert(tower, 2);
    file.node_layers.insert(scaffold, 3);
    file.layers.insert(
        0,
        svet_assets::vox::VoxLayer {
            name: "nave".into(),
            hidden: false,
        },
    );
    file.layers.insert(
        1,
        svet_assets::vox::VoxLayer {
            name: "transepts".into(),
            hidden: false,
        },
    );
    file.layers.insert(
        2,
        svet_assets::vox::VoxLayer {
            name: "tower".into(),
            hidden: false,
        },
    );
    file.layers.insert(
        3,
        svet_assets::vox::VoxLayer {
            name: "scaffold".into(),
            hidden: true,
        },
    );
    Ok(file)
}
