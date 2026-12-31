//! The `one_frame` example as the render API's contract (ADR-0057), on the CPU: its consumer
//! code stays short and the crate doc quotes it whole as a doctest (the consumer guide's quote
//! is `scripts/check-guide-examples.mjs`'s). `gpu_one_frame.rs` runs it. Beside it, the one
//! answer for the device limits.

const EXAMPLE: &str = include_str!("../../examples/one_frame.rs");
const LIB: &str = include_str!("../../src/lib.rs");

/// The example's consumer code holds fewer lines than this.
const MAX_CONSUMER_LINES: usize = 60;

/// The lines after the example's `use` block that are neither blank nor a comment: what a
/// consumer writes to go from a world to an image.
#[test]
fn the_examples_consumer_code_is_under_60_lines() {
    let lines: Vec<&str> = EXAMPLE.lines().collect();
    let last_use = lines
        .iter()
        .rposition(|l| l.starts_with("use "))
        .expect("a use line");
    let code = lines[last_use + 1..]
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .count();
    println!("{code} lines of consumer code");
    assert!(code < MAX_CONSUMER_LINES, "{code} lines of consumer code");
}

/// The crate doc includes the example file itself as a `no_run` doctest, so
/// `cargo test --doc -p svet-render` compiles it.
#[test]
fn the_crate_doc_quotes_the_example() {
    let line =
        r#"#![doc = concat!("```no_run\n", include_str!("../examples/one_frame.rs"), "```")]"#;
    assert_eq!(LIB.lines().filter(|l| *l == line).count(), 1);
}

/// An adapter's offer: `storage_buffers` per stage, `binding` bytes for a storage binding and a
/// buffer, and 1 << 20 sampled textures per stage (the Vulkan adapters offer about that); the
/// rest `wgpu`'s defaults.
fn offer(storage_buffers: u32, binding: u64) -> svet_render::wgpu::Limits {
    svet_render::wgpu::Limits {
        max_storage_buffers_per_shader_stage: storage_buffers,
        max_storage_buffer_binding_size: binding,
        max_buffer_size: binding,
        max_sampled_textures_per_shader_stage: 1 << 20,
        ..Default::default()
    }
}

/// One answer for the limits: the default mirror's are what `headless_device` asks for, and a
/// mirror of a 16 MiB pool asks for its binding size (at least the light store's 256 MiB
/// pool), capped at what the adapter offers.
#[test]
fn a_configs_limits_are_what_its_device_asks_for() {
    use svet_render::GpuWorldConfig;
    const MIB: u64 = 1 << 20;
    for o in [offer(16, 4 << 30), offer(13, 1 << 30), offer(13, 128 * MIB)] {
        let default = GpuWorldConfig::default()
            .limits_within(&o)
            .expect("13 buffers");
        let headless = svet_render::internals::headless_limits(&o).expect("13 buffers");
        assert_eq!(default, headless);
        assert_eq!(
            default.max_storage_buffer_binding_size,
            o.max_storage_buffer_binding_size.min(3 << 30)
        );
    }
    let config = |pool: u64| GpuWorldConfig {
        budget_bytes: pool,
        ..GpuWorldConfig::default()
    };
    let small = config(16 * MIB);
    let at = |c: &GpuWorldConfig, o| c.limits_within(&o).expect("13 buffers");
    let l = at(&small, offer(13, 1 << 30));
    assert_eq!(l.max_storage_buffer_binding_size, 256 * MIB);
    assert_eq!(l.max_buffer_size, 256 * MIB);
    assert_eq!(l.max_storage_buffers_per_shader_stage, 13);
    let l = at(&small, offer(13, 128 * MIB));
    assert_eq!(l.max_storage_buffer_binding_size, 128 * MIB);
    assert_eq!(l.max_buffer_size, 128 * MIB);
    let l = at(&config(512 * MIB), offer(13, 1 << 30));
    assert_eq!(l.max_storage_buffer_binding_size, 512 * MIB);
    let e = small
        .limits_within(&offer(8, 1 << 30))
        .expect_err("8 buffers");
    assert_eq!(
        (e.limit, e.needed, e.offered),
        ("max_storage_buffers_per_shader_stage", 13, 8)
    );
}

/// Plan 0226 Phase 2: `GpuWorldConfig::device_request_within` pairs `limits_within` with
/// `wgpu::Features::SHADER_F16` when offered (`wgpu::Features::empty()` when absent).
#[test]
fn a_configs_device_request_pairs_shader_f16_with_its_limits() {
    use svet_render::{GpuWorldConfig, wgpu::Features};
    let cfg = GpuWorldConfig {
        budget_bytes: 512 << 20,
        ..GpuWorldConfig::default()
    };
    let o = offer(16, 1 << 30);
    let want_limits = cfg.limits_within(&o).expect("16 buffers");

    let (feat_f16, lim_f16) = cfg
        .device_request_within(Features::SHADER_F16 | Features::TIMESTAMP_QUERY, &o)
        .expect("capable offer");
    assert_eq!(feat_f16, Features::SHADER_F16);
    assert_eq!(lim_f16, want_limits);

    let (feat_empty, lim_empty) = cfg
        .device_request_within(Features::TIMESTAMP_QUERY, &o)
        .expect("capable offer without SHADER_F16");
    assert_eq!(feat_empty, Features::empty());
    assert_eq!(lim_empty, want_limits);

    let err = cfg
        .device_request_within(Features::SHADER_F16, &offer(8, 1 << 30))
        .expect_err("8 buffers");
    assert_eq!(err.limit, "max_storage_buffers_per_shader_stage");
}
