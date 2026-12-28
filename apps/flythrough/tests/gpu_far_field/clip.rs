//! The far field while it fills (Plan 0139): what the raster draws beside a clip chunk that has
//! not arrived. A plateau of stone under a one-cell cap, some of its clip chunks held out of the
//! mirror: the cut through the stone is never on screen.

use super::*;
use svet_render::Camera;
use svet_render::glam::Vec3;
use svet_render::settings::{Lighting, ToneMap};
use svet_world::lod::ClipCoord;

/// The plateau's inside. Its cap and the ground are [`GROUND`].
const STONE: MaterialId = flythrough::cave::ORE;
/// The plateau, min and max exclusive: 400 voxels ahead of the eye, 512 square, 200 high. Its
/// cap is one level-1 cell (2 voxels) on the top and the four walls.
const PLATEAU: ([i32; 3], [i32; 3]) = ([400, -256, 0], [912, 256, 200]);
/// The level-1 clip chunks the plateau stands in.
const PLATEAU_CLIPS: ([i32; 3], [i32; 3]) = ([3, -2, 0], [8, 2, 2]);

/// The plane with the capped plateau, the near store generated and level 1 over x -512..1536,
/// y -768..768, z -128..384.
fn plateau_world() -> World {
    let (lo, hi) = PLATEAU;
    let source = PlaneBoxSource::new(GROUND)
        .with_box(lo, hi, GROUND)
        .with_box(
            [lo[0] + 2, lo[1] + 2, lo[2]],
            [hi[0] - 2, hi[1] - 2, hi[2] - 2],
            STONE,
        );
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    world.generate_clip(
        1,
        ChunkExtent::new([-4, -6, -1], [12, 6, 3]),
        MipRule::Half,
        &source,
        4,
    );
    world
}

/// One frame from the eye looking +x: each pixel's hit position and record words.
fn frame_of(rig: &FarRig) -> (Vec<[f32; 4]>, Vec<[u16; 4]>) {
    rig.frame
        .render(&rig.gpu, &camera_looking_x(EYE), &LightSettings::at_eye());
    (
        svet_render::debug::read_rgba32f(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_positions(&rig.frame),
        ),
        svet_render::debug::read_rgba16u(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_records(&rig.frame),
        ),
    )
}

/// The pixels of `frame` that hit `material`.
fn pixels_of(frame: &(Vec<[f32; 4]>, Vec<[u16; 4]>), material: MaterialId) -> usize {
    frame
        .1
        .iter()
        .filter(|r| r[3] & 1 != 0 && r[2] == material)
        .count()
}

/// The hash of a frame's hit positions and records.
fn frame_hash(frame: &(Vec<[f32; 4]>, Vec<[u16; 4]>)) -> u64 {
    let mut bytes = Vec::new();
    for (p, r) in frame.0.iter().zip(&frame.1) {
        bytes.extend(p.iter().flat_map(|v| v.to_bits().to_le_bytes()));
        bytes.extend(r.iter().flat_map(|v| v.to_le_bytes()));
    }
    fnv(&bytes)
}

/// Holds (or releases) the plateau's clip chunks `pick` chooses and syncs.
fn hold(rig: &mut FarRig, world: &World, on: bool, pick: impl Fn([i32; 3]) -> bool) -> usize {
    let mut n = 0;
    for c in ChunkExtent::new(PLATEAU_CLIPS.0, PLATEAU_CLIPS.1).coords() {
        if pick(c.0) {
            svet_render::debug::hold_clip(&mut rig.gpu, ClipCoord::new(1, c.0), on);
            n += 1;
        }
    }
    for _ in 0..3 {
        svet_render::test_support::sync_now(&mut rig.gpu, world).expect("the mirror fits");
    }
    n
}

/// The frame of [`plateau_world`] with nothing held, as a far field draws it that shows every
/// side beside every neighbour and meshes the uniform chunks against theirs: [`frame_hash`]
/// on lavapipe. The collapse of a side beside an absent or uniform solid chunk changes no
/// pixel of a whole plateau (Plan 0139 Phase 2). The far limit is 1e9, so the misses just
/// under the horizon at the frame's sides walk out of the finite world into clip chunks it
/// never holds and carry the far haze (Plan 0141 Phase 5): 500 records marked.
const WHOLE_HASH: u64 = 0x6c80_dd2f_a12f_20f7;

/// Plan 0139 Phase 2: the plateau seen from the side. With nothing held, no pixel is stone
/// (the cap covers it) and the frame is [`WHOLE_HASH`]'s, exact. With every
/// other clip chunk of the plateau held out of the mirror (a checkerboard, half of them), so
/// that every clip chunk left stands beside held ones on all its sides, 0 pixels are stone,
/// exact: no side is drawn beside an absent clip chunk (a far field that draws them shows
/// the cut sides of the held chunks' neighbours as stone). Released, the frame is the first
/// one again. A hold that puts absent chunks in front of the ones left is
/// [`a_hit_behind_an_unmirrored_chunk_reads_as_haze`]'s.
#[test]
fn a_held_back_neighbor_shows_no_side() {
    let world = plateau_world();
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 1,
        clip_window: CLIP_WINDOW,
        clip_records: 2048,
        budget: 192 << 20,
    };
    let Some(mut rig) = rig_at(
        &world,
        true,
        &place,
        [SWITCH_1, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1.0e9],
    ) else {
        return;
    };
    rig.frame.drain_sun_terms(&rig.gpu, EYE);
    let whole = frame_of(&rig);
    let wall = whole
        .0
        .iter()
        .zip(&whole.1)
        .filter(|(p, r)| r[3] & 1 != 0 && (p[0] - PLATEAU.0[0] as f32).abs() < 1e-3)
        .count();
    println!(
        "whole: {wall} wall pixels, {} stone, hash {:#018x}",
        pixels_of(&whole, STONE),
        frame_hash(&whole)
    );
    assert!(wall > 2000, "{wall} pixels of the plateau's wall");
    assert_eq!(pixels_of(&whole, STONE), 0, "the cap covers the stone");
    if !svet_render::test_support::hardware_named() {
        assert_eq!(frame_hash(&whole), WHOLE_HASH, "the whole plateau's frame");
    }

    let checker = |c: [i32; 3]| (c[0] + c[1] + c[2]).rem_euclid(2) == 1;
    let n = hold(&mut rig, &world, true, checker);
    assert_eq!(n, 20, "half of the plateau's 40 clip chunks");
    let held = frame_of(&rig);
    let wall_held = held
        .0
        .iter()
        .zip(&held.1)
        .filter(|(p, r)| r[3] & 1 != 0 && (p[0] - PLATEAU.0[0] as f32).abs() < 1e-3)
        .count();
    println!(
        "checkerboard held: {wall_held} wall pixels, {} stone",
        pixels_of(&held, STONE)
    );
    assert!(
        wall_held < wall * 3 / 4,
        "the held chunks' wall is gone: {wall_held} of {wall}"
    );
    assert_eq!(pixels_of(&held, STONE), 0, "a side beside an absent chunk");

    hold(&mut rig, &world, false, checker);
    rig.frame.drain_sun_terms(&rig.gpu, EYE);
    let back = frame_of(&rig);
    assert_eq!(
        frame_hash(&back),
        frame_hash(&whole),
        "released matches whole"
    );
    if !svet_render::test_support::hardware_named() {
        assert_eq!(frame_hash(&back), WHOLE_HASH, "released");
    }
}

/// The haze's manual exposure: the sky at the horizon and the aerial term under 1 at noon,
/// so the identity tone map clamps none of them.
const HAZE_EX: f32 = 5e-5;

/// The far limit of the haze's rigs, voxels: the ball it bounds lies inside level 1's
/// generated clip chunks over every ray of the view (a ray at the view's side, 51 degrees off
/// +x, reaches y 740 of 768), so with nothing held no ray crosses an absent entry.
const HAZE_LIMIT: f32 = 900.0;

/// The rig of the plateau at `focus`, the far limit `limit`, with the noon sky (no mist), the
/// aerial perspective on, the lamp off, the manual exposure [`HAZE_EX`] and the identity
/// tone map.
fn haze_rig(world: &World, focus: [f32; 3], limit: f32) -> Option<FarRig> {
    let place = Place {
        focus: VoxelCoord(focus.map(|v| v as i32)),
        levels: 1,
        clip_window: CLIP_WINDOW,
        clip_records: 2048,
        budget: 192 << 20,
    };
    let mut rig = rig_at(
        world,
        true,
        &place,
        [SWITCH_1, f32::MAX, f32::MAX, f32::MAX, f32::MAX, limit],
    )?;
    rig.frame.set_lighting(Lighting {
        lamp: false,
        exposure: svet_render::exposure::Exposure::Manual(HAZE_EX),
        tone_map: ToneMap::Identity,
        ..svet_render::settings::Lighting::default()
    });
    let noon = flythrough::daylight::Clock {
        minutes: 720.0,
        ..Default::default()
    };
    rig.frame.set_sky(Some(noon.sky(0.0)));
    let mut st = rig.frame.settings();
    st.aerial = true;
    rig.frame.apply_settings(&st);
    Some(rig)
}

/// One frame under a camera: the target's rgba bytes, the hit records, and the far raster's
/// record and plane.
struct HazeFrame {
    rgba: Vec<u8>,
    records: Vec<[u16; 4]>,
    raster: Vec<u32>,
    plane: Vec<f32>,
}

fn haze_frame(rig: &FarRig, camera: &Camera) -> HazeFrame {
    rig.frame.render(&rig.gpu, camera, &LightSettings::at_eye());
    let (d, q) = (&rig.device, &rig.queue);
    let words = |t: &wgpu::Texture| {
        svet_render::debug::read_texels4(d, q, t)
            .chunks(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect::<Vec<u32>>()
    };
    HazeFrame {
        rgba: svet_render::debug::read_rgba8(d, q, rig.frame.target()),
        records: svet_render::debug::read_rgba16u(
            d,
            q,
            svet_render::debug::hit_records(&rig.frame),
        ),
        raster: words(svet_render::debug::far_raster_record(&rig.frame).expect("drawn")),
        plane: words(svet_render::debug::far_raster_plane(&rig.frame).expect("drawn"))
            .into_iter()
            .map(f32::from_bits)
            .collect(),
    }
}

/// The hit record's far haze bit (`hitrec.wgsl`'s HIT_HAZE).
const HIT_HAZE: u16 = 2;

/// Whether record `r` is marked by the far haze.
fn marked(r: &[u16; 4]) -> bool {
    r[3] & HIT_HAZE != 0
}

/// Whether record `r` is a near hit: found, no entity, level 0.
fn near_hit(r: &[u16; 4]) -> bool {
    r[3] & 1 != 0 && r[3] & 32 == 0 && (r[3] >> 7) & 7 == 0
}

/// The unit ray of pixel `i` under `c` (the hit pass's `pixel_ray` with no jitter).
fn pixel_dir(c: &Camera, i: usize) -> Vec3 {
    let (f, r, u) = c.basis();
    let t = (c.vfov * 0.5).tan();
    let a = WIDTH as f32 / HEIGHT as f32;
    let (px, py) = ((i % WIDTH as usize) as f32, (i / WIDTH as usize) as f32);
    let nx = (px + 0.5) / WIDTH as f32 * 2.0 - 1.0;
    let ny = (py + 0.5) / HEIGHT as f32 * 2.0 - 1.0;
    (f + r * (nx * t * a) - u * (ny * t)).normalize()
}

/// The far raster's hit `t` at pixel `i` of `f` along `d` from `o` (`far_raster_hit`): none
/// where it drew nothing.
fn raster_t(f: &HazeFrame, i: usize, o: Vec3, d: Vec3) -> Option<f32> {
    let r = f.raster[i];
    if r & 0x8000_0000 == 0 {
        return None;
    }
    let axis = (((r >> 16) & 7) / 2) as usize;
    (d[axis] != 0.0).then(|| (f.plane[i] - o[axis]) / d[axis])
}

/// Level 1's window minimum about a focus at `focus`: its clip chunk less [`CLIP_WINDOW`].
fn window_min(focus: [f32; 3]) -> [i32; 3] {
    focus.map(|v| (v as i32).div_euclid(128) - CLIP_WINDOW)
}

/// The test's own walk of pixel `i` (`svet_render::internals::haze_walk`, the hit pass's
/// CPU twin) over the table the test knows: a clip chunk is absent where `held` holds it or
/// `world` holds none. Whether the pixel is to be marked: no near hit, a far hit or a ray under
/// the horizon, and an absent entry met before the far hit or the limit.
fn walk_marks(
    world: &World,
    held: &dyn Fn([i32; 3]) -> bool,
    (f, camera, limit): (&HazeFrame, &Camera, f32),
    i: usize,
) -> bool {
    if near_hit(&f.records[i]) {
        return false;
    }
    let o = camera.position;
    let d = pixel_dir(camera, i);
    let hit = raster_t(f, i, o, d);
    if hit.is_none() && d.z >= 0.0 {
        return false;
    }
    let p = o.to_array();
    let entry = |c: [i32; 3]| {
        if held(c) || world.clip(ClipCoord::new(1, c)).is_none() {
            svet_render::internals::ABSENT
        } else {
            0
        }
    };
    let stop = hit.unwrap_or(f32::MAX).min(limit);
    let w = 2 * CLIP_WINDOW + 1;
    svet_render::internals::haze_walk(p, d.to_array(), stop, (1, w, window_min(p)), entry).0
}

/// The sky-view LUT's texel row of zenith angle `zenith` (`sky_view_v` of
/// `sky_atmosphere.wgsl` and the texel-centre mapping) for a camera at radius `r` km over a
/// planet of radius `b` km.
fn sky_view_row(zenith: f32, rows: usize, b: f32, r: f32) -> f32 {
    use std::f32::consts::PI;
    let beta = ((r * r - b * b).max(0.0).sqrt() / r)
        .clamp(-1.0, 1.0)
        .acos();
    let zha = PI - beta;
    let v = if zenith < zha {
        0.5 * (1.0 - (1.0 - zenith / zha).max(0.0).sqrt())
    } else {
        0.5 + 0.5 * ((zenith - zha) / beta.max(1e-6)).clamp(0.0, 1.0).sqrt()
    };
    v * (rows as f32 - 1.0)
}

/// `t`, a `w`-wide texture, bilinear at texel coordinates `(x, y)`: x wrapping when `wrap`,
/// clamped otherwise; y clamped.
fn bilinear(t: &[[f32; 4]], w: usize, x: f32, y: f32, wrap: bool) -> [f32; 4] {
    let h = t.len() / w;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let mut out = [0.0; 4];
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let xi = if wrap {
            (x0 as i32 + dx).rem_euclid(w as i32)
        } else {
            (x0 as i32 + dx).clamp(0, w as i32 - 1)
        } as usize;
        let yi = (y0 as i32 + dy).clamp(0, h as i32 - 1) as usize;
        let wgt = if dx == 1 { fx } else { 1.0 - fx } * if dy == 1 { fy } else { 1.0 - fy };
        for k in 0..4 {
            out[k] += wgt * t[yi * w + xi][k];
        }
    }
    out
}

/// The haze's display colour as the test computes it: `inscatter(limit) + transmittance(limit)
/// x sky(horizon, azimuth)`, the sky read from the read-back sky-view LUT on the pixel's
/// azimuth at the horizon, the aerial term from the read-back volume (an atlas of 32 x 32
/// froxels a slice of 32 km, `aerial_at`) at the pixel's own place and the far limit, both
/// over the sky's view scale and times the exposure, then the identity tone map and the
/// display encode.
struct HazeTruth {
    view: (Vec<[f32; 4]>, usize),
    volume: (Vec<[f32; 4]>, usize),
    /// The sky uniform's words (`SkyUniform`): the planet's radius in km (3), the view scale
    /// (35), the voxel's edge in metres (40) and the camera's altitude in km (42).
    sky: Vec<f32>,
}

impl HazeTruth {
    fn read(rig: &FarRig) -> Self {
        let (d, q) = (&rig.device, &rig.queue);
        let luts = svet_render::debug::sky_luts(&rig.frame).expect("a sky is set");
        let vol = svet_render::debug::aerial_volume(&rig.frame).expect("a sky is set");
        let buf = svet_render::debug::sky_uniform(&rig.frame);
        let bytes = svet_render::debug::read_buffer(d, q, buf, 0, 44 * 4);
        Self {
            view: (
                svet_render::debug::read_float(d, q, luts[1]),
                luts[1].width() as usize,
            ),
            volume: (
                svet_render::debug::read_float(d, q, vol),
                vol.width() as usize,
            ),
            sky: bytes
                .chunks(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect(),
        }
    }

    /// The volume's slice `k` at `uv`, bilinear in the slice (`aerial_tap`).
    fn tap(&self, uv: [f32; 2], k: usize) -> [f32; 4] {
        let (vol, w) = (&self.volume.0, self.volume.1);
        let p = uv.map(|u| u * 32.0 - 0.5);
        let f = p.map(|v| v - v.floor());
        let mut t = [0.0; 4];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let q = [p[0].floor() as i32 + dx, p[1].floor() as i32 + dy]
                .map(|v| v.clamp(0, 31) as usize);
            let wx = if dx == 1 { f[0] } else { 1.0 - f[0] };
            let wy = if dy == 1 { f[1] } else { 1.0 - f[1] };
            for c in 0..4 {
                t[c] += wx * wy * vol[q[1] * w + 32 * k + q[0]][c];
            }
        }
        t
    }

    /// Pixel `i`'s haze along `d` at far limit `limit` voxels, display values.
    fn color(&self, i: usize, d: Vec3, limit: f32) -> [f32; 3] {
        let (b, scale, voxel, alt) = (self.sky[3], self.sky[35], self.sky[40], self.sky[42]);
        let (view, vw) = (&self.view.0, self.view.1);
        let tau = 2.0 * std::f32::consts::PI;
        let az = d.y.atan2(d.x).rem_euclid(tau);
        let x = az / tau * vw as f32 - 0.5;
        let y = sky_view_row(
            std::f32::consts::FRAC_PI_2,
            view.len() / vw,
            b,
            b + alt.max(0.01),
        );
        let sky = bilinear(view, vw, x, y, true);
        let slices = self.volume.1 / 32;
        let uv = [
            ((i % WIDTH as usize) as f32 + 0.5) / WIDTH as f32,
            ((i / WIDTH as usize) as f32 + 0.5) / HEIGHT as f32,
        ];
        let s = (limit * voxel / 32_000.0).max(0.0).sqrt() * slices as f32;
        let ap = if s >= slices as f32 {
            self.tap(uv, slices - 1)
        } else {
            let k = s.floor() as usize;
            let lo = if k > 0 {
                self.tap(uv, k - 1)
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            let hi = self.tap(uv, k);
            [0, 1, 2, 3].map(|c| lo[c] + (hi[c] - lo[c]) * (s - k as f32))
        };
        [0, 1, 2].map(|c| {
            let v = HAZE_EX / scale * (sky[c] * ap[3] + ap[c]);
            v.clamp(0.0, 1.0).powf(1.0 / 2.2)
        })
    }
}

/// Holds every level-1 clip chunk `world` holds out of the mirror and syncs.
fn hold_all(rig: &mut FarRig, world: &World) -> usize {
    let all: Vec<ClipCoord> = world
        .clip_coords()
        .into_iter()
        .filter(|c| c.level == 1)
        .collect();
    for &at in &all {
        svet_render::debug::hold_clip(&mut rig.gpu, at, true);
    }
    for _ in 0..3 {
        svet_render::test_support::sync_now(&mut rig.gpu, world).expect("the mirror fits");
    }
    all.len()
}

/// The eye over the plateau's rim (Plan 0141 Phase 5): 200 voxels short of it, 100 over its
/// top, looking +x and 25 degrees down at its top, the ground past it and the horizon.
const RIM_EYE: [f32; 3] = [200.5, 0.5, 300.5];

fn rim_camera() -> Camera {
    Camera {
        position: RIM_EYE.into(),
        yaw: 0.0,
        pitch: (-25f32).to_radians(),
        vfov: 70f32.to_radians(),
    }
}

/// The frame of [`plateau_world`] from [`RIM_EYE`] with nothing held, under [`haze_rig`]:
/// the fnv hash of its rgba bytes on lavapipe (Plan 0180 temporal froxels and 16/4/1-rooks
/// shadowed `sky_aerial`, with below-horizon misses past the far-field rim shaded through
/// `far_haze`).
const RIM_HASH: u64 = 0xe67e_b15a_3708_1e0e;

/// Plan 0141 Phase 5: the plateau seen from over its rim, the far field on, the far limit
/// [`HAZE_LIMIT`]. With nothing held, 0 pixels carry `HIT_HAZE` (a ray that leaves the ball
/// through the far limit with every entry on its way mirrored is not marked, while below-horizon
/// far-field misses still shade through `far_haze` at [`RIM_HASH`]).
/// With every clip chunk of the coarsest level (level 1) held out of the mirror, the marked
/// pixels are exactly the misses under the horizon (the two sets equal, so no miss over it
/// is marked), and each reads within 2/255 a channel `inscatter(limit) + transmittance(limit)
/// x sky(horizon, azimuth)`, which the test computes from the read-back volume and sky view
/// ([`HazeTruth`]).
#[test]
fn an_unmirrored_level_reads_as_haze() {
    let world = plateau_world();
    let Some(mut rig) = haze_rig(&world, RIM_EYE, HAZE_LIMIT) else {
        return;
    };
    let camera = rim_camera();
    let n = WIDTH as usize * HEIGHT as usize;
    let below = |i: usize| pixel_dir(&camera, i).z < 0.0;
    let misses_below = |f: &HazeFrame| -> Vec<usize> {
        (0..n)
            .filter(|&i| f.records[i][3] & 1 == 0 && below(i))
            .collect()
    };
    let marks =
        |f: &HazeFrame| -> Vec<usize> { (0..n).filter(|&i| marked(&f.records[i])).collect() };
    let whole = haze_frame(&rig, &camera);
    let hash = fnv(&whole.rgba);
    println!(
        "nothing held: {} marked, {} misses under the horizon, hash {hash:#018x}",
        marks(&whole).len(),
        misses_below(&whole).len()
    );
    assert!(
        !misses_below(&whole).is_empty(),
        "the ball's edge is on screen"
    );
    assert_eq!(marks(&whole).len(), 0, "marked with nothing held");
    if !svet_render::test_support::hardware_named() {
        assert_eq!(hash, RIM_HASH, "the image with nothing held");
    }

    let held_n = hold_all(&mut rig, &world);
    let held = haze_frame(&rig, &camera);
    let truth = HazeTruth::read(&rig);
    let m = marks(&held);
    let mut worst = 0f32;
    for &i in &m {
        let want = truth.color(i, pixel_dir(&camera, i), HAZE_LIMIT);
        for (c, w) in want.iter().enumerate() {
            let got = held.rgba[4 * i + c];
            let off = (f32::from(got) - w * 255.0).abs();
            worst = worst.max(off);
            assert!(
                off <= 2.0,
                "pixel {i} channel {c}: {got} against {:.2}",
                w * 255.0
            );
        }
    }
    println!(
        "every clip chunk held ({held_n}): {} marked, {} misses under the horizon, the haze within {worst:.2} of 255 of the test's",
        m.len(),
        misses_below(&held).len()
    );
    assert!(m.len() > 1000, "{} marked", m.len());
    assert_eq!(
        m,
        misses_below(&held),
        "the marked pixels are the misses under the horizon"
    );
}

/// Plan 0141 Phase 5: Plan 0139 Phase 2's plateau and eye, the far limit [`HAZE_LIMIT`], its
/// two columns of clip chunks nearest the eye held (clip x 3 and 4, voxels x < 640): every
/// ray into the plateau crosses held chunks before the ones left, which stand beside each
/// other. First, the test's own walk ([`walk_marks`]) finds over 0 pixels whose raster hit is
/// stone behind a held chunk: a side a chunk left draws toward a `Cells` chunk left in front
/// of it, on screen. Then the marked pixels are exactly those whose ray that walk takes across
/// a held chunk before its far hit or the limit (the two sets equal); 0 pixels are stone,
/// exact; a near hit is never marked; a marked hit over the horizon has the image of the miss
/// at its pixel (the frame with every clip chunk held, where it is a miss), exact.
///
/// Read on the tree before the phase (it bites): the stone pixels of the hold are over 0.
#[test]
fn a_hit_behind_an_unmirrored_chunk_reads_as_haze() {
    let world = plateau_world();
    let Some(mut rig) = haze_rig(&world, EYE, HAZE_LIMIT) else {
        return;
    };
    let camera = camera_looking_x(EYE);
    let n = WIDTH as usize * HEIGHT as usize;
    let near = |c: [i32; 3]| c[0] < 5;
    hold(&mut rig, &world, true, near);
    let f = haze_frame(&rig, &camera);
    let in_plateau =
        |c: [i32; 3]| (0..3).all(|a| c[a] >= PLATEAU_CLIPS.0[a] && c[a] < PLATEAU_CLIPS.1[a]);
    let held = |c: [i32; 3]| in_plateau(c) && near(c);
    let expect: Vec<usize> = (0..n)
        .filter(|&i| walk_marks(&world, &held, (&f, &camera, HAZE_LIMIT), i))
        .collect();
    let behind_stone = expect
        .iter()
        .filter(|&&i| f.raster[i] & 0x8000_0000 != 0 && (f.raster[i] & 0xFFFF) as u16 == STONE)
        .count();
    let stone = f
        .records
        .iter()
        .filter(|r| r[3] & 1 != 0 && r[2] == STONE)
        .count();
    let marks: Vec<usize> = (0..n).filter(|&i| marked(&f.records[i])).collect();
    println!(
        "the near two fifths held: {} rays across a held chunk, {behind_stone} onto stone behind it; {} marked, {stone} stone pixels",
        expect.len(),
        marks.len()
    );
    assert!(
        behind_stone > 0,
        "a stone side behind a held chunk is on screen"
    );
    assert_eq!(marks, expect, "the marked pixels are the walk's");
    assert_eq!(stone, 0, "stone pixels");
    assert!(
        f.records.iter().all(|r| !(marked(r) && near_hit(r))),
        "a near hit is marked"
    );

    let above: Vec<usize> = marks
        .iter()
        .copied()
        .filter(|&i| pixel_dir(&camera, i).z >= 0.0)
        .collect();
    hold_all(&mut rig, &world);
    let bare = haze_frame(&rig, &camera);
    println!(
        "{} marked hits over the horizon, against the frame with every clip chunk held",
        above.len()
    );
    assert!(!above.is_empty(), "a marked hit over the horizon");
    for &i in &above {
        assert_eq!(
            bare.records[i][3] & 1,
            0,
            "pixel {i} is a miss with every chunk held"
        );
        assert_eq!(
            f.rgba[4 * i..4 * i + 4],
            bare.rgba[4 * i..4 * i + 4],
            "pixel {i}"
        );
    }
}

/// The lone clip chunk of [`lone_world`], level 1: voxels x 640..768, y 0..128, z 0..128.
const LONE: [i32; 3] = [5, 0, 0];

/// Air everywhere but [`LONE`], which holds 600 seeded boxes of rock and ore (a 64-bit LCG:
/// each 4 to 14 voxels a side on even voxels, inside the chunk), level 1 generated two clip
/// chunks around it: the chunk is `Cells` and every clip chunk beside it uniform air. Its
/// mesh is thousands of quads, over the count the pass draws a chunk whole under.
fn lone_world() -> World {
    let mut x = 0x0144_u64;
    let mut next = move |n: u32| {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((x >> 33) as u32 % n) as i32
    };
    let mut source = PlaneBoxSource::new(svet_world::AIR);
    for i in 0..600 {
        let size = [0; 3].map(|_| 4 + 2 * next(6));
        let lo: [i32; 3] =
            std::array::from_fn(|a| 128 * LONE[a] + 2 * next(64 - size[a] as u32 / 2));
        let hi = std::array::from_fn(|a| lo[a] + size[a]);
        source = source.with_box(lo, hi, if i % 2 == 0 { GROUND } else { STONE });
    }
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    world.generate_clip(
        1,
        ChunkExtent::new(LONE.map(|c| c - 2), LONE.map(|c| c + 3)),
        MipRule::Half,
        &source,
        4,
    );
    world
}

/// A camera at `eye` looking at the middle of [`LONE`].
fn lone_camera(eye: [f32; 3]) -> Camera {
    let d = Vec3::from(LONE.map(|c| (128 * c + 64) as f32)) - Vec3::from(eye);
    Camera {
        position: eye.into(),
        yaw: d.y.atan2(d.x),
        pitch: (d.z / d.length()).asin(),
        vfov: 70f32.to_radians(),
    }
}

/// One frame from `camera` under the steps view: what the raster pass drew, with its
/// fragments, and the hash of its plane and record targets' bytes.
fn raster_of(rig: &FarRig, camera: &Camera) -> (svet_render::RasterDrawn, u64) {
    rig.frame.render(&rig.gpu, camera, &LightSettings::at_eye());
    let mut bytes = Vec::new();
    for t in [
        svet_render::debug::far_raster_plane(&rig.frame),
        svet_render::debug::far_raster_record(&rig.frame),
    ] {
        let t = t.expect("the far field is drawn");
        bytes.extend(svet_render::debug::read_texels4(&rig.device, &rig.queue, t));
    }
    (rig.frame.far_raster_reading(), fnv(&bytes))
}

/// The fragments the raster shades of [`lone_world`] from [`LONE_EYES`]' first eye, on
/// lavapipe: the same under the facing draws and with every direction drawn.
const LONE_FRAGMENTS: u64 = 3106;

/// The eyes of [`the_raster_draws_the_directions_toward_the_eye`], each with the faces it is
/// drawn (axis times 2, plus 1 facing +): off the chunk's box on all three axes (under x and
/// y, over z) by more than a level-1 cell, and the same eye moved inside the box's span on y.
const LONE_EYES: [([f32; 3], &[u32]); 2] = [
    ([200.5, -80.5, 200.5], &[0, 2, 5]),
    ([200.5, 64.5, 200.5], &[0, 2, 3, 5]),
];

/// Plan 0144 Phase 1: a seeded clip chunk alone among mirrored air. From an eye off its box
/// on all three axes the pass draws exactly the mesh's quads of the three directions toward
/// the eye, counted here from the quad words; with the eye inside the box's span on y, both
/// y directions too. Under `set_far_raster_all_faces` it draws the whole mesh, and between
/// the two the plane and record targets hash equal and the fragments shaded are equal, the
/// first eye's [`LONE_FRAGMENTS`].
#[test]
fn the_raster_draws_the_directions_toward_the_eye() {
    let world = lone_world();
    let at = ClipCoord::new(1, LONE);
    let place = Place {
        focus: VoxelCoord(LONE_EYES[0].0.map(|v| v as i32)),
        levels: 1,
        clip_window: CLIP_WINDOW,
        clip_records: 2048,
        budget: 192 << 20,
    };
    let Some(mut rig) = rig_at(
        &world,
        true,
        &place,
        [SWITCH_1, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1.0e9],
    ) else {
        return;
    };
    let mut look = rig.frame.look();
    look.view = svet_render::settings::ViewMode::Steps;
    rig.frame.set_look(look);

    let words = svet_render::debug::far_clip_quad_words(&world, at).expect("resident");
    let mut by_face = [0u64; 6];
    for q in &words {
        by_face[((q[0] >> 18) & 7) as usize] += 1;
    }
    println!("the mesh: {} quads, by face {by_face:?}", words.len());
    assert!(by_face.iter().all(|&n| n > 0), "a face has no quad");
    let stats = svet_render::debug::far_stats(&rig.gpu).expect("a far field");
    assert_eq!(stats.cells[0], 1, "one Cells clip chunk");
    assert_eq!(
        stats.quads[0],
        words.len() as u64,
        "the pool holds the mesh"
    );

    for (i, (eye, faces)) in LONE_EYES.into_iter().enumerate() {
        let camera = lone_camera(eye);
        svet_render::debug::set_far_raster_all_faces(&mut rig.frame, false);
        let (facing, facing_hash) = raster_of(&rig, &camera);
        svet_render::debug::set_far_raster_all_faces(&mut rig.frame, true);
        let (all, all_hash) = raster_of(&rig, &camera);
        println!("eye {eye:?}: facing {facing:?}, all {all:?}, hash {facing_hash:#018x}");
        let want: u64 = faces.iter().map(|&f| by_face[f as usize]).sum();
        assert_eq!(facing.chunks, [1, 0, 0, 0, 0]);
        assert_eq!(
            facing.quads,
            [want, 0, 0, 0, 0],
            "eye {eye:?}: faces {faces:?}"
        );
        assert_eq!(
            all.quads,
            [words.len() as u64, 0, 0, 0, 0],
            "the whole mesh"
        );
        assert_eq!(facing_hash, all_hash, "eye {eye:?}: the targets");
        assert_eq!(facing.fragments, all.fragments, "eye {eye:?}");
        assert!(facing.fragments > 500, "{} fragments", facing.fragments);
        if i == 0 {
            assert_eq!(facing.fragments, LONE_FRAGMENTS);
        }
    }
}

/// Color, hit (`hit_positions` + `hit_records`) and far-raster (`plane` + `record`) hashes of
/// one frame from `camera`.
fn split_hashes(rig: &FarRig, camera: &Camera) -> (u64, u64, u64) {
    rig.frame.render(&rig.gpu, camera, &LightSettings::at_eye());
    let (d, q) = (&rig.device, &rig.queue);
    let color = fnv(&svet_render::debug::read_rgba8(d, q, rig.frame.target()));
    let hit = frame_hash(&(
        svet_render::debug::read_rgba32f(d, q, svet_render::debug::hit_positions(&rig.frame)),
        svet_render::debug::read_rgba16u(d, q, svet_render::debug::hit_records(&rig.frame)),
    ));
    let mut raster = Vec::new();
    for t in [
        svet_render::debug::far_raster_plane(&rig.frame),
        svet_render::debug::far_raster_record(&rig.frame),
    ] {
        raster.extend(svet_render::debug::read_texels4(d, q, t.expect("drawn")));
    }
    (color, hit, fnv(&raster))
}

/// Lavapipe baseline hashes of `three_world` (`THREE`) and `slope_world` (`SWITCH_1`), pinned to
/// verify sign-major run order and the Early-Z interior/boundary split are bit-identical
/// (Plan 0149 Phase 1).
const THREE_SPLIT_HASHES: (u64, u64, u64) = (
    0xfad7_c3ab_98aa_7721,
    0x4f2d_73c4_0b29_56a3,
    0x7c3a_8bd3_4146_592d,
);
const SLOPE_SPLIT_HASHES: (u64, u64, u64) = (
    0xae5e_8501_58e4_8ce8,
    0x2ba2_50dd_d594_d3c3,
    0xaebb_188a_d437_8499,
);

/// Plan 0149 Phase 1: on both `three_world` (levels 1..=3 with overlap rings) and `slope_world`
/// (level 1 with front-to-back box-over-slope occlusion), the Early-Z interior/boundary split
/// and sign-major run order produce bit-identical color, hit and far-raster targets, and
/// `FarField::encode` allocates zero `BindGroup`s or `TextureView`s on steady frames.
#[test]
fn the_interior_split_is_bit_identical_and_caches_binds() {
    let cam = camera_looking_x(EYE);
    let three = three_world();
    let Some(rig) = three_rig(&three, THREE) else {
        return;
    };
    let h1 = split_hashes(&rig, &cam);
    println!(
        "three_world: color={:#018x} hit={:#018x} raster={:#018x}",
        h1.0, h1.1, h1.2
    );
    if !svet_render::test_support::hardware_named() {
        assert_eq!(h1, THREE_SPLIT_HASHES, "three_world shifted after split");
    }
    // Second frame warms the second history parity; frames 3 and 4 must allocate zero
    // bind groups and zero texture views (including far-raster bind group & attachment views).
    let h2 = split_hashes(&rig, &cam);
    assert_eq!(h2.1, h1.1, "three_world: hit buffer deterministic");
    assert_eq!(h2.2, h1.2, "three_world: raster buffer deterministic");
    let warm = (
        svet_render::debug::bind_groups_built(&rig.frame),
        svet_render::debug::views_built(&rig.frame),
    );
    for _ in 0..2 {
        let h = split_hashes(&rig, &cam);
        assert_eq!(h.2, h1.2, "three_world: steady-frame raster deterministic");
    }
    let after = (
        svet_render::debug::bind_groups_built(&rig.frame),
        svet_render::debug::views_built(&rig.frame),
    );
    assert_eq!(
        after, warm,
        "three_world: steady frames allocated (bind_groups, views): {warm:?} -> {after:?}"
    );

    let slope = slope_world();
    let Some(rig_s) = far_rig(&slope, true, 1) else {
        return;
    };
    let hs = split_hashes(&rig_s, &cam);
    println!(
        "slope_world: color={:#018x} hit={:#018x} raster={:#018x}",
        hs.0, hs.1, hs.2
    );
    if !svet_render::test_support::hardware_named() {
        assert_eq!(hs, SLOPE_SPLIT_HASHES, "slope_world shifted after split");
    }
}

/// Plan 0151 Phase 3: on the outdoor hills scene (`ForestSource` + `OutdoorSource` across clip
/// levels 1..=3), clip records allocate 0 pool units for solid multi-material bricks and 1 unit
/// (`64 B`) in `bin_of(1)` for mixed surface bricks, cutting clip-record pool units by `>= 50%`
/// compared to legacy full-brick `slot_units` packing.
#[test]
fn outdoor_clip_records_drop_pool_units_by_over_half() {
    use flythrough::outdoor::{BASE_Z, MAX_RISE, OutdoorSource, Spawn};
    use flythrough::trees::TreeDensity;
    use svet_render::internals::{BINS, UNIT_BYTES, bin_of, slot_units};
    use svet_world::layout::Brick;
    use svet_world::lod::ClipChunk;

    let mats = flythrough::outdoor_materials();
    let source =
        flythrough::test_support::grown_set::forest(OutdoorSource::new(1), TreeDensity::Sparse);
    let (eye, _) = source.base().spawn(Spawn::Outside);
    let r_clip = 4;
    let rise = MAX_RISE as i32;
    let z_bounds = |e: i32| {
        [
            (BASE_Z - rise).div_euclid(e) - 1,
            (BASE_Z + rise).div_euclid(e) + 1,
        ]
    };
    let world = World::new(&mats);
    for k in 1..=3u8 {
        let e = 64 << k;
        let at = eye.0.map(|v| v.div_euclid(e));
        let z = z_bounds(e);
        let lo = [at[0] - r_clip, at[1] - r_clip, z[0]];
        let hi = [at[0] + r_clip + 1, at[1] + 1, z[1] + 1];
        world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &source, 4);
    }

    let mut legacy_units = 0u64;
    let mut solid_multi_bricks = 0u64;
    let mut mixed_bricks = 0u64;
    let is_translucent = |m: MaterialId| mats.is_translucent(m);
    for at in world.clip_coords() {
        let Some(chunk) = world.clip(at) else {
            continue;
        };
        let ClipChunk::Cells(cells) = chunk.as_ref() else {
            continue;
        };
        for b in cells.bricks() {
            let Brick::Full(p) = b else { continue };
            legacy_units += u64::from(BINS[bin_of(slot_units(p, is_translucent))]);
            let mut opaque = 0u32;
            for i in 0..512 {
                let m = p.get(i);
                if m != svet_world::AIR && !is_translucent(m) {
                    opaque += 1;
                }
            }
            if opaque == 512 {
                solid_multi_bricks += 1;
            } else if opaque > 0 {
                mixed_bricks += 1;
            }
        }
    }
    assert!(
        legacy_units > 0 && mixed_bricks > 0,
        "outdoor clip world has Cells chunks with Full bricks: legacy={legacy_units} mixed={mixed_bricks}"
    );

    let (Some((device, queue)),) = (software_device(128 << 20),) else {
        return;
    };
    let cfg = GpuWorldConfig {
        budget_bytes: 128 << 20,
        clip_window: r_clip + 1,
        clip_records: 3 * 4096,
        clip_quads: 4 << 20,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(ChunkExtent::new([0, 0, 0], [1, 1, 1])))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(eye);
    gpu.set_far(3, [96.0, 192.0, 384.0, f32::MAX, f32::MAX, 1024.0]);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("outdoor clip records fit")
        .pending_chunks
        > 0
        || svet_render::debug::far_pending(&gpu) > 0
    {}
    let far = svet_render::debug::far_stats(&gpu).expect("far field set");
    assert_eq!(far.deferred_syncs, 0, "all outdoor clip chunks mirrored");
    assert_eq!(
        svet_render::debug::far_pending(&gpu),
        far.pending,
        "O(1) far_pending matches far_stats().pending"
    );

    let new_units = gpu.live_units();
    let bins = gpu.bin_stats();
    let k1 = bin_of(1);
    assert_eq!(
        u64::from(bins[k1].live),
        new_units,
        "every clip-record unit lives in bin_of(1) (64 B): {bins:?}"
    );
    for (k, b) in bins.iter().enumerate() {
        if k != k1 {
            assert_eq!(
                b.live, 0,
                "no clip record allocates in bin {k} ({} units)",
                b.units
            );
        }
    }
    assert_eq!(
        new_units, mixed_bricks,
        "only mixed-opacity bricks allocate 1 unit; solid multi-material ({solid_multi_bricks}) take 0"
    );
    let drop_pct = 100.0 * (1.0 - new_units as f64 / legacy_units as f64);
    println!(
        "outdoor clip-record pool units: legacy={legacy_units} ({} KiB) -> new={new_units} \
         ({} KiB), -{drop_pct:.1}% (mixed={mixed_bricks}, solid_multi={solid_multi_bricks})",
        legacy_units * UNIT_BYTES / 1024,
        new_units * UNIT_BYTES / 1024
    );
    assert!(
        new_units * 2 <= legacy_units,
        "expected >= 50% clip-record pool unit reduction: legacy={legacy_units}, new={new_units} (-{drop_pct:.1}%)"
    );
}

/// Two-layer terrain for Plan 0161 Phase 2: `GROUND` crust at `28..32` (2 level-1 cells thick,
/// so level-1 top faces are `GROUND` at `z = 32`) over `STONE` underground at `z < 28` (so any
/// exposed cross-section wall on an adjacent mirrored chunk reveals `STONE`).
struct TwoLayerGround {
    /// Optional single near chunk coordinate gated until `open` is set.
    withheld: Option<svet_world::ChunkCoord>,
    gate: std::sync::Mutex<bool>,
    wake: std::sync::Condvar,
    completed: std::sync::Mutex<usize>,
    done_wake: std::sync::Condvar,
}

impl TwoLayerGround {
    fn new(withheld: Option<svet_world::ChunkCoord>) -> Self {
        Self {
            withheld,
            gate: std::sync::Mutex::new(withheld.is_none()),
            wake: std::sync::Condvar::new(),
            completed: std::sync::Mutex::new(0),
            done_wake: std::sync::Condvar::new(),
        }
    }

    fn note_done(&self) {
        let mut n = self.completed.lock().expect("completed lock");
        *n += 1;
        self.done_wake.notify_all();
    }

    fn wait_completed(&self, target: usize) {
        let mut n = self.completed.lock().expect("completed lock");
        while *n < target {
            n = self.done_wake.wait(n).expect("completed lock");
        }
    }

    fn open(&self) {
        *self.gate.lock().expect("gate lock") = true;
        self.wake.notify_all();
    }

    fn material(z: i32) -> MaterialId {
        if z < 28 {
            STONE
        } else if z < 32 {
            GROUND
        } else {
            svet_world::AIR
        }
    }
}

impl svet_world::WorldSource for TwoLayerGround {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        if self.withheld == Some(coord) {
            let mut open = self.gate.lock().expect("gate lock");
            while !*open {
                open = self.wake.wait(open).expect("gate lock");
            }
        }
        let base = coord.min_voxel().0;
        for slot in 0..svet_world::layout::CHUNK_BRICKS {
            let b = svet_world::layout::brick_of_slot(slot);
            let z0 = base[2] + b[2] * 8;
            let brick = if z0 + 8 <= 28 {
                svet_world::layout::Brick::Uniform(STONE)
            } else if z0 >= 32 {
                svet_world::layout::Brick::Uniform(svet_world::AIR)
            } else {
                svet_world::layout::Brick::from_fn(|l| Self::material(z0 + l[2]))
            };
            out.set_brick(slot, brick);
        }
        self.note_done();
    }

    fn coarse_chunk(
        &self,
        at: ClipCoord,
        _rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> svet_world::lod::ClipFill {
        let lo = at.min_voxel();
        let span = at.span();
        if lo[2] >= 32 {
            self.note_done();
            return svet_world::lod::ClipFill::Uniform(svet_world::AIR);
        }
        if lo[2] + span <= 28 {
            self.note_done();
            return svet_world::lod::ClipFill::Uniform(STONE);
        }
        let e = at.cell_edge();
        for slot in 0..svet_world::layout::CHUNK_BRICKS {
            let b = svet_world::layout::brick_of_slot(slot);
            let z0 = lo[2] as i32 + b[2] * 8 * e;
            let brick = if z0 + 8 * e <= 28 {
                svet_world::layout::Brick::Uniform(STONE)
            } else if z0 >= 32 {
                svet_world::layout::Brick::Uniform(svet_world::AIR)
            } else {
                svet_world::layout::Brick::from_fn(|l| Self::material(z0 + l[2] * e))
            };
            out.set_brick(slot, brick);
        }
        self.note_done();
        svet_world::lod::ClipFill::Cells
    }
}

struct OpenGroundOnDrop(std::sync::Arc<TwoLayerGround>);

impl Drop for OpenGroundOnDrop {
    fn drop(&mut self) {
        self.0.open();
    }
}

struct ParentHoldTally {
    sky_holes: usize,
    stone_px: usize,
    expected_held: usize,
    held_l1_ground: usize,
    held_l0_ground: usize,
    held_l0_any: usize,
    neighbor_l0_ground: usize,
}

fn tally_parent_hold_frame(
    frame: &(Vec<[f32; 4]>, Vec<[u16; 4]>),
    camera: &Camera,
) -> ParentHoldTally {
    let mut out = ParentHoldTally {
        sky_holes: 0,
        stone_px: 0,
        expected_held: 0,
        held_l1_ground: 0,
        held_l0_ground: 0,
        held_l0_any: 0,
        neighbor_l0_ground: 0,
    };
    for (i, (p, r)) in frame.0.iter().zip(&frame.1).enumerate() {
        let hit = r[3] & 1 != 0;
        let dir = pixel_dir(camera, i);
        if dir.z < -1e-4 {
            let t = (32.0 - camera.position.z) / dir.z;
            if t > 0.0 && t <= 350.0 {
                let gx = camera.position.x + dir.x * t;
                let gy = camera.position.y + dir.y * t;
                if !hit {
                    out.sky_holes += 1;
                }
                if (65.0..=127.0).contains(&gx) && (1.0..=63.0).contains(&gy) {
                    out.expected_held += 1;
                }
            }
        }
        if !hit {
            continue;
        }
        if r[2] == STONE {
            out.stone_px += 1;
        }
        let level = (r[3] >> 7) & 7;
        let on_top = r[2] == GROUND && (p[2] - 32.0).abs() < 0.5;
        let in_held_xy = p[0] >= 65.0 && p[0] <= 127.0 && p[1] >= 1.0 && p[1] <= 63.0;
        let in_next_xy = p[0] >= 129.0 && p[0] <= 191.0 && p[1] >= 1.0 && p[1] <= 63.0;
        if in_held_xy {
            if level == 1 && on_top {
                out.held_l1_ground += 1;
            } else if level == 0 {
                out.held_l0_any += 1;
                if on_top {
                    out.held_l0_ground += 1;
                }
            }
        } else if in_next_xy && level == 0 && on_top {
            out.neighbor_l0_ground += 1;
        }
    }
    out
}

/// Plan 0161 Phase 2: withholding a near level-0 terrain chunk (`[1, 0, 0]`, `x in [64, 128)`)
/// strictly inside `switch_t[0]` (`320.0` voxels) while level 1 is mirrored renders continuous
/// level-1 `GROUND` across the gap with `0` sky-hole pixels and `0` internal `STONE`
/// cross-section pixels on the adjacent mirrored chunk `[2, 0, 0]`, and switches atomically to
/// level-0 voxels on the exact frame `[1, 0, 0]` mirrors.
#[test]
fn a_withheld_near_chunk_holds_level1_terrain_until_it_mirrors() {
    use std::sync::Arc;
    use svet_world::ChunkCoord;
    use svet_world::lod::ClipResidency;
    use svet_world::persist::PersistConfig;
    use svet_world::stream::{Residency, StreamConfig, Streamer};

    let Some((device, queue)) = software_device(192 << 20) else {
        return;
    };
    let held_chunk = ChunkCoord([1, 0, 0]);
    let eye = VoxelCoord([16, 32, 72]);
    let camera = Camera {
        position: Vec3::new(16.5, 32.5, 72.5),
        yaw: 0.0,
        pitch: -0.45,
        vfov: 60.0_f32.to_radians(),
    };
    let switch = [320.0, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1024.0];

    let source = Arc::new(TwoLayerGround::new(Some(held_chunk)));
    let (_, mut res) = World::new(&cave_table()).into_writer();
    let world = Arc::clone(res.world());
    let mut streamer = Streamer::new(
        source.clone(),
        StreamConfig {
            residency: Residency {
                r_full: 3,
                r_lod: 3,
                hysteresis: 1,
                clip: Some(ClipResidency {
                    levels: 1,
                    r_clip: 4,
                    r_clip_inner: None,
                    hysteresis: 1,
                    rule: MipRule::Half,
                }),
            },
            workers: 2,
            persist: PersistConfig::default(),
        },
    );
    // Declared after `streamer` so drop opens the gate before `Streamer::drop` joins workers.
    let _open = OpenGroundOnDrop(source.clone());
    streamer.update(&[eye]);
    let want_full = svet_world::stream::chunks_in_ball(3) as usize - 1;
    let want_clip = svet_world::stream::chunks_in_ball(4) as usize;

    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig {
            budget_bytes: 192 << 20,
            clip_window: 5,
            clip_records: 2048,
            clip_quads: 2 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(ChunkExtent::new(
                [-4, -4, -4],
                [5, 5, 5],
            )))
        },
    );
    gpu.set_focus(eye);
    gpu.set_far(1, switch);

    source.wait_completed(want_full + want_clip);
    let mut ready = false;
    for _ in 0..5000 {
        let ev = streamer.poll(&mut res);
        gpu.apply_events(&ev);
        gpu.set_focus(eye);
        svet_render::test_support::sync_now(&mut gpu, &world).expect("mirror fits");
        let st = streamer.stats();
        if st.resident_full >= want_full
            && st.resident_clip[0] >= want_clip
            && gpu.pending_chunks() == 0
            && svet_render::debug::far_pending(&gpu) == 0
        {
            ready = true;
            break;
        }
    }
    assert!(
        ready && !gpu.is_mirrored(held_chunk),
        "held chunk must remain unmirrored during hold frame"
    );
    assert!(
        gpu.is_mirrored(ChunkCoord([0, 0, 0]))
            && gpu.is_mirrored(ChunkCoord([2, 0, 0]))
            && svet_render::debug::clip_mirrored(&gpu, ClipCoord::new(1, [0, 0, 0])),
        "neighboring near chunks and covering level-1 clip chunk must be mirrored"
    );

    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);

    let read_frame = |frame: &Frame, gpu: &GpuWorld| {
        frame.render(gpu, &camera, &LightSettings::at_eye());
        (
            svet_render::debug::read_rgba32f(
                &device,
                &queue,
                svet_render::debug::hit_positions(frame),
            ),
            svet_render::debug::read_rgba16u(
                &device,
                &queue,
                svet_render::debug::hit_records(frame),
            ),
        )
    };

    // Frame 1: `held_chunk` is withheld while level 1 is mirrored.
    let held = tally_parent_hold_frame(&read_frame(&frame, &gpu), &camera);
    println!(
        "withheld [1,0,0]: sky_holes={}, stone={}, held_l1_ground={}/{}, held_l0={}, neighbor_l0_ground={}",
        held.sky_holes,
        held.stone_px,
        held.held_l1_ground,
        held.expected_held,
        held.held_l0_any,
        held.neighbor_l0_ground
    );
    assert_eq!(held.sky_holes, 0, "0 sky-hole pixels across withheld chunk");
    assert_eq!(held.stone_px, 0, "0 internal STONE cross-section pixels");
    assert!(held.expected_held > 500 && held.held_l1_ground == held.expected_held);
    assert_eq!(held.held_l0_any, 0);
    assert!(held.neighbor_l0_ground > 200);

    // Release `held_chunk` and mirror it on the very next sync.
    source.open();
    let ev = streamer.wait_idle(&mut res);
    gpu.apply_events(&ev);
    gpu.set_focus(eye);
    svet_render::test_support::sync_now(&mut gpu, &world).expect("mirror fits after release");
    assert!(gpu.is_mirrored(held_chunk));

    // Frame 2: atomic switch to level-0 voxels across `[1, 0, 0]`'s footprint.
    let landed = tally_parent_hold_frame(&read_frame(&frame, &gpu), &camera);
    println!(
        "mirrored [1,0,0]: sky={}, stone={}, held_l1={}, held_l0={}/{}",
        landed.sky_holes,
        landed.stone_px,
        landed.held_l1_ground,
        landed.held_l0_ground,
        landed.expected_held
    );
    assert_eq!(landed.sky_holes, 0);
    assert_eq!(landed.stone_px, 0);
    assert_eq!(landed.held_l1_ground, 0);
    assert_eq!(landed.held_l0_ground, held.expected_held);
}

/// Plan 0166 Phase 3: across `switch_t[1]` (Level 1 <-> Level 2 clip ring), `far_normal_read`,
/// `far_sky_horizon`, and `far_raster`'s world-space cell-hash dissolve transition smoothly with
/// zero abrupt normal snap or luminance step AND zero dual-discard sky pinholes (`0` misses across
/// 100% of interior `SLOPE` rays straddling `[220, 380)`).
#[test]
fn level_one_to_two_transition_is_smooth_across_switch_t1() {
    let slope = SLOPE;
    let eye_v = [0, 0, 100];
    let near = ChunkExtent::new([0, -1, 0], [1, 1, 2]);
    let world = World::generate(near, &slope, &cave_table());
    for level in 1..=3u8 {
        let span = 64i32 << level;
        let ry = (448 / span).max(2);
        let extent = ChunkExtent::new(
            [0, -ry, 0],
            [(640 / span).max(2) + 1, ry + 1, (256 / span).max(1) + 1],
        );
        world.generate_clip(level, extent, MipRule::Half, &slope, 4);
    }

    let place = Place {
        focus: VoxelCoord(eye_v),
        levels: 3,
        clip_window: 5,
        clip_records: 1024,
        budget: 128 << 20,
    };
    let switch = [64.0, 320.0, 768.0, f32::MAX, f32::MAX, 1536.0];
    let Some(mut rig) = rig_at(&world, true, &place, switch) else {
        return;
    };
    // Enable default dissolve seam (`band = 128`, `ramp = 128`) so L1->L2 dissolves across
    // `[switch[1] - 64, switch[1])` (`0.25 * (320 - 64) = 64`).
    svet_render::debug::set_far_seam(&mut rig.frame, 128.0, 128.0);
    sun::set_sun(&mut rig, 35.0);
    let cam = flythrough::camera_looking_at([0.5, 0.5, 100.0], [360.0, 0.5, 90.0]);
    rig.frame.reset_history();
    rig.frame
        .render_once(&rig.gpu, &cam, &LightSettings::default());

    let pos = svet_render::debug::read_rgba32f(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_positions(&rig.frame),
    );
    let info = svet_render::debug::read_rgba16u(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_records(&rig.frame),
    );
    let rgba = svet_render::debug::read_rgba8(&rig.device, &rig.queue, rig.frame.target());
    let luma = luminance(&rgba);

    // Every analytical pixel ray hitting `SLOPE` (`4 z = x`) in `[220, 380)` lies strictly inside
    // the mirrored clip extent (`x in [0, 768)`, `|y| < 320 < 384`, `z in [0, 256)`) and must hit
    // with zero dual-discard sky pinholes.
    let o = cam.position;
    let (mut slope_rays, mut slope_misses) = (0usize, 0usize);
    let (mut inner_l, mut inner_n, mut inner_norm) = (0.0, 0usize, [0.0f64; 3]);
    let (mut outer_l, mut outer_n, mut outer_norm) = (0.0, 0usize, [0.0f64; 3]);
    let (mut band_l1, mut band_l2) = (0usize, 0usize);
    for (idx, (p, r)) in pos.iter().zip(&info).enumerate() {
        let d = pixel_dir(&cam, idx);
        let denom = 4.0 * d.z - d.x;
        let hit = r[3] & 1 != 0;
        if denom < -1e-4 {
            let t_plane = (o.x - 4.0 * o.z) / denom;
            let meet_y = o.y + d.y * t_plane;
            if (220.0..380.0).contains(&t_plane) && meet_y.abs() < 320.0 {
                slope_rays += 1;
                if !hit {
                    slope_misses += 1;
                } else {
                    let off = (p[2] - p[0] / 4.0).abs();
                    assert!(
                        off <= 4.0 + 1e-3,
                        "pixel {idx}: hit {p:?} strayed {off} voxels off 4z = x slope"
                    );
                }
            }
        }
        if !hit {
            continue;
        }
        let level = (r[3] >> 7) & 7;
        let t = p[3];
        let n = svet_render::test_support::octa16_normal(r[0], r[1]);
        if (220.0..256.0).contains(&t) && level == 1 {
            inner_l += luma[idx];
            inner_n += 1;
            for c in 0..3 {
                inner_norm[c] += f64::from(n[c]);
            }
        } else if (260.0..318.0).contains(&t) {
            if level == 1 {
                band_l1 += 1;
            } else if level == 2 {
                band_l2 += 1;
            }
        } else if (322.0..380.0).contains(&t) && level == 2 {
            outer_l += luma[idx];
            outer_n += 1;
            for c in 0..3 {
                outer_norm[c] += f64::from(n[c]);
            }
        }
    }
    assert!(
        slope_rays > 1000,
        "expected > 1000 interior SLOPE rays in [220, 380), got {slope_rays}"
    );
    assert_eq!(
        slope_misses, 0,
        "expected 0 misses across {slope_rays} interior SLOPE rays in [220, 380), got {slope_misses} pinholes"
    );
    assert!(
        inner_n > 100 && outer_n > 100,
        "expected both Level-1 ({inner_n}) and Level-2 ({outer_n}) slope hits across switch_t[1]"
    );
    assert!(
        band_l1 > 20 && band_l2 > 20,
        "expected world-space cell-hash dissolve inside [260, 318): l1={band_l1}, l2={band_l2}"
    );
    let inner_mean = inner_l / inner_n as f64;
    let outer_mean = outer_l / outer_n as f64;
    let luma_rel = (inner_mean - outer_mean).abs() / inner_mean.max(outer_mean).max(1.0);
    let unit = |v: [f64; 3]| {
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
        [v[0] / len, v[1] / len, v[2] / len]
    };
    let n1 = unit(inner_norm);
    let n2 = unit(outer_norm);
    let ndot = (n1[0] * n2[0] + n1[1] * n2[1] + n1[2] * n2[2]).clamp(-1.0, 1.0);
    let angle_deg = ndot.acos().to_degrees();
    println!(
        "L1<->L2 across switch_t[1]=320: slope_rays={slope_rays} (misses={slope_misses}), \
         inner(L1) luma={inner_mean:.2} (n={inner_n}), outer(L2) luma={outer_mean:.2} (n={outer_n}), \
         rel={:.1}%, band(L1={band_l1}, L2={band_l2}), mean normal angle={angle_deg:.2} deg",
        luma_rel * 100.0
    );
    assert!(
        angle_deg < 8.0,
        "mean normal jumped {angle_deg:.2} deg across switch_t[1] (n1={n1:.3?}, n2={n2:.3?})"
    );
    assert!(
        luma_rel < 0.12,
        "luminance stepped {:.1}% across switch_t[1] ({inner_mean:.2} -> {outer_mean:.2})",
        luma_rel * 100.0
    );
}

/// Plan 0204 Phase 2 (ADR-0143): multi-level far clipmap scroll + sun-sweep updates under
/// `sync_budget_time` and `sync_budget_bytes` keep `far_pending() == far_stats().pending`,
/// advance all three level windows cleanly, and drain to the exact same mirrored clip state
/// as an unbudgeted control mirror.
#[test]
fn budgeted_far_scroll_and_sun_step_bounds_per_sync_work() {
    use std::time::Duration;
    use svet_runtime::streaming::key_light_sweep;
    use svet_world::StreamEvents;
    use svet_world::stream::StreamView;

    let Some((device, queue)) = software_device(128 << 20) else {
        return;
    };
    let source = PlaneBoxSource::new(GROUND)
        .with_box([128, -256, 0], [1600, 256, 160], GROUND)
        .with_box([256, -128, 0], [1400, 128, 220], STONE);
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &source,
        &cave_table(),
    );
    for level in 1..=3u8 {
        world.generate_clip(
            level,
            ChunkExtent::new([-6, -6, -2], [12, 7, 3]),
            MipRule::Half,
            &source,
            4,
        );
    }

    let switch = [192.0, 512.0, 1024.0, f32::MAX, f32::MAX, 2048.0];
    let make_gpu = |budget_time: Option<Duration>, budget_bytes: u64| {
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                budget_bytes: 128 << 20,
                sync_budget_bytes: budget_bytes,
                sync_budget_time: budget_time,
                clip_window: 5,
                clip_records: 2048,
                clip_quads: 2 << 20,
                ..GpuWorldConfig::new(MirrorWindow::Follow { side: 1 })
            },
        );
        gpu.set_focus(VoxelCoord([32, 32, 64]));
        gpu.set_far(3, switch);
        gpu
    };

    let mut budgeted = make_gpu(Some(Duration::from_millis(6)), 256 << 10);
    let base_view = StreamView::new([16384, 0, 0], 8192);
    for step in 0..16i32 {
        let focus = VoxelCoord([32 + step * 128, 32, 64]);
        let el = (15.0 + step as f32 * 2.5).to_radians();
        let az = (180.0 + step as f32 * 5.0).to_radians();
        let toward = [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()];
        let view = key_light_sweep(base_view, Some(toward), 220.0, 2048.0);
        budgeted.apply_events(&StreamEvents {
            view: Some(view),
            clip_ball: Some(5),
            ..StreamEvents::default()
        });
        budgeted.set_focus(focus);
        svet_render::test_support::sync_now(&mut budgeted, &world).expect("budgeted sync fits");
        let st = svet_render::debug::far_stats(&budgeted).expect("far set");
        assert_eq!(
            budgeted.far_pending(),
            st.pending,
            "step {step}: O(1) far_pending matches far_stats().pending"
        );
    }

    // Drain budgeted mirror at the final focus.
    let final_focus = VoxelCoord([32 + 15 * 128, 32, 64]);
    let mut drain_syncs = 0usize;
    while budgeted.far_pending() > 0 {
        svet_render::test_support::sync_now(&mut budgeted, &world).expect("drain sync fits");
        drain_syncs += 1;
        assert!(drain_syncs < 512, "budgeted far field failed to drain");
    }
    let st_b = svet_render::debug::far_stats(&budgeted).expect("far set");
    assert!(
        st_b.moves[0] > 0 && st_b.moves[1] > 0 && st_b.moves[2] > 0,
        "all 3 clip levels scrolled: {:?}",
        st_b.moves
    );

    // Compare settled cell/solid/air counts against a fresh unbudgeted mirror at final_focus.
    let mut oracle = make_gpu(None, u64::MAX);
    oracle.apply_events(&StreamEvents {
        clip_ball: Some(5),
        ..StreamEvents::default()
    });
    oracle.set_focus(final_focus);
    loop {
        svet_render::test_support::sync_now(&mut oracle, &world).expect("oracle sync fits");
        if oracle.far_pending() == 0 {
            break;
        }
    }
    let st_o = svet_render::debug::far_stats(&oracle).expect("oracle far set");
    assert_eq!(st_b.cells, st_o.cells, "settled cells match oracle");
    assert_eq!(st_b.solid, st_o.solid, "settled solid match oracle");
    assert_eq!(st_b.air, st_o.air, "settled air match oracle");
    assert_eq!(st_b.quads, st_o.quads, "settled quads match oracle");
}

mod reading {
    use super::*;
    use std::collections::HashMap;
    use std::time::Duration;
    use svet_render::bake::ChunkWork;
    use svet_runtime::streaming::key_light_sweep;
    use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
    use svet_world::lod::ClipFill;
    use svet_world::stream::{ChunkPrep as _, StreamView};
    use svet_world::{ChunkCoord, StreamEvents, WorldSource};

    /// Multi-height terraced terrain whose `Cells` clip chunks have realistic surface quad
    /// counts (~400–1,200 quads/chunk) so `upload_queue` hits `sync_budget_bytes` cleanly
    /// instead of uploading hundreds of 1-quad planes.
    struct TerracedHills;

    impl WorldSource for TerracedHills {
        fn chunk(&self, _coord: ChunkCoord, _out: &mut Chunk) {}

        fn coarse_chunk(&self, at: ClipCoord, _rule: MipRule, out: &mut Chunk) -> ClipFill {
            let lo = at.min_voxel();
            if lo[2] >= 512 {
                return ClipFill::Uniform(svet_world::AIR);
            }
            if lo[2] + at.span() <= -64 {
                return ClipFill::Uniform(GROUND);
            }
            let e = at.cell_edge();
            let mut any_solid = false;
            let mut any_air = false;
            for slot in 0..CHUNK_BRICKS {
                let b = brick_of_slot(slot);
                let bmin = [0, 1, 2].map(|k| lo[k] as i32 + b[k] * 8 * e);
                let bx = bmin[0] >> 5;
                let by = bmin[1] >> 5;
                let h = (bx.wrapping_mul(37) ^ by.wrapping_mul(59)).rem_euclid(11) * 32;
                let brick = if bmin[2] + 8 * e <= h {
                    any_solid = true;
                    Brick::Uniform(GROUND)
                } else if bmin[2] >= h + 8 * e {
                    any_air = true;
                    Brick::Uniform(svet_world::AIR)
                } else {
                    any_solid = true;
                    any_air = true;
                    Brick::from_fn(|l| {
                        let vx = bmin[0] + l[0] * e;
                        let vy = bmin[1] + l[1] * e;
                        let vz = bmin[2] + l[2] * e;
                        let ridge = (((vx / e) ^ (vy / e)) & 7) * e;
                        if vz < h + ridge {
                            if ((vx + vy) & 64) == 0 { GROUND } else { STONE }
                        } else {
                            svet_world::AIR
                        }
                    })
                };
                out.set_brick(slot, brick);
            }
            if !any_solid {
                ClipFill::Uniform(svet_world::AIR)
            } else if !any_air {
                ClipFill::Uniform(GROUND)
            } else {
                ClipFill::Cells
            }
        }
    }

    /// Plan 0204 Phase 2 ABBA reading: 120 frames of 3-level `clip_window = 22` (`W = 45`)
    /// clipmap scrolling + sun-sweep stepping under `sync_budget_bytes = 512 KiB` and
    /// `sync_budget_time = 2 ms`, with realistic multi-height terrain and worker-prepared
    /// `ClipMesh`es (`ChunkWork::prepare_clip`, fed per frame as the window scrolls just like
    /// `Streamer::poll`). With an empty 1x1x1 near window, `GpuWorld::sync` measures
    /// `mirror sync: far` directly (`p50`, `p95`, `p99`, `max` in microseconds).
    #[test]
    #[ignore = "Plan 0204 Phase 2 ABBA far-scroll + sun-step reading; run under perf-lock.sh exclusive"]
    fn far_scroll_and_sun_step_abba_reading() {
        let (device, queue) =
            svet_render::headless_device(svet_render::DevicePreference::HighPerformance)
                .expect("hardware adapter required for Phase 2 ABBA reading");
        let table = cave_table();
        let source = TerracedHills;
        let world = World::new(&table);
        world.generate_clip(
            1,
            ChunkExtent::new([-24, -22, -4], [86, 23, 5]),
            MipRule::Half,
            &source,
            4,
        );
        world.generate_clip(
            2,
            ChunkExtent::new([-24, -22, -4], [56, 23, 5]),
            MipRule::Half,
            &source,
            4,
        );
        world.generate_clip(
            3,
            ChunkExtent::new([-24, -22, -4], [40, 23, 5]),
            MipRule::Half,
            &source,
            4,
        );

        let prep = ChunkWork::new(&table);
        let mut by_lx: HashMap<(u8, i32), Vec<(ClipCoord, svet_world::stream::Prepared)>> =
            HashMap::new();
        for at in world.clip_coords() {
            if let Some(chunk) = world.clip(at)
                && let Some(p) = prep.prepare_clip(at, &chunk)
            {
                by_lx
                    .entry((at.level, at.chunk.0[0]))
                    .or_default()
                    .push((at, p));
            }
        }

        let switch = [192.0, 768.0, 1536.0, f32::MAX, f32::MAX, 4096.0];
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig {
                budget_bytes: 256 << 20,
                sync_budget_bytes: 512 << 10,
                sync_budget_time: Some(Duration::from_millis(2)),
                clip_window: 22,
                clip_records: 8192,
                clip_quads: 4 << 20,
                record_chunks: Some(128),
                ..GpuWorldConfig::new(MirrorWindow::Follow { side: 1 })
            },
        );
        let base_view = StreamView::new([16384, 0, 0], 8192);
        let mut init_prep = Vec::new();
        for level in 1..=3u8 {
            for x in -22..=22 {
                if let Some(v) = by_lx.get(&(level, x)) {
                    init_prep.extend(v.iter().cloned());
                }
            }
        }
        gpu.apply_events(&StreamEvents {
            clip_prepared: init_prep,
            view: Some(key_light_sweep(
                base_view,
                Some([-0.7, 0.2, 0.68]),
                260.0,
                4096.0,
            )),
            clip_ball: Some(22),
            ..StreamEvents::default()
        });
        gpu.set_focus(VoxelCoord([32, 32, 64]));
        gpu.set_far(3, switch);

        for _ in 0..4 {
            let mut enc = device.create_command_encoder(&Default::default());
            gpu.sync(&world, &mut enc).expect("warmup sync fits");
            queue.submit([enc.finish()]);
        }

        const FRAMES: usize = 120;
        let mut far_us = Vec::with_capacity(FRAMES);
        let mut last_x = [0i32; 3];
        for frame in 0..FRAMES {
            let focus_chunk_x = frame as i32 + 1;
            let focus = VoxelCoord([32 + focus_chunk_x * 64, 32, 64]);
            let mut step_prep = Vec::new();
            for (l, prev_x) in last_x.iter_mut().enumerate() {
                let cx = focus_chunk_x.div_euclid(1 << (l + 1));
                if cx != *prev_x {
                    for x in (*prev_x + 23)..=(cx + 22) {
                        if let Some(v) = by_lx.get(&(l as u8 + 1, x)) {
                            step_prep.extend(v.iter().cloned());
                        }
                    }
                    *prev_x = cx;
                }
            }
            let step_idx = (frame / 6) as f32;
            let el = (12.0 + step_idx * 3.0).to_radians();
            let az = (160.0 + step_idx * 10.0).to_radians();
            let toward = [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()];
            let view = key_light_sweep(base_view, Some(toward), 260.0, 4096.0);
            gpu.apply_events(&StreamEvents {
                clip_prepared: step_prep,
                view: Some(view),
                clip_ball: Some(22),
                ..StreamEvents::default()
            });
            gpu.set_focus(focus);

            let mut enc = device.create_command_encoder(&Default::default());
            let sync_st = gpu.sync(&world, &mut enc).expect("flight sync fits");
            queue.submit([enc.finish()]);
            far_us.push(sync_st.far_us as f64);
        }

        far_us.sort_by(|a, b| a.total_cmp(b));
        let pct = |p: usize| far_us[(far_us.len() * p / 100).min(far_us.len() - 1)];
        let mean = far_us.iter().sum::<f64>() / far_us.len() as f64;
        let st = svet_render::debug::far_stats(&gpu).expect("far set");
        println!(
            "FAR_ABBA frames={FRAMES} p50_us={:.1} p95_us={:.1} p99_us={:.1} max_us={:.1} mean_us={:.1} uploaded={} worker_meshes={} meshed={} moves={:?} pending={}",
            pct(50),
            pct(95),
            pct(99),
            far_us[far_us.len() - 1],
            mean,
            st.uploaded,
            st.worker_meshes,
            st.meshed,
            st.moves,
            st.pending,
        );
    }
}

/// Plan 0201 Phase 1: a 5-level `PlaneBoxSource` world renders finite (`0` `NaN`/`Inf`) hits
/// across all 5 `FLAG_FAR_LEVELS` tint bands out to `far_limit`, while `Profile::Portable`
/// continues drawing 2 levels.
#[test]
fn five_levels_tint_bands_and_portable_two_levels() {
    assert_eq!(
        svet_runtime::far::far_levels(svet_render::Profile::Portable),
        2,
        "Portable keeps 2 clip levels"
    );
    assert_eq!(
        svet_runtime::far::far_levels(svet_render::Profile::Floor),
        5,
        "Floor uses 5 clip levels"
    );

    let source = PlaneBoxSource::new(GROUND);
    let world = World::generate(
        ChunkExtent::new([-2, -3, -1], [4, 3, 1]),
        &source,
        &cave_table(),
    );
    for level in 1..=svet_world::lod::CLIP_LEVELS {
        world.generate_clip(
            level,
            ChunkExtent::new([-1, -3, -1], [4, 3, 1]),
            MipRule::Half,
            &source,
            4,
        );
    }

    let eye = [0.5, 0.5, 160.5];
    let cam = svet_render::Camera {
        pitch: -0.35,
        ..camera_looking_x(eye)
    };
    let switch = [240.0, 460.0, 920.0, 1850.0, 3700.0, 7200.0];
    let Some((device, queue)) = software_device(128 << 20) else {
        return;
    };
    let cfg = GpuWorldConfig {
        budget_bytes: 128 << 20,
        clip_window: 4,
        clip_records: 256,
        clip_quads: 1 << 18,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(eye.map(|v| v as i32)));
    gpu.set_far(5, switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("5-level mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}
    let mut frame = Frame::new(&device, &queue, 160, 90);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
    svet_render::debug::set_far_levels_view(&mut frame, true);
    frame.reset_history();
    frame.render(&gpu, &cam, &LightSettings::at_eye());

    let pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    let mut by_level = [0usize; 6];
    let mut rgb_sum = [[0u64; 3]; 6];
    for (i, (p, r)) in pos.iter().zip(&info).enumerate() {
        assert!(
            p.iter().all(|v| v.is_finite()),
            "pixel {i}: non-finite hit_pos {p:?}"
        );
        if r[3] & 1 == 0 {
            continue;
        }
        let level = usize::from((r[3] >> 7) & 7);
        assert!(level <= 5, "pixel {i}: invalid level {level}");
        assert!(
            p[3] <= switch[5] + 64.0,
            "pixel {i}: hit t={} past far_limit={}",
            p[3],
            switch[5]
        );
        by_level[level] += 1;
        let px = &rgba[i * 4..i * 4 + 3];
        for c in 0..3 {
            rgb_sum[level][c] += u64::from(px[c]);
        }
    }
    println!("5-level hits by level: {by_level:?}");
    for level in 0..=5 {
        assert!(
            by_level[level] >= 25,
            "expected >= 25 hits at L{level}, got {by_level:?}"
        );
    }
    // Check FLAG_FAR_LEVELS tint signatures: L1 red, L2 green, L3 blue, L4 yellow, L5 magenta.
    let mean = |l: usize| -> [f64; 3] {
        let n = by_level[l] as f64;
        [
            rgb_sum[l][0] as f64 / n,
            rgb_sum[l][1] as f64 / n,
            rgb_sum[l][2] as f64 / n,
        ]
    };
    let [r1, g1, b1] = mean(1);
    let [r2, g2, b2] = mean(2);
    let [r3, g3, b3] = mean(3);
    let [r4, g4, b4] = mean(4);
    let [r5, g5, b5] = mean(5);
    println!(
        "FLAG_FAR_LEVELS mean RGB: L1=({r1:.1},{g1:.1},{b1:.1}) L2=({r2:.1},{g2:.1},{b2:.1}) L3=({r3:.1},{g3:.1},{b3:.1}) L4=({r4:.1},{g4:.1},{b4:.1}) L5=({r5:.1},{g5:.1},{b5:.1})"
    );
    assert!(r1 > g1 + 5.0 && r1 > b1 + 5.0, "L1 red tint");
    assert!(g2 > r2 + 5.0 && g2 > b2 + 5.0, "L2 green tint");
    assert!(b3 > r3 + 5.0 && b3 > g3 + 5.0, "L3 blue tint");
    assert!(r4 > b4 + 5.0 && g4 > b4 + 5.0, "L4 yellow tint");
    assert!(r5 > g5 + 5.0 && b5 > g5 + 5.0, "L5 magenta tint");

    // Profile::Portable draws 2 levels only (reusing the same device/frame).
    let p_levels = svet_runtime::far::far_levels(svet_render::Profile::Portable);
    let p_switch = [240.0, 460.0, f32::MAX, f32::MAX, f32::MAX, 920.0];
    gpu.set_far(p_levels, p_switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("portable mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}
    frame.set_far_field(true, p_switch);
    frame.reset_history();
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let p_pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let p_info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let mut p_by_level = [0usize; 6];
    for (i, (p, r)) in p_pos.iter().zip(&p_info).enumerate() {
        assert!(
            p.iter().all(|v| v.is_finite()),
            "portable pixel {i}: non-finite {p:?}"
        );
        if r[3] & 1 != 0 {
            p_by_level[usize::from((r[3] >> 7) & 7)] += 1;
        }
    }
    println!("Portable 2-level hits by level: {p_by_level:?}");
    assert!(p_by_level[0] >= 25 && p_by_level[1] >= 25 && p_by_level[2] >= 25);
    assert_eq!(&p_by_level[3..], &[0, 0, 0], "Portable draws only 2 levels");
}

/// Plan 0201 Phase 2: `MeshPool` holds `0` live draws for `L5` chunks whose nearest point
/// exceeds `far_limit`, releases a level-`k` chunk's quads once every covering level-`(k-1)`
/// (or level-`0` near) chunk is mirrored, restores the parent draw with `0` sky holes if a
/// finer chunk evicts, and keeps reserved 5-level far VRAM `<= 680 MB` (`<= 0.72 GB`).
#[test]
fn mesh_pool_evicts_past_far_limit_and_covered_chunks_with_zero_sky_holes() {
    let source = PlaneBoxSource::new(GROUND);
    // Near world covers `[0..2, 0..2, -2..2)` (`2x2x2` children of L1 `(0, 0, -1)` and `(0, 0, 0)`).
    let world = World::generate(
        ChunkExtent::new([0, 0, -2], [2, 2, 2]),
        &source,
        &cave_table(),
    );
    // Generate L5 chunks strictly past `far_limit = 12_000`: x = 6 starts at 12,288 > 12,000 + 64,
    // plus air `L5 (0, 0, 0)` at the camera origin so `far_haze_walk` sees the coarsest level
    // present around the eye without adding any L5 quads.
    world.generate_clip(
        5,
        ChunkExtent::new([6, 0, -1], [8, 1, 1]),
        MipRule::Half,
        &source,
        4,
    );
    world.generate_clip(
        5,
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        MipRule::Half,
        &source,
        4,
    );
    // Generate L2 `(0, 0, -1)` (covered footprint `[0..256, 0..256, -256..0]`) plus air above it
    // so its top face is exposed (`uniform_drawn == true`).
    world.generate_clip(
        2,
        ChunkExtent::new([0, 0, -1], [1, 1, 1]),
        MipRule::Half,
        &source,
        4,
    );

    let switch = [640.0, 1400.0, 2800.0, 5600.0, 11200.0, 12000.0];
    let Some((device, queue)) = software_device(128 << 20) else {
        return;
    };
    let cfg = GpuWorldConfig {
        budget_bytes: 128 << 20,
        clip_window: 8,
        clip_records: 256,
        clip_quads: 1 << 18,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([32, 32, 32]));
    gpu.set_far(5, switch);
    let drain = |g: &mut GpuWorld, w: &World| {
        while svet_render::test_support::sync_now(g, w)
            .expect("mirror fits")
            .pending_chunks
            > 0
            || svet_render::debug::far_stats(g).is_some_and(|s| s.pending > 0)
        {}
    };
    drain(&mut gpu, &world);

    // 1. L5 chunks strictly past far_limit are held in chunk_table but take 0 MeshPool quads;
    //    L2 `(0, 0, -1)` holds live quads while its L1 children are absent.
    let s1 = svet_render::debug::far_stats(&gpu).expect("far stats");
    assert!(s1.solid[4] >= 2, "past-limit L5 solid chunks held: {s1:?}");
    assert_eq!(
        s1.quads[4], 0,
        "L5 chunks strictly past far_limit must hold 0 live draws: {s1:?}"
    );
    assert!(
        s1.quads[1] > 0,
        "uncovered L2 chunk must hold live draws: {s1:?}"
    );

    // 2. Load all 8 covering L1 children (`[0..2, 0..2, -2..0]`, plus air `[0..2, 0..2, 0..1]`):
    //    L2 `(0, 0, -1)` becomes fully covered -> releases its MeshPool quads (`quads[1] == 0`);
    //    L1 `(0, 0, -1)` is covered by 8 mirrored L0 near chunks -> releases its own quads while
    //    the 3 outer L1 solid chunks (`(1,0,-1)`, `(0,1,-1)`, `(1,1,-1)`) keep theirs (18 quads).
    world.generate_clip(
        1,
        ChunkExtent::new([0, 0, -2], [2, 2, 1]),
        MipRule::Half,
        &source,
        4,
    );
    let mut loaded = Vec::new();
    for z in -2..1 {
        for y in 0..2 {
            for x in 0..2 {
                loaded.push(ClipCoord::new(1, [x, y, z]));
            }
        }
    }
    gpu.apply_events(&svet_world::stream::StreamEvents {
        clip_loaded: loaded,
        ..Default::default()
    });
    drain(&mut gpu, &world);
    let s2 = svet_render::debug::far_stats(&gpu).expect("far stats");
    assert_eq!(
        s2.quads[1], 0,
        "fully covered L2 chunk must release its MeshPool quads: {s2:?}"
    );
    // 4 solid L1 chunks at z=-1 have 6 quads each = 24; `(0, 0, -1)` is covered by 8 mirrored
    // L0 near chunks, so only the 3 uncovered L1 solid chunks remain drawn (18 quads).
    assert_eq!(
        s2.quads[0], 18,
        "covered L1 `(0,0,-1)` must release its 6 quads leaving 18 live L1 quads: {s2:?}"
    );

    // 3. Evict/hold back one covering L1 child `(1, 1, -1)` (`[128..256, 128..256, -128..0]`):
    //    L2 `(0, 0, -1)` immediately re-allocates its draw before flush and renders 0 sky holes!
    //    (Note: `hold_clip(..., true)` keeps the held child in `pending`, so sync once.)
    let held_child = ClipCoord::new(1, [1, 1, -1]);
    svet_render::debug::hold_clip(&mut gpu, held_child, true);
    svet_render::test_support::sync_now(&mut gpu, &world).expect("mirror fits");
    let s3 = svet_render::debug::far_stats(&gpu).expect("far stats");
    assert!(
        s3.quads[1] > 0,
        "parent L2 chunk must restore its MeshPool draw when L1 child evicts: {s3:?}"
    );

    let mut frame = Frame::new(&device, &queue, 160, 90);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
    let mut cam = flythrough::camera_looking_at([184.0, 184.0, 24.0], [196.0, 196.0, 0.0]);
    cam.vfov = 45.0_f32.to_radians();
    frame.reset_history();
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let mut holes = 0usize;
    let mut l2_hits = 0usize;
    for (p, r) in pos.iter().zip(&info) {
        if r[3] & 1 == 0 {
            holes += 1;
            continue;
        }
        assert!(p[2].abs() < 1e-2, "ground hit z={} off plane", p[2]);
        if ((r[3] >> 7) & 7) == 2 {
            l2_hits += 1;
        }
    }
    println!("uncovered L1 child fallback: l2_hits={l2_hits}, holes={holes}");
    assert_eq!(holes, 0, "0 sky holes when finer L1 child evicts");
    assert!(
        l2_hits >= 1000,
        "restored L2 parent must cover the evicted L1 child footprint, got {l2_hits}"
    );

    // 4. Release the L1 child -> L2 releases its quads again.
    svet_render::debug::hold_clip(&mut gpu, held_child, false);
    drain(&mut gpu, &world);
    let s4 = svet_render::debug::far_stats(&gpu).expect("far stats");
    assert_eq!(
        s4.quads[1], 0,
        "re-covered L2 chunk must release its MeshPool quads again: {s4:?}"
    );
    assert_five_level_far_vram_under_680mb();
}

/// Asserts that 5-level reserved far VRAM at `Profile::Floor` stays `<= 680 MB` (`<= 0.72 GB`).
fn assert_five_level_far_vram_under_680mb() {
    let floor_cfg = svet_runtime::far::far_mirror_config(
        GpuWorldConfig::default(),
        svet_render::Profile::Floor,
    );
    assert_eq!(floor_cfg.clip_quads, 60_000_000);
    assert_eq!(floor_cfg.clip_window, 23);
    let w = (2 * floor_cfg.clip_window + 1) as u64;
    let side = w * 32;
    let levels = u64::from(svet_world::lod::CLIP_LEVELS);
    let level_col_bytes = (side * side * 4 * 4 / 3) * levels;
    let level_store_bytes = (side * side * levels + (side / 2).pow(2) + (side / 4).pow(2)) * 8;
    let table_bytes = (levels * w.pow(3) + levels * w.pow(2)) * 4;
    let chunks_bytes = levels * w.pow(3) * 16;
    let pool_bytes = u64::from(floor_cfg.clip_quads) * 8;
    let reserved_far =
        level_col_bytes + level_store_bytes + table_bytes + chunks_bytes + pool_bytes;
    println!(
        "5-level reserved far VRAM: {:.1} MB (cap 680.0 MB <= 720.0 MB)",
        reserved_far as f64 / 1_000_000.0
    );
    assert!(
        reserved_far <= 680_000_000,
        "reserved far VRAM {reserved_far} B exceeds 680 MB"
    );
}
