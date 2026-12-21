//! Shader constructs that validate under naga and run on Vulkan but fail to compile on one of
//! the backends we ship, caught headless on any host.

use std::collections::BTreeSet;

use naga::{
    AddressSpace, Block, Expression, ImageClass, ShaderStage, Statement, StorageAccess, TypeInner,
    back::msl,
};

/// Every shader the renderer compiles: the composed compute sources from the renderer's own
/// list (`internals::shader_sources`, built from the pass tables and the bake's composer), and
/// every `.wgsl` file under `src/shaders/` (subdirectories included) whose text no composed
/// source holds, read alone (the HUD's, the loading frame's and the present pass's render
/// sources). A new module that no pass composes is read alone too, and fails to parse without
/// its prelude, so no shader file is missed.
fn shaders() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = svet_render::internals::shader_sources()
        .into_iter()
        .map(|s| (format!("{} ({})", s.label, s.entry), s.source))
        .collect();
    let mut files = Vec::new();
    shader_files(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shaders"),
        &mut files,
    );
    assert!(
        files.len() > 20,
        "the walk finds the shader files: {files:?}"
    );
    let mut alone = Vec::new();
    for path in files {
        let text = std::fs::read_to_string(&path).expect("shader reads");
        if !out.iter().any(|(_, source)| source.contains(text.trim())) {
            alone.push((path.display().to_string(), text));
        }
    }
    out.extend(alone);
    out
}

/// Every `.wgsl` file under `dir`, recursively, in a fixed order.
fn shader_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .expect("shaders dir reads")
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            shader_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "wgsl") {
            out.push(p);
        }
    }
}

/// The files read alone are exactly the four render sources that join no module (the far
/// field's raster among them, ADR-0095): every other shader file is held by a composed source.
#[test]
fn every_shader_file_is_composed_or_read_alone() {
    let composed = svet_render::internals::shader_sources().len();
    let alone: Vec<String> = shaders()
        .into_iter()
        .skip(composed)
        .map(|(name, _)| {
            std::path::Path::new(&name)
                .file_name()
                .expect("a file name")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(alone, ["hud.wgsl", "loading.wgsl", "present.wgsl"]);
}

/// FXC, the D3D12 HLSL compiler, rejects a store to a vector component chosen at run time
/// (`v[k] = x`) with "array reference cannot be used as an l-value; not natively
/// addressable". Every shader writes such a component through a whole-vector `select`.
#[test]
fn no_shader_stores_through_a_runtime_vector_index() {
    let mut offenders = Vec::new();
    for (name, source) in shaders() {
        let module =
            naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let functions = module
            .functions
            .iter()
            .map(|(handle, f)| (f, &info[handle]))
            .chain(
                module
                    .entry_points
                    .iter()
                    .enumerate()
                    .map(|(i, ep)| (&ep.function, info.get_entry_point(i))),
            );
        for (function, function_info) in functions {
            let mut stores = Vec::new();
            collect_stores(&function.body, &mut stores);
            for pointer in stores {
                let Expression::Access { base, .. } = function.expressions[pointer] else {
                    continue;
                };
                let is_vector = match *function_info[base].ty.inner_with(&module.types) {
                    TypeInner::Pointer { base, .. } => {
                        matches!(module.types[base].inner, TypeInner::Vector { .. })
                    }
                    TypeInner::ValuePointer { size, .. } => size.is_some(),
                    _ => false,
                };
                if is_vector {
                    offenders.push(format!(
                        "{name}: fn {}",
                        function.name.as_deref().unwrap_or("?")
                    ));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "runtime-indexed vector component stores: {offenders:?}"
    );
}

fn collect_stores(block: &Block, out: &mut Vec<naga::Handle<Expression>>) {
    for statement in block.iter() {
        match statement {
            Statement::Store { pointer, .. } => out.push(*pointer),
            Statement::Block(inner) => collect_stores(inner, out),
            Statement::If { accept, reject, .. } => {
                collect_stores(accept, out);
                collect_stores(reject, out);
            }
            Statement::Switch { cases, .. } => {
                for case in cases {
                    collect_stores(&case.body, out);
                }
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                collect_stores(body, out);
                collect_stores(continuing, out);
            }
            _ => {}
        }
    }
}

/// Metal per-stage resource argument table limits (MSL 2.4 / macOS 13+, ADR-0130).
const METAL_MAX_BUFFERS: u32 = 31;
const METAL_MAX_TEXTURES: u32 = 128;
const METAL_MAX_SAMPLERS: u32 = 16;
const METAL_MAX_WRITE_STORAGE_TEXTURES: u32 = 8;

/// Resource counts assigned to one entry point for Metal's flat per-stage argument tables.
struct MetalSlotUsage {
    resources: msl::EntryPointResources,
    buffers: u32,
    textures: u32,
    samplers: u32,
    write_storage_textures: u32,
}

/// Assigns sequential Metal buffer, texture and sampler slots to every global resource used by
/// `ep_index` in `(group, binding)` order, reserving `sizes_buffer` whenever the stage binds a
/// storage buffer or is a vertex stage (matching `wgpu-hal`'s Metal layout).
fn assign_metal_slots(
    name: &str,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    ep_index: usize,
) -> MetalSlotUsage {
    let ep = &module.entry_points[ep_index];
    let ep_info = info.get_entry_point(ep_index);
    let mut globals: Vec<_> = module
        .global_variables
        .iter()
        .filter(|&(handle, _)| !ep_info[handle].is_empty())
        .collect();
    globals.sort_by_key(|(_, gv)| gv.binding.map(|b| (b.group, b.binding)));

    let mut resources = msl::BindingMap::new();
    let mut buffers = 0u32;
    let mut textures = 0u32;
    let mut samplers = 0u32;
    let mut write_storage_textures = 0u32;
    let mut has_storage = false;
    let mut immediates_buffer = None;

    for (_, gv) in globals {
        if gv.space == AddressSpace::Immediate {
            immediates_buffer = Some(buffers as msl::Slot);
            buffers += 1;
            continue;
        }
        let Some(binding) = gv.binding else {
            continue;
        };
        let mut target = msl::BindTarget::default();
        match gv.space {
            AddressSpace::Uniform => {
                target.buffer = Some(buffers as msl::Slot);
                buffers += 1;
            }
            AddressSpace::Storage { access } => {
                target.buffer = Some(buffers as msl::Slot);
                target.mutable = access.intersects(StorageAccess::STORE | StorageAccess::ATOMIC);
                buffers += 1;
                has_storage = true;
            }
            AddressSpace::Handle => match module.types[gv.ty].inner {
                TypeInner::Image { class, .. } => {
                    target.texture = Some(textures as msl::Slot);
                    textures += 1;
                    if let ImageClass::Storage { access, .. } = class {
                        let writable =
                            access.intersects(StorageAccess::STORE | StorageAccess::ATOMIC);
                        target.mutable = writable;
                        if writable {
                            write_storage_textures += 1;
                        }
                    }
                }
                TypeInner::Sampler { .. } => {
                    target.sampler = Some(msl::BindSamplerTarget::Resource(samplers as msl::Slot));
                    samplers += 1;
                }
                ref other => panic!("{name} ({}): unexpected handle type {other:?}", ep.name),
            },
            other => panic!("{name} ({}): unexpected resource space {other:?}", ep.name),
        }
        resources.insert(binding, target);
    }

    let sizes_buffer = (has_storage || ep.stage == ShaderStage::Vertex).then(|| {
        let slot = buffers as msl::Slot;
        buffers += 1;
        slot
    });

    MetalSlotUsage {
        resources: msl::EntryPointResources {
            resources,
            immediates_buffer,
            sizes_buffer,
        },
        buffers,
        textures,
        samplers,
        write_storage_textures,
    }
}

/// Translates entry point `(stage, ep_name)` of `module` to MSL 2.4 after resolving pipeline
/// overrides, asserts every Metal per-stage resource table limit and returns its slot usage.
fn translate_entry_point_to_msl(
    name: &str,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    stage: ShaderStage,
    ep_name: &str,
) -> MetalSlotUsage {
    let constants = naga::back::PipelineConstants::default();
    let (resolved, resolved_info) = naga::back::pipeline_constants::process_overrides(
        module,
        info,
        Some((stage, ep_name)),
        &constants,
    )
    .unwrap_or_else(|e| panic!("{name} ({stage:?} {ep_name}): override resolution failed: {e}"));
    let ep_index = resolved
        .entry_points
        .iter()
        .position(|e| e.stage == stage && e.name == ep_name)
        .unwrap_or_else(|| {
            panic!("{name} ({stage:?} {ep_name}): missing entry point after override resolution")
        });

    let usage = assign_metal_slots(name, &resolved, &resolved_info, ep_index);
    assert!(
        usage.buffers <= METAL_MAX_BUFFERS,
        "{name} ({stage:?} {ep_name}): uses {} Metal buffer slots (limit {METAL_MAX_BUFFERS})",
        usage.buffers
    );
    assert!(
        usage.textures <= METAL_MAX_TEXTURES,
        "{name} ({stage:?} {ep_name}): uses {} Metal texture slots (limit {METAL_MAX_TEXTURES})",
        usage.textures
    );
    assert!(
        usage.samplers <= METAL_MAX_SAMPLERS,
        "{name} ({stage:?} {ep_name}): uses {} Metal sampler slots (limit {METAL_MAX_SAMPLERS})",
        usage.samplers
    );
    assert!(
        usage.write_storage_textures <= METAL_MAX_WRITE_STORAGE_TEXTURES,
        "{name} ({stage:?} {ep_name}): uses {} write storage textures (limit {METAL_MAX_WRITE_STORAGE_TEXTURES})",
        usage.write_storage_textures
    );

    let options = msl::Options {
        lang_version: (2, 4),
        fake_missing_bindings: false,
        per_entry_point_map: msl::EntryPointResourceMap::from([(
            ep_name.to_owned(),
            usage.resources.clone(),
        )]),
        ..msl::Options::default()
    };
    let pipeline_options = msl::PipelineOptions {
        entry_point: Some((stage, ep_name.to_owned())),
        ..msl::PipelineOptions::default()
    };
    let (msl_source, translation) =
        msl::write_string(&resolved, &resolved_info, &options, &pipeline_options).unwrap_or_else(
            |e| panic!("{name} ({stage:?} {ep_name}): MSL translation failed: {e}"),
        );
    assert!(
        !msl_source.is_empty(),
        "{name} ({stage:?} {ep_name}): empty MSL output"
    );
    let ep_result = translation
        .entry_point_names
        .get(ep_index)
        .unwrap_or_else(|| {
            panic!("{name} ({stage:?} {ep_name}): missing translation entry point result")
        });
    assert!(
        ep_result.is_ok(),
        "{name} ({stage:?} {ep_name}): MSL entry point error: {ep_result:?}"
    );
    usage
}

/// Every composed compute/render entry point and standalone render shader translates cleanly
/// to MSL 2.4 via `naga::back::msl` with explicit per-entry-point resource bindings (no faked
/// missing bindings) and fits within Metal's per-stage argument table caps (`<= 31` buffers
/// including storage, uniform and `sizes_buffer`, `<= 128` textures, `<= 16` samplers, `<= 8`
/// write storage textures).
#[test]
fn every_shader_translates_to_msl_within_metal_limits() {
    let mut seen = BTreeSet::new();
    let mut translated = 0usize;
    let mut max_buffers = 0u32;
    let mut max_textures = 0u32;
    let mut max_samplers = 0u32;
    let mut max_write_storage_textures = 0u32;

    for (name, source) in shaders() {
        let module =
            naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));

        assert!(
            !module.entry_points.is_empty(),
            "{name}: module has no entry points"
        );

        for ep in &module.entry_points {
            if !seen.insert((source.clone(), ep.stage, ep.name.clone())) {
                continue;
            }
            let usage = translate_entry_point_to_msl(&name, &module, &info, ep.stage, &ep.name);
            max_buffers = max_buffers.max(usage.buffers);
            max_textures = max_textures.max(usage.textures);
            max_samplers = max_samplers.max(usage.samplers);
            max_write_storage_textures =
                max_write_storage_textures.max(usage.write_storage_textures);
            translated += 1;
        }
    }

    println!(
        "MSL 2.4 translated {translated} entry points; peaks: buffers {max_buffers}/{METAL_MAX_BUFFERS}, textures {max_textures}/{METAL_MAX_TEXTURES}, samplers {max_samplers}/{METAL_MAX_SAMPLERS}, write_storage_textures {max_write_storage_textures}/{METAL_MAX_WRITE_STORAGE_TEXTURES}"
    );
    assert!(
        translated >= 20,
        "expected every composed and standalone shader entry point, got {translated}"
    );
}
