//! The bake queue's key-ray and key-only re-bake scheduling (ADR-0079): when `BakeRun::key` /
//! `View::key` is `None` no key rays are planned and a record's key words stay 0; when `Some`
//! key rays and turn-triggered key-only re-bakes run (live shading uses the 3D sun walk of
//! ADR-0122; queue key-ray internals remain tested here).

use super::*;
use crate::bake::job::BAKE_SKY_ON;
use crate::bake::job_loop::JobCtx;

/// The sun's angular radius in radians (about 0.27 degrees).
const SUN_RADIUS: f32 = 0.004_65;

/// The sun at `el` degrees up, in the x-z plane: a turn of one degree of elevation is one
/// degree of arc.
pub(super) fn sun(el: f32) -> Option<([f32; 3], f32)> {
    let e = el.to_radians();
    Some(([e.cos(), 0.0, e.sin()], SUN_RADIUS))
}

/// A far tier job of 256 samples a brick direction, one face in each direction of one brick:
/// each face draws its direction's samples, plus `KEY_BAKE_RAYS` (64) key rays where the bake
/// draws them. Under `key far column` the planned rays are 256 a direction and no key
/// ray; under `key far baked` 256 + 64, as before the gate.
#[test]
fn a_column_bake_draws_no_key_ray() {
    let rig = Rig::new(None);
    let mut settings = rig.queue.settings.clone();
    settings.brick_samples = 256;
    let planned = |with_key: bool| {
        let run = BakeRun {
            mirror: &rig.shadow,
            world: &rig.world,
            sky: 0,
            key: with_key.then(|| sun(30.0)).flatten(),
        };
        let ctx = JobCtx {
            run: &run,
            settings: &settings,
            round: 64,
            rounds_cap: 0,
        };
        let job = Job {
            coord: ChunkCoord([0, 0, 0]),
            faces: ChunkFaces {
                bricks: vec![(0, (0..6u16).collect())],
                glass: Vec::new(),
            },
            first_word: 0,
            kept_bricks: KeptBricks::default(),
            samples: 6 * 256,
            brick_samples: None,
            key_only: false,
            tier: TIER_FAR,
            class: JobClass::Other,
        };
        let open = ctx.open(job, 0);
        let mut rays = [(0u32, 0u32); 6];
        for s in &open.states {
            let d = usize::from(s.face);
            rays[d] = (rays[d].0 + s.n_max, rays[d].1 + s.key_n);
        }
        rays
    };
    assert_eq!(planned(false), [(256, 0); 6], "no key: no key ray");
    assert_eq!(planned(true), [(256, 64); 6], "with key: 256 + 64");
}

/// The key-only jobs a sun turning 30 degrees in 1-degree steps (elevation 10 to 40) opens on a
/// one-chunk rig settled at 10 degrees, each step's re-bake landed before the next: none under
/// `key far column`; under `key far baked` (the control) one each time the sun has turned past
/// `key_step` (3 degrees, `key_turned`'s strict `>` against the block's packed sun stamp) from
/// the light the block's key words were last baked under.
#[test]
fn a_moving_sun_opens_no_key_job_under_column() {
    let turned = |with_key: bool| {
        let mut rig = Rig::sized(None, 1, 1);
        rig.view.key = with_key.then(|| sun(10.0)).flatten();
        rig.until("the queue settles", |r| r.read().empty());
        let before = rig.read().stats().keys_baked;
        let mut waiting = 0;
        for el in 11..=40 {
            rig.view.key = with_key.then(|| sun(el as f32)).flatten();
            rig.step();
            waiting += rig.read().stats().keys;
            rig.until("the re-key lands", |r| {
                r.read().empty() && r.read().stats().keys == 0
            });
        }
        (rig.read().stats().keys_baked - before, waiting)
    };
    let (column, column_waiting) = turned(false);
    assert_eq!((column, column_waiting), (0, 0), "no key: no key-only job");
    let (baked, _) = turned(true);
    assert_eq!(baked, 8, "with key: the turn re-keys 8 times");
}

/// Every record a non-dig job writes with the key rays gated (`key far column`, the sky on) has
/// `KEY_BAKED` clear and no `DIG_HELD` bit in its first key word, and its held read
/// (`record_dig_visibility`) gives each face no more than its own visibility. Under
/// `key far baked` the same rig's records hold `KEY_BAKED` (the control).
#[test]
fn an_unkeyed_record_is_not_held() {
    let records = |with_key: bool| {
        let mut rig = Rig::new(None);
        rig.view.sky = BAKE_SKY_ON;
        rig.view.key = with_key.then(|| sun(30.0)).flatten();
        rig.until("the queue settles", |r| r.read().empty());
        let record = rig.queue.record_words();
        let mut out: Vec<Vec<u32>> = Vec::new();
        for block in rig.store.words.values() {
            for &dir in block.iter().take(CHUNK_BRICKS) {
                if dir == 0 {
                    continue;
                }
                let run = (dir >> 11) as usize;
                for cell in (run - record..run).step_by(BRICK_WORDS) {
                    out.push(block[cell..cell + BRICK_WORDS].to_vec());
                }
            }
        }
        out
    };
    let column = records(false);
    assert!(!column.is_empty(), "the rig's blocks hold records");
    for r in &column {
        assert_eq!(r[KEY_WORD + 1] & KEY_BAKED, 0, "KEY_BAKED clear: {r:?}");
        assert_eq!(r[KEY_WORD] & DIG_HELD, 0, "no held mark: {r:?}");
        for f in 0..6 {
            assert_eq!(
                record_dig_visibility(r, f),
                record_visibility(r, f),
                "face {f}: no held value"
            );
        }
    }
    let baked = records(true);
    assert!(
        baked.iter().any(|r| r[KEY_WORD + 1] & KEY_BAKED != 0),
        "baked: the records hold KEY_BAKED"
    );
}
