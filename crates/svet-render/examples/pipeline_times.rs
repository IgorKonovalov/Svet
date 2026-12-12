//! Times the creation of every pipeline the renderer composes, one row per pass, on the
//! adapter the environment picks.
//!
//! The instance and adapter honour `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` and
//! `WGPU_DX12_COMPILER`, so one binary reads Vulkan on Linux and DX12 under FXC or DXC on
//! Windows. A compute pass is a shader module plus a compute pipeline with an automatic
//! layout, built from the same composed source and entry point the renderer uses; the far
//! raster pass, the one render pass in the list, is built by the renderer's own builder
//! (`internals::far_raster_pipeline`: its layout, targets and depth). The timed span runs from
//! `create_shader_module` through the pipeline's creation and a `device.poll` wait. Each pass
//! is created three times on one fresh device: `cold` is the first creation, `min` the
//! fastest of the three (a driver-side pipeline cache can make the later two cheap).
//!
//! `--hlsl <dir>` also writes naga's HLSL of each entry point for Shader Model 5.1 (what FXC
//! compiles) and 6.0 (what DXC compiles) as `<stem>.sm51.hlsl` and `<stem>.sm60.hlsl`, and
//! `entries.txt` with one `<stem> <stage> <hlsl entry point>` line each (`cs`, `vs` or `ps`,
//! the compilers' profile prefix), so the Microsoft compilers can be timed outside wgpu. A
//! compute pass's stem is its name; the render pass writes its vertex and fragment entries
//! as `<pass>.vs` and `<pass>.ps`. Overrides take their declared defaults.
//!
//! ```text
//! cargo run -p svet-render --release --example pipeline_times [-- --hlsl <dir>]
//! ```

use std::time::Instant;

use svet_render::wgpu::{self, naga};

/// One pipeline the renderer creates: its source as compiled and its entry point (the
/// fragment entry for the render pass).
struct Pass {
    name: &'static str,
    source: String,
    entry: &'static str,
    /// Built by the renderer's render pipeline builder, not as a compute pipeline.
    render: bool,
}

/// Every pass, each source composed exactly as the renderer composes it: the
/// renderer's own list (`internals::shader_sources`).
fn passes() -> Vec<Pass> {
    svet_render::internals::shader_sources()
        .into_iter()
        .map(|s| {
            let render = match stage_of(s.label, &s.source, s.entry) {
                naga::ShaderStage::Compute => false,
                naga::ShaderStage::Fragment if s.label == RENDER_PASS => true,
                other => panic!("{}: a {other:?} entry this example cannot build", s.label),
            };
            Pass {
                name: s.label,
                source: s.source,
                entry: s.entry,
                render,
            }
        })
        .collect()
}

/// Creations per pass on the one device.
const REPEATS: usize = 3;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut hlsl_dir = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--hlsl" => hlsl_dir = Some(args.next().expect("--hlsl takes a directory")),
            other => panic!("unknown argument {other:?}; the only one is --hlsl <dir>"),
        }
    }
    let passes = passes();
    if let Some(dir) = &hlsl_dir {
        write_hlsl(&passes, std::path::Path::new(dir));
    }

    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(
        &instance, None,
    ))
    .expect("no adapter");
    let info = adapter.get_info();
    let compiler = std::env::var("WGPU_DX12_COMPILER").unwrap_or_else(|_| "auto".to_owned());
    let (device, _queue) = pollster::block_on(
        adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: svet_render::GpuWorldConfig {
                budget_bytes: 16 << 20,
                ..Default::default()
            }
            .limits(&adapter)
            .expect("the frame's limits"),
            ..Default::default()
        }),
    )
    .expect("no device");

    println!(
        "adapter: {} ({:?}), WGPU_DX12_COMPILER={compiler}",
        info.name, info.backend
    );
    println!(
        "{:<11} {:>6} {:>10} {:>10}",
        "pass", "lines", "cold ms", "min ms"
    );
    let (mut cold_sum, mut min_sum) = (0.0, 0.0);
    for pass in &passes {
        let mut times = [0.0f64; REPEATS];
        for t in &mut times {
            *t = create_once(&device, pass);
        }
        let min = times.iter().copied().fold(f64::INFINITY, f64::min);
        cold_sum += times[0];
        min_sum += min;
        println!(
            "{:<11} {:>6} {:>10.1} {:>10.1}",
            pass.name,
            pass.source.lines().count(),
            times[0],
            min
        );
    }
    println!(
        "{:<11} {:>6} {:>10.1} {:>10.1}",
        "total", "", cold_sum, min_sum
    );
}

/// The far raster pass, the list's one render pass, whose entry is its fragment stage.
const RENDER_PASS: &str = "far raster";

/// The stage of `source`'s entry point `entry`.
fn stage_of(name: &str, source: &str, entry: &str) -> naga::ShaderStage {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
    module
        .entry_points
        .iter()
        .find(|e| e.name == entry)
        .unwrap_or_else(|| panic!("{name}: no entry point {entry}"))
        .stage
}

/// Creates `pass`'s module and pipeline once and returns the milliseconds it took, panicking
/// with wgpu's message if either is invalid.
#[allow(
    clippy::disallowed_methods,
    reason = "the example measures pipeline creation in wall time; it is no simulation code"
)]
fn create_once(device: &wgpu::Device, pass: &Pass) -> f64 {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let start = Instant::now();
    // The renderer's builder makes the render pass's module itself.
    let pipeline: Box<dyn std::any::Any> = if pass.render {
        Box::new(svet_render::internals::far_raster_pipeline(device))
    } else {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(pass.name),
            source: wgpu::ShaderSource::Wgsl(pass.source.as_str().into()),
        });
        Box::new(
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(pass.name),
                layout: None,
                module: &module,
                entry_point: Some(pass.entry),
                compilation_options: Default::default(),
                cache: None,
            }),
        )
    };
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll");
    let ms = start.elapsed().as_secs_f64() * 1e3;
    if let Some(e) = pollster::block_on(scope.pop()) {
        panic!("{}: {e}", pass.name);
    }
    drop(pipeline);
    ms
}

/// Writes the HLSL of each pass's entry points for Shader Models 5.1 and 6.0 into `dir`, and
/// `entries.txt` with one `<stem> <stage> <hlsl entry point>` line per entry point.
fn write_hlsl(passes: &[Pass], dir: &std::path::Path) {
    use naga::ShaderStage as Stage;
    std::fs::create_dir_all(dir).expect("create the --hlsl directory");
    let mut entries = String::new();
    for pass in passes {
        let module = naga::front::wgsl::parse_str(&pass.source)
            .unwrap_or_else(|e| panic!("{}: {}", pass.name, e.emit_to_string(&pass.source)));
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}: {e:?}", pass.name));
        // A compute pass is its one entry; the render pass is its vertex and fragment entries.
        let stages: Vec<(String, Stage, String)> = if pass.render {
            [Stage::Vertex, Stage::Fragment]
                .into_iter()
                .map(|stage| {
                    let entry = module
                        .entry_points
                        .iter()
                        .find(|e| e.stage == stage)
                        .unwrap_or_else(|| panic!("{}: no {stage:?} entry", pass.name));
                    (
                        format!("{}.{}", pass.name, profile_prefix(stage)),
                        stage,
                        entry.name.clone(),
                    )
                })
                .collect()
        } else {
            vec![(pass.name.to_owned(), Stage::Compute, pass.entry.to_owned())]
        };
        for (stem, stage, entry) in stages {
            // Overrides take their declared defaults, as a pipeline without constants does.
            let (module, info) = naga::back::pipeline_constants::process_overrides(
                &module,
                &info,
                Some((stage, &entry)),
                &Default::default(),
            )
            .unwrap_or_else(|e| panic!("{stem}: {e}"));
            let pipeline = naga::back::hlsl::PipelineOptions {
                entry_point: Some((stage, entry)),
            };
            let mut entry_name = None;
            for (model, tag) in [
                (naga::back::hlsl::ShaderModel::V5_1, "sm51"),
                (naga::back::hlsl::ShaderModel::V6_0, "sm60"),
            ] {
                let options = naga::back::hlsl::Options {
                    shader_model: model,
                    ..Default::default()
                };
                let mut out = String::new();
                let reflection = naga::back::hlsl::Writer::new(&mut out, &options, &pipeline)
                    .write(&module, &info, None)
                    .unwrap_or_else(|e| panic!("{stem} {tag}: {e}"));
                entry_name = reflection
                    .entry_point_names
                    .into_iter()
                    .find_map(Result::ok);
                std::fs::write(dir.join(format!("{stem}.{tag}.hlsl")), out)
                    .expect("write the HLSL");
            }
            let entry_name = entry_name.unwrap_or_else(|| panic!("{stem}: no entry point"));
            entries.push_str(&format!("{stem} {} {entry_name}\n", profile_prefix(stage)));
        }
    }
    std::fs::write(dir.join("entries.txt"), entries).expect("write entries.txt");
}

/// The Microsoft compilers' profile prefix of `stage` (`cs_6_0`, `vs_6_0`, `ps_6_0`).
fn profile_prefix(stage: naga::ShaderStage) -> &'static str {
    match stage {
        naga::ShaderStage::Vertex => "vs",
        naga::ShaderStage::Fragment => "ps",
        naga::ShaderStage::Compute => "cs",
        other => panic!("no profile for a {other:?} entry"),
    }
}
