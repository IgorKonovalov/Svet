//! Draw pipeline setup, atmospheric transmittance helper and proportional chip spawn staging
//! extracted from `rubble.rs` (`ADR-0138`, `Plan 0196`).

use std::collections::BTreeMap;

use super::*;

pub(super) fn rubble_draw_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let uniform = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let storage = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let tex = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vf,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("rubble draw"),
        entries: &[
            uniform(0),
            uniform(1),
            storage(2),
            storage(3),
            storage(4),
            storage(5),
            storage(6),
            storage(7),
            storage(8),
            storage(9),
            storage(10),
            storage(11),
            tex(12, wgpu::TextureSampleType::Float { filterable: false }),
            tex(13, wgpu::TextureSampleType::Sint),
            uniform(14),
        ],
    })
}

pub(super) fn build_rubble_draw_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    source: &str,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("rubble draw"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("rubble draw"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let cache = crate::gpu_util::pipeline_cache(device);
    let make = |label, vs, fs, write_mask, depth_compare| {
        crate::gpu_util::create_render_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipe_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth16Unorm,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(depth_compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: cache.as_ref(),
            },
        )
    };
    (
        make(
            "rubble depth seed",
            "vs_depth_seed",
            "fs_depth_seed",
            wgpu::ColorWrites::empty(),
            wgpu::CompareFunction::Always,
        ),
        make(
            "rubble draw",
            "vs_rubble",
            "fs_rubble",
            wgpu::ColorWrites::ALL,
            wgpu::CompareFunction::Greater,
        ),
    )
}

/// Builds the `"rubble draw"` render pipeline (`examples/pipeline_times.rs`).
pub(crate) fn rubble_draw_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let src = rubble_draw_source_for(device_has_f16(device));
    build_rubble_draw_pipelines(device, &rubble_draw_layout(device), &src).1
}

/// Evaluates Hillaire 2020 atmospheric transmittance along zenith cosine `mu` from `alt_km`
/// above the planet surface so `rubble_draw.wgsl` matches `sky.wgsl::key_light_at`.
pub(super) fn sky_sun_transmittance(
    sky: &crate::sky::Sky,
    cam_z: f32,
    voxel_size: f32,
    mu: f32,
) -> [f32; 3] {
    if mu <= 0.0 {
        return [0.0; 3];
    }
    let a = &sky.atmosphere;
    let alt_km = ((cam_z - sky.altitude_zero_z) * voxel_size + sky.base_altitude_m).max(0.0) * 1e-3;
    let r0 = a.bottom_radius_km + alt_km;
    let disc = (r0 * r0 * (mu * mu - 1.0) + a.top_radius_km * a.top_radius_km).max(0.0);
    let t_top = (-r0 * mu + disc.sqrt()).max(0.0);
    let steps = 16usize;
    let dt = t_top / steps as f32;
    let mut od = [0.0f32; 3];
    for s in 0..steps {
        let t = (s as f32 + 0.5) * dt;
        let h = ((r0 * r0 + t * t + 2.0 * r0 * t * mu).sqrt() - a.bottom_radius_km).max(0.0);
        let dr = (-h / a.rayleigh_scale_height_km.max(1e-3)).exp();
        let dm = (-h / a.mie_scale_height_km.max(1e-3)).exp();
        let doz = (1.0 - (h - 25.0).abs() / 15.0).max(0.0);
        for (c, slot) in od.iter_mut().enumerate() {
            let ext = a.rayleigh_scattering[c] * 1000.0 * dr
                + a.mie_extinction[c] * 1000.0 * dm
                + a.ozone_absorption[c] * 1000.0 * doz;
            *slot += ext * dt;
        }
    }
    od.map(|d| (-d).exp())
}

/// Low-bias 32-bit hash matching `common.wgsl::hash_u32`.
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

fn hash_unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// Converts a [`GpuRubbleSpawn`] + material `(restitution, friction)` into a `64 B` GPU chip.
/// Returns `None` if `pos_voxels` has any non-finite component, and zeros any non-finite
/// `vel_voxels_s` component so `NaN` never enters `vel`, `spin_amp` or `ang_vel`.
pub(super) fn build_chip(
    s: GpuRubbleSpawn,
    slot: u32,
    restitution: u8,
    friction: u8,
) -> Option<RubbleChip> {
    if !s.pos_voxels.iter().all(|c| c.is_finite()) {
        return None;
    }
    let vel = s.vel_voxels_s.map(|c| if c.is_finite() { c } else { 0.0 });
    let mat_id = s.material_id & 0xFFFF;
    let seed = s.material_id >> 16;
    let h0 = hash_u32(seed ^ mat_id.wrapping_mul(0x9E37_79B9) ^ slot.wrapping_mul(0x85EB_CA6B));
    let h1 = hash_u32(h0 ^ 0xA24B_AED4);
    let h2 = hash_u32(h1 ^ 0x9FB2_1C65);
    let h3 = hash_u32(h2 ^ 0x27D4_EB2D);

    let rot_q = if seed == 0 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        let u1 = hash_unit(h0);
        let u2 = hash_unit(h1) * std::f32::consts::TAU;
        let u3 = hash_unit(h2) * std::f32::consts::TAU;
        let r1 = (1.0 - u1).max(0.0).sqrt();
        let r2 = u1.max(0.0).sqrt();
        [r1 * u2.sin(), r1 * u2.cos(), r2 * u3.sin(), r2 * u3.cos()]
    };

    let speed = (f64::from(vel[0]).powi(2) + f64::from(vel[1]).powi(2) + f64::from(vel[2]).powi(2))
        .sqrt() as f32;
    let spin_amp = if seed == 0 && speed == 0.0 {
        0.0
    } else if speed.is_finite() {
        (speed * 0.25).clamp(1.5, 9.0)
    } else {
        9.0
    };
    let ang_vel = [
        (hash_unit(h3) * 2.0 - 1.0) * spin_amp,
        (hash_unit(hash_u32(h3 ^ 1)) * 2.0 - 1.0) * spin_amp,
        (hash_unit(hash_u32(h3 ^ 2)) * 2.0 - 1.0) * spin_amp,
    ];

    let half = if s.half_voxels.is_finite() {
        s.half_voxels.clamp(0.05, 1.0)
    } else {
        0.25
    };
    let flags = CHIP_ALIVE | (u32::from(restitution) << 8) | (u32::from(friction) << 16);
    Some(RubbleChip {
        pos: s.pos_voxels,
        half,
        vel,
        flags,
        rot_q,
        ang_vel,
        mat_and_age: mat_id,
    })
}

/// Caps `spawns` to `cap` entries while preserving proportional representation across materials
/// and keeping a `>= 1` floor per present `MaterialId` (up to `cap` distinct materials) via
/// largest-remainder rounding, matching `apps/flythrough/src/rubble.rs`.
pub(super) fn cap_spawns_proportionally(
    spawns: Vec<GpuRubbleSpawn>,
    cap: usize,
) -> Vec<GpuRubbleSpawn> {
    if spawns.len() <= cap {
        return spawns;
    }
    if cap == 0 {
        return Vec::new();
    }
    let mut by_mat: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    for (idx, s) in spawns.iter().enumerate() {
        by_mat
            .entry((s.material_id & 0xFFFF) as u16)
            .or_default()
            .push(idx);
    }
    let mut active: Vec<(u16, usize)> = by_mat
        .iter()
        .map(|(&mat, idxs)| (mat, idxs.len()))
        .collect();
    let scaled: Vec<(u16, usize)> = if active.len() >= cap {
        active.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        active.truncate(cap);
        active.sort_by_key(|&(m, _)| m);
        active.into_iter().map(|(m, _)| (m, 1)).collect()
    } else {
        let k = active.len();
        let rem = (cap - k) as u128;
        let total_excess: u128 = active.iter().map(|&(_, n)| (n - 1) as u128).sum();
        let mut alloc = Vec::with_capacity(k);
        let mut remainders = Vec::with_capacity(k);
        let mut used = k;
        for (idx, &(mat, count)) in active.iter().enumerate() {
            let excess = (count - 1) as u128;
            let num = rem * excess;
            let extra = (num / total_excess) as usize;
            let frac = num % total_excess;
            let a = 1 + extra;
            alloc.push(a);
            used += extra;
            if a < count {
                remainders.push((frac, count, mat, idx));
            }
        }
        let mut leftover = cap.saturating_sub(used);
        remainders.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        for &(_, _, _, idx) in &remainders {
            if leftover == 0 {
                break;
            }
            alloc[idx] += 1;
            leftover -= 1;
        }
        active
            .into_iter()
            .zip(alloc)
            .map(|((m, _), n)| (m, n))
            .collect()
    };

    let mut keep_indices = Vec::with_capacity(cap);
    for (mat, want) in scaled {
        let idxs = &by_mat[&mat];
        let have = idxs.len();
        if want >= have {
            keep_indices.extend_from_slice(idxs);
        } else {
            for i in 0..want {
                keep_indices.push(idxs[(i * have) / want]);
            }
        }
    }
    keep_indices.sort_unstable();
    keep_indices.into_iter().map(|i| spawns[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chip_layout_matches_64_byte_contract() {
        assert_eq!(size_of::<RubbleChip>(), 64);
        assert_eq!(size_of::<GpuRubbleSpawn>(), 32);
        assert_eq!(
            u64::from(RUBBLE_CAPACITY_FULL) * size_of::<RubbleChip>() as u64,
            4 << 20
        );
        assert_eq!(
            u64::from(RUBBLE_CAPACITY_PORTABLE) * size_of::<RubbleChip>() as u64,
            1 << 20
        );
    }

    #[test]
    fn build_chip_packs_flags_and_unit_quaternion() {
        let c = build_chip(
            GpuRubbleSpawn {
                pos_voxels: [10.0, 12.0, 20.0],
                half_voxels: 0.25,
                vel_voxels_s: [5.0, -3.0, 8.0],
                material_id: 7 | (42 << 16),
            },
            3,
            120,
            180,
        )
        .expect("finite spawn builds chip");
        assert_eq!(c.flags & CHIP_ALIVE, CHIP_ALIVE);
        assert_eq!(c.flags & CHIP_SLEEPING, 0);
        assert_eq!((c.flags >> 8) & 0xFF, 120);
        assert_eq!((c.flags >> 16) & 0xFF, 180);
        assert_eq!(c.mat_and_age & 0xFFFF, 7);
        let qlen =
            (c.rot_q[0].powi(2) + c.rot_q[1].powi(2) + c.rot_q[2].powi(2) + c.rot_q[3].powi(2))
                .sqrt();
        assert!((qlen - 1.0).abs() < 1e-5, "unit quaternion: {qlen}");
    }

    #[test]
    fn build_chip_skips_non_finite_pos_and_sanitizes_velocity() {
        let bad_pos = GpuRubbleSpawn {
            pos_voxels: [1.0, f32::NAN, 3.0],
            half_voxels: 0.25,
            vel_voxels_s: [1.0, 2.0, 3.0],
            material_id: 1,
        };
        assert!(build_chip(bad_pos, 0, 50, 100).is_none());

        let inf_pos = GpuRubbleSpawn {
            pos_voxels: [f32::INFINITY, 0.0, 0.0],
            ..bad_pos
        };
        assert!(build_chip(inf_pos, 0, 50, 100).is_none());

        let bad_vel = GpuRubbleSpawn {
            pos_voxels: [1.0, 2.0, 3.0],
            half_voxels: f32::NAN,
            vel_voxels_s: [f32::NAN, f32::NEG_INFINITY, 4.0],
            material_id: 2 | (9 << 16),
        };
        let chip = build_chip(bad_vel, 1, 50, 100).expect("finite pos builds chip");
        assert_eq!(chip.vel, [0.0, 0.0, 4.0]);
        assert_eq!(chip.half, 0.25);
        assert!(chip.ang_vel.iter().all(|c| c.is_finite()));
        assert!(chip.rot_q.iter().all(|c| c.is_finite()));
    }

    #[test]
    fn cap_spawns_proportionally_preserves_minority_materials() {
        let mut spawns = Vec::new();
        for i in 0..5000u32 {
            spawns.push(GpuRubbleSpawn {
                pos_voxels: [i as f32, 0.0, 0.0],
                half_voxels: 0.25,
                vel_voxels_s: [0.0; 3],
                material_id: 1,
            });
        }
        spawns.push(GpuRubbleSpawn {
            pos_voxels: [1.0, 1.0, 1.0],
            half_voxels: 0.25,
            vel_voxels_s: [0.0; 3],
            material_id: 2,
        });
        for i in 0..3u32 {
            spawns.push(GpuRubbleSpawn {
                pos_voxels: [2.0, i as f32, 2.0],
                half_voxels: 0.25,
                vel_voxels_s: [0.0; 3],
                material_id: 3,
            });
        }
        let capped = cap_spawns_proportionally(spawns, 64);
        assert_eq!(capped.len(), 64);
        let c1 = capped
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) == 1)
            .count();
        let c2 = capped
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) == 2)
            .count();
        let c3 = capped
            .iter()
            .filter(|s| (s.material_id & 0xFFFF) == 3)
            .count();
        assert_eq!(c2, 1, "single-chip minority material must be preserved");
        assert!(c3 >= 1, "small minority material must be preserved");
        assert_eq!(c1 + c2 + c3, 64);
    }
}
