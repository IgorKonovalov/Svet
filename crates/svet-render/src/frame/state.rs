//! What the frame's uniforms are built from between encodes: the history the temporal pass
//! reads, the light and lamp change keys, the light table, the edit boxes and the blue noise.

use super::*;

/// One held dig AABB with its remaining fade frames (`History::dig_held`, Plan 0218 Phase 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HeldEdit {
    pub(super) aabb: [[i32; 3]; 2],
    pub(super) frames_left: u8,
}

/// What the next frame's temporal pass reads of the past.
#[derive(Default)]
pub(super) struct History {
    /// The previous frame's views, and whether its hit buffer and history are valid.
    pub(super) prev_views: [View; MAX_VIEWS],
    pub(super) valid: bool,
    /// The views of the last `encode` with history, and whether one ran since `advance`.
    pub(super) last_views: [View; MAX_VIEWS],
    pub(super) encoded: bool,
    /// The frames since the view last changed, the jitter aside, of the previous frame and of
    /// the last encode (`Params::history` bits 16..32, [`HISTORY_STILL_SHIFT`]).
    pub(super) prev_still: u32,
    pub(super) last_still: u32,
    /// The edit boxes collected for the next `encode`, and whether more than `MAX_EDITS`
    /// arrived.
    pub(super) edits: Vec<[[i32; 3]; 2]>,
    pub(super) overflow: bool,
    /// Bounded (`<= MAX_EDITS`) newest-retained held dig boxes for `bake::held` (`in_held_box`),
    /// each expiring once `frames_left == 0` after the live queue holds no dig (Plan 0218 Phase 4).
    pub(super) dig_held: Vec<HeldEdit>,
    /// The view mode changed since the last encode: the upscaler's history holds another
    /// view's image.
    pub(super) view_changed: bool,
    /// The light list of the last encode with history: the bouncing lights' moves are against it.
    pub(super) last: Option<LightList>,
    /// The consumer's lights (the headlamp's slot left out) of the last encode with history.
    pub(super) listed: Option<Vec<Light>>,
    /// The static light of the last encode with history (`None` before the first).
    pub(super) light_key: Option<LightKey>,
    /// The bounce channel's list lights of the last encode with history ([`bounce_key`]).
    pub(super) bounce_key: Option<Vec<Light>>,
    /// Encoded frames with a probe update left in the open light-change window.
    pub(super) light_window: u32,
    /// `GpuWorld::id` of the last encode with history; a mismatch drops temporal and upscaler
    /// history automatically (Plan 0149 Phase 5).
    pub(super) last_world_id: Option<u64>,
}

impl History {
    /// This encode's `still` ([`HISTORY_STILL_SHIFT`]): one more than the previous frame's
    /// while the history is `valid` and each of `views` is the previous frame's but for the
    /// jitter ([`view_still`]), else 0.
    pub(super) fn step_still(&mut self, valid: bool, views: &[View]) -> u32 {
        let same = views
            .iter()
            .zip(&self.prev_views)
            .all(|(v, p)| view_still(p, v));
        self.last_still = if valid && same {
            (self.prev_still + 1).min(STILL_MAX)
        } else {
            0
        };
        self.last_still
    }

    /// Records the encoded `GpuWorld`'s id; returns `true` and clears all temporal/upscaler
    /// history when the mirror changed from the previous encode (Plan 0149 Phase 5).
    pub(super) fn note_world(&mut self, world_id: u64) -> bool {
        let swapped = self.last_world_id.is_some_and(|prev| prev != world_id);
        if swapped {
            *self = Self {
                view_changed: true,
                last_world_id: Some(world_id),
                ..Self::default()
            };
        } else {
            self.last_world_id = Some(world_id);
        }
        swapped
    }
}

/// What a frame's static light depends on, as the probe volume's light-change window compares
/// it between encodes: the lamp's switch and its parameters (not `masks` or `skips`, which
/// leave the walk byte-identical, and not its pose, which follows the camera). Exposure and the
/// tone map come after the light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LightKey {
    pub(super) lamp: bool,
    pub(super) params: LampKey,
}

/// The lamp's parameters as a frame's [`Params`] carry them: its camera-relative pose
/// ([`Params::lamp_pose`]), its intensity, its colour, its cone's cosines and its shadow switch. `masks`
/// and `skips` leave the walk byte-identical and are not part of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LampKey {
    pub(super) pose: [f32; 3],
    pub(super) intensity: f32,
    pub(super) color: [f32; 3],
    pub(super) cos_inner: f32,
    pub(super) cos_outer: f32,
    pub(super) shadows: bool,
}

impl LampKey {
    pub(super) fn of(p: &Params) -> Self {
        Self {
            pose: p.lamp_pose,
            intensity: p.lamp.intensity,
            color: p.lamp.color,
            cos_inner: p.lamp.cos_inner,
            cos_outer: p.lamp.cos_outer,
            shadows: p.flags & FLAG_SHADOWS != 0,
        }
    }
}

impl LightKey {
    /// Whether the lamp's light differs between `self` and `other`: its switch or its
    /// parameters.
    pub(super) fn lamp_differs(&self, other: &Self) -> bool {
        self.lamp != other.lamp || self.params != other.params
    }
}

/// Entries the candidate table holds at most.
pub(crate) const LIGHT_TABLE_ENTRIES: usize = 1024;

/// The light pass's candidate table as written past the light-sample reservation
/// (`GpuWorld::light_table_base`): a header slot `count, total (f32 bits), 0, 0`, then per
/// entry `start, len`, the cumulative weight (f32 bits) and a pad.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LightTableUniform {
    pub(crate) count: u32,
    pub(crate) total: f32,
    pub(crate) _pad: [u32; 2],
    pub(crate) chunks: [[u32; 4]; LIGHT_TABLE_ENTRIES],
}

/// The candidate table's chunks for the camera chunk and the light ranges it was chosen
/// from, kept between encodes: `(epoch, camera chunk, light radius, light buffer)` and the
/// chosen chunks with their ranges and powers, in chunk-coordinate order.
#[derive(Default)]
pub(super) struct LightNear {
    key: Option<(u64, [i32; 3], i32, wgpu::Buffer)>,
    chunks: Vec<(i64, ChunkCoord, u32, u32, f32)>,
}

/// The candidate table for a camera at `eye` over `world`: the chunks holding a range within
/// the light radius of the camera's chunk (squared chunk distance), the nearest
/// [`LIGHT_TABLE_ENTRIES`] of them, in chunk-coordinate order, each weighing its power over
/// `max(d^2, 64^2)`, `d` the eye's distance in voxels to the chunk's box. The chosen chunks are
/// taken again from `near` while the light ranges ([`GpuWorld::light_epoch`]), the camera
/// chunk, the radius and the buffer are those it holds; the weights are the eye's each time.
pub(super) fn light_table(
    world: &GpuWorld,
    eye: [f32; 3],
    near: &std::sync::Mutex<LightNear>,
) -> LightTableUniform {
    let r = i64::from(world.light_radius());
    let cam = eye.map(|v| (v / 64.0).floor() as i32);
    let mut near = near
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let fresh = near.key.as_ref().is_some_and(|(epoch, c, radius, buffer)| {
        *epoch == world.light_epoch()
            && *c == cam
            && *radius == world.light_radius()
            && buffer == world.light_buffer()
    });
    if !fresh {
        let list = &mut near.chunks;
        list.clear();
        list.extend(
            world
                .light_chunks()
                .map(|(c, start, len, power)| {
                    let d2 = c.distance2(ChunkCoord(cam));
                    (d2, c, start, len, power)
                })
                .filter(|&(d2, ..)| d2 <= r * r),
        );
        list.sort_unstable_by_key(|&(d2, c, ..)| (d2, c.0));
        list.truncate(LIGHT_TABLE_ENTRIES);
        list.sort_unstable_by_key(|&(_, c, ..)| c.0);
        near.key = Some((
            world.light_epoch(),
            cam,
            world.light_radius(),
            world.light_buffer().clone(),
        ));
    }
    let mut t = LightTableUniform {
        count: near.chunks.len() as u32,
        total: 0.0,
        _pad: [0; 2],
        chunks: [[0; 4]; LIGHT_TABLE_ENTRIES],
    };
    let mut cdf = 0.0f32;
    for (i, &(_, c, start, len, power)) in near.chunks.iter().enumerate() {
        let d2: f32 = (0..3)
            .map(|k| {
                let lo = c.0[k] as f32 * 64.0;
                let gap = (lo - eye[k]).max(eye[k] - (lo + 64.0)).max(0.0);
                gap * gap
            })
            .sum();
        cdf += power / d2.max(64.0 * 64.0);
        t.chunks[i] = [start, len, cdf.to_bits(), 0];
    }
    t.total = cdf;
    t
}

/// The temporal pass's edit boxes, field for field with `Edits` in `temporal.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct EditsUniform {
    pub(crate) count: u32,
    /// The held dig boxes (`Frame::hold_digs`), after the `count` kill boxes.
    pub(crate) held: u32,
    pub(crate) _pad: [u32; 2],
    pub(crate) boxes: [[i32; 4]; 2 * MAX_EDITS],
}

/// The 128 x 128 blue-noise ranks (`assets/blue_noise_128.r8`, made by
/// `assets/blue_noise_128.py`: void and cluster, Ulichney 1993), one byte per texel, row-major.
pub(super) const BLUE_NOISE: &[u8; 128 * 128] = include_bytes!("../../assets/blue_noise_128.r8");

/// Material ids the emission-scale buffer covers: every `u16`.
pub(crate) const EMISSION_ROWS: usize = 1 << 16;

/// What the frame's uniforms are built from: the parameter and edit-box buffers, the a-trous
/// strides, the LOD, the look, the lighting, the emission scales, the blue noise, the frame
/// index and the history the next encode reads.
pub(super) struct FrameState {
    pub(super) params: wgpu::Buffer,
    pub(super) edits: wgpu::Buffer,
    /// The a-trous iterations' strides, one uniform each.
    pub(super) atrous_steps: [[wgpu::Buffer; 2]; ATROUS_ITERATIONS],
    pub(super) lod: LodSettings,
    /// Forced LOD mip level for tests (`crate::debug::set_forced_level`), `None` for distance.
    pub(super) forced_level: Option<u32>,
    pub(super) look: LookSettings,
    pub(super) lighting: Lighting,
    /// Optical liquid reflection tier (`RenderSettings::water_reflection`, ADR-0029).
    pub(super) water_reflection: WaterReflection,
    /// Coastal surf foam, whitecap and beach swash intensity multiplier (`0.0..=2.0`, ADR-0146).
    pub(super) water_foam: f32,
    /// Seabed caustics and submerged volumetric sun-shaft intensity multiplier (`0.0..=2.0`, ADR-0146).
    pub(super) water_caustics: f32,
    /// The reading hooks (`LightStoreMut::set_light_hooks`).
    #[cfg(feature = "test-support")]
    pub(super) hooks: LightHooks,
    /// The per-material emission scales, 1.0 unless set: an `f32` per material id for the
    /// light the frame's pixels sample, then [`EMISSION_ROWS`] more for the light the probe
    /// rays sample; then [`EMISSION_ROWS`] style words ([`Frame::set_material_styles`]), each
    /// an integer as `f32`, 0 unless set.
    pub(super) emission_scale: wgpu::Buffer,
    pub(super) emission_cpu: Vec<f32>,
    /// The style words as last set, trailing zeros dropped.
    pub(super) styles: Vec<u32>,
    /// The colour rows as last set ([`Frame::set_material_colors`]) and the rows the
    /// emission-scale buffer holds past its three blocks (at least the table's length).
    pub(super) colors: crate::color::ColorTable,
    pub(super) color_capacity: usize,
    /// The colour layers drawn ([`Frame::set_color`]).
    pub(super) color: crate::color::ColorLayers,
    /// The blue-noise texture, uploaded by the first `encode`.
    pub(super) blue_noise: wgpu::Texture,
    pub(super) blue_noise_written: std::sync::atomic::AtomicBool,
    /// The frame index the random numbers are seeded with.
    pub(super) frame: u32,
    /// The frame index of the last emission-scale change.
    pub(super) emission_changed_at: Option<u32>,
    pub(super) history: std::sync::Mutex<History>,
    /// Whether the last encode with history found the headlamp's light changed (its switch or
    /// parameters; [`Frame::lamp_changed`]).
    pub(super) lamp_changed: std::sync::atomic::AtomicBool,
    /// `Params.history` and `Params.lighting` as the last encode wrote them
    /// ([`Frame::last_encoded_flags`]).
    pub(super) last_flags: [std::sync::atomic::AtomicU32; 2],
    /// The list of lights ([`Frame::set_lights`]) and its uniform.
    pub(super) lights: LightsState,
    /// The a-trous dispatches the last encode recorded ([`Frame::atrous_dispatches`]).
    pub(super) atrous_dispatches: std::sync::atomic::AtomicU32,
    /// Compute pass scopes opened by `record_passes` in the last encode ([`crate::debug::compute_passes`]).
    pub(super) compute_passes: std::sync::atomic::AtomicU32,
    /// The light table's chunks, chosen again only when what they are chosen from changes.
    pub(super) light_near: std::sync::Mutex<LightNear>,
}

/// The emission-scale buffer's first contents: the two blocks of scales at 1.0, then the style
/// words at 0.
fn initial_emission_rows() -> Vec<f32> {
    let mut v = vec![1.0f32; 3 * EMISSION_ROWS];
    v[2 * EMISSION_ROWS..].fill(0.0);
    v
}

impl FrameState {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        // Per iteration, its stride with the last flag clear (index 0) and set (index 1).
        let atrous_steps = std::array::from_fn(|i| {
            [false, true].map(|last| {
                wgpu::util::DeviceExt::create_buffer_init(
                    device,
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("atrous step"),
                        contents: bytemuck::cast_slice(&[1u32 << i, u32::from(last), 0, 0]),
                        usage: wgpu::BufferUsages::UNIFORM,
                    },
                )
            })
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame params"),
            size: size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let edits = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("edit boxes"),
            size: size_of::<EditsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            params,
            edits,
            atrous_steps,
            lod: LodSettings::default(),
            forced_level: None,
            look: LookSettings::default(),
            // Bare Frame::new starts neutral (manual exposure 1.0, lamp bounce off) until
            // apply_settings / set_lighting applies a profile (Plan 0158 Phase 2).
            lighting: Lighting {
                exposure: Exposure::Manual(1.0),
                lamp_bounce: false,
                ..Lighting::default()
            },
            water_reflection: WaterReflection::default(),
            water_foam: 1.0,
            water_caustics: 1.0,
            #[cfg(feature = "test-support")]
            hooks: LightHooks::default(),
            emission_scale: wgpu::util::DeviceExt::create_buffer_init(
                device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("emission scale"),
                    contents: bytemuck::cast_slice(&initial_emission_rows()),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                },
            ),
            emission_cpu: vec![1.0; 2 * EMISSION_ROWS],
            styles: Vec::new(),
            colors: crate::color::ColorTable::default(),
            color_capacity: 0,
            color: crate::color::ColorLayers::default(),
            blue_noise: device.create_texture(&wgpu::TextureDescriptor {
                label: Some("blue noise"),
                size: wgpu::Extent3d {
                    width: 128,
                    height: 128,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }),
            blue_noise_written: std::sync::atomic::AtomicBool::new(false),
            frame: 0,
            emission_changed_at: None,
            history: std::sync::Mutex::new(History::default()),
            lamp_changed: std::sync::atomic::AtomicBool::new(false),
            last_flags: Default::default(),
            lights: LightsState::new(device),
            atrous_dispatches: std::sync::atomic::AtomicU32::new(0),
            compute_passes: std::sync::atomic::AtomicU32::new(0),
            light_near: std::sync::Mutex::default(),
        }
    }
}
