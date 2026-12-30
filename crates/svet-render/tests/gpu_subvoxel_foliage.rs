//! GPU stillness, overhang-carve and `Rich` shadow-dapple gates for near-camera cosmetic
//! sub-voxel hanging vines and opt-in still canopy leaf fringes (`ADR-0129`, `Plan 0174 Phase 5`).
//!
//! Runs on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe in `< 8 s`:
//! 1. `FoliageDetail::Vines` (`Floor`/`High` default) renders ceiling-pinned hanging vines under
//!    exposed overhangs while keeping broadleaf trees clean `10 cm` crowns (`0` leaf fringes),
//!    fits inside `<= 26 MiB` (`overflow == 0`), and executes `0` sub-brick shadow reads in
//!    `ViewMode::Steps`.
//! 2. `FoliageDetail::RichVines` and `FoliageDetail::RichDapple` cast non-zero `4^3` macro-mask
//!    sun dapple shadow onto the sunlit floor beneath overhang vines and leaf fringes, while
//!    opt-in `FoliageDetail::Fringes` keeps leaf fringes strictly still (`0` wind shear) even
//!    under non-zero wind (`Wind::default()`).
//! 3. With `Wind::STILL` + `UpscalerChoice::Off`, 16 consecutive frames produce `0` changed
//!    pixels (`ADR-0076` rule 1), and carving an overhang brick clears all hanging vine
//!    sub-voxels beneath it immediately on the dig frame (`0` floating vines, `overflow == 0`).

mod support;

use support::{device, small, sync_now};
use svet_render::debug::{
    direct, hit_positions, hit_records, read_rgba8, read_rgba16f, read_rgba16u, read_rgba32f,
    subvoxel_reserved_bytes, subvoxel_stats,
};
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::{
    CloudQuality, FoliageDetail, Grass, Lighting, LookSettings, RenderScale, RenderSettings,
    ToneMap, UpscalerChoice, ViewMode, VolumetricQuality, Wind,
};
use svet_render::sky::{Body, Sky};
use svet_render::{Camera, Frame, GpuWorld, LightSettings, MirrorWindow};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialId, MaterialTable,
    Mode, World, WorldWriter,
};

const W: u32 = 40;
const H: u32 = 30;
const HIT_SUBVOXEL_SHIFT: u16 = 12;
const HIT_SUBVOXEL_MASK: u16 = 15;
const MAX_RESERVED_BYTES: u64 = 26 * 1024 * 1024;

#[derive(Clone, Copy)]
struct SceneMats {
    floor_stone: MaterialId,
    overhang_rock: MaterialId,
    leaf_broad: MaterialId,
}

fn overhang_and_canopy_world() -> (World, SceneMats) {
    let mut table = MaterialTable::new();
    let floor_stone = table.push(Material {
        albedo: [0.68, 0.66, 0.62],
        ..Material::named("floor_stone")
    });
    let overhang_rock = table.push(Material {
        albedo: [0.42, 0.40, 0.38],
        ..Material::named("overhang_rock")
    });
    let leaf_broad = table.push(Material {
        albedo: [0.22, 0.46, 0.16],
        ..Material::named("leaf_broad")
    });
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 {
                floor_stone
            } else if (8..36).contains(&x) && (26..28).contains(&y) && (24..26).contains(&z) {
                overhang_rock
            } else if (40..54).contains(&x) && (26..28).contains(&y) && (17..22).contains(&z) {
                leaf_broad
            } else {
                AIR
            }
        }),
        &table,
    );
    (
        world,
        SceneMats {
            floor_stone,
            overhang_rock,
            leaf_broad,
        },
    )
}

fn sunlit_sky() -> Sky {
    let sun_dir = Vec3::new(0.0, 0.60, 0.80).normalize().to_array();
    let moon_dir = sun_dir.map(|c| -c);
    let mut sun = Body::sun(sun_dir);
    sun.angular_radius = 0.0;
    Sky::new(sun, Body::moon(moon_dir))
}

fn foliage_settings(
    foliage_detail: FoliageDetail,
    wind: Wind,
    view: ViewMode,
    lamp: bool,
) -> RenderSettings {
    RenderSettings {
        grass: Grass::Off,
        foliage_detail,
        wind,
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        clouds: CloudQuality::Off,
        volumetrics: VolumetricQuality::Off,
        aerial: false,
        bloom_levels: 0,
        look: LookSettings {
            view,
            ..LookSettings::default()
        },
        lighting: Lighting {
            lamp,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(if lamp { 0.85 } else { 0.008 }),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    }
}

fn luma_u8(px: &[u8]) -> f32 {
    0.2126 * f32::from(px[0]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[2])
}

struct Rig {
    device: svet_render::wgpu::Device,
    queue: svet_render::wgpu::Queue,
    gpu: GpuWorld,
    frame: Frame,
    cam: Camera,
    mats: SceneMats,
}

impl Rig {
    fn count_variants(&self) -> (usize, usize) {
        let rec = read_rgba16u(&self.device, &self.queue, hit_records(&self.frame));
        let mut leaf_px = 0usize;
        let mut vine_px = 0usize;
        for r in &rec {
            if (r[3] & 1) != 0 {
                let sv = (r[3] >> HIT_SUBVOXEL_SHIFT) & HIT_SUBVOXEL_MASK;
                if sv == 12 || sv == 13 {
                    leaf_px += 1;
                } else if sv == 14 || sv == 15 {
                    vine_px += 1;
                }
            }
        }
        (leaf_px, vine_px)
    }

    fn assert_zero_floor_shadow_reads(&mut self, light: &LightSettings) -> Vec<[u16; 4]> {
        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::Off,
            Wind::STILL,
            ViewMode::Shaded,
            false,
        ));
        self.frame.render_once(&self.gpu, &self.cam, light);
        assert_eq!(
            subvoxel_reserved_bytes(&self.frame),
            0,
            "FoliageDetail::Off must reserve 0 B of sub-voxel VRAM"
        );
        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::Off,
            Wind::STILL,
            ViewMode::Steps,
            false,
        ));
        self.frame.render_once(&self.gpu, &self.cam, light);
        let steps_off = read_rgba16f(&self.device, &self.queue, direct(&self.frame));
        let rec_off = read_rgba16u(&self.device, &self.queue, hit_records(&self.frame));

        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::Vines,
            Wind::STILL,
            ViewMode::Steps,
            false,
        ));
        self.frame.render_once(&self.gpu, &self.cam, light);
        let steps_vines = read_rgba16f(&self.device, &self.queue, direct(&self.frame));
        let rec_vines = read_rgba16u(&self.device, &self.queue, hit_records(&self.frame));

        let mut floor_casting = 0usize;
        for (i, ((so, sv), (ro, rv))) in steps_off
            .iter()
            .zip(steps_vines.iter())
            .zip(rec_off.iter().zip(rec_vines.iter()))
            .enumerate()
        {
            let both_floor = (ro[3] & 1) != 0
                && (rv[3] & 1) != 0
                && ro[2] == self.mats.floor_stone
                && rv[2] == self.mats.floor_stone
                && ((rv[3] >> HIT_SUBVOXEL_SHIFT) & HIT_SUBVOXEL_MASK) == 0;
            if both_floor && so[3] > 0.5 {
                floor_casting += 1;
                assert_eq!(sv[0], so[0], "Floor Vines pixel {i} key shadow steps");
                assert_eq!(sv[1], so[1], "Floor Vines pixel {i} key shadow loads");
                assert_eq!(sv[2], so[2], "Floor Vines pixel {i} key shadow pool reads");
            }
        }
        assert!(
            floor_casting > 60,
            "expected >60 sunlit floor pixels casting key shadows, got {floor_casting}"
        );
        rec_vines
    }

    fn assert_dapple_and_still_fringes(&mut self, light: &LightSettings, rec_vines: &[[u16; 4]]) {
        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::Vines,
            Wind::STILL,
            ViewMode::Shaded,
            false,
        ));
        self.frame.reset_history();
        self.frame.render_once(&self.gpu, &self.cam, light);
        let img_vines_sun = read_rgba8(&self.device, &self.queue, self.frame.target());

        let stats_vines = subvoxel_stats(&self.frame);
        assert!(
            stats_vines.reserved_bytes > 0 && stats_vines.reserved_bytes <= MAX_RESERVED_BYTES,
            "sub-voxel reservation {} B must be in (0, {MAX_RESERVED_BYTES}]",
            stats_vines.reserved_bytes
        );
        assert!(
            stats_vines.live_slots > 0 && stats_vines.overflow_count == 0,
            "Vines expected live sub-voxel slots with zero overflow, got {stats_vines:?}"
        );
        let (leaf_in_vines, vine_in_vines) = self.count_variants();
        assert_eq!(leaf_in_vines, 0, "Vines must emit 0 canopy leaf fringes");
        assert!(vine_in_vines > 10, "expected live vines ({vine_in_vines})");

        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::RichVines,
            Wind::STILL,
            ViewMode::Shaded,
            false,
        ));
        self.frame.reset_history();
        self.frame.render_once(&self.gpu, &self.cam, light);
        let img_rich_vines = read_rgba8(&self.device, &self.queue, self.frame.target());
        let vine_dappled_floor = img_vines_sun
            .chunks_exact(4)
            .zip(img_rich_vines.chunks_exact(4))
            .zip(rec_vines.iter())
            .filter(|((a, b), r)| {
                (r[3] & 1) != 0
                    && r[2] == self.mats.floor_stone
                    && ((r[3] >> HIT_SUBVOXEL_SHIFT) & HIT_SUBVOXEL_MASK) == 0
                    && luma_u8(a) - luma_u8(b) > 4.0
            })
            .count();
        assert!(
            vine_dappled_floor > 5,
            "RichVines must darken sunlit floor beneath vines ({vine_dappled_floor} px)"
        );

        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::Fringes,
            Wind::STILL,
            ViewMode::Shaded,
            false,
        ));
        self.frame.reset_history();
        self.frame.render_once(&self.gpu, &self.cam, light);
        let (leaf_in_fringes, vine_in_fringes) = self.count_variants();
        assert!(
            leaf_in_fringes > 10 && vine_in_fringes > 10,
            "opt-in Fringes must render both fringes ({leaf_in_fringes}) and vines ({vine_in_fringes})"
        );
        let img_fringes_sun = read_rgba8(&self.device, &self.queue, self.frame.target());
        let rec_fringes0 = read_rgba16u(&self.device, &self.queue, hit_records(&self.frame));

        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::RichDapple,
            Wind::STILL,
            ViewMode::Shaded,
            false,
        ));
        self.frame.reset_history();
        self.frame.render_once(&self.gpu, &self.cam, light);
        let img_rich_dapple = read_rgba8(&self.device, &self.queue, self.frame.target());
        let pos_fringes = read_rgba32f(&self.device, &self.queue, hit_positions(&self.frame));
        let leaf_dappled_floor = img_fringes_sun
            .chunks_exact(4)
            .zip(img_rich_dapple.chunks_exact(4))
            .zip(rec_fringes0.iter().zip(pos_fringes.iter()))
            .filter(|((a, b), (r, p))| {
                (r[3] & 1) != 0
                    && r[2] == self.mats.floor_stone
                    && ((r[3] >> HIT_SUBVOXEL_SHIFT) & HIT_SUBVOXEL_MASK) == 0
                    && p[0] >= 38.0
                    && luma_u8(a) - luma_u8(b) > 4.0
            })
            .count();
        assert!(
            leaf_dappled_floor > 3,
            "RichDapple must darken sunlit floor beneath leaf fringes ({leaf_dappled_floor} px)"
        );

        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::Fringes,
            Wind::default(),
            ViewMode::Shaded,
            false,
        ));
        for _ in 0..2 {
            self.frame.render_once(&self.gpu, &self.cam, light);
        }
        let rec_fringes_wind = read_rgba16u(&self.device, &self.queue, hit_records(&self.frame));
        let moved_leaf_px = rec_fringes0
            .iter()
            .zip(rec_fringes_wind.iter())
            .filter(|(r0, rw)| {
                let sv = |r: &[u16; 4]| {
                    if (r[3] & 1) != 0 {
                        (r[3] >> HIT_SUBVOXEL_SHIFT) & HIT_SUBVOXEL_MASK
                    } else {
                        0
                    }
                };
                let (s0, sw) = (sv(r0), sv(rw));
                (s0 == 12 || s0 == 13 || sw == 12 || sw == 13) && r0 != rw
            })
            .count();
        assert_eq!(
            moved_leaf_px, 0,
            "opt-in leaf fringes must stay strictly still under wind ({moved_leaf_px} px moved)"
        );
    }

    fn assert_stillness_and_overhang_carve(&mut self, writer: &mut WorldWriter) {
        let lamp_light = LightSettings::at_eye();
        self.frame.set_sky(None);
        self.frame.apply_settings(&foliage_settings(
            FoliageDetail::Fringes,
            Wind::STILL,
            ViewMode::Shaded,
            true,
        ));
        self.frame.reset_history();
        self.frame.render_once(&self.gpu, &self.cam, &lamp_light);
        let img0 = read_rgba8(&self.device, &self.queue, self.frame.target());
        for f in 1..16u32 {
            self.frame.render_once(&self.gpu, &self.cam, &lamp_light);
            let img = read_rgba8(&self.device, &self.queue, self.frame.target());
            let changed = img
                .chunks_exact(4)
                .zip(img0.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(
                changed, 0,
                "wind = 0 with FSR 2 off changed {changed} pixels on frame {f}"
            );
        }

        let count_vines_by_bx = |rig: &Self| -> [usize; 8] {
            let rec = read_rgba16u(&rig.device, &rig.queue, hit_records(&rig.frame));
            let pos = read_rgba32f(&rig.device, &rig.queue, hit_positions(&rig.frame));
            let mut counts = [0usize; 8];
            for (r, p) in rec.iter().zip(pos.iter()) {
                let sv = if (r[3] & 1) != 0 {
                    (r[3] >> HIT_SUBVOXEL_SHIFT) & HIT_SUBVOXEL_MASK
                } else {
                    0
                };
                if sv == 14 || sv == 15 {
                    let bx = (p[0].floor() as i32) >> 3;
                    if (0..8).contains(&bx) {
                        counts[bx as usize] += 1;
                    }
                }
            }
            counts
        };
        let before_bx = count_vines_by_bx(self);
        let (target_bx, target_before) = before_bx
            .iter()
            .copied()
            .enumerate()
            .max_by_key(|&(_, n)| n)
            .expect("non-empty vine brick counts");
        let other_before: usize = before_bx.iter().sum::<usize>() - target_before;
        assert!(
            target_before > 3 && other_before > 3,
            "expected vines in target brick {target_bx} ({target_before}) and neighbors ({other_before})"
        );

        let x0 = (target_bx * 8) as i32;
        let dig_min = Fixed3([x0, 26, 24].map(|v| i64::from(v) * FIXED_ONE));
        let dig_max = Fixed3([x0 + 8, 28, 26].map(|v| i64::from(v) * FIXED_ONE));
        let res = writer
            .apply(&EditOp::box_(dig_min, dig_max, Mode::Carve))
            .expect("carve overhang brick");
        let (aabb_min, aabb_max) = res.aabb.expect("overhang carve returned non-empty AABB");
        sync_now(&mut self.gpu, writer.world()).expect("sync carved overhang world");
        self.frame.invalidate(aabb_min.0, aabb_max.0);

        self.frame.render_once(&self.gpu, &self.cam, &lamp_light);
        let after_bx = count_vines_by_bx(self);
        let target_after = after_bx[target_bx];
        let other_after: usize = after_bx.iter().sum::<usize>() - target_after;
        assert_eq!(
            target_after, 0,
            "carving overhang brick {target_bx} left {target_after} floating vines on the dig frame"
        );
        assert!(
            other_after > 3,
            "neighboring uncarved overhang bricks must keep hanging vines ({other_after})"
        );
        assert_eq!(subvoxel_stats(&self.frame).overflow_count, 0);
    }
}

#[test]
fn stillness_zero_floor_shadow_reads_dapple_and_overhang_carve_clear() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, mats) = overhang_and_canopy_world();
    let (mut writer, _residency) = world.into_writer();
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        small(MirrorWindow::Fixed(writer.world().extent())),
    );
    sync_now(&mut gpu, writer.world()).expect("sync overhang/canopy world");

    let cam = Camera {
        position: Vec3::new(32.0, 5.5, 16.5),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.10,
        vfov: 0.88,
    };
    let mut frame = Frame::new(&device, &queue, W, H);
    frame.set_foliage_materials(&[mats.leaf_broad], &[], &[], &[mats.overhang_rock]);
    frame.set_sky(Some(sunlit_sky()));
    frame.set_dt(1.0 / 60.0);

    let mut rig = Rig {
        device,
        queue,
        gpu,
        frame,
        cam,
        mats,
    };
    let light = LightSettings::default();
    let rec_vines = rig.assert_zero_floor_shadow_reads(&light);
    rig.assert_dapple_and_still_fringes(&light, &rec_vines);
    rig.assert_stillness_and_overhang_carve(&mut writer);
}
