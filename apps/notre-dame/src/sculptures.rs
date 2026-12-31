//! Bespoke in-repo `.vox` sculptures, *flèche* copper apostles, chimera gargoyles,
//! Lacordaire pulpit, Touret crossing altar, *Vierge du Pilier*, royal statues and
//! shared `(Arc<Prefab>, VoxelCoord, Rot)` placement builder (`ADR-0132`, `Plan 0223 Phase 2`).
//!
//! All `19` compact `.vox` models under `assets/prefabs/` (`< 5 MiB` committed, `< 16 MiB`
//! runtime `Prefab` RAM) are parsed once and reused across world placements via
//! `svet_world::StampedSource`, sharing both `Arc<Prefab>` bricks and lazy `CLIP_LEVELS`
//! coarse mip caches.

use std::sync::{Arc, Mutex, OnceLock};

use crate::Rows;
use crate::facade::{CHIMERA_EAST_OVERLOOK_YS, CHIMERA_PEDESTAL_TOP_Z, CHIMERA_WEST_YS};
use crate::landmarks::{CHARLEMAGNE_PEDESTAL_CENTER, CHARLEMAGNE_PEDESTAL_TOP_Z};
use crate::plan::{CENTRAL_PORTAL_Y, NORTH_PORTAL_Y, SOUTH_PORTAL_Y, SOUTH_TOWER_Y_LO};
use svet_assets::{Slot, VoxFile, VoxMap, VoxModel};
use svet_world::{Prefab, Rot, VoxelCoord};

const PORTAL_TYMPANUM_CENTRAL_VOX: &[u8] =
    include_bytes!("../assets/prefabs/portal_tympanum_central.vox");
const PORTAL_TYMPANUM_SIDE_VOX: &[u8] =
    include_bytes!("../assets/prefabs/portal_tympanum_side.vox");
const KING_STATUE_A_VOX: &[u8] = include_bytes!("../assets/prefabs/king_statue_a.vox");
const KING_STATUE_B_VOX: &[u8] = include_bytes!("../assets/prefabs/king_statue_b.vox");
const APOSTLE_STATUE_VOX: &[u8] = include_bytes!("../assets/prefabs/apostle_statue.vox");
const EVANGELIST_SYMBOL_VOX: &[u8] = include_bytes!("../assets/prefabs/evangelist_symbol.vox");
const CHIMERA_STRYX_VOX: &[u8] = include_bytes!("../assets/prefabs/chimera_stryx.vox");
const CHIMERA_GARGOYLE_VOX: &[u8] = include_bytes!("../assets/prefabs/chimera_gargoyle.vox");
const CAVAILLE_COLL_ORGAN_VOX: &[u8] = include_bytes!("../assets/prefabs/cavaille_coll_organ.vox");
const CHOIR_STALL_VOX: &[u8] = include_bytes!("../assets/prefabs/choir_stall.vox");
const HIGH_ALTAR_PIETA_VOX: &[u8] = include_bytes!("../assets/prefabs/high_altar_pieta.vox");
const CHANDELIER_VOX: &[u8] = include_bytes!("../assets/prefabs/chandelier.vox");
const VOTIVE_STAND_VOX: &[u8] = include_bytes!("../assets/prefabs/votive_stand.vox");
const CHARLEMAGNE_STATUE_VOX: &[u8] = include_bytes!("../assets/prefabs/charlemagne_statue.vox");
const LACORDAIRE_PULPIT_VOX: &[u8] = include_bytes!("../assets/prefabs/lacordaire_pulpit.vox");
const TOURET_CROSSING_ALTAR_VOX: &[u8] =
    include_bytes!("../assets/prefabs/touret_crossing_altar.vox");
const VIERGE_DU_PILIER_VOX: &[u8] = include_bytes!("../assets/prefabs/vierge_du_pilier.vox");
const ST_DENIS_STATUE_VOX: &[u8] = include_bytes!("../assets/prefabs/st_denis_statue.vox");
const ROYAL_STATUE_VOX: &[u8] = include_bytes!("../assets/prefabs/royal_statue.vox");

/// All committed `.vox` sculpture and furnishing assets for size-budget verification.
pub const RAW_PREFAB_ASSETS: [(&str, &[u8]); 19] = [
    ("portal_tympanum_central.vox", PORTAL_TYMPANUM_CENTRAL_VOX),
    ("portal_tympanum_side.vox", PORTAL_TYMPANUM_SIDE_VOX),
    ("king_statue_a.vox", KING_STATUE_A_VOX),
    ("king_statue_b.vox", KING_STATUE_B_VOX),
    ("apostle_statue.vox", APOSTLE_STATUE_VOX),
    ("evangelist_symbol.vox", EVANGELIST_SYMBOL_VOX),
    ("chimera_stryx.vox", CHIMERA_STRYX_VOX),
    ("chimera_gargoyle.vox", CHIMERA_GARGOYLE_VOX),
    ("cavaille_coll_organ.vox", CAVAILLE_COLL_ORGAN_VOX),
    ("choir_stall.vox", CHOIR_STALL_VOX),
    ("high_altar_pieta.vox", HIGH_ALTAR_PIETA_VOX),
    ("chandelier.vox", CHANDELIER_VOX),
    ("votive_stand.vox", VOTIVE_STAND_VOX),
    ("charlemagne_statue.vox", CHARLEMAGNE_STATUE_VOX),
    ("lacordaire_pulpit.vox", LACORDAIRE_PULPIT_VOX),
    ("touret_crossing_altar.vox", TOURET_CROSSING_ALTAR_VOX),
    ("vierge_du_pilier.vox", VIERGE_DU_PILIER_VOX),
    ("st_denis_statue.vox", ST_DENIS_STATUE_VOX),
    ("royal_statue.vox", ROYAL_STATUE_VOX),
];

/// Exact 90-degree counterclockwise rotation around `+z` (`(x, y, z) -> (-y, x, z)`).
pub fn rot_90() -> Rot {
    Rot::from_rows([1, 0, 2], [true, false, false]).expect("det +1")
}

/// Exact 180-degree rotation around `+z` (`(x, y, z) -> (-x, -y, z)`).
pub fn rot_180() -> Rot {
    Rot::from_rows([0, 1, 2], [true, true, false]).expect("det +1")
}

/// Exact 270-degree counterclockwise rotation around `+z` (`(x, y, z) -> (y, -x, z)`).
pub fn rot_270() -> Rot {
    Rot::from_rows([1, 0, 2], [false, true, false]).expect("det +1")
}

/// Shared `Arc<Prefab>` library decoded from [`RAW_PREFAB_ASSETS`] for a resolved [`Rows`].
#[derive(Clone, Debug)]
pub struct PrefabLibrary {
    pub portal_tympanum_central: Arc<Prefab>,
    pub portal_tympanum_side: Arc<Prefab>,
    pub king_a: Arc<Prefab>,
    pub king_b: Arc<Prefab>,
    pub apostle: Arc<Prefab>,
    pub evangelist: Arc<Prefab>,
    pub chimera_stryx: Arc<Prefab>,
    pub chimera_gargoyle: Arc<Prefab>,
    pub organ: Arc<Prefab>,
    pub choir_stall: Arc<Prefab>,
    pub high_altar_pieta: Arc<Prefab>,
    pub chandelier: Arc<Prefab>,
    pub votive_stand: Arc<Prefab>,
    pub charlemagne: Arc<Prefab>,
    pub pulpit: Arc<Prefab>,
    pub crossing_altar: Arc<Prefab>,
    pub vierge_du_pilier: Arc<Prefab>,
    pub st_denis: Arc<Prefab>,
    pub royal_statue: Arc<Prefab>,
}

impl PrefabLibrary {
    /// Returns all `19` unique [`Arc<Prefab>`] assets in this library.
    pub fn unique_prefabs(&self) -> [&Arc<Prefab>; 19] {
        [
            &self.portal_tympanum_central,
            &self.portal_tympanum_side,
            &self.king_a,
            &self.king_b,
            &self.apostle,
            &self.evangelist,
            &self.chimera_stryx,
            &self.chimera_gargoyle,
            &self.organ,
            &self.choir_stall,
            &self.high_altar_pieta,
            &self.chandelier,
            &self.votive_stand,
            &self.charlemagne,
            &self.pulpit,
            &self.crossing_altar,
            &self.vierge_du_pilier,
            &self.st_denis,
            &self.royal_statue,
        ]
    }

    /// Total heap memory (`Prefab::bytes`) held by all unique [`Arc<Prefab>`] models.
    pub fn total_ram_bytes(&self) -> usize {
        self.unique_prefabs().iter().map(|p| p.bytes()).sum()
    }
}

struct ParsedModels {
    portal_tympanum_central: VoxModel,
    portal_tympanum_side: VoxModel,
    king_a: VoxModel,
    king_b: VoxModel,
    apostle: VoxModel,
    evangelist: VoxModel,
    chimera_stryx: VoxModel,
    chimera_gargoyle: VoxModel,
    organ: VoxModel,
    choir_stall: VoxModel,
    high_altar_pieta: VoxModel,
    chandelier: VoxModel,
    votive_stand: VoxModel,
    charlemagne: VoxModel,
    pulpit: VoxModel,
    crossing_altar: VoxModel,
    vierge_du_pilier: VoxModel,
    st_denis: VoxModel,
    royal_statue: VoxModel,
}

fn parse_first_model(name: &str, bytes: &[u8]) -> VoxModel {
    let file =
        VoxFile::parse(bytes).unwrap_or_else(|e| panic!("notre-dame prefab `{name}` parse: {e}"));
    file.models
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("notre-dame prefab `{name}` has no models"))
}

fn parsed_models() -> &'static ParsedModels {
    static MODELS: OnceLock<ParsedModels> = OnceLock::new();
    MODELS.get_or_init(|| ParsedModels {
        portal_tympanum_central: parse_first_model(
            "portal_tympanum_central.vox",
            PORTAL_TYMPANUM_CENTRAL_VOX,
        ),
        portal_tympanum_side: parse_first_model(
            "portal_tympanum_side.vox",
            PORTAL_TYMPANUM_SIDE_VOX,
        ),
        king_a: parse_first_model("king_statue_a.vox", KING_STATUE_A_VOX),
        king_b: parse_first_model("king_statue_b.vox", KING_STATUE_B_VOX),
        apostle: parse_first_model("apostle_statue.vox", APOSTLE_STATUE_VOX),
        evangelist: parse_first_model("evangelist_symbol.vox", EVANGELIST_SYMBOL_VOX),
        chimera_stryx: parse_first_model("chimera_stryx.vox", CHIMERA_STRYX_VOX),
        chimera_gargoyle: parse_first_model("chimera_gargoyle.vox", CHIMERA_GARGOYLE_VOX),
        organ: parse_first_model("cavaille_coll_organ.vox", CAVAILLE_COLL_ORGAN_VOX),
        choir_stall: parse_first_model("choir_stall.vox", CHOIR_STALL_VOX),
        high_altar_pieta: parse_first_model("high_altar_pieta.vox", HIGH_ALTAR_PIETA_VOX),
        chandelier: parse_first_model("chandelier.vox", CHANDELIER_VOX),
        votive_stand: parse_first_model("votive_stand.vox", VOTIVE_STAND_VOX),
        charlemagne: parse_first_model("charlemagne_statue.vox", CHARLEMAGNE_STATUE_VOX),
        pulpit: parse_first_model("lacordaire_pulpit.vox", LACORDAIRE_PULPIT_VOX),
        crossing_altar: parse_first_model("touret_crossing_altar.vox", TOURET_CROSSING_ALTAR_VOX),
        vierge_du_pilier: parse_first_model("vierge_du_pilier.vox", VIERGE_DU_PILIER_VOX),
        st_denis: parse_first_model("st_denis_statue.vox", ST_DENIS_STATUE_VOX),
        royal_statue: parse_first_model("royal_statue.vox", ROYAL_STATUE_VOX),
    })
}

/// Builds the canonical `.vox` palette map (`0 -> Slot::Skip`, `1..=19 -> rows.*`).
pub fn vox_map(rows: &Rows) -> VoxMap {
    let mut map = VoxMap::new();
    map.set(0, Slot::Skip)
        .set(1, Slot::Material(rows.ashlar))
        .set(2, Slot::Material(rows.trim))
        .set(3, Slot::Material(rows.plinth))
        .set(4, Slot::Material(rows.verdigris))
        .set(5, Slot::Material(rows.verdigris_dark))
        .set(6, Slot::Material(rows.gilt))
        .set(7, Slot::Material(rows.bronze))
        .set(8, Slot::Material(rows.organ_pipe))
        .set(9, Slot::Material(rows.choir_oak))
        .set(10, Slot::Material(rows.marble))
        .set(11, Slot::Material(rows.wax))
        .set(12, Slot::Material(rows.candle_flame))
        .set(13, Slot::Material(rows.velvet))
        .set(14, Slot::Material(rows.oak_timber))
        .set(15, Slot::Material(rows.lead_batten))
        .set(16, Slot::Material(rows.oak_plank))
        .set(17, Slot::Material(rows.marble_black))
        .set(18, Slot::Material(rows.polychrome_blue))
        .set(19, Slot::Material(rows.iron));
    map
}

const FACE6: [[i32; 3]; 6] = [
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
];

fn components_6(grid: &[u8], [sx, sy, sz]: [usize; 3]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; grid.len()];
    let mut comps = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    let idx = |x: usize, y: usize, z: usize| x + sx * (y + sy * z);
    for z in 0..sz {
        for y in 0..sy {
            for x in 0..sx {
                let start = idx(x, y, z);
                if grid[start] == 0 || seen[start] {
                    continue;
                }
                seen[start] = true;
                queue.push_back([x as i32, y as i32, z as i32]);
                let mut comp = Vec::new();
                while let Some([cx, cy, cz]) = queue.pop_front() {
                    comp.push(idx(cx as usize, cy as usize, cz as usize));
                    for [dx, dy, dz] in FACE6 {
                        let (nx, ny, nz) = (cx + dx, cy + dy, cz + dz);
                        if nx >= 0
                            && ny >= 0
                            && nz >= 0
                            && (nx as usize) < sx
                            && (ny as usize) < sy
                            && (nz as usize) < sz
                        {
                            let ni = idx(nx as usize, ny as usize, nz as usize);
                            if grid[ni] != 0 && !seen[ni] {
                                seen[ni] = true;
                                queue.push_back([nx, ny, nz]);
                            }
                        }
                    }
                }
                comps.push(comp);
            }
        }
    }
    comps.sort_by_key(|c| std::cmp::Reverse(c.len()));
    comps
}

/// Ensures close-up chimera sculptures (`chimera_stryx`, `chimera_gargoyle`) form a single
/// 6-face-connected stone mass with `0` isolated, corner-only, edge-only, or 1-voxel burrs.
fn sanitize_chimera_6_connected(model: &VoxModel) -> VoxModel {
    let [sx, sy, sz] = model.size.map(|v| v as usize);
    let mut grid = vec![0u8; sx * sy * sz];
    let idx = |x: usize, y: usize, z: usize| x + sx * (y + sy * z);
    let coords = |i: usize| -> [i32; 3] {
        [
            (i % sx) as i32,
            ((i / sx) % sy) as i32,
            (i / (sx * sy)) as i32,
        ]
    };
    for &[x, y, z, c] in &model.voxels {
        if (x as usize) < sx && (y as usize) < sy && (z as usize) < sz && c != 0 {
            grid[idx(x as usize, y as usize, z as usize)] = c;
        }
    }

    for _ in 0..8 {
        let comps = components_6(&grid, [sx, sy, sz]);
        if comps.len() <= 1 {
            break;
        }
        let main = &comps[0];
        for comp in &comps[1..] {
            if comp.len() <= 3 {
                for &i in comp {
                    grid[i] = 0;
                }
                continue;
            }
            let mut best: Option<(i32, [i32; 3], [i32; 3], u8)> = None;
            for &ui in comp {
                let u = coords(ui);
                for &wi in main {
                    let w = coords(wi);
                    let dist = (u[0] - w[0]).abs() + (u[1] - w[1]).abs() + (u[2] - w[2]).abs();
                    if dist <= 3 && best.is_none_or(|b| dist < b.0) {
                        best = Some((dist, u, w, grid[ui]));
                    }
                }
            }
            if let Some((_, mut cur, goal, color)) = best {
                for axis in 0..3 {
                    while cur[axis] != goal[axis] {
                        cur[axis] += (goal[axis] - cur[axis]).signum();
                        let bi = idx(cur[0] as usize, cur[1] as usize, cur[2] as usize);
                        if grid[bi] == 0 {
                            grid[bi] = color;
                        }
                    }
                }
            } else {
                for &i in comp {
                    grid[i] = 0;
                }
            }
        }
    }

    loop {
        let mut pruned = false;
        for z in 0..sz {
            for y in 0..sy {
                for x in 0..sx {
                    let i = idx(x, y, z);
                    if grid[i] == 0 {
                        continue;
                    }
                    let mut deg = 0u8;
                    for [dx, dy, dz] in FACE6 {
                        let (nx, ny, nz) = (x as i32 + dx, y as i32 + dy, z as i32 + dz);
                        if nx >= 0
                            && ny >= 0
                            && nz >= 0
                            && (nx as usize) < sx
                            && (ny as usize) < sy
                            && (nz as usize) < sz
                            && grid[idx(nx as usize, ny as usize, nz as usize)] != 0
                        {
                            deg += 1;
                        }
                    }
                    if deg < 2 {
                        grid[i] = 0;
                        pruned = true;
                    }
                }
            }
        }
        if !pruned {
            break;
        }
    }

    let comps = components_6(&grid, [sx, sy, sz]);
    for comp in comps.iter().skip(1) {
        for &i in comp {
            grid[i] = 0;
        }
    }

    let mut voxels = Vec::with_capacity(model.voxels.len());
    for z in 0..sz {
        for y in 0..sy {
            for x in 0..sx {
                let c = grid[idx(x, y, z)];
                if c != 0 {
                    voxels.push([x as u8, y as u8, z as u8, c]);
                }
            }
        }
    }
    VoxModel {
        size: model.size,
        voxels,
    }
}

fn build_library_uncached(rows: &Rows) -> Arc<PrefabLibrary> {
    let m = parsed_models();
    let map = vox_map(rows);
    let conv = |name: &str, model: &VoxModel| -> Arc<Prefab> {
        Arc::new(
            map.to_prefab(model)
                .unwrap_or_else(|e| panic!("notre-dame prefab `{name}` map: {e}")),
        )
    };
    let clean_stryx = sanitize_chimera_6_connected(&m.chimera_stryx);
    let clean_gargoyle = sanitize_chimera_6_connected(&m.chimera_gargoyle);
    Arc::new(PrefabLibrary {
        portal_tympanum_central: conv("portal_tympanum_central", &m.portal_tympanum_central),
        portal_tympanum_side: conv("portal_tympanum_side", &m.portal_tympanum_side),
        king_a: conv("king_statue_a", &m.king_a),
        king_b: conv("king_statue_b", &m.king_b),
        apostle: conv("apostle_statue", &m.apostle),
        evangelist: conv("evangelist_symbol", &m.evangelist),
        chimera_stryx: conv("chimera_stryx", &clean_stryx),
        chimera_gargoyle: conv("chimera_gargoyle", &clean_gargoyle),
        organ: conv("cavaille_coll_organ", &m.organ),
        choir_stall: conv("choir_stall", &m.choir_stall),
        high_altar_pieta: conv("high_altar_pieta", &m.high_altar_pieta),
        chandelier: conv("chandelier", &m.chandelier),
        votive_stand: conv("votive_stand", &m.votive_stand),
        charlemagne: conv("charlemagne_statue", &m.charlemagne),
        pulpit: conv("lacordaire_pulpit", &m.pulpit),
        crossing_altar: conv("touret_crossing_altar", &m.crossing_altar),
        vierge_du_pilier: conv("vierge_du_pilier", &m.vierge_du_pilier),
        st_denis: conv("st_denis_statue", &m.st_denis),
        royal_statue: conv("royal_statue", &m.royal_statue),
    })
}

/// Returns the cached [`Arc<PrefabLibrary>`] mapped to `rows` (building once per distinct [`Rows`]).
pub fn prefab_library(rows: &Rows) -> Arc<PrefabLibrary> {
    type LibraryCache = Vec<(Rows, Arc<PrefabLibrary>)>;
    static CACHE: OnceLock<Mutex<LibraryCache>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, lib)) = guard.iter().find(|(r, _)| r == rows) {
        return Arc::clone(lib);
    }
    let lib = build_library_uncached(rows);
    guard.push((*rows, Arc::clone(&lib)));
    lib
}

/// Categorized placement counts & handles for Notre-Dame's bespoke sculptures and furnishings.
#[derive(Clone, Debug)]
pub struct SculptureManifest {
    pub library: Arc<PrefabLibrary>,
    pub portal_tympana: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub gallery_of_kings: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub fleche_apostles: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub chimeras: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub organ: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub choir_stalls: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub high_altar: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub chandeliers: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub votives: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub pulpit: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub crossing_altar: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub pillar_statues: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
    pub charlemagne: Vec<(Arc<Prefab>, VoxelCoord, Rot)>,
}

impl SculptureManifest {
    /// Collects all bespoke sculpture and furnishing placements in deterministic stamp order.
    pub fn all_placements(&self) -> Vec<(Arc<Prefab>, VoxelCoord, Rot)> {
        let mut out = Vec::with_capacity(
            self.portal_tympana.len()
                + self.gallery_of_kings.len()
                + self.fleche_apostles.len()
                + self.chimeras.len()
                + self.organ.len()
                + self.choir_stalls.len()
                + self.high_altar.len()
                + self.chandeliers.len()
                + self.votives.len()
                + self.pulpit.len()
                + self.crossing_altar.len()
                + self.pillar_statues.len()
                + self.charlemagne.len(),
        );
        out.extend(self.portal_tympana.iter().cloned());
        out.extend(self.gallery_of_kings.iter().cloned());
        out.extend(self.fleche_apostles.iter().cloned());
        out.extend(self.chimeras.iter().cloned());
        out.extend(self.organ.iter().cloned());
        out.extend(self.choir_stalls.iter().cloned());
        out.extend(self.high_altar.iter().cloned());
        out.extend(self.chandeliers.iter().cloned());
        out.extend(self.votives.iter().cloned());
        out.extend(self.pulpit.iter().cloned());
        out.extend(self.crossing_altar.iter().cloned());
        out.extend(self.pillar_statues.iter().cloned());
        out.extend(self.charlemagne.iter().cloned());
        out
    }
}

/// Builds the complete categorized [`SculptureManifest`] for Notre-Dame de Paris.
pub fn manifest(rows: &Rows) -> SculptureManifest {
    let lib = prefab_library(rows);

    // 1. Three sculpted West Portal tympana (`z >= 92`, leaving `z < 92` portal doors walkable).
    let portal_tympana = vec![
        (
            Arc::clone(&lib.portal_tympanum_central),
            VoxelCoord([18, CENTRAL_PORTAL_Y - 37, 92]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.portal_tympanum_side),
            VoxelCoord([18, SOUTH_PORTAL_Y - 29, 92]),
            Rot::IDENTITY,
        ),
        (
            Arc::clone(&lib.portal_tympanum_side),
            VoxelCoord([18, NORTH_PORTAL_Y - 29, 92]),
            Rot::IDENTITY,
        ),
    ];

    // 2. All `28` *Galerie des Rois* statues spanning `y in [-376, +408)` (`28`-voxel niche pitch).
    let gallery_of_kings = (0..28)
        .map(|i| {
            let prefab = if i % 2 == 0 {
                Arc::clone(&lib.king_a)
            } else {
                Arc::clone(&lib.king_b)
            };
            let y = SOUTH_TOWER_Y_LO + i * 28 + 6;
            (prefab, VoxelCoord([2, y, 244]), Rot::IDENTITY)
        })
        .collect();

    // 3. `16` verdigris-copper *fleche* apostles & evangelists along the 4 diagonal ridges.
    let fleche_apostles = crate::fleche::apostle_placements(&lib);

    // 4. `14` *Galerie des Chimeres* statues perched on stepped foliate stone pedestals.
    let mut chimeras: Vec<(Arc<Prefab>, VoxelCoord, Rot)> = CHIMERA_WEST_YS
        .into_iter()
        .enumerate()
        .map(|(i, y)| {
            if i % 2 == 0 {
                (
                    Arc::clone(&lib.chimera_stryx),
                    VoxelCoord([-4, y - 8, CHIMERA_PEDESTAL_TOP_Z]),
                    Rot::IDENTITY,
                )
            } else {
                (
                    Arc::clone(&lib.chimera_gargoyle),
                    VoxelCoord([-8, y - 7, CHIMERA_PEDESTAL_TOP_Z]),
                    Rot::IDENTITY,
                )
            }
        })
        .collect();
    chimeras.push((
        Arc::clone(&lib.chimera_stryx),
        VoxelCoord([83, CHIMERA_EAST_OVERLOOK_YS[0] - 8, CHIMERA_PEDESTAL_TOP_Z]),
        rot_180(),
    ));
    chimeras.push((
        Arc::clone(&lib.chimera_gargoyle),
        VoxelCoord([82, CHIMERA_EAST_OVERLOOK_YS[1] - 7, CHIMERA_PEDESTAL_TOP_Z]),
        rot_180(),
    ));

    // 5. Liturgical furnishings + 6. Rochet's 1878 bronze Charlemagne equestrian monument.
    let f = crate::furnishings::furnishing_placements(&lib);
    let charlemagne_sz = lib.charlemagne.size();
    let charlemagne = vec![(
        Arc::clone(&lib.charlemagne),
        VoxelCoord([
            CHARLEMAGNE_PEDESTAL_CENTER[0] - (charlemagne_sz[0] as i32) / 2,
            CHARLEMAGNE_PEDESTAL_CENTER[1] - (charlemagne_sz[1] as i32) / 2,
            CHARLEMAGNE_PEDESTAL_TOP_Z,
        ]),
        Rot::IDENTITY,
    )];

    SculptureManifest {
        library: lib,
        portal_tympana,
        gallery_of_kings,
        fleche_apostles,
        chimeras,
        organ: f.organ,
        choir_stalls: f.choir_stalls,
        high_altar: f.high_altar,
        chandeliers: f.chandeliers,
        votives: f.votives,
        pulpit: f.pulpit,
        crossing_altar: f.crossing_altar,
        pillar_statues: f.pillar_statues,
        charlemagne,
    }
}
