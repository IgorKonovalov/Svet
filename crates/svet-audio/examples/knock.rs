//! Two knocks heard through the world, headless: one in the listener's room, one behind half a
//! metre of rock. The mixer renders without a device; the result is written to
//! `knock.wav` beside the example's binary (`target/debug/examples/`), whose path it prints.
//!
//!     cargo run -p svet-audio --example knock
//!
//! `docs/consumer-guide.md` quotes this file from its first `use` line, and
//! `scripts/check-guide-examples.mjs` holds the quote equal to it.

use svet_audio::occlusion;
use svet_audio::{Acoustics, Command, Hrtf, Listener, Mixer, PlaySettings, RATE, Sound, VoiceId};
use svet_world::{AIR, ChunkExtent, FnSource, Material, MaterialTable, World};

fn main() -> std::io::Result<()> {
    // A wall 5 voxels thick (0.5 m at the default scale) across an air volume; its row's
    // acoustics are absorption per metre, transmission and resonance.
    let mut table = MaterialTable::new();
    let mut rock = Material::named("rock");
    rock.acoustic = [0.3, 0.5, 0.0];
    let rock = table.push(rock);
    let source =
        FnSource(move |[x, _, _]: [i32; 3]| if (60..65).contains(&x) { rock } else { AIR });
    let world = World::generate(ChunkExtent::new([0; 3], [2; 3]), &source, &table);
    let (ear, near, far) = ([30.5, 64.5, 64.5], [50.5, 40.5, 64.5], [90.5, 64.5, 64.5]);

    // The probes read the world's voxel size; the mixer is told it once.
    let behind = occlusion(&world, world.materials(), ear, far);
    assert_eq!(behind.thickness_m, 0.5);
    assert!(behind.gain < 1.0 && behind.cutoff_hz < 4000.0);
    assert_eq!(occlusion(&world, world.materials(), ear, near).gain, 1.0);

    let mut mixer = Mixer::new(Hrtf::sadie2_d2(), world.voxel_size());
    let listener = Listener {
        position: ear,
        ..Listener::default()
    };
    mixer.apply(Command::SetListener(listener));
    let mut acoustics = Acoustics::new(mixer.clock());
    let at = |n: usize| n as f32 / RATE as f32;
    let tone = |n| (at(n) * 180.0 * std::f32::consts::TAU).sin() * (-at(n) * 40.0).exp();
    let knock: Vec<f32> = (0..4800).map(tone).collect();
    // Half a second each, the near knock, then the far one: `Acoustics::update` probes each
    // voice and sends the mixer its occlusion and reflection taps.
    let half = RATE as usize;
    let mut out = vec![0.0; 2 * half];
    for (k, (id, at)) in [(VoiceId(1), near), (VoiceId(2), far)]
        .into_iter()
        .enumerate()
    {
        mixer.apply(Command::Play(
            id,
            Sound::new(knock.clone()),
            PlaySettings::at(at),
        ));
        let mut send = |c| mixer.apply(c);
        acoustics.update(&world, world.materials(), &listener, &[(id, at)], &mut send);
        mixer.render(&mut out[k * half..(k + 1) * half], half / 2);
    }
    let peak = |s: &[f32]| s.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let (near_peak, far_peak) = (peak(&out[..half]), peak(&out[half..]));
    assert!(far_peak < near_peak);
    let path = std::env::current_exe()?.with_file_name("knock.wav");
    std::fs::write(&path, wav(&out))?;
    println!("behind the wall: {behind:?}; peaks {near_peak} near, {far_peak} far");
    println!("{}", path.display());
    Ok(())
}

/// Interleaved stereo at [`RATE`] as 16-bit PCM behind a 44-byte RIFF header.
fn wav(stereo: &[f32]) -> Vec<u8> {
    let pcm = stereo.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16);
    let len = 2 * stereo.len() as u32;
    let mut b = [b"RIFF".as_slice(), &(36 + len).to_le_bytes(), b"WAVEfmt "].concat();
    b.extend([16, 0, 0, 0, 1, 0, 2, 0]);
    b.extend([RATE, 4 * RATE].map(u32::to_le_bytes).concat());
    b.extend([4, 0, 16, 0]);
    b.extend([b"data".as_slice(), &len.to_le_bytes()].concat());
    b.extend(pcm.flat_map(i16::to_le_bytes));
    b
}
