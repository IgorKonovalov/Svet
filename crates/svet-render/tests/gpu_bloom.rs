//! The bloom chain (ADR-0096) on synthetic images: FSR 2 bypassed at equal sizes, so the chain
//! reads the composite's colour, which the test hook `Frame::set_tone_input` replaces with an
//! image of known radiance (pre-exposed, as the tone input is). The term is the bloomed image
//! (`Bloom::output`, rgba16float) less the input; every input value is exact in binary16, so a
//! term of zero reads exactly zero. Lavapipe, like every render test.

mod support;

use std::f32::consts::FRAC_PI_2;
use support::device;
use svet_render::test_support::{FrameOnce, FrameSetters};

use svet_render::{
    Camera, Frame, GpuWorld, LightSettings,
    exposure::Exposure,
    glam::Vec3,
    settings::{Fsr2Settings, Lighting, UpscalerKind},
    wgpu,
};
use svet_world::*;

/// A mirror of one chunk at the origin, air but for a rock wall at `y < 4` that fills the
/// camera's view: the threshold pass passes only pixels whose hit record holds a surface, so
/// every pixel of the synthetic input sits on the wall.
fn wall(device: &wgpu::Device, queue: &wgpu::Queue) -> GpuWorld {
    mirror(device, queue, |v| if v[1] < 4 { 1 } else { AIR })
}

/// A mirror of one chunk at the origin whose voxels are `voxel`'s, material 1 rock.
fn mirror(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    voxel: fn([i32; 3]) -> MaterialId,
) -> GpuWorld {
    let table: MaterialTable = [Material::named("rock")].into_iter().collect();
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(voxel),
        &table,
    );
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

fn camera() -> Camera {
    Camera {
        position: Vec3::new(32.0, 32.0, 32.0),
        yaw: -FRAC_PI_2,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    }
}

/// The small frame for the knee, the flash and the off check.
const SMALL: [u32; 2] = [256, 144];

/// A frame that holds a 16 x 16 patch at least 128 + 64 pixels from every edge.
const LARGE: [u32; 2] = [512, 512];

/// A frame of `size` with FSR 2 bypassed, a manual exposure of 1, no lamp, the bloom at
/// `levels`, threshold 1, knee 0.5, strength 1 and the Karis average `karis`.
fn bloom_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: [u32; 2],
    levels: u32,
    karis: bool,
) -> Frame {
    let mut frame = Frame::new(device, queue, size[0], size[1]);
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    frame.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    frame.fsr2_mut().expect("FSR 2 runs").set_bypass(true);
    frame.set_bloom_levels(levels);
    frame.set_bloom_threshold(1.0);
    frame.set_bloom_knee(0.5);
    frame.set_bloom_strength(1.0);
    frame.set_bloom_karis(karis);
    frame
}

/// Encodes an `f32` into IEEE binary16 bits (round-to-nearest-even).
fn f32_to_f16(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xFF) as i32;
    let frac = b & 0x007F_FFFF;
    if exp == 255 {
        return sign | 0x7C00 | if frac != 0 { 0x0200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 31 {
        return sign | 0x7C00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = (frac | 0x0080_0000) >> (14 - e);
        return sign | (m as u16);
    }
    let half_frac = (frac + 0x0000_0FFF + ((frac >> 13) & 1)) >> 13;
    if half_frac >= 0x400 {
        sign | (((e + 1) as u16) << 10)
    } else {
        sign | ((e as u16) << 10) | (half_frac as u16)
    }
}

/// The rgba16float tone input of `size` holding `pixels`.
fn input_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: [u32; 2],
    pixels: &[[f32; 4]],
) -> wgpu::Texture {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tone input"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let half: Vec<[u16; 4]> = pixels.iter().map(|p| p.map(f32_to_f16)).collect();
    queue.write_texture(
        t.as_image_copy(),
        bytemuck::cast_slice(&half),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size[0] * 8),
            rows_per_image: None,
        },
        t.size(),
    );
    t
}

fn lum(c: [f32; 4]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The term's luminance per pixel after one frame over `pixels`, row-major.
fn term(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    gpu: &GpuWorld,
    frame: &mut Frame,
    size: [u32; 2],
    pixels: &[[f32; 4]],
) -> Vec<f32> {
    frame.set_tone_input(Some(input_texture(device, queue, size, pixels)));
    frame.render(gpu, &camera(), &LightSettings::at_eye());
    let bloom = frame.bloom().expect("the chain is made");
    let want: &[&str] = if frame.bloom_settings().0 > 1 {
        &["bloom threshold", "bloom down", "bloom up"]
    } else {
        &["bloom threshold", "bloom up"]
    };
    assert_eq!(bloom.dispatched(), want);
    let out = svet_render::debug::read_float(
        device,
        queue,
        bloom.output().expect("the chain's textures while on"),
    );
    out.iter()
        .zip(pixels)
        .map(|(o, i)| lum(*o) - lum(*i))
        .collect()
}

fn uniform(size: [u32; 2], y: f32) -> Vec<[f32; 4]> {
    vec![[y, y, y, 1.0]; (size[0] * size[1]) as usize]
}

/// A 16 x 16 patch of grey `v` centred on black, and its box (inclusive).
fn patch(size: [u32; 2], v: f32) -> (Vec<[f32; 4]>, [i32; 4]) {
    let mut px = uniform(size, 0.0);
    let (x0, y0) = (size[0] as i32 / 2 - 8, size[1] as i32 / 2 - 8);
    for y in y0..y0 + 16 {
        for x in x0..x0 + 16 {
            px[(y as u32 * size[0] + x as u32) as usize] = [v, v, v, 1.0];
        }
    }
    (px, [x0, y0, x0 + 15, y0 + 15])
}

/// The Chebyshev distance of pixel `(x, y)` from the box `b`, 0 inside it.
fn distance(b: [i32; 4], x: i32, y: i32) -> i32 {
    let dx = (b[0] - x).max(x - b[2]).max(0);
    let dy = (b[1] - y).max(y - b[3]).max(0);
    dx.max(dy)
}

/// Done-when 1: with threshold 1, knee 0.5, exposure 1 and strength 1, a uniform image at
/// exposed luminance 0.4 (0.39990234375, binary16's nearest) gives a term of exactly 0
/// everywhere; at 2.0 the term's luminance at the centre is 1.0 (the part above the
/// threshold) within 1/256 after the chain's 1/L; at 0.75 it lies strictly between 0 and
/// 0.75 - 1.0 + 0.5 = 0.25 (the knee's band: (0.25)^2 / 2 = 0.03125).
#[test]
fn the_knee_is_soft_and_exact() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = wall(&device, &queue);
    let mut frame = bloom_frame(&device, &queue, SMALL, 3, true);
    let center = (SMALL[1] / 2 * SMALL[0] + SMALL[0] / 2) as usize;
    let below = term(
        &device,
        &queue,
        &gpu,
        &mut frame,
        SMALL,
        &uniform(SMALL, 0.399_902_34),
    );
    assert!(below.iter().all(|&t| t == 0.0), "a term below the knee");
    let above = term(
        &device,
        &queue,
        &gpu,
        &mut frame,
        SMALL,
        &uniform(SMALL, 2.0),
    );
    assert!(
        (above[center] - 1.0).abs() <= 1.0 / 256.0,
        "the centre at 2.0: {}",
        above[center]
    );
    let knee = term(
        &device,
        &queue,
        &gpu,
        &mut frame,
        SMALL,
        &uniform(SMALL, 0.75),
    );
    assert!(
        knee[center] > 0.0 && knee[center] < 0.25,
        "the centre at 0.75: {}",
        knee[center]
    );
}

/// The farthest pixel from the patch with a term above 0, and the term 8 and 32 pixels out on
/// the patch's centre row.
fn reach(levels: u32) -> Option<(i32, f32, f32)> {
    let (device, queue) = device()?;
    let gpu = wall(&device, &queue);
    let mut frame = bloom_frame(&device, &queue, LARGE, levels, false);
    let (px, b) = patch(LARGE, 100.0);
    let t = term(&device, &queue, &gpu, &mut frame, LARGE, &px);
    let w = LARGE[0] as i32;
    let mut far = 0;
    for (i, &v) in t.iter().enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        if v != 0.0 {
            far = far.max(distance(b, x, y));
        }
    }
    let row = (b[1] + 8) * w;
    let at = |d: i32| t[(row + b[2] + d) as usize];
    Some((far, at(8), at(32)))
}

/// Done-when 2: a 16 x 16 patch of radiance 100 on black, Karis off, on the 512 x 512 frame.
/// With 3 levels the pixel 8 out reads above 0 and every pixel farther than 37 reads exactly 0;
/// with 5 levels the pixel 32 out reads above 0 and every pixel farther than 181 reads exactly 0.
///
/// The radii are the chain's footprint, one axis at a time (the support is a box, so the
/// Chebyshev reach is the larger side's). The 13-tap downsample makes level texel `o` from the
/// level above's texels `2o - 2 ..= 2o + 3`, so a support `[a, b]` becomes
/// `[ceil((a - 3) / 2), floor((b + 2) / 2)]`. The tent makes texel `p` of the level above from
/// the lower level's texels `p / 2 - 2 ..= p / 2 + 1` for an even `p` and `p / 2 - 1 ..= p / 2 + 2`
/// for an odd one (three bilinear samples one lower texel apart, each over 2 texels at weights
/// 1/4 and 3/4, never 0). Each level's sum is its own support joined with the tent of the sum
/// below. The patch spans `[248, 263]`:
///
/// | level | downsampled  | sum, 3 levels | sum, 5 levels |
/// |-------|--------------|---------------|---------------|
/// | 5     | `[5, 10]`    |               | `[5, 10]`     |
/// | 4     | `[13, 18]`   |               | `[7, 24]`     |
/// | 3     | `[29, 34]`   | `[29, 34]`    | `[11, 52]`    |
/// | 2     | `[60, 67]`   | `[55, 72]`    | `[19, 108]`   |
/// | 1     | `[123, 132]` | `[107, 148]`  | `[35, 220]`   |
/// | 0     | the patch    | `[211, 300]`  | `[67, 444]`   |
///
/// 248 - 211 = 300 - 263 = 37 and 248 - 67 = 444 - 263 = 181. The 5-level tail may read nearer
/// (binary16 underflows there); the bar is that nothing reads past the footprint.
#[test]
#[ignore = "soak"]
fn the_halo_reach_is_bounded_by_the_chains_footprint() {
    let Some((far3, at8, _)) = reach(3) else {
        return;
    };
    let (far5, _, at32) = reach(5).expect("the adapter rendered once");
    println!("reading: the farthest term above 0: {far3} px at 3 levels, {far5} px at 5");
    assert!(at8 > 0.0, "8 out at 3 levels: {at8}");
    assert!(far3 <= 37, "a term {far3} px out at 3 levels");
    assert!(at32 > 0.0, "32 out at 5 levels: {at32}");
    assert!(far5 <= 181, "a term {far5} px out at 5 levels");
}

/// Done-when 3: the same patch, Karis off, strength 1: the term's luminance summed over the
/// image equals the thresholded input's (256 pixels of 100 - 1) within 2 %, at 3 and at 5
/// levels; the patch sits more than 128 + 64 pixels from every edge, so no tap is clamped.
#[test]
#[ignore = "soak"]
fn the_chain_keeps_the_energy() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = wall(&device, &queue);
    let (px, _) = patch(LARGE, 100.0);
    let want = 256.0 * 99.0;
    for levels in [3, 5] {
        let mut frame = bloom_frame(&device, &queue, LARGE, levels, false);
        let t = term(&device, &queue, &gpu, &mut frame, LARGE, &px);
        let sum: f64 = t.iter().map(|&v| f64::from(v)).sum();
        println!("reading: {levels} levels, the term's sum {sum:.1} against {want}");
        assert!(
            (sum / want - 1.0).abs() < 0.02,
            "{levels} levels: {sum} against {want}"
        );
    }
}

/// Done-when 4: one pixel at exposed luminance 10 000 on black: with the Karis average on, the
/// term's peak is under 1 % of its peak with the average off.
#[test]
#[ignore = "soak"]
fn a_lone_pixel_cannot_flash() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = wall(&device, &queue);
    let mut px = uniform(SMALL, 0.0);
    px[(SMALL[1] / 2 * SMALL[0] + SMALL[0] / 2) as usize] = [10_000.0, 10_000.0, 10_000.0, 1.0];
    let peak = |karis: bool| {
        let mut frame = bloom_frame(&device, &queue, SMALL, 3, karis);
        let t = term(&device, &queue, &gpu, &mut frame, SMALL, &px);
        t.iter().copied().fold(0.0f32, f32::max)
    };
    let (on, off) = (peak(true), peak(false));
    println!("reading: the term's peak {on} with the Karis average, {off} without");
    assert!(off > 0.0, "the flash without the average");
    assert!(on < 0.01 * off, "{on} against {off}");
}

/// The sky passes nothing: over an all-air chunk every pixel's hit record is a miss, so a
/// uniform input at exposed luminance 2.0, which gives a term of 1.0 on the wall, gives a term
/// of exactly 0 everywhere.
#[test]
fn the_sky_passes_nothing() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = mirror(&device, &queue, |_| AIR);
    let mut frame = bloom_frame(&device, &queue, SMALL, 3, true);
    let t = term(
        &device,
        &queue,
        &gpu,
        &mut frame,
        SMALL,
        &uniform(SMALL, 2.0),
    );
    assert!(t.iter().all(|&t| t == 0.0), "a term over the sky");
}

/// The chain's textures exist only while it is on: made at levels 3 under FSR 2, dropped at
/// levels 0, made again at 3, dropped when FSR 2 goes off; the chain itself (its pipelines) is
/// kept throughout. No frame is rendered.
#[test]
fn the_chain_off_holds_no_texture() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut frame = bloom_frame(&device, &queue, SMALL, 3, true);
    let bytes = |f: &Frame| f.bloom().expect("the chain is kept").bytes();
    let on = bytes(&frame);
    assert!(on > 0, "levels 3 under FSR 2: {on} bytes");
    frame.set_bloom_levels(0);
    assert_eq!(bytes(&frame), 0, "levels 0");
    frame.set_bloom_levels(3);
    assert_eq!(bytes(&frame), on, "levels 3 again");
    frame.set_upscaler_kind(UpscalerKind::Off);
    assert_eq!(bytes(&frame), 0, "FSR 2 off");
}

/// Done-when 5: with the level count 0 no bloom pass is dispatched and the frame's bytes are
/// those of a frame that never made the chain; a frame that ran the chain and was set back to
/// 0 draws them again, byte for byte, and its tone pass alone of FSR 2's runs.
#[test]
#[ignore = "soak"]
fn off_is_byte_for_byte_off() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = wall(&device, &queue);
    let (px, _) = patch(SMALL, 100.0);
    let draw = |frame: &mut Frame| {
        frame.set_tone_input(Some(input_texture(&device, &queue, SMALL, &px)));
        frame.render(&gpu, &camera(), &LightSettings::at_eye());
        svet_render::debug::read_rgba8(&device, &queue, frame.target())
    };
    let mut never = bloom_frame(&device, &queue, SMALL, 0, true);
    let plain = draw(&mut never);
    assert!(never.bloom().is_none(), "the chain is made only when on");
    let mut frame = bloom_frame(&device, &queue, SMALL, 3, true);
    let bloomed = draw(&mut frame);
    assert_ne!(bloomed, plain, "the patch blooms at 3 levels");
    frame.set_bloom_levels(0);
    let off = draw(&mut frame);
    let chain = frame.bloom().expect("made once");
    assert_eq!(chain.dispatched(), Vec::<&str>::new());
    assert_eq!(chain.bytes(), 0, "the chain off holds no texture");
    assert_eq!(frame.fsr2().expect("FSR 2").dispatched(), ["fsr2 tone"]);
    assert!(
        off == plain,
        "the frame with the bloom off differs from one without it"
    );
}
