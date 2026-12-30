//! Shader constructs that validate under naga and run on Vulkan but fail to compile on one of
//! the backends we ship, caught headless on any host.

use std::collections::{BTreeMap, BTreeSet};

use naga::{
    AddressSpace, Block, Expression, Handle, ImageClass, ShaderStage, Statement, StorageAccess,
    TypeInner, back::msl,
};

/// Every shader the renderer compiles for `shader_f16` (`alias hf = f32;` when false,
/// `enable f16; alias hf = f16;` when true, ADR-0088): the composed sources from the
/// renderer's own list (`internals::shader_sources_for`), and every `.wgsl` file under
/// `src/shaders/` (subdirectories included) whose text no composed source holds, read alone
/// (the HUD's, the loading frame's and the present pass's render sources). A new module that
/// no pass composes is read alone too, and fails to parse without its prelude, so no shader
/// file is missed.
fn shaders_for(shader_f16: bool) -> Vec<(String, String)> {
    let tag = if shader_f16 { "f16" } else { "f32" };
    let mut out: Vec<(String, String)> = svet_render::internals::shader_sources_for(shader_f16)
        .into_iter()
        .map(|s| (format!("{} ({}) [{tag}]", s.label, s.entry), s.source))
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

/// Both precision builds `(shader_f16, naga validation capabilities)` checked by portability
/// gates (ADR-0088, Plan 0110 Phase 2).
const PRECISION_MODES: [(bool, naga::valid::Capabilities); 2] = [
    (false, naga::valid::Capabilities::empty()),
    (true, naga::valid::Capabilities::SHADER_FLOAT16),
];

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
    for shader_f16 in [false, true] {
        let composed = svet_render::internals::shader_sources_for(shader_f16).len();
        let alone: Vec<String> = shaders_for(shader_f16)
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
        assert_eq!(
            alone,
            ["hud.wgsl", "loading.wgsl", "present.wgsl"],
            "shader_f16={shader_f16}"
        );
    }
}

/// FXC, the D3D12 HLSL compiler, rejects a store to a vector component chosen at run time
/// (`v[k] = x`) with "array reference cannot be used as an l-value; not natively
/// addressable". Every shader writes such a component through a whole-vector `select`,
/// validated under both `alias hf = f32;` and `enable f16; alias hf = f16;` (ADR-0088).
#[test]
fn no_shader_stores_through_a_runtime_vector_index() {
    let offenders: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = PRECISION_MODES
            .into_iter()
            .map(|(shader_f16, caps)| {
                s.spawn(move || {
                    let mut local = Vec::new();
                    let mut seen = BTreeSet::new();
                    for (name, source) in shaders_for(shader_f16) {
                        if !seen.insert(source.clone()) {
                            continue;
                        }
                        let module = naga::front::wgsl::parse_str(&source)
                            .unwrap_or_else(|e| panic!("{name}: {e}"));
                        let info =
                            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), caps)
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
                                let Expression::Access { base, .. } = function.expressions[pointer]
                                else {
                                    continue;
                                };
                                let is_vector = match *function_info[base]
                                    .ty
                                    .inner_with(&module.types)
                                {
                                    TypeInner::Pointer { base, .. } => {
                                        matches!(module.types[base].inner, TypeInner::Vector { .. })
                                    }
                                    TypeInner::ValuePointer { size, .. } => size.is_some(),
                                    _ => false,
                                };
                                if is_vector {
                                    local.push(format!(
                                        "{name}: fn {}",
                                        function.name.as_deref().unwrap_or("?")
                                    ));
                                }
                            }
                        }
                    }
                    local
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("portability worker"))
            .collect()
    });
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
fn translate_entry_point_to_msl_with(
    name: &str,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    stage: ShaderStage,
    ep_name: &str,
    constants: &naga::back::PipelineConstants,
) -> MetalSlotUsage {
    let (resolved, resolved_info) = naga::back::pipeline_constants::process_overrides(
        module,
        info,
        Some((stage, ep_name)),
        constants,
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
/// to MSL 2.4 via `naga::back::msl` under both `alias hf = f32;` (`Capabilities::empty()`)
/// and `enable f16; alias hf = f16;` (`Capabilities::SHADER_FLOAT16`, ADR-0088, ADR-0130) with
/// explicit per-entry-point resource bindings (no faked missing bindings) and fits within
/// Metal's per-stage argument table caps (`<= 31` buffers including storage, uniform and
/// `sizes_buffer`, `<= 128` textures, `<= 16` samplers, `<= 8` write storage textures).
#[test]
fn every_shader_translates_to_msl_within_metal_limits() {
    let results: Vec<(usize, u32, u32, u32, u32)> = std::thread::scope(|s| {
        let handles: Vec<_> = PRECISION_MODES
            .into_iter()
            .map(|(shader_f16, caps)| {
                s.spawn(move || {
                    let mut seen = BTreeSet::new();
                    let mut translated = 0usize;
                    let mut max_buffers = 0u32;
                    let mut max_textures = 0u32;
                    let mut max_samplers = 0u32;
                    let mut max_write_storage_textures = 0u32;
                    for (name, source) in shaders_for(shader_f16) {
                        let module = naga::front::wgsl::parse_str(&source)
                            .unwrap_or_else(|e| panic!("{name}: {e}"));
                        let info =
                            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), caps)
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
                            let defaults = naga::back::PipelineConstants::default();
                            let usage = translate_entry_point_to_msl_with(
                                &name, &module, &info, ep.stage, &ep.name, &defaults,
                            );
                            max_buffers = max_buffers.max(usage.buffers);
                            max_textures = max_textures.max(usage.textures);
                            max_samplers = max_samplers.max(usage.samplers);
                            max_write_storage_textures =
                                max_write_storage_textures.max(usage.write_storage_textures);
                            translated += 1;

                            // Verify steady-state `STORE_FADING = false` specialization (Plan 0110 Phase 1).
                            if ep.name == "temporal" {
                                let mut steady = naga::back::PipelineConstants::default();
                                steady.insert("STORE_FADING".to_owned(), 0.0);
                                let usage_steady = translate_entry_point_to_msl_with(
                                    &format!("{name} [STORE_FADING=false]"),
                                    &module,
                                    &info,
                                    ep.stage,
                                    &ep.name,
                                    &steady,
                                );
                                max_buffers = max_buffers.max(usage_steady.buffers);
                                max_textures = max_textures.max(usage_steady.textures);
                                max_samplers = max_samplers.max(usage_steady.samplers);
                                max_write_storage_textures = max_write_storage_textures
                                    .max(usage_steady.write_storage_textures);
                                translated += 1;
                            }
                        }
                    }
                    (
                        translated,
                        max_buffers,
                        max_textures,
                        max_samplers,
                        max_write_storage_textures,
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("msl worker"))
            .collect()
    });

    let translated = [results[0].0, results[1].0];
    let max_buffers = results[0].1.max(results[1].1);
    let max_textures = results[0].2.max(results[1].2);
    let max_samplers = results[0].3.max(results[1].3);
    let max_write_storage_textures = results[0].4.max(results[1].4);

    println!(
        "MSL 2.4 translated {} f32 + {} f16 entry points; peaks: buffers {max_buffers}/{METAL_MAX_BUFFERS}, textures {max_textures}/{METAL_MAX_TEXTURES}, samplers {max_samplers}/{METAL_MAX_SAMPLERS}, write_storage_textures {max_write_storage_textures}/{METAL_MAX_WRITE_STORAGE_TEXTURES}",
        translated[0], translated[1]
    );
    assert!(
        translated[0] >= 20 && translated[1] >= 20,
        "expected every composed and standalone shader entry point in both modes, got {translated:?}"
    );
    assert_eq!(
        translated[0], translated[1],
        "f32 and f16 builds must translate the exact same entry-point count"
    );
}

/// Metal compiler inlining budget (ADR-0130): Apple's Metal backend inlines the full static
/// call graph of an entry point and emits `force_loop_bounding` guards on every loop and
/// `Restrict` bounds clamps on every `textureLoad`/`textureSample`. Keeping call-graph-expanded
/// loops, image ops and their combined total well below the 212-loop / 228-load (440 combined)
/// cliff that timed out `macos-latest` on `composite` prevents any shader from silently
/// regressing Metal pipeline creation time.
const METAL_MAX_INLINED_LOOPS: usize = 200;
const METAL_MAX_INLINED_IMAGE_OPS: usize = 176;
const METAL_MAX_INLINED_COMBINED: usize = 320;

struct CallGraphFunc {
    loops: usize,
    image_ops: usize,
    calls: Vec<Handle<naga::Function>>,
}

#[derive(Clone, Copy, Default)]
struct ExpandedOps {
    loops: usize,
    image_ops: usize,
}

fn scan_call_graph_block(block: &Block, stats: &mut CallGraphFunc) {
    for stmt in block.iter() {
        match stmt {
            Statement::Block(b) => scan_call_graph_block(b, stats),
            Statement::If { accept, reject, .. } => {
                scan_call_graph_block(accept, stats);
                scan_call_graph_block(reject, stats);
            }
            Statement::Switch { cases, .. } => {
                for c in cases {
                    scan_call_graph_block(&c.body, stats);
                }
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                stats.loops += 1;
                scan_call_graph_block(body, stats);
                scan_call_graph_block(continuing, stats);
            }
            Statement::Call { function, .. } => {
                stats.calls.push(*function);
            }
            _ => {}
        }
    }
}

fn call_graph_func(func: &naga::Function) -> CallGraphFunc {
    let mut stats = CallGraphFunc {
        loops: 0,
        image_ops: func
            .expressions
            .iter()
            .filter(|(_, e)| {
                matches!(
                    e,
                    Expression::ImageLoad { .. } | Expression::ImageSample { .. }
                )
            })
            .count(),
        calls: Vec::new(),
    };
    scan_call_graph_block(&func.body, &mut stats);
    stats
}

fn expand_call_graph(
    f: Handle<naga::Function>,
    all: &BTreeMap<Handle<naga::Function>, CallGraphFunc>,
    memo: &mut BTreeMap<Handle<naga::Function>, ExpandedOps>,
) -> ExpandedOps {
    if let Some(&cached) = memo.get(&f) {
        return cached;
    }
    let st = &all[&f];
    let mut total = ExpandedOps {
        loops: st.loops,
        image_ops: st.image_ops,
    };
    for &callee in &st.calls {
        let sub = expand_call_graph(callee, all, memo);
        total.loops += sub.loops;
        total.image_ops += sub.image_ops;
    }
    memo.insert(f, total);
    total
}

/// Every entry point's fully inlined call graph stays within the Metal loop and texture-op
/// budgets after pipeline-override resolution.
#[test]
fn every_shader_stays_within_call_graph_inlining_budget() {
    struct InliningBudgetRun {
        checked: usize,
        max_loops: (usize, String),
        max_image_ops: (usize, String),
        offenders: Vec<String>,
    }
    let results: Vec<InliningBudgetRun> = std::thread::scope(|s| {
        let handles: Vec<_> = PRECISION_MODES
                .into_iter()
                .map(|(shader_f16, caps)| {
                    s.spawn(move || {
                        let mut seen = BTreeSet::new();
                        let mut checked = 0usize;
                        let mut max_loops = (0usize, String::new());
                        let mut max_image_ops = (0usize, String::new());
                        let mut offenders = Vec::new();
                        let constants = naga::back::PipelineConstants::default();
                        for (name, source) in shaders_for(shader_f16) {
                            let module = naga::front::wgsl::parse_str(&source)
                                .unwrap_or_else(|e| panic!("{name}: {e}"));
                            let info = naga::valid::Validator::new(
                                naga::valid::ValidationFlags::all(),
                                caps,
                            )
                            .validate(&module)
                            .unwrap_or_else(|e| panic!("{name}: {e:?}"));

                            for ep in &module.entry_points {
                                if !seen.insert((source.clone(), ep.stage, ep.name.clone())) {
                                    continue;
                                }
                                let mut variants: Vec<(String, naga::back::PipelineConstants)> =
                                    vec![(format!("{name}::{}", ep.name), constants.clone())];
                                if ep.name == "temporal" {
                                    let mut steady = naga::back::PipelineConstants::default();
                                    steady.insert("STORE_FADING".to_owned(), 0.0);
                                    variants.push((
                                        format!("{name}[STORE_FADING=false]::{}", ep.name),
                                        steady,
                                    ));
                                }
                                for (tag, var_constants) in variants {
                                    let (resolved, _) =
                                        naga::back::pipeline_constants::process_overrides(
                                            &module,
                                            &info,
                                            Some((ep.stage, &ep.name)),
                                            &var_constants,
                                        )
                                        .unwrap_or_else(|e| panic!("{tag}: overrides: {e}"));
                                    let ep_resolved = resolved
                                        .entry_points
                                        .iter()
                                        .find(|e| e.stage == ep.stage && e.name == ep.name)
                                        .unwrap_or_else(|| panic!("{tag}: missing entry point"));

                                    let all: BTreeMap<_, _> = resolved
                                        .functions
                                        .iter()
                                        .map(|(h, f)| (h, call_graph_func(f)))
                                        .collect();
                                    let ep_stats = call_graph_func(&ep_resolved.function);
                                    let mut memo = BTreeMap::new();
                                    let mut total = ExpandedOps {
                                        loops: ep_stats.loops,
                                        image_ops: ep_stats.image_ops,
                                    };
                                    for &callee in &ep_stats.calls {
                                        let sub = expand_call_graph(callee, &all, &mut memo);
                                        total.loops += sub.loops;
                                        total.image_ops += sub.image_ops;
                                    }

                                    let combined = total.loops + total.image_ops;
                                    if total.loops > max_loops.0 {
                                        max_loops = (total.loops, tag.clone());
                                    }
                                    if total.image_ops > max_image_ops.0 {
                                        max_image_ops = (total.image_ops, tag.clone());
                                    }
                                    if ep.name == "composite" {
                                        println!(
                                            "  {tag}: loops={}, image_ops={}, combined={combined}",
                                            total.loops, total.image_ops
                                        );
                                    }
                                    if total.loops > METAL_MAX_INLINED_LOOPS
                                        || total.image_ops > METAL_MAX_INLINED_IMAGE_OPS
                                        || combined > METAL_MAX_INLINED_COMBINED
                                    {
                                        offenders.push(format!(
                                            "{tag}: loops={} (cap {METAL_MAX_INLINED_LOOPS}), image_ops={} (cap {METAL_MAX_INLINED_IMAGE_OPS}), combined={combined} (cap {METAL_MAX_INLINED_COMBINED})",
                                            total.loops, total.image_ops
                                        ));
                                    }
                                    checked += 1;
                                }
                            }
                        }
                        InliningBudgetRun {
                            checked,
                            max_loops,
                            max_image_ops,
                            offenders,
                        }
                    })
                })
                .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("inlining budget worker"))
            .collect()
    });

    let checked = results[0].checked + results[1].checked;
    let max_loops = if results[0].max_loops.0 >= results[1].max_loops.0 {
        results[0].max_loops.clone()
    } else {
        results[1].max_loops.clone()
    };
    let max_image_ops = if results[0].max_image_ops.0 >= results[1].max_image_ops.0 {
        results[0].max_image_ops.clone()
    } else {
        results[1].max_image_ops.clone()
    };
    let offenders: Vec<String> = results.into_iter().flat_map(|r| r.offenders).collect();

    println!(
        "inlined call-graph budget checked {checked} entry points; peaks: loops={} ({}), image_ops={} ({})",
        max_loops.0, max_loops.1, max_image_ops.0, max_image_ops.1
    );
    assert!(
        offenders.is_empty(),
        "shaders exceeding Metal call-graph inlining budget:\n{}",
        offenders.join("\n")
    );
    assert!(checked >= 20, "expected >= 20 entry points, got {checked}");
}
