// `gpu_outdoor`'s canopy readings (Plan 0086 Phase 24b, the 86c window's defect B), included by
// `gpu_outdoor.rs` (kept apart for the file-size cap).

mod canopy {
    pub(super) mod reading {
        use svet_render::test_support::{FrameSetters};
        use super::super::support;
        use support::terms::Rig;
        use svet_render::{Camera, Frame, LightSettings, exposure::Exposure, settings::{LightHooks, Lighting}};

        /// The pairs of frames the pop share reads, the last of a run's.
        const POP_PAIRS: u32 = 32;

        /// A pixel's class: the floor (no leaf or bark among the 8 voxels about the hit), a
        /// trunk (bark), or neither (a leaf, the sky).
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(in super::super) enum Class {
            Floor,
            Trunk,
            Other,
        }

        /// A frame stepped by hand with its step count (the jitter's phase follows it) and its
        /// display size.
        pub(in super::super) struct Run {
            f: Frame,
            steps: u32,
        }

        impl Run {
            pub(in super::super) fn step(&mut self, rig: &Rig, cam: &Camera, light: &LightSettings) {
                self.f.render_once(&rig.gpu, cam, light);
                self.steps += 1;
            }
        }

        /// The defaults' frame on the forest rig under `sky`, FSR 2 from `internal` to `out`.
        pub(in super::super) fn frame_sized(
            rig: &mut Rig,
            sky: Option<svet_render::sky::Sky>,
            baked: bool,
            exposure: Exposure,
            internal: [u32; 2],
            out: [u32; 2],
        ) -> Run {
            let mut f = Frame::with_sizes(&rig.device, &rig.queue, internal, out);
            f.set_upscaler_kind(
                svet_render::settings::UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings::default()),
            );
            f.set_look(svet_render::settings::LookSettings {
                far_normal: flythrough::LookPreset::DEFAULT.far_normal,
                ..svet_render::settings::LookSettings::default()
            });
            f.set_material_styles(
                &flythrough::outdoor_styles(flythrough::LeafShadow::Voxel),
            );
            let base = flythrough::default_lighting();
            f.set_lighting(Lighting {
                lamp: sky.is_none(),
                exposure,
                sky_rays: if baked || sky.is_none() {
                    base.sky_rays
                } else {
                    0
                },
                ..base
            });
            f.set_sky(sky);
            if baked && sky.is_some() {
                f.light_mut().bake_until(
                    &mut rig.gpu,
                    &rig.world,
                    rig.world.extent(),
                    &svet_render::BakeSettings::default(),
                    &mut |_| {},
                )
                .expect("the store fits");
            }
            f.set_dt(1.0 / 60.0);
            Run { f, steps: 0 }
        }

        /// What a run's last frame reads: per lighting pixel the class and history age, plus
        /// history rejections over the last [`POP_PAIRS`] frames.
        pub(in super::super) struct Read {
            /// Per lighting pixel at the last frame: the class and the history's age.
            pub(in super::super) light_class: Vec<Class>,
            pub(in super::super) light_age: Vec<f32>,
            /// The history rejections per frame over the last [`POP_PAIRS`] frames.
            pub(in super::super) rejections: Vec<[u32; 4]>,
        }

        /// Resets `r`'s history, sets `hooks`, `history`, and `key`, steps `frames` frames, and
        /// reads the last [`POP_PAIRS`] + 1.
        #[allow(clippy::too_many_arguments, reason = "a reading's knobs")]
        pub(in super::super) fn hold_capped(
            rig: &Rig,
            cam: &Camera,
            r: &mut Run,
            hooks: LightHooks,
            history: u32,
            key: u32,
            frames: u32,
            align: Option<(u32, u32)>,
        ) -> Read {
            use svet_render::debug::{read_rgba16f, read_rgba32f};
            r.f.light_mut().set_light_hooks(hooks);
            r.f.light_mut().set_count_store(true);
            r.f.set_lighting(Lighting {
                sky_history: history,
                key_history: key,
                ..r.f.lighting()
            });
            r.f.reset_history();
            let mut total = frames;
            if let Some((phase, phases)) = align {
                while (r.steps + total) % phases != phase {
                    total += 1;
                }
            }
            let light = LightSettings::default();
            for _ in 0..total - POP_PAIRS {
                r.step(rig, cam, &light);
            }
            let (d, q) = (&rig.device, &rig.queue);
            let mut rejections = Vec::with_capacity(POP_PAIRS as usize);
            for _ in 0..POP_PAIRS {
                r.step(rig, cam, &light);
                rejections.push(r.f.light().read_history_rejections());
            }
            let hits = read_rgba32f(d, q, svet_render::debug::light_hit_positions(&r.f));
            Read {
                light_class: hits.iter().map(|h| class_of(&rig.world, h)).collect(),
                light_age: read_rgba16f(d, q, svet_render::debug::moments(&r.f))
                    .iter()
                    .map(|m| m[2])
                    .collect(),
                rejections,
            }
        }

        /// The class of a lighting pixel's hit `h`.
        fn class_of(world: &svet_world::World, h: &[f32; 4]) -> Class {
            use flythrough::outdoor::{BARK, is_leaf};
            if h[3] <= 0.0 || h[3] >= 1.0e30 || h[..3].iter().any(|v| v.is_nan()) {
                return Class::Other;
            }
            let (mut leaf, mut bark) = (false, false);
            for k in 0..8 {
                let v: [i32; 3] = std::array::from_fn(|a| {
                    let o = if k >> a & 1 == 1 { 0.01 } else { -0.01 };
                    (h[a] + o).floor() as i32
                });
                match world.material_at(svet_world::VoxelCoord(v)) {
                    Some(m) if is_leaf(m) => leaf = true,
                    Some(m) if m == BARK => bark = true,
                    _ => {}
                }
            }
            if leaf {
                Class::Other
            } else if bark {
                Class::Trunk
            } else {
                Class::Floor
            }
        }
    }
}
