//! Plan 0085 Phase 3 on the software adapter (ADR-0068): `spider.rig` rendered in its
//! `damaged` variant (missing `leg_l2`, swapped `leg_r2` `leg_broken` stump, charred `rubble`
//! shell and `ember` markings) under hard sun shadows, checked against a lavapipe golden.
//! `SVET_BLESS=1` rewrites `apps/flythrough/tests/golden/spider_damaged.png`.

use std::path::Path;

use flythrough::cave::ROCK;
use flythrough::entities::library;
use flythrough::showcase_materials;
use flythrough::test_support as support;
use flythrough::viewer::{Viewer, placed};
use support::bake::rig_on;
use svet_entity::EntitySet;
use svet_render::Camera;
use svet_render::exposure::Exposure;
use svet_render::settings::{EntitySunShadow, LightHooks, Lighting};
use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
use svet_render::test_support::FrameSetters;
use svet_world::{AIR, ChunkExtent, FnSource, World};

const W: u32 = 192;
const H: u32 = 108;

/// Sun direction from front-left-above so the charred `rubble` shell, `ember` markings,
/// missing `leg_l2` gap and `leg_broken` stump are lit while casting a crisp floor shadow.
const SUN: [f32; 3] = [-0.350_823_2, -0.551_293_6, 0.757_778_1];

fn assert_golden_sized(name: &str, rgba: &[u8]) {
    let path = support::golden_path(name);
    if std::env::var("SVET_BLESS").as_deref() == Ok("1") {
        support::write_png(&path, rgba, W, H);
        println!("blessed {path:?}");
        return;
    }
    let (golden, w, h) = support::read_png(&path);
    assert_eq!((w, h), (W, H));
    let f = support::fraction_differing(rgba, &golden, 2);
    println!(
        "{name}: {:.4} % of pixels differ by more than 2/255",
        f * 100.0
    );
    assert!(f <= 0.001, "{name}: {:.4} % of pixels differ", f * 100.0);
}

/// Plan 0085 Phase 3 done-when: `spider.rig` in its `damaged` variant (`variant = 1`:
/// `leg_l2` hidden, `leg_r2` swapped to `leg_broken`, `shell -> rubble`, `amethyst -> ember`)
/// standing on a sunlit floor at 192 x 108 matches `spider_damaged.png` within 0.1 % of pixels,
/// and the uploaded spider's pool footprint equals `library::pool_bytes`.
#[test]
fn spider_damaged_golden() {
    let table = library::with_entity_materials(&showcase_materials());
    let floor = FnSource(|p: [i32; 3]| if p[2] < 2 { ROCK } else { AIR });
    let (writer, _residency) =
        World::generate(ChunkExtent::new([0, 0, 0], [3, 2, 1]), &floor, &table).into_writer();
    let Some(mut rig) = rig_on(writer, [W, H], None) else {
        return;
    };
    rig.frame.set_lighting(Lighting {
        filter: false,
        entity_sun_shadow: EntitySunShadow::Hard,
        exposure: Exposure::Manual(1.5),
        ..support::lights::box_lighting()
    });
    rig.frame.light_mut().set_light_hooks(LightHooks {
        key_no_jitter: true,
        sky_rays_off: true,
        ..Default::default()
    });
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky {
        altitude_zero_z: 2.0,
        ..Sky::new(body(SUN, [1.2; 3]), body([0.0, 0.0, -1.0], [0.0; 3]))
    }));

    let rig_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/entities/spider/spider.rig");
    let mut viewer = Viewer::open(&rig_path, Some("idle".into())).expect("spider.rig opens");
    assert_eq!(viewer.build_pending(&table), None, "spider.rig builds");
    let loaded = viewer.loaded.expect("spider loaded");
    let damaged_idx = loaded
        .variant_index("damaged")
        .expect("spider has damaged variant");
    assert_eq!(damaged_idx, 1);

    let handle = rig
        .frame
        .entity_mirror_mut()
        .upload_model(&loaded.model, &table)
        .expect("spider uploads to entity pool");
    assert_eq!(
        rig.frame.entity_mirror().pool_used_bytes(),
        library::pool_bytes(&loaded.model),
        "spider pool bytes match library::pool_bytes"
    );

    let feet = [96.0, 68.0, 2.0];
    let walk0 = svet_entity::sample(&loaded.model, &loaded.rest, &loaded.clips[0].1, 0);
    let pose = placed(&walk0, feet, 0.0);
    let mut set = EntitySet::new();
    let id = set.insert(loaded.model.clone(), pose).expect("spider fits");
    set.set_variant(id, damaged_idx).expect("set damaged");
    rig.frame
        .entity_mirror_mut()
        .set_variants(&[(id, damaged_idx)]);
    rig.frame.set_entities(&set, &[(id, handle)]);

    // Elevated front-3/4 view showing the fanned `walk` stance: missing `leg_l2` gap,
    // broken `leg_r2` stump with glowing ember tip, charred `rubble` shell and sun shadow.
    let camera = Camera {
        position: [84.0, 18.0, 40.0].into(),
        yaw: 1.335,
        pitch: -0.58,
        vfov: 1.0,
    };
    rig.frame.reset_history();
    rig.step(&camera);

    assert_golden_sized("spider_damaged.png", &rig.display());
}
