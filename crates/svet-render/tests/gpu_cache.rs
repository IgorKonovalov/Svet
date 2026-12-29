//! GPU integration tests for `svet_render::ShaderCache` and pipeline creation counters
//! (Plan 0212 Phase 1, ADR-0150).

use svet_render::loading::LoadingScreen;
use svet_render::test_support::{any_adapter, device_on_uncached};
use svet_render::{
    CacheStatus, ColdReason, Frame, HudOverlay, Presenter, ShaderCache, debug, wgpu,
};

const MAGIC: &[u8; 8] = b"SVETPC01";
const HEADER_BYTES: usize = 36;

/// Cold `ShaderCache::open(..., None)` -> `Frame::new` -> `bytes()` emits a valid 36-byte-header
/// `SVETPC01` envelope (`> 36 B` when `Features::PIPELINE_CACHE` is supported); warm
/// `open(..., Some(&bytes))` returns `CacheStatus::Warm`; truncated, bit-flipped, wrong-magic
/// and wrong-key slices return `Cold(Envelope | Key)` without panicking and still emit fresh
/// valid `bytes()`; `Drop` detaches the device entry from `PIPELINE_CACHES`; and compute +
/// render pipeline creation counters increment on every pipeline created.
#[test]
fn shader_cache_round_trips_validates_corrupt_bytes_and_counts_pipelines() {
    let Some(adapter) = any_adapter() else {
        return;
    };
    let wanted = ShaderCache::wanted_features(&adapter);
    let supported = adapter.features().contains(wgpu::Features::PIPELINE_CACHE)
        && wgpu::util::pipeline_cache_key(&adapter.get_info()).is_some();

    let (device, queue) = device_on_uncached(&adapter, 16 << 20, wanted);
    let cold = ShaderCache::open(&adapter, &device, None);
    if !supported {
        assert_eq!(cold.status(), CacheStatus::Cold(ColdReason::Unsupported));
        assert_eq!(cold.bytes(), None);
        assert_eq!(ShaderCache::file_key(&adapter), None);
        return;
    }

    assert!(
        ShaderCache::file_key(&adapter).is_some(),
        "adapter with PIPELINE_CACHE must produce a file_key"
    );
    assert_eq!(cold.status(), CacheStatus::Cold(ColdReason::NoBytes));

    let compute_before = debug::compute_pipelines_created();
    let render_before = debug::render_pipelines_created();
    let _frame = Frame::new(&device, &queue, 64, 48);
    let _presenter = Presenter::new(&device, wgpu::TextureFormat::Rgba8Unorm);
    let _hud = HudOverlay::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm, 1);
    let _loading = LoadingScreen::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm, 1);
    let compute_delta = debug::compute_pipelines_created() - compute_before;
    let render_delta = debug::render_pipelines_created() - render_before;
    assert!(
        compute_delta > 0,
        "Frame::new must increment compute_pipelines_created"
    );
    assert!(
        render_delta >= 4,
        "Presenter + HudOverlay + LoadingScreen (which owns a HudOverlay) must increment render_pipelines_created (got {render_delta})"
    );

    let bytes = cold
        .bytes()
        .expect("cold cache after Frame::new emits envelope bytes");
    assert!(
        bytes.len() > HEADER_BYTES,
        "envelope must exceed 36-byte header (got {} B)",
        bytes.len()
    );
    assert_eq!(&bytes[0..8], MAGIC);

    // Dropping `ShaderCache` detaches its device entry from `PIPELINE_CACHES`.
    drop(cold);
    assert_eq!(
        debug::pipeline_cache_data(&device),
        None,
        "ShaderCache::drop must detach its device entry"
    );

    // Warm open on a fresh device accepts the envelope bytes.
    let (device_warm, queue_warm) = device_on_uncached(&adapter, 16 << 20, wanted);
    let warm = ShaderCache::open(&adapter, &device_warm, Some(&bytes));
    assert_eq!(warm.status(), CacheStatus::Warm);
    let _frame_warm = Frame::new(&device_warm, &queue_warm, 64, 48);
    let warm_bytes = warm.bytes().expect("warm cache still emits valid bytes");
    assert!(warm_bytes.len() > HEADER_BYTES);
    assert_eq!(&warm_bytes[0..8], MAGIC);
    drop(warm);
    assert_eq!(debug::pipeline_cache_data(&device_warm), None);

    // Corrupt inputs: truncated, bit-flipped payload, wrong magic, wrong key.
    let truncated = bytes[..HEADER_BYTES + 1].to_vec();
    let mut bit_flipped = bytes.clone();
    let last = bit_flipped.len() - 1;
    bit_flipped[last] ^= 0x80;
    let mut wrong_magic = bytes.clone();
    wrong_magic[0] = b'X';
    let mut wrong_key = bytes.clone();
    wrong_key[12] ^= 0x01;

    let cases: [(&str, &[u8], ColdReason); 4] = [
        ("truncated", &truncated, ColdReason::Envelope),
        ("bit-flipped", &bit_flipped, ColdReason::Envelope),
        ("wrong-magic", &wrong_magic, ColdReason::Envelope),
        ("wrong-key", &wrong_key, ColdReason::Key),
    ];
    for (name, bad_slice, expected_reason) in cases {
        let (dev, _q) = device_on_uncached(&adapter, 16 << 20, wanted);
        let cache = ShaderCache::open(&adapter, &dev, Some(bad_slice));
        assert_eq!(
            cache.status(),
            CacheStatus::Cold(expected_reason),
            "{name} must fall back cleanly to Cold({expected_reason:?})"
        );
        let _p = Presenter::new(&dev, wgpu::TextureFormat::Rgba8Unorm);
        let fresh = cache
            .bytes()
            .unwrap_or_else(|| panic!("{name}: recovered cache must still emit fresh bytes"));
        assert!(fresh.len() > HEADER_BYTES);
        assert_eq!(&fresh[0..8], MAGIC);
        drop(cache);
        assert_eq!(debug::pipeline_cache_data(&dev), None);
    }
}
