//! The beacon veins' list lights (`--beacon-lights N`): the cave's beacon peaks nearest the
//! camera, each a point light in the list (ADR-0044) after the headlamp's slot and before the
//! testbed's own lights, so a beacon lights walls past the baked store's light radius.
//!
//! A beacon peak is an ore-noise lattice point where a climb ends (`cave::is_peak`) above the
//! ore threshold whose vein draws the beacon kind (`cave::kind_draw`), and whose voxel is
//! still beacon ore in the world (a dug peak leaves the list). The scan reads the lattice
//! within [`SCAN_RADIUS`] of the camera when the camera enters another chunk; the lights are
//! the first `N` peaks, nearest first, whose vein shows a face within [`AIR_SEARCH`] voxels,
//! each just out of that face ([`light_near`]). Integer lattice reads and world reads only: the
//! same camera chunk and world give the same list.

use crate::cave::{self, OreKinds};
use svet_render::Light;
use svet_world::hash::ValueNoise;
use svet_world::{AIR, CHUNK_EDGE, MaterialId, World};

/// The scan's radius in voxels (64 m at 10 cm).
pub const SCAN_RADIUS: i32 = 640;

/// How far from its peak, in voxels along each axis, a beacon's light looks for the vein's
/// face; a vein with none so near is buried and lights nothing.
pub const AIR_SEARCH: i32 = 16;

/// The face searches ([`light_near`]) a scan makes at most, on the nearest peaks whose box
/// holds air: its cost's bound.
pub const SCAN_PEAKS: usize = 16;

/// A beacon light's intensity (radiance on the axis at one voxel): set so the light's term
/// at 1 m out from the vein equals the vein's baked term there with the beacon row's emission
/// at 5 times the ore's (`docs/plans/logs/0126.md`, Phase 2 reading 7's calibration); the
/// shipped row's emission is higher, and this value was not rescaled to it.
pub const INTENSITY: f32 = 18.0;

/// The beacon row's colour at unit luminance: the ore's hue, `ORE_EMISSION` over its Rec. 709
/// luminance.
pub fn color() -> [f32; 3] {
    let e = crate::ORE_EMISSION;
    let y = 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
    e.map(|c| c / y)
}

/// One beacon of the list: its peak's lattice point, the peak's voxel and the light's
/// position (voxels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beacon {
    pub peak: [i32; 3],
    pub voxel: [i32; 3],
    pub light: [f32; 3],
}

/// The scan's state: the ore noise and kinds it reads, the lights it keeps, the camera chunk
/// it last scanned from.
#[derive(Clone, Debug, PartialEq)]
pub struct Beacons {
    seed: u64,
    noise: ValueNoise,
    kinds: OreKinds,
    /// The lights kept, at most this many.
    pub count: usize,
    /// Each light's intensity: [`INTENSITY`] unless `--beacon-light-intensity` sets it.
    pub intensity: f32,
    chunk: Option<[i32; 3]>,
    pub list: Vec<Beacon>,
}

impl Beacons {
    /// The scan of the cave of `seed` under `kinds`, keeping `count` lights; `None` with one
    /// kind or no light.
    pub fn new(seed: u64, kinds: OreKinds, count: usize) -> Option<Self> {
        (count > 0 && !kinds.is_one()).then(|| Self {
            seed,
            noise: cave::CaveSource::unbounded(seed).ore_noise(),
            kinds,
            count,
            intensity: INTENSITY,
            chunk: None,
            list: Vec::new(),
        })
    }

    /// The beacon peaks within `radius` voxels of voxel `eye`, by the lattice alone (no world
    /// read), nearest first, ties by coordinate.
    pub fn peaks_near(&self, eye: [i32; 3], radius: i32) -> Vec<[i32; 3]> {
        let cell = 1i32 << self.noise.cell_log2;
        let c = eye.map(|v| v.div_euclid(cell));
        let rl = radius / cell + 1;
        let r2 = i64::from(radius) * i64::from(radius);
        let d2 = |q: [i32; 3]| -> i64 {
            (0..3)
                .map(|k| (i64::from(q[k]) * i64::from(cell) - i64::from(eye[k])).pow(2))
                .sum()
        };
        let mut out = Vec::new();
        for z in -rl..=rl {
            for y in -rl..=rl {
                for x in -rl..=rl {
                    let q = [c[0] + x, c[1] + y, c[2] + z];
                    if self.noise.lattice(q) <= cave::ORE_ABOVE || d2(q) > r2 {
                        continue;
                    }
                    if cave::is_peak(&self.noise, q)
                        && self.kinds.of_draw(cave::kind_draw(self.seed, q)) == self.beacon()
                    {
                        out.push(q);
                    }
                }
            }
        }
        out.sort_by_key(|&q| (d2(q), q));
        out
    }

    /// The beacon row's id.
    pub fn beacon(&self) -> MaterialId {
        self.kinds.ids[2]
    }

    /// The voxel of lattice point `q`.
    pub fn voxel_of(&self, q: [i32; 3]) -> [i32; 3] {
        q.map(|v| v << self.noise.cell_log2)
    }

    /// The beacons of the first `count` peaks nearest `eye` (as [`Beacons::peaks_near`]) whose
    /// voxel is beacon ore in `world` and whose vein shows a face near it, searched on at most
    /// [`SCAN_PEAKS`] peaks.
    pub fn scan(&self, world: &World, eye: [i32; 3]) -> Vec<Beacon> {
        let mut out = Vec::new();
        let mut searched = 0;
        for q in self.peaks_near(eye, SCAN_RADIUS) {
            if out.len() == self.count || searched == SCAN_PEAKS {
                break;
            }
            let v = self.voxel_of(q);
            if world.material_at(v) != Some(self.beacon()) {
                continue;
            }
            // A box with no air around the peak (counted by bricks, cheap) holds no face.
            let r = AIR_SEARCH + 1;
            let lo = v.map(|c| c - r);
            let hi = v.map(|c| c + r);
            let open = world
                .count_in_box(lo, hi)
                .is_ok_and(|c| c.iter().any(|&(m, n)| m == AIR && n > 0));
            if !open {
                continue;
            }
            searched += 1;
            if let Some(light) = light_near(world, v, self.beacon(), AIR_SEARCH) {
                out.push(Beacon {
                    peak: q,
                    voxel: v,
                    light,
                });
            }
        }
        out
    }

    /// One frame at camera position `eye` (voxels): a listed peak whose voxel is not beacon
    /// ore is dropped and the list scanned again, as it is when the camera enters another
    /// chunk. Returns whether the list was scanned.
    pub fn update(&mut self, world: &World, eye: [f32; 3]) -> bool {
        let v = eye.map(|c| c.floor() as i32);
        let chunk = v.map(|c| c.div_euclid(CHUNK_EDGE));
        let dug = self
            .list
            .iter()
            .any(|b| world.material_at(b.voxel) != Some(self.beacon()));
        if !dug && self.chunk == Some(chunk) {
            return false;
        }
        self.chunk = Some(chunk);
        self.list = self.scan(world, v);
        true
    }

    /// The list's lights, nearest peak first: white-balanced to the ore's hue, at
    /// [`Beacons::intensity`], casting shadows.
    pub fn lights(&self) -> Vec<Light> {
        self.list
            .iter()
            .map(|b| Light {
                color: color(),
                ..Light::point(b.light, self.intensity)
            })
            .collect()
    }
}

/// Where a beacon's light sits: the vein's face nearest its peak `v`, searched within
/// `search` voxels along each axis (the shells of growing Chebyshev radius in turn, the nearest
/// beacon voxel with an air face by Euclidean distance in the first shell that holds one, ties
/// to the lowest `z`, `y`, `x`, and its faces in the order -x, +x, -y, +y, -z, +z), one voxel
/// out of that face, or two when the second is air too; the light at that air voxel's centre.
pub fn light_near(world: &World, v: [i32; 3], beacon: MaterialId, search: i32) -> Option<[f32; 3]> {
    const FACES: [[i32; 3]; 6] = [
        [-1, 0, 0],
        [1, 0, 0],
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
    ];
    let add = |p: [i32; 3], n: [i32; 3], k: i32| [0, 1, 2].map(|i| p[i] + n[i] * k);
    let is = |p: [i32; 3], m: MaterialId| world.material_at(p) == Some(m);
    for r in 0..=search {
        let mut best: Option<(i32, [i32; 3], [i32; 3])> = None;
        for z in -r..=r {
            for y in -r..=r {
                let edge = r == 0 || z.abs() == r || y.abs() == r;
                let xs: Vec<i32> = if edge {
                    (-r..=r).collect()
                } else {
                    vec![-r, r]
                };
                for x in xs {
                    let p = [v[0] + x, v[1] + y, v[2] + z];
                    let d = x * x + y * y + z * z;
                    if best.is_some_and(|(b, _, _)| d >= b) || !is(p, beacon) {
                        continue;
                    }
                    if let Some(n) = FACES.into_iter().find(|&n| is(add(p, n, 1), AIR)) {
                        best = Some((d, p, n));
                    }
                }
            }
        }
        if let Some((_, p, n)) = best {
            let out = if is(add(p, n, 2), AIR) { 2 } else { 1 };
            return Some(add(p, n, out).map(|c| c as f32 + 0.5));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cave::{CaveSource, LEVEL_CHUNKS};
    use svet_world::ChunkExtent;

    fn kinds() -> OreKinds {
        OreKinds {
            ids: [5, cave::ORE, 6],
            shares: OreKinds::THREE_SHARES,
        }
    }

    /// One kind or no light builds no scan.
    #[test]
    fn no_scan_without_kinds_or_lights() {
        assert!(Beacons::new(1, OreKinds::ONE, 2).is_none());
        assert!(Beacons::new(1, kinds(), 0).is_none());
        assert!(Beacons::new(1, kinds(), 1).is_some());
    }

    /// Every listed peak is a peak whose own cell climbs to it and draws the beacon, the list
    /// is nearest first, and a second scan from the same voxel lists the same peaks in the same
    /// order.
    #[test]
    fn the_lattice_scan_is_the_climbs_beacon_peaks_nearest_first() {
        let b = Beacons::new(1, kinds(), 2).unwrap();
        let source =
            CaveSource::new(1, ChunkExtent::new([0, 0, 0], LEVEL_CHUNKS)).with_ore_kinds(kinds());
        let eye = [640, 640, 256];
        let peaks = b.peaks_near(eye, SCAN_RADIUS);
        assert!(!peaks.is_empty());
        let d2 = |q: [i32; 3]| -> i64 {
            let v = b.voxel_of(q);
            (0..3).map(|k| i64::from(v[k] - eye[k]).pow(2)).sum()
        };
        for w in peaks.windows(2) {
            assert!(d2(w[0]) <= d2(w[1]));
        }
        for &q in &peaks {
            assert_eq!(source.ore_peak(b.voxel_of(q)), q);
            assert!(d2(q) <= i64::from(SCAN_RADIUS).pow(2));
        }
        assert_eq!(b.peaks_near(eye, SCAN_RADIUS), peaks);
    }
}
