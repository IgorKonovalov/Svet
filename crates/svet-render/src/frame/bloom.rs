//! The bloom chain (ADR-0096, `shaders/bloom.wgsl`): the part of each pixel's exposed
//! luminance above a soft knee, downsampled by a 13-tap filter through `levels` halvings and
//! upsampled back by a tent, each level's sum added on the way, then added to the tone pass's
//! input times `strength / levels`. A pixel whose hit record holds no surface (the sky, the
//! sun's disc) passes nothing into the chain, though a surface's halo still spreads over it. It runs under FSR 2 alone (bypassed or not), after the
//! accumulate pass and before RCAS or the tone pass, which read the bloomed image in place of
//! the input; FSR 2's history is not touched. Stateless: no frame reads another's levels.

use super::*;

/// The bloom passes' raw source: four entry points, no constant prelude.
pub(crate) const BLOOM_WGSL: &str = include_str!("../shaders/bloom.wgsl");

/// The bloom passes' source prefixed with the precision header (`hf_header_for`, ADR-0088).
pub(crate) fn bloom_source_for(shader_f16: bool) -> String {
    format!("{}{BLOOM_WGSL}", hf_header_for([BLOOM_WGSL], shader_f16))
}

/// The chain's deepest level count; level `i` is `ceil(output / 2^i)`.
pub const MAX_BLOOM_LEVELS: u32 = 5;

/// The exposed luminance the knee is centred on ([`crate::RenderSettings::bloom_threshold`]).
pub(crate) const DEFAULT_BLOOM_THRESHOLD: f32 = 1.0;

/// The knee's half width ([`crate::RenderSettings::bloom_knee`]).
pub(crate) const DEFAULT_BLOOM_KNEE: f32 = 0.5;

/// The halo's share of the thresholded energy ([`crate::RenderSettings::bloom_strength`]).
pub(crate) const DEFAULT_BLOOM_STRENGTH: f32 = 0.08;

/// The bloom's frame passes, each its own slot of [`crate::FRAME_PASSES`] between FSR 2's
/// accumulate and RCAS: the threshold (the knee and the first downsample), the further
/// downsamples, and the upsamples with the add into the bloomed image.
pub(crate) const BLOOM_PASSES: [&str; 3] = ["bloom threshold", "bloom down", "bloom up"];

/// `BloomUniform` in bloom.wgsl, field for field.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct BloomUniform {
    pub(crate) threshold: f32,
    pub(crate) knee: f32,
    pub(crate) scale: f32,
    pub(crate) karis: u32,
}

/// The bloom's settings as the frame holds them: the four `RenderSettings` fields and the
/// Karis switch, a test hook.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BloomKnobs {
    pub(super) levels: u32,
    pub(super) threshold: f32,
    pub(super) knee: f32,
    pub(super) strength: f32,
    pub(super) karis: bool,
}

impl Default for BloomKnobs {
    /// Off, with the default threshold, knee and strength, and the Karis average on.
    fn default() -> Self {
        Self {
            levels: 0,
            threshold: DEFAULT_BLOOM_THRESHOLD,
            knee: DEFAULT_BLOOM_KNEE,
            strength: DEFAULT_BLOOM_STRENGTH,
            karis: true,
        }
    }
}

/// The entry points in the order [`Bloom::pipes`] holds them.
const ENTRIES: [&str; 4] = ["bloom_threshold", "bloom_down", "bloom_up", "bloom_add"];

/// The chain's pipelines, kept once made, and its textures while it is on.
pub struct Bloom {
    layout: wgpu::BindGroupLayout,
    pipes: [wgpu::ComputePipeline; 4],
    uniform: wgpu::Buffer,
    /// The textures at one output size; `None` while the chain is off (no levels or no
    /// FSR 2), so an off chain holds no texture memory.
    chain: Option<Chain>,
    /// The [`BLOOM_PASSES`] the last encoded frame dispatched.
    dispatched: std::sync::Mutex<Vec<&'static str>>,
}

/// The chain's textures at one output size.
struct Chain {
    /// Levels 1 to [`MAX_BLOOM_LEVELS`], the downsamples (rgba16float).
    down: Vec<wgpu::Texture>,
    /// Levels 1 to [`MAX_BLOOM_LEVELS`] - 1, each level's sum with the ones below it.
    up: Vec<wgpu::Texture>,
    /// The bloomed image at the output size (rgba16float): the tone pass's input.
    out: wgpu::Texture,
    size: [u32; 2],
}

fn level_size(size: [u32; 2], level: u32) -> [u32; 2] {
    size.map(|n| n.div_ceil(1 << level).max(1))
}

fn chain_texture(device: &wgpu::Device, label: &str, [width, height]: [u32; 2]) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl Chain {
    fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let down = (1..=MAX_BLOOM_LEVELS)
            .map(|i| chain_texture(device, "bloom down", level_size(size, i)))
            .collect();
        let up = (1..MAX_BLOOM_LEVELS)
            .map(|i| chain_texture(device, "bloom up", level_size(size, i)))
            .collect();
        Self {
            down,
            up,
            out: chain_texture(device, "bloom out", size),
            size,
        }
    }
}

impl Bloom {
    /// The chain's pipelines and its textures for an output of `size` pixels, compiling the
    /// four bloom pipelines in parallel across `threads`.
    pub(super) fn with_threads(device: &wgpu::Device, size: [u32; 2], threads: usize) -> Self {
        let layout = io_layout(
            device,
            "bloom",
            &[
                Io::Float,
                Io::Float,
                Io::Store(wgpu::TextureFormat::Rgba16Float),
                Io::Uniform,
                Io::Uint,
            ],
        );
        let built: [std::sync::OnceLock<wgpu::ComputePipeline>; 4] =
            std::array::from_fn(|_| std::sync::OnceLock::new());
        let source = bloom_source_for(device_has_f16(device));
        run_jobs(threads.clamp(1, MAX_BUILD_THREADS), ENTRIES.len(), |i| {
            let entry = ENTRIES[i];
            let pipe = compute_pipeline(device, entry, source.clone(), &[Some(&layout)], entry);
            let _ = built[i].set(pipe);
        });
        let pipes = built.map(|cell| cell.into_inner().expect("every bloom job ran"));
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bloom uniform"),
            size: size_of::<BloomUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            layout,
            pipes,
            uniform,
            chain: Some(Chain::new(device, size)),
            dispatched: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// Fits the textures to an output of `size` pixels, made anew when the size changes;
    /// `None` drops them (the chain is off).
    pub(super) fn fit(&mut self, device: &wgpu::Device, size: Option<[u32; 2]>) {
        match size {
            None => self.chain = None,
            Some(size) if self.chain.as_ref().is_none_or(|c| c.size != size) => {
                self.chain = Some(Chain::new(device, size));
            }
            Some(_) => {}
        }
    }

    /// The bloomed image of the last frame that ran the chain (rgba16float, output size);
    /// `None` while the chain is off and holds no textures.
    pub fn output(&self) -> Option<&wgpu::Texture> {
        self.chain.as_ref().map(|c| &c.out)
    }

    /// The [`BLOOM_PASSES`] the last encoded frame dispatched (none with the chain off).
    pub fn dispatched(&self) -> Vec<&'static str> {
        self.dispatched
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Records the passes named in `names` as the last frame's; the record's storage is
    /// kept, so a frame allocates nothing.
    fn record<'n>(&self, names: impl IntoIterator<Item = &'n &'static str>) {
        let mut d = self
            .dispatched
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        d.clear();
        d.extend(names);
    }

    /// Bytes the chain's textures occupy: every level, the sums and the bloomed image; 0 while
    /// it is off.
    pub fn bytes(&self) -> u64 {
        self.chain.as_ref().map_or(0, |c| {
            c.down
                .iter()
                .chain(&c.up)
                .chain([&c.out])
                .map(|t| u64::from(t.width()) * u64::from(t.height()) * 8)
                .sum()
        })
    }

    /// The bind groups of one frame of `knobs.levels` levels over `input`, its uniform
    /// written; `hits` is the frame's hit records, which keep the sky out of the threshold.
    /// `None` while the chain holds no textures.
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        binds: &BindCache,
        input: &wgpu::Texture,
        hits: &wgpu::Texture,
        knobs: &BloomKnobs,
    ) -> Option<BloomBinds> {
        let chain = self.chain.as_ref()?;
        let levels = knobs.levels.clamp(1, MAX_BLOOM_LEVELS) as usize;
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::bytes_of(&BloomUniform {
                threshold: knobs.threshold,
                knee: knobs.knee.max(0.0),
                scale: knobs.strength / levels as f32,
                karis: u32::from(knobs.karis),
            }),
        );
        let group = |src: &wgpu::Texture, low: &wgpu::Texture, dst: &wgpu::Texture| {
            let g = binds.io(
                device,
                &self.layout,
                &[
                    Res::Tex(src),
                    Res::Tex(low),
                    Res::Tex(dst),
                    Res::Buf(&self.uniform),
                    Res::Tex(hits),
                ],
            );
            (
                g,
                [dst.width(), dst.height()].map(|n| n.div_ceil(WORKGROUP)),
            )
        };
        // The sum at level index j (level j + 1): the deepest level is its own sum.
        let sum = |j: usize| {
            if j + 1 == levels {
                &chain.down[j]
            } else {
                &chain.up[j]
            }
        };
        let threshold = group(input, input, &chain.down[0]);
        let down = (1..levels)
            .map(|j| group(&chain.down[j - 1], &chain.down[j - 1], &chain.down[j]))
            .collect();
        let mut up: Vec<_> = (0..levels - 1)
            .rev()
            .map(|j| group(&chain.down[j], sum(j + 1), &chain.up[j]))
            .collect();
        up.push(group(input, sum(0), &chain.out));
        Some(BloomBinds {
            threshold,
            down,
            up,
        })
    }
}

/// One frame's bloom bind groups and their workgroups, in dispatch order.
pub(super) struct BloomBinds {
    threshold: (wgpu::BindGroup, [u32; 2]),
    down: Vec<(wgpu::BindGroup, [u32; 2])>,
    /// The upsamples, deepest first, then the add.
    up: Vec<(wgpu::BindGroup, [u32; 2])>,
}

impl BloomBinds {
    /// The dispatches of [`BLOOM_PASSES`], one slot each.
    pub(super) fn passes<'a>(&'a self, bloom: &'a Bloom) -> [Dispatches<'a>; 3] {
        let d = |pipe: usize, (g, workgroups): &'a (wgpu::BindGroup, [u32; 2])| Dispatch {
            pipeline: &bloom.pipes[pipe],
            groups: [Some(g), None, None, None],
            workgroups: [workgroups[0], workgroups[1], 1],
            indirect: None,
        };
        let mut down = Dispatches::default();
        for b in &self.down {
            down.push(d(1, b));
        }
        let mut up = Dispatches::default();
        let last = self.up.len() - 1;
        for (i, b) in self.up.iter().enumerate() {
            up.push(d(if i == last { 3 } else { 2 }, b));
        }
        let passes = [Dispatches::one(d(0, &self.threshold)), down, up];
        bloom.record(
            BLOOM_PASSES
                .iter()
                .zip(&passes)
                .filter(|(_, p)| !p.is_empty())
                .map(|(n, _)| n),
        );
        passes
    }
}

impl Frame {
    /// The bloom's level count, 0 (off) to [`MAX_BLOOM_LEVELS`] (clamped), from the next frame
    /// on (`RenderSettings::bloom_levels`). The chain runs under FSR 2 alone and in the shaded
    /// view; its pipelines are made the first time it is on and kept, its textures are made
    /// at the output size while it is on and dropped while it is off.
    pub(crate) fn set_bloom_levels(&mut self, levels: u32) {
        self.up.bloom_knobs.levels = levels.min(MAX_BLOOM_LEVELS);
        self.sync_bloom();
    }

    /// The exposed luminance the bloom's knee is centred on (`RenderSettings::bloom_threshold`).
    pub(crate) fn set_bloom_threshold(&mut self, threshold: f32) {
        self.up.bloom_knobs.threshold = threshold;
    }

    /// The bloom knee's half width (`RenderSettings::bloom_knee`).
    pub(crate) fn set_bloom_knee(&mut self, knee: f32) {
        self.up.bloom_knobs.knee = knee;
    }

    /// The bloom's strength (`RenderSettings::bloom_strength`): the share of the thresholded
    /// energy the halo adds back.
    pub(crate) fn set_bloom_strength(&mut self, strength: f32) {
        self.up.bloom_knobs.strength = strength;
    }

    /// A test hook: the threshold pass's Karis average (on by default).
    pub fn set_bloom_karis(&mut self, on: bool) {
        self.up.bloom_knobs.karis = on;
    }

    /// The bloom chain, once made.
    pub fn bloom(&self) -> Option<&Bloom> {
        self.up.bloom.as_ref()
    }

    /// A test hook: from the next frame on, `texture` (the output size, the tone input's
    /// format) is copied over the tone pass's input right before the bloom's slots, so the
    /// chain and the tone pass read it in place of FSR 2's output; `None` stops it.
    pub fn set_tone_input(&mut self, texture: Option<wgpu::Texture>) {
        self.up.tone_input = texture;
    }

    /// Makes the chain when FSR 2 runs and the level count is above 0 and fits its textures
    /// to the output size; drops its textures (not its pipelines) when either is not so.
    pub(super) fn sync_bloom(&mut self) {
        let device = &self.device.clone();
        let on = self.up.fsr.is_some() && self.up.bloom_knobs.levels > 0;
        let size = on.then_some(self.output);
        if let Some(b) = self.up.bloom.as_mut() {
            b.fit(device, size);
        } else if let Some(size) = size {
            self.up.bloom = Some(Bloom::with_threads(device, size, self.pipes.threads));
        }
    }

    /// The chain's bind groups this frame, `None` when it does not run: off, no FSR 2, or a
    /// view other than shaded (the views store display values). An empty record of the last
    /// frame's passes when it does not.
    pub(super) fn bloom_frame(&self) -> Option<BloomBinds> {
        let device = &self.device;
        let queue = &self.queue;
        let bloom = self.up.bloom.as_ref()?;
        let knobs = &self.up.bloom_knobs;
        let on = knobs.levels > 0 && self.state.look.view == ViewMode::Shaded;
        let fsr = self.up.fsr.as_ref().filter(|_| on);
        let Some(fsr) = fsr else {
            bloom.record(std::iter::empty());
            return None;
        };
        bloom.prepare(
            device,
            queue,
            &self.binds,
            fsr.tone_input(self.cur),
            &self.targets.hit_info[self.cur],
            knobs,
        )
    }

    /// Copies [`Frame::set_tone_input`]'s texture over the tone input, when one is set and
    /// FSR 2 runs.
    pub(super) fn copy_tone_input(&self, encoder: &mut wgpu::CommandEncoder) {
        if let (Some(src), Some(fsr)) = (&self.up.tone_input, &self.up.fsr) {
            let dst = fsr.tone_input(self.cur);
            encoder.copy_texture_to_texture(src.as_image_copy(), dst.as_image_copy(), dst.size());
        }
    }
}
