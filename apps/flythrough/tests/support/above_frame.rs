//! The frame of the dig from above: the eye the scene `above` digs from, and the two conditions
//! of the forest about it that the fresh hole's bars are read under, counted by CPU rays on
//! the generated world. No device: the gate tier asserts the frame on every run, and the soak
//! test before it opens an adapter.

use flythrough::outdoor::{BARK, BARK_RED, GRASS, OutdoorSource, Spawn};
use flythrough::trees::{ForestSource, LEAF_FILL, TreeDensity};
use svet_world::{ChunkExtent, MaterialId, VoxelCoord, World};

/// The eye of the scene `above`, voxels: the forest spawn's facing and height over the ground
/// at the eye whose view down and whose sky over the dig match the spawn's in the forest the
/// bars were read in (before the planted scatter, ADR-0101). The spawn itself now reads
/// 27.1 % of sky over the footprint.
pub const ABOVE_EYE: [i32; 3] = [-112, 784, 582];

/// The pitch of the dig from above (degrees, up positive): the owner's pose, looking steeply
/// down at open ground.
pub const PITCH: f32 = -65.0;

/// The view's rays, columns by rows, over a vertical field of 70 degrees at 16:9.
const VIEW: [usize; 2] = [64, 36];
/// The centre ray's length to the grass (voxels) and the band about it.
const CENTER: [f32; 2] = [19.5, 1.0];
/// The sky open over the footprint (%) and the band about it (points).
const SKY: [f64; 2] = [14.2, 5.0];

/// What the rays read at one eye.
#[derive(Debug, Clone, Copy)]
pub struct Census {
    /// The share of the view's rays that end on neither a tree nor the sky (%).
    pub ground: f64,
    /// The centre ray's first solid voxel's material (0: none) and its distance (voxels).
    pub center: (MaterialId, f32),
    /// The share of the footprint's rays that reach the sky (%).
    pub sky: f64,
}

/// The spawn's heading at `eye`, level; the scene pitches it to [`PITCH`].
pub fn camera(eye: [i32; 3]) -> svet_render::Camera {
    let d = OutdoorSource::new(1)
        .spawn(Spawn::Forest)
        .1
        .map(|v| v as f32);
    let p = eye.map(|v| v as f32 + 0.5);
    flythrough::camera_looking_at(p, [p[0] + d[0], p[1] + d[1], p[2]])
}

/// The census at `eye` on the forest of seed 1 as the rig generates it (the chunks within 4
/// of the eye's, 2 in z; a voxel outside reads as air). The view: [`VIEW`] rays along the
/// spawn's heading pitched to [`PITCH`], stepped half a voxel to 200. The footprint: 5 x 5
/// ground points 8 voxels apart about the centre ray's hit, 96 cosine-weighted rays each (a
/// Fibonacci spiral), open when no voxel stands within 300.
pub fn census(eye: [i32; 3]) -> Census {
    let source = ForestSource::new(OutdoorSource::new(1), TreeDensity::Forest, LEAF_FILL);
    let facing = source.base().spawn(Spawn::Forest).1;
    let c = VoxelCoord(eye).chunk().0;
    let extent = ChunkExtent::new(
        [c[0] - 4, c[1] - 4, c[2] - 2],
        [c[0] + 5, c[1] + 5, c[2] + 3],
    );
    let world = World::generate(extent, &source, &flythrough::outdoor_materials());
    let m = |v: [i32; 3]| world.material_at(VoxelCoord(v)).unwrap_or(0);
    // Bark and leaf rows, the planted kinds' included.
    let tree = |q: MaterialId| (BARK..=BARK_RED).contains(&q);
    let cell = |o: [f32; 3], d: [f32; 3], t: f32| -> [i32; 3] {
        std::array::from_fn(|a| (o[a] + d[a] * t).floor() as i32)
    };
    let p = eye.map(|v| v as f32 + 0.5);
    let yaw = (facing[1] as f32).atan2(facing[0] as f32);
    let (cy, sy) = (yaw.cos(), yaw.sin());
    let (cp, sp) = (PITCH.to_radians().cos(), PITCH.to_radians().sin());
    let f = [cp * cy, cp * sy, sp];
    let right = [sy, -cy, 0.0];
    let up = [-sp * cy, -sp * sy, cp];
    let th = 35f32.to_radians().tan();
    let [w, h] = VIEW;
    let mut ground = 0usize;
    let mut center = (0, 0.0f32);
    for j in 0..h {
        for i in 0..w {
            let u = ((i as f32 + 0.5) / w as f32 * 2.0 - 1.0) * th * 16.0 / 9.0;
            let v = (1.0 - (j as f32 + 0.5) / h as f32 * 2.0) * th;
            let d: [f32; 3] = std::array::from_fn(|a| f[a] + right[a] * u + up[a] * v);
            let l = d.iter().map(|x| x * x).sum::<f32>().sqrt();
            let d = d.map(|x| x / l);
            let hit = (1..400).map(|k| k as f32 * 0.5).find_map(|t| {
                let q = m(cell(p, d, t));
                (q != 0).then_some((q, t))
            });
            let hit = hit.unwrap_or((0, 0.0));
            ground += usize::from(hit.0 != 0 && !tree(hit.0));
            if (i, j) == (w / 2, h / 2) {
                center = hit;
            }
        }
    }
    let hc = cell(p, f, center.1);
    let (mut open, mut all) = (0usize, 0usize);
    for gy in -2..=2 {
        for gx in -2..=2 {
            let (x, y) = (hc[0] + gx * 8, hc[1] + gy * 8);
            let Some(z) = (hc[2] - 24..hc[2] + 24).rev().find(|&z| m([x, y, z]) != 0) else {
                continue;
            };
            if m([x, y, z + 1]) != 0 {
                continue;
            }
            let o = [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 1.05];
            for k in 0..96 {
                let r2 = (k as f32 + 0.5) / 96.0;
                let ph = k as f32 * 2.399_963;
                let d = [
                    r2.sqrt() * ph.cos(),
                    r2.sqrt() * ph.sin(),
                    (1.0 - r2).sqrt(),
                ];
                all += 1;
                open += usize::from((1..600).all(|j| m(cell(o, d, j as f32 * 0.5)) == 0));
            }
        }
    }
    Census {
        ground: 100.0 * ground as f64 / (w * h) as f64,
        center,
        sky: 100.0 * open as f64 / all.max(1) as f64,
    }
}

/// Whether `eye` still frames the dig from above, else the first condition out of its band:
/// the view holds ground only (no ray ends on a tree or the sky) with the centre ray on grass
/// within [`CENTER`]'s band, and the sky over the footprint is within [`SKY`]'s. Both are the
/// forest's, so a re-planting that moves either fails here and not at a bar.
pub fn above_frame(eye: [i32; 3]) -> Result<Census, String> {
    let c = census(eye);
    let miss = |what: &str, read: String, old: String, band: &str| {
        Err(format!(
            "the pose no longer frames {what}: {read} against {old} within {band}"
        ))
    };
    if c.ground < 100.0 {
        return miss(
            "a view of ground only",
            format!("{:.1} % ground", c.ground),
            "100.0 %".into(),
            "0",
        );
    }
    if c.center.0 != GRASS || (c.center.1 - CENTER[0]).abs() > CENTER[1] {
        let read = format!("material {} at {:.1} voxels", c.center.0, c.center.1);
        let old = format!("grass ({GRASS}) at {:.1}", CENTER[0]);
        return miss(
            "the centre ray's grass",
            read,
            old,
            &format!("{:.1} voxel", CENTER[1]),
        );
    }
    if (c.sky - SKY[0]).abs() > SKY[1] {
        let read = format!("{:.1} %", c.sky);
        return miss(
            "the sky over the footprint",
            read,
            format!("{:.1} %", SKY[0]),
            &format!("{:.0} points", SKY[1]),
        );
    }
    Ok(c)
}
