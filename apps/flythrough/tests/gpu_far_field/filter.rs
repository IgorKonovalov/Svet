//! What the spatial filter takes at full resolution (Plan 0136 Phase 2, ADR-0113): a pixel with
//! no traced sample this frame passes around the filter and is no tap, near and far; and the
//! lamp's traced light is still filtered; and the composite's light is its own texel's (Phase 5).

use super::*;
use svet_render::settings::{LightHooks, Lighting};

/// The size the rigs here render at: the smaller arm of the far tests.
const SIZE: [u32; 2] = [160, 90];

/// The frames each arm renders before it is read.
const FRAMES: usize = 6;

/// One frame's readback at full resolution: the composite's bytes, the hit positions and
/// records, the light pass's visibility samples, the moments and the filtered irradiance.
struct Read {
    rgba: Vec<u8>,
    pos: Vec<[f32; 4]>,
    info: Vec<[u16; 4]>,
    vis: Vec<u8>,
    moments: Vec<[f32; 4]>,
    filtered: Vec<[f32; 4]>,
}

impl Read {
    fn of(rig: &FarRig, frame: &Frame) -> Self {
        use svet_render::debug::{
            filtered, hit_positions, hit_records, moments, read_rgba8, read_rgba16f, read_rgba16u,
            read_rgba32f, visibility_samples,
        };
        let (d, q) = (&rig.device, &rig.queue);
        Self {
            rgba: read_rgba8(d, q, frame.target()),
            pos: read_rgba32f(d, q, hit_positions(frame)),
            info: read_rgba16u(d, q, hit_records(frame)),
            vis: read_rgba8(d, q, visibility_samples(frame)),
            moments: read_rgba16f(d, q, moments(frame)),
            filtered: read_rgba16f(d, q, filtered(frame)),
        }
    }

    fn hit(&self, i: usize) -> bool {
        self.pos[i][3] < 1.0e30 && self.info[i][3] & 1 != 0
    }

    /// Whether pixel `i`'s hit is a far record past level 1's start (no store read).
    fn far(&self, i: usize) -> bool {
        self.hit(i) && (self.info[i][3] >> 7) & 3 >= 1 && self.pos[i][3] >= SWITCH_1
    }

    /// Whether pixel `i` cast a ray this frame, as the light pass's visibility samples say: the
    /// key light's shadow ray (b at 1) anywhere, or the sky rays (a at 1) at a hit inside level
    /// 1's start (a far record's sky rays feed the pair's long mean, which the composite reads as
    /// a stored value). The rigs here shade no list light and draw no emissive sample.
    fn traced(&self, i: usize) -> bool {
        let v = &self.vis[4 * i..4 * i + 4];
        v[2] == 255 || (v[3] == 255 && !self.far(i))
    }

    /// Whether the temporal pass marked pixel `i` as passing around the filter (the moments'
    /// w at 4 or more).
    fn passes(&self, i: usize) -> bool {
        self.moments[i][3] >= 3.5
    }

    fn rgb(&self, i: usize) -> [u8; 3] {
        [self.rgba[4 * i], self.rgba[4 * i + 1], self.rgba[4 * i + 2]]
    }
}

/// The camera of the slope rigs: at [`PASS_A`], looking +x, pitched 0.2 down.
fn slope_camera() -> svet_render::Camera {
    svet_render::Camera {
        pitch: -0.2,
        ..camera_looking_x(PASS_A)
    }
}

/// [`pass_frame`]'s frame over `rig` under `scene` with `hooks`, the sun term drained as the
/// loader's far stage drains it, with the filter `filter`, after [`FRAMES`] still frames from
/// [`slope_camera`].
fn slope_arm(
    rig: &mut FarRig,
    world: &World,
    scene: Scene,
    hooks: LightHooks,
    filter: bool,
) -> Read {
    let (mut frame, _) = pass_frame(rig, world, SIZE, 0.0, hooks, scene);
    frame.drain_sun_terms(&rig.gpu, PASS_A);
    let lighting = frame.lighting();
    frame.set_lighting(Lighting { filter, ..lighting });
    let camera = slope_camera();
    for _ in 0..FRAMES {
        frame.render_once(&rig.gpu, &camera, &LightSettings::default());
    }
    Read::of(rig, &frame)
}

/// Plan 0136 Phase 2, done-when 1: on the open slope at full resolution, every hit pixel with
/// no traced sample this frame (no key ray, no sky ray inside level 1's start), near and far,
/// has a composite bit-identical with `lighting.filter` on and off: its stored light passes
/// around the filter. The temporal pass marks exactly those pixels (the moments' w).
#[test]
fn stored_light_passes_around_the_filter() {
    let world = pass_world(SLOPE);
    let Some(mut rig) = far_rig(&world, true, 1) else {
        return;
    };
    let on = slope_arm(&mut rig, &world, Scene::Away, LightHooks::default(), true);
    let off = slope_arm(&mut rig, &world, Scene::Away, LightHooks::default(), false);
    let n = (SIZE[0] * SIZE[1]) as usize;
    let (mut near, mut far, mut differ, mut traced) = (0, 0, Vec::new(), 0);
    for i in (0..n).filter(|&i| on.hit(i)) {
        assert_eq!(
            on.traced(i),
            off.traced(i),
            "pixel {i}: the arms cast differently"
        );
        if on.traced(i) {
            traced += 1;
            continue;
        }
        if on.far(i) {
            far += 1;
        } else {
            near += 1;
        }
        if on.rgb(i) != off.rgb(i) {
            differ.push((i, on.rgb(i), off.rgb(i)));
        }
    }
    println!(
        "untraced hits: near {near}, far {far}; traced {traced}; differing {}",
        differ.len()
    );
    assert!(near >= 500, "{near} near pixels with no traced sample");
    assert!(far >= 500, "{far} far pixels with no traced sample");
    assert!(
        differ.is_empty(),
        "{} untraced pixels differ with the filter on and off (first: {:?})",
        differ.len(),
        differ.first()
    );
    let marked: Vec<usize> = (0..n)
        .filter(|&i| on.hit(i) && on.passes(i) == on.traced(i))
        .collect();
    assert!(
        marked.is_empty(),
        "{} hit pixels whose mark disagrees with their samples (first: {:?})",
        marked.len(),
        marked.first()
    );
}

/// The a-trous filter's reach at four iterations (strides 1, 2, 4, 8, two taps each way), in
/// pixels.
const REACH: i64 = 30;

/// Plan 0136 Phase 2, done-when 2: on the walled slope, a traced pixel beside the seam holds the
/// same filtered light, and the same composite, whether the far records around it are lit or
/// dark (the reading hook `far_lit` sets their key to the unshadowed cosine): a stored pixel is
/// no tap of the filter, nor of its variance. The store answers every near face's key and sky
/// here, so both arms cast the sky rays at every hit (the reading hook `sky_ray_always`): the
/// near pixels are traced, the far records' light stays stored.
#[test]
fn a_stored_pixel_is_no_tap() {
    let world = pass_world(Slope { wall: true });
    let Some(mut rig) = far_rig(&world, true, 1) else {
        return;
    };
    let traced = LightHooks {
        sky_ray_always: true,
        ..LightHooks::default()
    };
    let lit = LightHooks {
        far_lit: true,
        ..traced
    };
    let dark = slope_arm(&mut rig, &world, Scene::Walled, traced, true);
    let lit = slope_arm(&mut rig, &world, Scene::Walled, lit, true);
    let n = (SIZE[0] * SIZE[1]) as usize;
    let w = i64::from(SIZE[0]);
    // The far pixels the hook changes: stored light that differs between the arms.
    let changed: Vec<usize> = (0..n)
        .filter(|&i| dark.far(i) && dark.rgb(i) != lit.rgb(i))
        .collect();
    let beside = |i: usize| {
        let (x, y) = (i as i64 % w, i as i64 / w);
        changed.iter().any(|&j| {
            let (u, v) = (j as i64 % w, j as i64 / w);
            (u - x).abs() <= REACH && (v - y).abs() <= REACH
        })
    };
    let near: Vec<usize> = (0..n)
        .filter(|&i| dark.hit(i) && dark.traced(i) && !dark.far(i) && beside(i))
        .collect();
    let held: Vec<&usize> = near
        .iter()
        .filter(|&&i| {
            dark.filtered[i].map(f32::to_bits) != lit.filtered[i].map(f32::to_bits)
                || dark.rgb(i) != lit.rgb(i)
        })
        .collect();
    println!(
        "far pixels changed {}, traced near pixels beside them {}, of them differing {}",
        changed.len(),
        near.len(),
        held.len()
    );
    assert!(changed.len() >= 100, "{} far pixels changed", changed.len());
    assert!(near.len() >= 20, "{} traced pixels beside them", near.len());
    assert!(
        held.is_empty(),
        "{} traced pixels' light follows the far records' (first: {:?})",
        held.len(),
        held.first()
    );
}

/// One pixel's inputs to the composite's light, as bits: its hit, its filter target's texel,
/// and what a pixel around the filter adds from its own texels (the accumulations, the moments,
/// the visibility pair and samples).
type Own = ([u32; 4], [u16; 4], [[u32; 4]; 5], [u8; 4]);

/// [`slope_arm`]'s frame under FSR 2 (the jitter on, the filter on) on the walled slope with
/// `hooks`, after [`FRAMES`] still frames: per internal pixel, whether it is a hit, its
/// [`Own`] inputs and the composite's linear colour (FSR 2's input) as bits; and the internal
/// width.
fn jittered_arm(
    rig: &mut FarRig,
    world: &World,
    hooks: LightHooks,
) -> (Vec<(bool, Own, [u32; 4])>, usize) {
    use svet_render::debug::{
        accumulated, direct_accumulated, filtered, hit_positions, hit_records, moments, read_rgba8,
        read_rgba16f, read_rgba16u, read_rgba32f, visibility_pair, visibility_samples,
    };
    use svet_render::settings::{Fsr2Settings, UpscalerKind};
    let (mut frame, _) = pass_frame(rig, world, SIZE, 0.0, hooks, Scene::Walled);
    frame.drain_sun_terms(&rig.gpu, PASS_A);
    frame.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    let camera = slope_camera();
    for _ in 0..FRAMES {
        frame.render_once(&rig.gpu, &camera, &LightSettings::default());
    }
    let (d, q) = (&rig.device, &rig.queue);
    let bits = |v: Vec<[f32; 4]>| -> Vec<[u32; 4]> {
        v.into_iter().map(|t| t.map(f32::to_bits)).collect()
    };
    let pos = read_rgba32f(d, q, hit_positions(&frame));
    let info = read_rgba16u(d, q, hit_records(&frame));
    let own = [
        bits(read_rgba16f(d, q, filtered(&frame))),
        bits(read_rgba16f(d, q, accumulated(&frame))),
        bits(read_rgba16f(d, q, direct_accumulated(&frame))),
        bits(read_rgba16f(d, q, moments(&frame))),
        bits(read_rgba16f(d, q, visibility_pair(&frame))),
    ];
    let vis = read_rgba8(d, q, visibility_samples(&frame));
    let color = bits(read_rgba16f(d, q, frame.fsr2().expect("FSR 2").color_in()));
    let width = filtered(&frame).width() as usize;
    assert_eq!(
        color.len(),
        pos.len(),
        "the composite at the lighting's size"
    );
    let px = (0..pos.len())
        .map(|i| {
            let hit = pos[i][3] < 1.0e30 && info[i][3] & 1 != 0;
            let v = [vis[4 * i], vis[4 * i + 1], vis[4 * i + 2], vis[4 * i + 3]];
            let o = (
                pos[i].map(f32::to_bits),
                info[i],
                own.each_ref().map(|t| t[i]),
                v,
            );
            (hit, o, color[i])
        })
        .collect();
    (px, width)
}

/// Plan 0136 Phase 5, done-when 2: at rest under FSR 2's jitter the composite's light at a hit
/// pixel is its own texel's and no neighbour's. The two arms of [`a_stored_pixel_is_no_tap`]
/// (the far records dark, and lit by the reading hook `far_lit`) differ in the light of the far
/// pixels along the seam; every hit pixel whose own inputs ([`Own`]) are bit-identical in both
/// arms has a bit-identical composite (FSR 2's linear input), and some of those pixels touch a
/// pixel whose filter target differs between the arms.
#[test]
fn the_composite_takes_its_own_texels_light() {
    let world = pass_world(Slope { wall: true });
    let Some(mut rig) = far_rig(&world, true, 1) else {
        return;
    };
    let traced = LightHooks {
        sky_ray_always: true,
        ..LightHooks::default()
    };
    let lit = LightHooks {
        far_lit: true,
        ..traced
    };
    let (dark, w) = jittered_arm(&mut rig, &world, traced);
    let (lit, _) = jittered_arm(&mut rig, &world, lit);
    let n = dark.len();
    let same = |i: usize| dark[i].0 && lit[i].0 && dark[i].1 == lit[i].1;
    // Far pixels pass around a-trous and carry `far_lit`'s change in `direct_accumulated`
    // (`own[2]`); count a neighbour whose `filtered` (`own[0]`) or `direct_accumulated` moved.
    let moved = |i: usize| dark[i].1.2[0] != lit[i].1.2[0] || dark[i].1.2[2] != lit[i].1.2[2];
    let (mut own, mut beside, mut differ) = (0, 0, Vec::new());
    for i in (0..n).filter(|&i| same(i)) {
        own += 1;
        let (x, y) = (i % w, i / w);
        let touches = [
            (-1i64, 0i64),
            (1, 0),
            (0, -1),
            (0, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
            (1, 1),
        ]
        .iter()
        .any(|&(dx, dy)| {
            let (u, v) = (x as i64 + dx, y as i64 + dy);
            u >= 0 && v >= 0 && (u as usize) < w && (v as usize) < n / w && {
                moved(v as usize * w + u as usize)
            }
        });
        beside += usize::from(touches);
        if dark[i].2 != lit[i].2 {
            differ.push(i);
        }
    }
    println!(
        "{n} pixels at width {w}: {own} hits with their own inputs equal, {beside} beside a moved filter texel, {} composites differ",
        differ.len()
    );
    if svet_render::test_support::hardware_named() {
        assert!(beside > 0, "{beside} pixels beside a moved texel");
    } else {
        assert!(beside >= BESIDE, "{beside} pixels beside a moved texel");
    }
    assert!(
        differ.is_empty(),
        "{} pixels' composite follows a neighbour (first: {:?})",
        differ.len(),
        differ.first()
    );
}

/// The least pixels [`the_composite_takes_its_own_texels_light`] reads beside a moved light texel:
/// its count on lavapipe at 160 x 90 (of 10062 hit pixels with their own inputs equal).
const BESIDE: usize = 124;

/// [`box_arm`]'s readback: the composite's bytes, the moments and the hit positions.
type BoxRead = (Vec<u8>, Vec<[f32; 4]>, Vec<[f32; 4]>);

/// [`support::lights`]' closed box, under the lamp at the eye with its shadow ray on and its
/// bounce, manual exposure 1, a frame of `SIZE` at full resolution with the filter `filter`;
/// after `frames` still frames from [`support::lights::box_camera`], the composite and the
/// moments.
fn box_arm(filter: bool, frames: usize) -> Option<BoxRead> {
    use support::lights::{box_camera, box_lighting, light_box};
    let mut rig = support::bake::rig_on(light_box(), SIZE, None)?;
    rig.frame.set_lighting(Lighting {
        lamp: true,
        lamp_bounce: true,
        filter,
        ..box_lighting()
    });
    let light = LightSettings {
        offset_right: 0.0,
        offset_down: 0.0,
        turn: 0.0,
        shadows: true,
        ..LightSettings::default()
    };
    for _ in 0..frames {
        rig.frame.render_once(&rig.gpu, &box_camera(), &light);
    }
    let (d, q) = (&rig.device, &rig.queue);
    Some((
        svet_render::debug::read_rgba8(d, q, rig.frame.target()),
        svet_render::debug::read_rgba16f(d, q, svet_render::debug::moments(&rig.frame)),
        svet_render::debug::read_rgba32f(d, q, svet_render::debug::hit_positions(&rig.frame)),
    ))
}

/// Plan 0136 Phase 2, done-when 3: in a closed room under the lamp, the pixels in the lamp's
/// penumbra (its cone's edge, between the inner and outer half-angles off the camera's axis,
/// the lamp at the eye) are traced (none marked to pass around), and the composite there
/// differs with `lighting.filter` on and off: the traced light is still filtered.
#[test]
fn the_lamps_light_is_still_filtered() {
    let frames = 4;
    let Some((on, mom, pos)) = box_arm(true, frames) else {
        return;
    };
    let (off, _, _) = box_arm(false, frames).expect("the adapter was there");
    let lamp = LightSettings::default();
    let cam = support::lights::box_camera();
    let tan_v = (cam.vfov / 2.0).tan();
    let tan_h = tan_v * SIZE[0] as f32 / SIZE[1] as f32;
    let penumbra: Vec<usize> = (0..(SIZE[0] * SIZE[1]) as usize)
        .filter(|&i| {
            let x = (i as u32 % SIZE[0]) as f32 + 0.5;
            let y = (i as u32 / SIZE[0]) as f32 + 0.5;
            let u = (2.0 * x / SIZE[0] as f32 - 1.0) * tan_h;
            let v = (1.0 - 2.0 * y / SIZE[1] as f32) * tan_v;
            let a = (u * u + v * v).sqrt().atan();
            pos[i][3] < 1.0e30 && a > lamp.inner + 0.02 && a < lamp.outer - 0.02
        })
        .collect();
    let passing = penumbra.iter().filter(|&&i| mom[i][3] >= 3.5).count();
    let differ = penumbra
        .iter()
        .filter(|&&i| on[4 * i..4 * i + 3] != off[4 * i..4 * i + 3])
        .count();
    println!(
        "penumbra pixels {}, marked to pass around {passing}, differing with the filter {differ}",
        penumbra.len()
    );
    assert!(penumbra.len() >= 200, "{} penumbra pixels", penumbra.len());
    assert_eq!(
        passing, 0,
        "penumbra pixels marked to pass around the filter"
    );
    assert!(
        differ >= 1,
        "no penumbra pixel differs with the filter on and off"
    );
}
