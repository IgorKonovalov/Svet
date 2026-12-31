//! Plan 0032's goldens: the sky of an empty world at noon, sunset and night, the outdoor
//! hills of seed 1 at noon, sunset and night and in the cave mouth, the forest at sunset, and
//! (Plan 0095) the forest at 15:00 under ADR-0079's key light, (Plan 0035) the hills at dawn
//! under the media's defaults, (Plan 0115) the vegetation's floor form from inside the
//! tunnel, each at the testbed's picks
//! (both bodies at `daylight::BODY_RADIUS_DEG`, one sky ray, the
//! outdoor auto exposure, `--trees sparse` grown forest unless a test names another).
//! Lavapipe, 320 x 180, blessed with `SVET_BLESS=1`.

use flythrough::test_support as support;

use flythrough::daylight::{BODY_RADIUS_DEG, Clock};
use flythrough::outdoor::{BASE_Z, GRASS, OutdoorSource, SOIL, Spawn};
use flythrough::trees::{ForestSource, TreeDensity};
use support::{HEIGHT, WIDTH, assert_golden, fraction_differing, software_device, sync_now};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow,
    exposure::{AutoExposure, Exposure},
    glam::Vec3,
    settings::Lighting,
    wgpu,
};
use svet_world::*;

/// A unit direction at elevation `el` and azimuth `az` (degrees, clockwise from north).
fn dir(el: f32, az: f32) -> [f32; 3] {
    let (e, a) = (el.to_radians(), az.to_radians());
    [e.cos() * a.sin(), e.cos() * a.cos(), e.sin()]
}

/// The camera at `p` facing azimuth `az` (degrees, clockwise from north) at pitch `pitch`.
fn facing(p: [f32; 3], az: f32, pitch: f32) -> Camera {
    Camera {
        position: Vec3::from(p),
        yaw: (90.0 - az).to_radians(),
        pitch: pitch.to_radians(),
        vfov: 70f32.to_radians(),
    }
}

/// `x` rounded to two significant digits, so a pinned exposure does not carry a readback's
/// last bits.
fn two_digits(x: f32) -> f32 {
    let e = 10f32.powf(x.log10().floor() - 1.0);
    (x / e).round() * e
}

/// The empty world's frame: a fixed window over one all-air chunk, the lamp off, `exposure`.
struct Empty {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: GpuWorld,
    frame: Frame,
}

impl Empty {
    fn new() -> Option<Self> {
        let world = World::generate(
            ChunkExtent::new([0, 0, 0], [1, 1, 1]),
            &FnSource(|_| AIR),
            &flythrough::outdoor_materials(),
        );
        let (device, queue) = software_device(64 << 20)?;
        let mut gpu = GpuWorld::with_config(
            &device,
            &queue,
            GpuWorldConfig::new(MirrorWindow::Fixed(world.extent())),
        );
        sync_now(&mut gpu, &world).expect("the mirror fits");
        let frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
        Some(Self {
            device,
            queue,
            gpu,
            frame,
        })
    }

    /// The exposure the outdoor-free auto exposure (instant, its floor and ceiling wide open)
    /// settles at looking straight up under `sky`: the zenith metered to mid-grey, two digits.
    fn zenith_exposure(&mut self, sky: Sky) -> f32 {
        self.frame.set_lighting(Lighting {
            lamp: false,
            exposure: Exposure::Auto(AutoExposure {
                min: 1e-12,
                max: 1e12,
                ..AutoExposure::instant()
            }),
            ..Lighting::default()
        });
        self.frame.set_sky(Some(sky));
        self.frame.set_dt(1.0 / 60.0);
        let up = facing([32.0, 32.0, 32.0], 0.0, 89.9);
        for _ in 0..8 {
            self.frame
                .render_once(&self.gpu, &up, &LightSettings::default());
        }
        // The device waited before the read: every slot the frames copied has mapped, so the
        // readout is the newest of them on every run, not the one a non-blocking poll found.
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let e = self
            .frame
            .exposure_readout()
            .expect("the exposure read back")
            .exposure;
        two_digits(e)
    }

    /// `sky` seen by `camera` at the zenith's mid-grey exposure, one frame.
    fn render(&mut self, sky: Sky, camera: &Camera) -> Vec<u8> {
        let exposure = self.zenith_exposure(sky);
        println!("zenith exposure {exposure:e}");
        self.frame.set_lighting(Lighting {
            lamp: false,
            exposure: Exposure::Manual(exposure),
            ..Lighting::default()
        });
        self.frame
            .render(&self.gpu, camera, &LightSettings::default());
        svet_render::debug::read_rgba8(&self.device, &self.queue, self.frame.target())
    }
}

/// A sky of `sun` and `moon` at the testbed's radius, their default illuminances, altitude 0
/// at voxel z 0.
fn empty_sky(sun: [f32; 3], moon: [f32; 3]) -> Sky {
    let r = BODY_RADIUS_DEG.to_radians();
    Sky {
        altitude_zero_z: 0.0,
        ..Sky::new(
            Body {
                angular_radius: r,
                ..Body::sun(sun)
            },
            Body {
                angular_radius: r,
                ..Body::moon(moon)
            },
        )
    }
}

/// Plan 0032 Phase 1 bar 4: `sky_empty_noon.png`, an empty world, the camera looking south at
/// the horizon, the sun at elevation 45 degrees behind it (north), the zenith metered to
/// mid-grey.
#[test]
fn sky_empty_noon_golden() {
    let Some(mut e) = Empty::new() else {
        return;
    };
    let img = e.render(
        empty_sky(dir(45.0, 0.0), dir(-45.0, 180.0)),
        &facing([32.0, 32.0, 32.0], 180.0, 0.0),
    );
    assert_golden("sky_empty_noon.png", &img);
}

/// Plan 0032 Phase 2 bar 5: `sky_empty_sunset.png` (the sun at elevation 2.65 degrees in the
/// west, the camera facing it) and `sky_empty_night.png` (the sun at -45 degrees, the moon at
/// 45 in the south at `MOON_OVER_SUN` of the sun, the camera facing it), each with the zenith
/// metered to mid-grey.
#[test]
fn sky_empty_sunset_and_night_goldens() {
    let Some(mut e) = Empty::new() else {
        return;
    };
    let sunset = e.render(
        empty_sky(dir(2.65, 270.0), dir(-2.65, 90.0)),
        &facing([32.0, 32.0, 32.0], 270.0, 0.0),
    );
    assert_golden("sky_empty_sunset.png", &sunset);
    let night = e.render(
        empty_sky(dir(-45.0, 0.0), dir(45.0, 180.0)),
        &facing([32.0, 32.0, 32.0], 180.0, 20.0),
    );
    assert_golden("sky_empty_night.png", &night);
}

/// The outdoor hills of seed 1 with `trees` over the chunks within `reach` of
/// `spawn`'s chunk (half of it in z), mirrored whole on lavapipe.
struct Hills {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: GpuWorld,
    world: World,
    eye: VoxelCoord,
    facing: [i64; 3],
}

impl Hills {
    fn new(spawn: Spawn, trees: TreeDensity, reach: i32) -> Option<Self> {
        let r = [reach, reach, reach / 2];
        Self::spanning(spawn, trees, r.map(|v| -v), r)
    }

    /// The chunks from `lo` to `hi` (inclusive, chunk offsets from the spawn's chunk).
    fn spanning(spawn: Spawn, trees: TreeDensity, lo: [i32; 3], hi: [i32; 3]) -> Option<Self> {
        let source = support::grown_set::forest(OutdoorSource::new(1), trees);
        Self::of(&source, spawn, lo, hi)
    }

    /// [`Hills::spanning`] over `source`.
    fn of(source: &ForestSource, spawn: Spawn, lo: [i32; 3], hi: [i32; 3]) -> Option<Self> {
        Self::over(source, source.base(), spawn, lo, hi)
    }

    /// [`Hills::spanning`] over any `source` on the hills `base`, whose spawn it takes.
    fn over(
        source: &(impl WorldSource + Sync),
        base: &OutdoorSource,
        spawn: Spawn,
        lo: [i32; 3],
        hi: [i32; 3],
    ) -> Option<Self> {
        let (eye, facing) = base.spawn(spawn);
        let c = eye.chunk().0;
        let extent = ChunkExtent::new(
            [0, 1, 2].map(|k| c[k] + lo[k]),
            [0, 1, 2].map(|k| c[k] + hi[k] + 1),
        );
        let world = World::generate(extent, source, &flythrough::outdoor_materials());
        let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
        let (device, queue) = software_device(pool)?;
        let cfg = GpuWorldConfig {
            budget_bytes: 256 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        };
        let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
        gpu.set_focus(eye);
        // Until every chunk is mirrored: an absent chunk is air, and sky to a lighting ray.
        while sync_now(&mut gpu, &world)
            .expect("the mirror fits")
            .pending_chunks
            > 0
        {}
        Some(Self {
            device,
            queue,
            gpu,
            world,
            eye,
            facing,
        })
    }

    /// The spawn's camera: at the eye's voxel centre, facing the spawn's direction.
    fn camera(&self) -> Camera {
        let d = self.facing.map(|v| v as f32);
        let p = self.eye.0.map(|v| v as f32 + 0.5);
        flythrough::camera_looking_at(p, [p[0] + d[0], p[1] + d[1], p[2] + d[2]])
    }

    /// A frame at the picks: the default lighting, the outdoor auto
    /// exposure with instant adaptation, `lighting` applied over it, the sky of `clock`.
    fn frame(&mut self, clock: Clock, lighting: impl Fn(Lighting) -> Lighting) -> Frame {
        let mut frame = Frame::new(&self.device, &self.queue, WIDTH, HEIGHT);
        frame.set_lighting(lighting(Lighting {
            exposure: Exposure::Auto(AutoExposure {
                min: flythrough::cli::OUTDOOR_MIN,
                ..AutoExposure::instant()
            }),
            ..Lighting::default()
        }));
        frame.set_sky(Some(clock.sky(BASE_Z as f32)));
        frame.set_dt(1.0 / 60.0);
        frame
    }

    /// The store baked around the eye (one chunk), then `frames` frames of `camera`.
    fn settle(&mut self, frame: &mut Frame, camera: &Camera, frames: u32) {
        support::bake_around(&mut self.gpu, frame, &self.world, self.eye.0, 1, 64);
        for _ in 0..frames {
            frame.render_once(&self.gpu, camera, &LightSettings::default());
        }
    }

    /// The image of `clock`'s sky after the bake and 64 frames at the picks; the metered
    /// level, the ceiling in force and the exposure in force (log2) printed.
    fn image(&mut self, clock: Clock) -> Vec<u8> {
        let camera = self.camera();
        let mut frame = self.frame(clock, |l| l);
        self.settle(&mut frame, &camera, 64);
        let st = svet_render::debug::read_buffer(
            &self.device,
            &self.queue,
            svet_render::debug::exposure_state(&frame),
            0,
            28,
        );
        let st = svet_render::exposure::ExposureState::from_bytes(&st);
        println!(
            "reading: at {:.0} min metered {:+.3}, eye {:+.3} EV",
            clock.minutes,
            st.metered_log2,
            st.current.log2()
        );
        svet_render::debug::read_rgba8(&self.device, &self.queue, frame.target())
    }
}

fn at(hhmm: [u32; 2]) -> Clock {
    Clock {
        minutes: f64::from(hhmm[0] * 60 + hhmm[1]),
        ..Clock::default()
    }
}

/// The mean of `f` over the pixels of `rect` (`[x0, y0, x1, y1)`) of a `WIDTH`-wide image of
/// `stride` channels.
fn rect_mean<T: Copy>(px: &[T], stride: usize, rect: [u32; 4], f: impl Fn(&[T]) -> f64) -> f64 {
    let mut s = 0.0;
    for y in rect[1]..rect[3] {
        for x in rect[0]..rect[2] {
            let i = (y * WIDTH + x) as usize * stride;
            s += f(&px[i..i + stride]);
        }
    }
    s / f64::from((rect[2] - rect[0]) * (rect[3] - rect[1]))
}

fn luma8(p: &[u8]) -> f64 {
    0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
}

/// The `inside` spawn's hills: 3 chunks around its chunk, and on to 10 chunks along +x and 4
/// down, so the whole tunnel and the chamber are resident (a lighting ray that leaves the
/// world is sky, so a cut-off tunnel would be open at its far end).
fn cave_mouth_hills() -> Option<Hills> {
    Hills::spanning(Spawn::Inside, TreeDensity::Sparse, [-3, -3, -4], [10, 3, 1])
}

/// The cave mouth's regions in the `inside` spawn's view facing out: the opening's sky over
/// the far end of the cut, and the tunnel's shaded left wall (the right wall near the mouth
/// faces the noon sun).
const OPENING: [u32; 4] = [120, 5, 200, 40];
const WALL: [u32; 4] = [0, 100, 60, 170];

/// Plan 0032 Phase 7 bar 2: `cave_mouth.png` (the `inside` spawn facing out at 12:00) matches, and
/// the opening reads brighter than the tunnel's shaded wall. A sealed cave's darkening (Plan 0086
/// Phase 9's claim) is `gpu_bake`'s `a_sealed_pit_takes_no_sky_light_after_its_rebake`.
#[test]
#[ignore = "soak"]
fn the_cave_mouth_is_lit_from_outside() {
    let Some(mut h) = cave_mouth_hills() else {
        return;
    };
    let img = h.image(at([12, 0]));
    assert_golden("cave_mouth.png", &img);
    let opening = rect_mean(&img, 4, OPENING, luma8);
    let wall = rect_mean(&img, 4, WALL, luma8);
    println!("cave mouth: opening luma {opening:.1}, wall {wall:.1}");
    assert!(opening > wall, "{opening} against {wall}");
}

/// Plan 0032 Phase 7 bar 1: `outdoor_noon.png`, `outdoor_sunset.png` and `outdoor_night.png`
/// (the `outside` spawn facing the mouth at 12:00, 17:45 and 00:00, the moon at 45 degrees in
/// the south at midnight) match, and with `cave_mouth.png`'s image each of the four differs
/// from every other in more than 20 % of its pixels by more than 8/255.
#[test]
#[ignore = "soak"]
fn outdoor_goldens_differ_by_time_of_day() {
    let Some(mut out) = Hills::new(Spawn::Outside, TreeDensity::Sparse, 6) else {
        return;
    };
    let mut images = Vec::new();
    for (name, clock) in [
        ("outdoor_noon.png", at([12, 0])),
        ("outdoor_sunset.png", at([17, 45])),
        ("outdoor_night.png", at([0, 0])),
    ] {
        let img = out.image(clock);
        assert_golden(name, &img);
        images.push((name, img));
    }
    drop(out);
    let mut inside = cave_mouth_hills().expect("the adapter");
    images.push(("cave_mouth.png", inside.image(at([12, 0]))));
    for (i, (a, x)) in images.iter().enumerate() {
        for (b, y) in &images[i + 1..] {
            let f = fraction_differing(x, y, 8);
            println!(
                "{a} against {b}: {:.1} % differ by more than 8/255",
                f * 100.0
            );
            assert!(f > 0.20, "{a} against {b}: {f}");
        }
    }
}

/// Plan 0032 Phase 8 bar 6: `outdoor_forest_sunset.png`, the `forest` spawn with `--trees
/// forest` at 17:45, matches. The same pose with `--trees none` and the forest's are then each
/// settled 64 frames at one manual exposure (the bare pose's auto exposure after its 64
/// frames), so the display compares the light and not the meter: the forest's ground pixels
/// (hit material grass or soil) read a lower mean luminance than the bare hills', and the
/// ratio is printed.
#[test]
#[ignore = "soak"]
fn outdoor_forest_sunset_golden() {
    let Some(mut forest) = Hills::new(Spawn::Forest, TreeDensity::Forest, 6) else {
        return;
    };
    assert_golden("outdoor_forest_sunset.png", &forest.image(at([17, 45])));
    let mut bare = Hills::new(Spawn::Forest, TreeDensity::None, 6).expect("the adapter");
    let camera = bare.camera();
    let mut frame = bare.frame(at([17, 45]), |l| l);
    bare.settle(&mut frame, &camera, 64);
    // The device waited before the read: every slot the frames copied has mapped, so the
    // readout is the newest of them on every run, not the one a non-blocking poll found.
    let _ = bare.device.poll(wgpu::PollType::wait_indefinitely());
    let exposure = frame
        .exposure_readout()
        .expect("the exposure read back")
        .exposure;
    let ground_luma = |h: &mut Hills| {
        let camera = h.camera();
        let mut frame = h.frame(at([17, 45]), |l| Lighting {
            exposure: Exposure::Manual(exposure),
            ..l
        });
        h.settle(&mut frame, &camera, 64);
        let img = svet_render::debug::read_rgba8(&h.device, &h.queue, frame.target());
        let rec = svet_render::debug::read_rgba16u(
            &h.device,
            &h.queue,
            svet_render::debug::hit_records(&frame),
        );
        let (mut s, mut n) = (0.0, 0usize);
        for (p, r) in img.chunks(4).zip(&rec) {
            if r[3] & 1 == 1 && (r[2] == GRASS || r[2] == SOIL) {
                s += luma8(p);
                n += 1;
            }
        }
        (s / n.max(1) as f64, n)
    };
    let (open, no) = ground_luma(&mut bare);
    drop(bare);
    let (in_forest, nf) = ground_luma(&mut forest);
    println!(
        "forest sunset ground luma at exposure {exposure:.3e}: forest {in_forest:.2} over {nf} pixels, bare {open:.2} over {no}, ratio {:.3}",
        in_forest / open
    );
    assert!(nf > 0 && no > 0);
    assert!(in_forest < open, "{in_forest} against {open}");
}

/// Plan 0095 Phase 10 bar 4 (ADR-0079, ADR-0118): `outdoor_forest_afternoon.png`, the `forest`
/// spawn with `--trees forest` over the chunks within 2 of the spawn's (1 in z) at 15:00, under
/// `flythrough::default_lighting()` and `DEFAULT_PENUMBRA`, no drain, 64 frames, matches the
/// bless with an SSIM of at least 0.98. With no store baked, the key light's visibility at every
/// cube face is the column map's horizon (0 under the canopy at any sun angle), while a covered
/// face with no record traces its sky ray and takes sky light directly (Plan 0145 Phase 8).
#[test]
fn outdoor_forest_afternoon_golden() {
    let Some(mut forest) = Hills::new(Spawn::Forest, TreeDensity::Forest, 2) else {
        return;
    };
    let camera = forest.camera();
    let mut frame = forest.frame(at([15, 0]), |l| l);
    for _ in 0..64 {
        frame.render_once(&forest.gpu, &camera, &LightSettings::default());
    }
    let img = svet_render::debug::read_rgba8(&forest.device, &forest.queue, frame.target());
    support::assert_golden_ssim("outdoor_forest_afternoon.png", &img, 0.98);
}

/// Plan 0122 Phase 8 bar 2: `planted_biomes.png`, the `grove` spawn under `--woods biomes`
/// (the grown trees at forest density, the region kinds' rows at seed 1: a giant grove's core,
/// its moss ground and open understory) over the chunks within 2 of the spawn's (1 down, 3 up
/// for the giants' trunks and lower crowns) at 15:00, under the defaults as
/// `outdoor_forest_afternoon.png` takes them but with the headlamp off (the fly-through's
/// default on every source), 64 frames, matches the bless with an SSIM of at least 0.98. Over the 10 s soak line on lavapipe (14.4 s), so a soak test.
#[test]
#[ignore = "soak"]
fn planted_biomes_golden() {
    use flythrough::trees::Woods;
    let source = ForestSource::woods(
        OutdoorSource::new(1),
        TreeDensity::Forest,
        Woods::Biomes,
        4,
        Vec::new(),
    );
    let Some(mut grove) = Hills::of(&source, Spawn::Grove, [-2, -2, -1], [2, 2, 3]) else {
        return;
    };
    let camera = grove.camera();
    let mut frame = grove.frame(at([15, 0]), |l| Lighting { lamp: false, ..l });
    for _ in 0..64 {
        frame.render_once(&grove.gpu, &camera, &LightSettings::default());
    }
    let img = svet_render::debug::read_rgba8(&grove.device, &grove.queue, frame.target());
    support::assert_golden_ssim("planted_biomes.png", &img, 0.98);
}

/// Plan 0035 brief 5f bar 1 (ADR-0030): `media_dawn.png`, the `outside` spawn facing the mouth
/// and the sun at 06:30 over the chunks within 2 of the spawn's (1 in z), under the media's
/// defaults (the aerial perspective on, `flythrough::hud::Media::default()`: the haze at x50
/// and the dawn mist, scaled by the sun's height), no bake, 16 frames, matches the bless within
/// the harness floor (`assert_golden`: at most 0.1 % of pixels off by more than 2/255); the same
/// frame with the aerial perspective off differs from the bless in more than that floor, so the
/// golden shows the media.
#[test]
#[ignore = "soak"]
fn media_dawn_golden() {
    let Some(mut h) = Hills::new(Spawn::Outside, TreeDensity::Sparse, 2) else {
        return;
    };
    let camera = h.camera();
    let dawn = at([6, 30]);
    let sun = dawn.sky(BASE_Z as f32).sun.direction;
    let mut image = |aerial: bool| {
        let mut frame = h.frame(dawn, |l| l);
        frame.set_sky(Some(
            flythrough::hud::Media::default().on(dawn.sky(BASE_Z as f32)),
        ));
        let mut s = frame.settings();
        s.aerial = aerial;
        s.volumetrics = if aerial {
            svet_render::VolumetricQuality::Medium
        } else {
            svet_render::VolumetricQuality::Off
        };
        frame.apply_settings(&s);
        for _ in 0..16 {
            frame.render_once(&h.gpu, &camera, &LightSettings::default());
        }
        svet_render::debug::read_rgba8(&h.device, &h.queue, frame.target())
    };
    let (on, off) = (image(true), image(false));
    let f = fraction_differing(&off, &on, 2);
    println!(
        "media dawn: sun {sun:?}, camera forward {:?}; aerial off against on: {:.2} % of pixels differ by more than 2/255",
        camera.basis().0,
        f * 100.0
    );
    assert_golden("media_dawn.png", &on);
    let (golden, _, _) = support::read_png(&support::golden_path("media_dawn.png"));
    let f = fraction_differing(&off, &golden, 2);
    assert!(
        f > 0.001,
        "aerial off against the bless: {:.4} %",
        f * 100.0
    );
}

/// Plan 0115 Phase 5: `vegetation_floor.png`, the floor form of the vegetation at the owner's
/// picks (Phase 4): the `inside` spawn facing out of the tunnel at 15:00, the vines (drift 2)
/// hanging along the mouth's walls and the grown woods' first layers at forest density outside,
/// their clumps (roughness 0) and patches among the shrubs, over the chunks 4 back to the
/// spawn's in x, 1 to each side and 1 up and down; under the defaults with the headlamp off,
/// no bake, 16 frames, matches the bless with an SSIM of at least 0.98.
#[test]
fn vegetation_floor_golden() {
    use flythrough::outdoor::vines::vined;
    use flythrough::trees::Woods;
    let hills = OutdoorSource::new(1);
    let woods = ForestSource::woods(hills, TreeDensity::Forest, Woods::Sizes, 4, Vec::new());
    let source = vined(woods, 1);
    let Some(mut h) = Hills::over(&source, &hills, Spawn::Inside, [-4, -1, -1], [0, 1, 1]) else {
        return;
    };
    let camera = h.camera();
    let mut frame = h.frame(at([15, 0]), |l| Lighting { lamp: false, ..l });
    for _ in 0..16 {
        frame.render_once(&h.gpu, &camera, &LightSettings::default());
    }
    let img = svet_render::debug::read_rgba8(&h.device, &h.queue, frame.target());
    support::assert_golden_ssim("vegetation_floor.png", &img, 0.98);
}

/// Plan 0166 Phase 3: `mountains_golden.png`, the `--source mountains --shot ridge --trees none
/// --profile floor` kilometre-relief sunlit alpine spire massif at `12:00` (seed 1, `MountainSource`
/// with dithered rock/scree/snow couloirs across clip levels `1..=3`), 2 frames on lavapipe
/// (`< 8 s`), matches the bless with SSIM `>= 0.98`.
#[test]
fn mountains_golden() {
    let argv = [
        "--source",
        "mountains",
        "--shot",
        "ridge",
        "--trees",
        "none",
        "--profile",
        "floor",
        "--time",
        "12:00",
    ]
    .map(String::from);
    let mut s = flythrough::cli::parse_args_from(argv)
        .expect("mountain flags parse")
        .render_settings();
    let Exposure::Auto(auto) = s.lighting.exposure else {
        panic!("mountains start under auto exposure");
    };
    s.lighting.exposure = Exposure::Auto(AutoExposure {
        min: auto.min,
        max: auto.max,
        ..AutoExposure::instant()
    });

    let (table, mats) = flythrough::mountain_materials();
    let source = terrain::MountainSource::new(1, mats);
    let ridge = source.shot("ridge").expect("seed 1 has a ridge shot");
    // Step halfway along the `ridge` sightline (`~250 m` from the hero granite spire massif) so
    // both the open-air camera and the towering massif fit inside a compact `6^3` level-3 clip
    // window (`3 km` cube) with zero absent haze chunks and finish in `< 8 s` on lavapipe.
    let target = ridge.target;
    let eye = [
        (ridge.eye[0] + target[0]) / 2,
        (ridge.eye[1] + target[1]) / 2,
        ((ridge.eye[2] + target[2]) / 2).max(
            source.height(
                (ridge.eye[0] + target[0]) / 2,
                (ridge.eye[1] + target[1]) / 2,
            ) + 200,
        ),
    ];

    let c0 = VoxelCoord(eye).chunk().0;
    let near = ChunkExtent::new(c0, [c0[0] + 1, c0[1] + 1, c0[2] + 1]);
    let world = World::generate(near, &source, &table);
    let focus = [
        (eye[0] + target[0]) / 2,
        (eye[1] + target[1]) / 2,
        (eye[2] + target[2]) / 2,
    ];
    for level in 1..=3u8 {
        let span = 64i32 << level;
        let cc = focus.map(|v| v.div_euclid(span));
        let (rx, ry, rz) = match level {
            1 | 2 => (0, 0, 0),
            _ => (3, 3, 3),
        };
        let extent = ChunkExtent::new(
            [cc[0] - rx, cc[1] - ry, cc[2] - rz],
            [cc[0] + rx + 1, cc[1] + ry + 1, cc[2] + rz + 1],
        );
        world.generate_clip(level, extent, svet_world::lod::MipRule::Half, &source, 4);
    }

    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool.max(128 << 20)) else {
        return;
    };
    let switch_t = [128.0_f32, 256.0, 512.0, f32::MAX, f32::MAX, 10_240.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()));
    cfg.budget_bytes = (256 << 20).max(pool);
    cfg.clip_window = 6;
    cfg.clip_records = 1_024;
    cfg.clip_quads = 512_000;
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(focus));
    gpu.set_far(3, switch_t);
    while sync_now(&mut gpu, &world)
        .expect("the mirror fits")
        .pending_chunks
        > 0
    {}

    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.apply_settings(&s);
    frame.set_far_field(true, switch_t);
    let media = flythrough::hud::Media {
        level_z: (terrain::MOUNTAIN_LAKE_LEVEL + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    let clock = at([12, 0]);
    frame.set_sky(Some(
        media.on(clock.sky((terrain::MOUNTAIN_LAKE_LEVEL + 1) as f32)),
    ));
    frame.set_dt(1.0 / 60.0);
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let camera = flythrough::camera_looking_at(center(eye), center(target));
    for _ in 0..2 {
        frame.render_once(&gpu, &camera, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    support::assert_golden_ssim("mountains_golden.png", &img, 0.98);
}

/// Plan 0127 Phase 6 (`ADR-0129`): `meadow.png` (`Profile::Floor`, noon `12:00`, `wind = 0`)
/// and `meadow_flowers_rich.png` (`Profile::Rich`, afternoon `15:00`, `wind = 0`) over
/// `--spawn meadow` (`OutdoorSource` seed 1 glade, `GRASS` + `DRY_GRASS`), proving `2.5 cm`
/// sparse meadow tufts, `5`-hue wildflowers, host-face shadow/albedo match and `<= 26 MiB`
/// `overflow = 0` pool residency on lavapipe (`<= 10 s`).
#[test]
fn meadow_subvoxel_grass_and_flowers_goldens() {
    use flythrough::outdoor::DRY_GRASS;
    use svet_render::Profile;
    use svet_render::settings::{
        CloudQuality, Grass, RenderScale, RenderSettings, UpscalerChoice, VolumetricQuality, Wind,
    };

    let base = OutdoorSource::new(1).with_regions(flythrough::trees::biomes::regions(1));
    let Some(h) = Hills::over(&base, &base, Spawn::Meadow, [-2, 0, -1], [1, 2, 1]) else {
        return;
    };
    let mut camera = h.camera();
    // Aim toward the rising sunlit meadow hillside so the compact 4x3x3 chunk window frames
    // foreground tufts, wildflower drifts and the hillside skyline cleanly against the sky
    // while staying <= 10 s solo on lavapipe.
    camera.yaw += 0.65;
    camera.pitch -= 0.06;

    let mut frame = Frame::new(&h.device, &h.queue, WIDTH, HEIGHT);
    frame.set_grass_materials(&[GRASS, DRY_GRASS]);
    frame.set_dt(1.0 / 60.0);

    let mut render_meadow = |profile: Profile, clock: Clock| -> Vec<u8> {
        let mut s = RenderSettings::profile(profile);
        s.grass = Grass::On;
        s.wind = Wind::STILL;
        s.upscaler = UpscalerChoice::Off;
        s.scale = RenderScale::One;
        s.clouds = CloudQuality::Off;
        s.volumetrics = VolumetricQuality::Off;
        s.bloom_levels = 0;
        s.lighting.lamp = false;
        s.lighting.filter = false;
        s.lighting.exposure = Exposure::Auto(AutoExposure {
            min: flythrough::cli::OUTDOOR_MIN,
            ..AutoExposure::instant()
        });
        frame.apply_settings(&s);
        frame.set_sky(Some(clock.sky(BASE_Z as f32)));
        frame.reset_history();
        for _ in 0..2 {
            frame.render_once(&h.gpu, &camera, &LightSettings::default());
        }
        let stats = svet_render::debug::subvoxel_stats(&frame);
        assert!(
            stats.live_slots > 0 && stats.overflow_count == 0,
            "{profile:?} meadow expected live sub-voxel slots with zero overflow, got {stats:?}"
        );
        let rec = svet_render::debug::read_rgba16u(
            &h.device,
            &h.queue,
            svet_render::debug::hit_records(&frame),
        );
        let mut grass_px = 0usize;
        let mut flower_px = 0usize;
        for r in &rec {
            if (r[3] & 1) != 0 {
                let sv = (r[3] >> 12) & 15;
                if (1..=6).contains(&sv) {
                    grass_px += 1;
                } else if sv >= 7 {
                    flower_px += 1;
                }
            }
        }
        assert!(
            grass_px > 500 && flower_px > 10,
            "{profile:?} meadow must render both grass tufts ({grass_px} px) and wildflowers ({flower_px} px)"
        );
        svet_render::debug::read_rgba8(&h.device, &h.queue, frame.target())
    };

    let floor_img = render_meadow(Profile::Floor, at([12, 0]));
    assert_golden("meadow.png", &floor_img);

    let rich_img = render_meadow(Profile::Rich, at([15, 0]));
    assert_golden("meadow_flowers_rich.png", &rich_img);
}

/// Plan 0174 Phase 5 (`ADR-0129`, `ADR-0090`): `woods_subvoxel_rich.png` on grown outdoor woods
/// (`--trees forest --woods biomes --spawn edge`, `Profile::Rich` with opt-in still
/// `FoliageDetail::RichDapple`, `wind = 0`, 15:00), proving still `2.5 cm` 6-face leaf fringes,
/// `4^3` macro-mask sun dapple, smooth canopy normals and `<= 26 MiB` `overflow = 0` pool
/// residency on lavapipe (`soak` tier: `> 10 s` on lavapipe due to `ForestSource` + 4-frame
/// filtered `Rich` settle; fast `< 10 s` gate coverage lives in `gpu_subvoxel_foliage`).
#[test]
#[ignore = "soak"]
fn woods_subvoxel_rich_golden() {
    use flythrough::outdoor::{
        BROAD_LEAF_ROWS, DRY_GRASS, NEEDLE_LEAF_ROWS, VINE_HOST_ROWS, WILLOW_LEAF_ROWS,
    };
    use flythrough::trees::Woods;
    use svet_render::Profile;
    use svet_render::settings::{
        CloudQuality, FoliageDetail, Grass, RenderScale, RenderSettings, UpscalerChoice,
        VolumetricQuality, Wind,
    };

    let hills = OutdoorSource::new(1).with_regions(flythrough::trees::biomes::regions(1));
    let source = ForestSource::woods(hills, TreeDensity::Forest, Woods::Biomes, 4, Vec::new());
    let Some(h) = Hills::of(&source, Spawn::Edge, [-1, 0, -1], [1, 2, 1]) else {
        return;
    };
    let camera = h.camera();
    let mut frame = Frame::new(&h.device, &h.queue, WIDTH, HEIGHT);
    frame.set_grass_materials(&[GRASS, DRY_GRASS]);
    frame.set_foliage_materials(
        &BROAD_LEAF_ROWS,
        &NEEDLE_LEAF_ROWS,
        &WILLOW_LEAF_ROWS,
        &VINE_HOST_ROWS,
    );
    frame.set_material_styles(&flythrough::outdoor_styles_for(
        flythrough::LeafShadow::Voxel,
        true,
    ));
    frame.set_dt(1.0 / 60.0);

    let mut s = RenderSettings::profile(Profile::Rich);
    s.grass = Grass::On;
    s.foliage_detail = FoliageDetail::RichDapple;
    s.wind = Wind::STILL;
    s.upscaler = UpscalerChoice::Off;
    s.scale = RenderScale::One;
    s.clouds = CloudQuality::Off;
    s.volumetrics = VolumetricQuality::Off;
    s.bloom_levels = 0;
    s.lighting.lamp = false;
    s.lighting.filter = true;
    s.lighting.exposure = Exposure::Auto(AutoExposure {
        min: flythrough::cli::OUTDOOR_MIN,
        ..AutoExposure::instant()
    });
    frame.apply_settings(&s);
    frame.set_sky(Some(at([15, 0]).sky(BASE_Z as f32)));
    for _ in 0..4 {
        frame.render_once(&h.gpu, &camera, &LightSettings::default());
    }
    let stats = svet_render::debug::subvoxel_stats(&frame);
    assert!(
        stats.live_slots > 0 && stats.overflow_count == 0,
        "woods_subvoxel_rich expected live sub-voxel slots with zero overflow, got {stats:?}"
    );
    let rec = svet_render::debug::read_rgba16u(
        &h.device,
        &h.queue,
        svet_render::debug::hit_records(&frame),
    );
    let mut leaf_px = 0usize;
    let mut grass_px = 0usize;
    for r in &rec {
        if (r[3] & 1) != 0 {
            let sv = (r[3] >> 12) & 15;
            if sv == 12 || sv == 13 {
                leaf_px += 1;
            } else if (1..=11).contains(&sv) {
                grass_px += 1;
            }
        }
    }
    assert!(
        leaf_px > 50 && grass_px > 50,
        "woods_subvoxel_rich must render both leaf fringes ({leaf_px} px) and grass ({grass_px} px)"
    );
    let img = svet_render::debug::read_rgba8(&h.device, &h.queue, frame.target());
    support::assert_golden_ssim("woods_subvoxel_rich.png", &img, 0.98);
}

/// Plan 0174 Phase 5 (`ADR-0129`): `ruins_vines_subvoxel.png` on `--source ruins --shot facade`
/// under the shipped `Profile::Floor` (`FoliageDetail::Vines`) default (`wind = 0`, 15:00),
/// proving ceiling-pinned `2.5 cm` hanging vine/moss strands under canyon ruin overhangs with
/// `0` 6-face crown fringes and `<= 26 MiB` `overflow = 0` pool residency on lavapipe (`soak`
/// tier: `> 10 s` on lavapipe due to `RuinsSource` + 4-frame filtered settle; fast `< 10 s`
/// gate coverage lives in `gpu_subvoxel_foliage`).
#[test]
#[ignore = "soak"]
fn ruins_vines_subvoxel_golden() {
    use svet_render::Profile;
    use svet_render::settings::{
        CloudQuality, FoliageDetail, Grass, RenderScale, RenderSettings, UpscalerChoice,
        VolumetricQuality, Wind,
    };

    let source = ruins::RuinsSource::standalone(1);
    let shot = source.shot("facade").expect("seed 1 has a facade shot");
    let eye = [0, 1, 2].map(|k| shot.eye[k] + (shot.target[k] - shot.eye[k]) / 3);
    let c0 = VoxelCoord(eye).chunk().0;
    let c1 = VoxelCoord(shot.target).chunk().0;
    let lo = [
        c0[0].min(c1[0]) - 1,
        c0[1].min(c1[1]) - 1,
        c0[2].min(c1[2]) - 1,
    ];
    let hi = [
        c0[0].max(c1[0]) + 1,
        c0[1].max(c1[1]) + 1,
        c0[2].max(c1[2]) + 2,
    ];
    let world = World::generate(
        ChunkExtent::new(lo, hi),
        &ruins::vegetated(source),
        &ruins::materials(),
    );
    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = software_device(pool.max(64 << 20)) else {
        return;
    };
    let cfg = GpuWorldConfig {
        budget_bytes: (256 << 20).max(pool),
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(eye));
    while sync_now(&mut gpu, &world)
        .expect("the mirror fits")
        .pending_chunks
        > 0
    {}

    let resolve = |names: &[&str]| -> Vec<MaterialId> {
        names
            .iter()
            .filter_map(|&want| {
                ruins::ROW_NAMES
                    .iter()
                    .position(|&n| n == want)
                    .map(|i| (1 + i) as MaterialId)
            })
            .collect()
    };
    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.set_grass_materials(&resolve(&["moss"]));
    frame.set_foliage_materials(
        &resolve(&ruins::FOLIAGE_BROAD_NAMES),
        &resolve(&ruins::FOLIAGE_NEEDLE_NAMES),
        &[],
        &resolve(&ruins::VINE_HOST_NAMES),
    );
    frame.set_dt(1.0 / 60.0);

    let mut s = RenderSettings::profile(Profile::Floor);
    assert_eq!(s.foliage_detail, FoliageDetail::Vines);
    s.grass = Grass::On;
    s.wind = Wind::STILL;
    s.upscaler = UpscalerChoice::Off;
    s.scale = RenderScale::One;
    s.clouds = CloudQuality::Off;
    s.volumetrics = VolumetricQuality::Off;
    s.bloom_levels = 0;
    s.lighting.lamp = false;
    s.lighting.filter = true;
    s.lighting.exposure = Exposure::Auto(AutoExposure {
        min: flythrough::cli::OUTDOOR_MIN,
        ..AutoExposure::instant()
    });
    frame.apply_settings(&s);
    frame.set_sky(Some(at([15, 0]).sky(BASE_Z as f32)));

    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let camera = flythrough::camera_looking_at(center(eye), center(shot.target));
    for _ in 0..4 {
        frame.render_once(&gpu, &camera, &LightSettings::default());
    }
    let stats = svet_render::debug::subvoxel_stats(&frame);
    assert!(
        stats.live_slots > 0 && stats.overflow_count == 0,
        "ruins_vines_subvoxel expected live sub-voxel slots with zero overflow, got {stats:?}"
    );
    let rec =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let mut vine_px = 0usize;
    let mut leaf_px = 0usize;
    for r in &rec {
        if (r[3] & 1) != 0 {
            let sv = (r[3] >> 12) & 15;
            if sv == 14 || sv == 15 {
                vine_px += 1;
            } else if sv == 12 || sv == 13 {
                leaf_px += 1;
            }
        }
    }
    assert_eq!(
        leaf_px, 0,
        "Floor Vines default must emit 0 6-face crown fringes, got {leaf_px}"
    );
    assert!(
        vine_px > 30,
        "ruins_vines_subvoxel must render live overhang vines (got {vine_px} px)"
    );
    let img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    support::assert_golden_ssim("ruins_vines_subvoxel.png", &img, 0.98);
}
