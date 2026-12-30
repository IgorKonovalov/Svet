// The FSR 2 input pass (ours, ADR-0034): FSR 2's depth, motion-vector and reactive inputs from
// the hit buffer, at the internal size, one invocation per internal pixel. Compiled after
// common.wgsl, hitrec.wgsl, entity.wgsl, edits.wgsl and the sky's modules, whose bindings (group 0), views, entity
// transforms and reprojection it uses.
//
// Bindings, group 2:
//   0  texture_2d<f32>   in_pos          this frame's hit positions (rgba32float, t in w)
//   1  texture_2d<u32>   in_info         this frame's hit records
//   2  texture_2d<f32>   in_layer        the hit pass's translucent layers (transmittance w)
//   3  uniform           in_tuning       `InputUniform` in fsr2/prepare.rs
//   4  uniform           edits           the frame's edit boxes (edits.wgsl's `Edits`)
//   5  storage texture   depth_out       r32float: inverted infinite device depth,
//                                        `near / z_view`, 0 on a miss
//   6  storage texture   motion_out      rg32float: motion to the previous frame, in UV
//   7  storage texture   reactive_out    rgba8unorm: FSR's reactive mask in x, its
//                                        transparency-and-composition mask in y (zero), and
//                                        in z 1 where the hit lies in an edit box dilated by
//                                        one voxel (the depth-clip pass's edit flag)
//   8  storage, read     liquid_rec_in   per-pixel liquid surface record (ADR-0029), read only
//                                        when `LIGHTING2_LIQUID` is set
//   9  uniform           sv_wind         sub-voxel vegetation wind uniform (`SubvoxelUniform`),
//                                        for previous-frame swaying blade reprojection (ADR-0129)
//
// Motion: where the hit of pixel `px` was in the frame before (`prev_world`: a moved entity
// part's voxel through the part's transform of the frame before, any other hit where it is;
// for an optical liquid pixel, the water surface point `o + d * t_s` rather than the refracted
// underwater floor) reprojected through the previous view as if both frames' rays went through
// their pixels' centres (`reproject_centered`), less the pixel's centre, over the internal
// size; a miss reprojects its ray direction (rotation only); a point behind the previous view
// moves off screen. When the previous view is this frame's view (jitter aside) the motion is 0
// exactly at every pixel but a moved part's.
//
// Reactive: the larger of a translucent layer's `1 - transmittance` times
// `in_tuning.reactive_translucent` (capped at 1), a liquid surface reactive weight on liquid
// pixels, and 1 where the hit lies in an edit box dilated by one voxel. A light change is
// FSR's rectification's to take.

@group(1) @binding(1) var cloud_bsm_in: texture_2d<f32>;
@group(1) @binding(2) var cloud_bsm_prev_in: texture_2d<f32>;
@group(2) @binding(0) var in_pos: texture_2d<f32>;
@group(2) @binding(1) var in_info: texture_2d<u32>;
@group(2) @binding(2) var in_layer: texture_2d<f32>;

struct Fsr2InputTuning {
    near: f32,
    reactive_translucent: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(2) @binding(3) var<uniform> in_tuning: Fsr2InputTuning;

@group(2) @binding(4) var<uniform> edits: Edits;

@group(2) @binding(5) var depth_out: texture_storage_2d<r32float, write>;
@group(2) @binding(6) var motion_out: texture_storage_2d<rg32float, write>;
@group(2) @binding(7) var reactive_out: texture_storage_2d<rgba8unorm, write>;
@group(2) @binding(8) var<storage, read> liquid_rec_in: array<vec4<u32>>;

struct SvWindUniform {
    origin_mode: vec4<i32>,
    cam_radius: vec4<f32>,
    taper: vec4<f32>,
    pool_info: vec4<u32>,
    box_min: vec4<i32>,
    cam_brick: vec4<i32>,
    wind_params: vec4<f32>,
    wind_time: vec4<f32>,
    push_origin: vec4<f32>,
};

@group(2) @binding(9) var<uniform> sv_wind: SvWindUniform;

// Stateless wind displacement matching `subvoxel_walk.wgsl::svw_wind_base` so windswept
// sub-voxel blades reproject cleanly in FSR 2 (`0` at `strength == 0`, ADR-0076 rule 1).
fn sv_wind_disp(world_xy: vec2<f32>, h_vox: f32, time_s: f32) -> vec2<f32> {
    let strength = sv_wind.wind_params.z;
    if (strength <= 0.0 || h_vox <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = sv_wind.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let k = sv_wind.wind_params.w;
    let speed = sv_wind.wind_time.x;
    let pos_m = world_xy * params.voxel_size;
    let u = dot(pos_m, dir);
    let v = dot(pos_m, perp);
    let phase1 = k * (u - speed * time_s) + 0.55 * sin(0.65 * k * v);
    let gust1 = 0.5 + 0.5 * sin(phase1);
    let phase2 = 2.13 * k * (u - 1.25 * speed * time_s) + 1.37 * k * v + 1.7;
    let gust2 = 0.5 + 0.5 * sin(phase2);
    let gust = 0.28 + 0.52 * (gust1 * gust1) + 0.20 * gust2;
    let flutter = sin(2.4 * (pos_m.x * 1.3 + pos_m.y * 0.9) - (2.2 + 0.55 * speed) * time_s);
    let h_norm = clamp(h_vox / 5.0, 0.0, 1.2);
    let amp = min(strength * 0.18, 2.2) * (h_norm * h_norm);
    var disp = dir * (amp * gust) + perp * (amp * 0.16 * flutter);
    let dlen = length(disp);
    if (dlen > 1.85) {
        disp *= 1.85 / dlen;
    }
    return disp;
}

// Coherent tree-crown bough sway matching `subvoxel_walk.wgsl::svw_crown_bough_disp`.
fn sv_crown_bough_disp(world_xyz: vec3<f32>, time_s: f32) -> vec2<f32> {
    let strength = sv_wind.wind_params.z;
    if (strength <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = sv_wind.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let k = sv_wind.wind_params.w * 0.55;
    let speed = sv_wind.wind_time.x;
    let pos_m = world_xyz * params.voxel_size;
    let u = dot(pos_m.xy, dir);
    let v = dot(pos_m.xy, perp);
    let phase1 = k * (u - 0.68 * speed * time_s) + 0.45 * sin(0.5 * k * v) + 0.14 * pos_m.z;
    let gust1 = 0.5 + 0.5 * sin(phase1);
    let phase2 = 1.65 * k * (u - 0.92 * speed * time_s) + 0.85 * k * v + 1.1;
    let gust2 = 0.5 + 0.5 * sin(phase2);
    let sway = 0.25 + 0.55 * gust1 + 0.20 * gust2;
    let cross_w = sin(0.75 * k * (u + 0.5 * v) - (0.9 + 0.32 * speed) * time_s);
    let amp = min(strength * 0.095, 1.05);
    var disp = dir * (amp * sway) + perp * (amp * 0.22 * cross_w);
    let dlen = length(disp);
    if (dlen > 1.25) {
        disp *= 1.25 / dlen;
    }
    return disp;
}

// Pendulum hanging vine/willow sway matching `subvoxel_walk.wgsl::svw_vine_disp`.
fn sv_vine_disp(world_xyz: vec3<f32>, drop_vox: f32, time_s: f32) -> vec2<f32> {
    let strength = sv_wind.wind_params.z;
    if (strength <= 0.0 || drop_vox <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = sv_wind.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let k = sv_wind.wind_params.w;
    let speed = sv_wind.wind_time.x;
    let pos_m = world_xyz * params.voxel_size;
    let u = dot(pos_m.xy, dir);
    let v = dot(pos_m.xy, perp);
    let phase1 = k * (u - speed * time_s) + 0.50 * sin(0.65 * k * v);
    let gust1 = 0.5 + 0.5 * sin(phase1);
    let phase2 = 1.85 * k * (u - 1.15 * speed * time_s) + 1.10 * k * v + 2.3;
    let gust2 = 0.5 + 0.5 * sin(phase2);
    let gust = 0.25 + 0.55 * (gust1 * gust1) + 0.20 * gust2;
    let pend_osc = sin(1.65 * time_s + 0.75 * (pos_m.x * 1.1 - pos_m.y * 0.85));
    let d_norm = clamp(drop_vox / 6.0, 0.0, 1.5);
    let pend = d_norm * (0.45 + 0.55 * d_norm);
    let amp = min(strength * 0.14, 1.65) * pend;
    var disp = dir * (amp * gust) + perp * (amp * 0.32 * pend_osc);
    let dlen = length(disp);
    if (dlen > 1.65) {
        disp *= 1.65 / dlen;
    }
    return disp;
}

fn sv_est_height_vox(variant: u32) -> f32 {
    if (variant == 1u) {
        return 0.8;
    }
    if (variant == 2u || variant == 4u || variant == 5u) {
        return 2.4;
    }
    if (variant == 3u || variant == 6u) {
        return 3.8;
    }
    return 4.6;
}

// A motion that leaves the screen: FSR finds no history there.
const OFF_SCREEN: vec2<f32> = vec2<f32>(-4.0, -4.0);
// Liquid surface reactive mask weight (scaled by `reactive_translucent`), balancing wave and
// reflection responsiveness against still-camera FSR 2 stability (ADR-0029). When submerged
// looking up at the undulating ceiling (`lrec.submerged && lrec.t_s > 0.0`), wave tilt shifts
// refracted cliffs and TIR ripples by many pixels per frame, so use a higher reactive weight
// to avoid trailing ghost frames.
const LIQUID_REACTIVE: f32 = 0.25;
const SUBMERGED_LIQUID_REACTIVE: f32 = 0.85;

// Whether `a` is `b` but for the jitter: the same eye, basis, frustum and rectangle.
fn same_view(a: View, b: View) -> bool {
    return all(a.origin == b.origin) && all(a.right == b.right) && all(a.up == b.up)
        && all(a.fwd == b.fwd) && a.tan_left == b.tan_left && a.tan_right == b.tan_right
        && a.tan_up == b.tan_up && a.tan_down == b.tan_down && all(a.rect == b.rect);
}

@compute @workgroup_size(8, 8, 1)
fn fsr2_input(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    let vi = view_of(gid.xy);
    let v = params.views[vi];
    let prev = params.prev_views[vi];
    let rec = unpack_hit(textureLoad(in_pos, px, 0), textureLoad(in_info, px, 0));
    var depth = 0.0;
    var motion = vec2<f32>(0.0);
    var reactive = 0.0;
    var edit = 0.0;
    let still = same_view(v, prev);
    var liquid_surf = false;
    var p_surf = vec3<f32>(0.0);
    if ((params.lighting2 & LIGHTING2_LIQUID) != 0u) {
        let lrec = unpack_liquid_rec(liquid_rec_in[gid.y * params.size.x + gid.x]);
        if (lrec.present && (!lrec.submerged || lrec.t_s > 0.0)) {
            liquid_surf = true;
            let ray = pixel_ray(gid.xy);
            p_surf = ray.o + ray.d * lrec.t_s;
            if (lrec.submerged && !lrec.tir) {
                // Non-TIR Snell's window (ADR-0146): reproject by virtual refracted hit depth
                // (`lrec.t_s + 1.333 * t_air` along the primary ray) on hits, or ray infinity
                // on sky misses, eliminating pan smear on above-water cliffs seen from underwater.
                if (rec.found) {
                    let t_virt = lrec.t_s + 1.333 * max(rec.t - lrec.t_s, 0.0);
                    let p_virt = ray.o + ray.d * t_virt;
                    let z = dot(p_virt - v.origin, v.fwd);
                    depth = in_tuning.near / max(z, 1e-6);
                    if (!still) {
                        let q = reproject_centered(prev, v.jitter, p_virt);
                        motion = select(
                            (q - (vec2<f32>(px) + 0.5)) / vec2<f32>(params.size),
                            OFF_SCREEN,
                            q.x < 0.0,
                        );
                    }
                } else {
                    depth = 0.0;
                    if (!still) {
                        let q = reproject_centered(prev, v.jitter, prev.origin + ray.d);
                        motion = select(
                            (q - (vec2<f32>(px) + 0.5)) / vec2<f32>(params.size),
                            OFF_SCREEN,
                            q.x < 0.0,
                        );
                    }
                }
            } else {
                let z = dot(p_surf - v.origin, v.fwd);
                depth = in_tuning.near / max(z, 1e-6);
                if (!still) {
                    let q = reproject_centered(prev, v.jitter, p_surf);
                    motion = select(
                        (q - (vec2<f32>(px) + 0.5)) / vec2<f32>(params.size),
                        OFF_SCREEN,
                        q.x < 0.0,
                    );
                }
            }
            let liq_react = select(LIQUID_REACTIVE, SUBMERGED_LIQUID_REACTIVE, lrec.submerged);
            reactive = max(reactive, min(1.0, liq_react * in_tuning.reactive_translucent));
        }
    }
    if (!liquid_surf) {
        if (rec.found) {
            let z = dot(rec.p - v.origin, v.fwd);
            depth = in_tuning.near / max(z, 1e-6);
            let wind_on = rec.subvoxel != 0u && sv_wind.wind_params.z > 0.0;
            if (!still || entity_moved(rec) || wind_on) {
                var p_prev = prev_world(rec);
                if (wind_on) {
                    var delta = vec2<f32>(0.0);
                    var react_scale = 2.5;
                    var react_cap = 0.40;
                    if (rec.subvoxel < 12u) {
                        let h_est = sv_est_height_vox(rec.subvoxel);
                        let d_cur = sv_wind_disp(rec.p.xy, h_est, sv_wind.wind_time.y);
                        let d_prev = sv_wind_disp(rec.p.xy, h_est, sv_wind.wind_time.z);
                        delta = d_cur - d_prev;
                    } else if (rec.subvoxel <= 13u) {
                        let dist_m = rec.t * params.voxel_size;
                        let r_fol = sv_wind.taper.w;
                        let r_max = sv_wind.cam_radius.w;
                        let fade = select(
                            clamp((r_max - dist_m) / max(r_max - r_fol, 1.0), 0.0, 1.0),
                            1.0,
                            dist_m <= r_fol,
                        );
                        let d_cur = sv_crown_bough_disp(rec.p, sv_wind.wind_time.y) * fade;
                        let d_prev = sv_crown_bough_disp(rec.p, sv_wind.wind_time.z) * fade;
                        delta = d_cur - d_prev;
                        react_scale = 2.2;
                        react_cap = 0.35;
                    } else {
                        let drop_est = select(2.8, 5.2, rec.subvoxel == 15u);
                        let d_cur = sv_vine_disp(rec.p, drop_est, sv_wind.wind_time.y);
                        let d_prev = sv_vine_disp(rec.p, drop_est, sv_wind.wind_time.z);
                        delta = d_cur - d_prev;
                        react_cap = 0.45;
                    }
                    p_prev = vec3<f32>(p_prev.x - delta.x, p_prev.y - delta.y, p_prev.z);
                    reactive = max(reactive, min(react_cap, length(delta) * react_scale));
                }
                let q = reproject_centered(prev, v.jitter, p_prev);
                motion = select((q - (vec2<f32>(px) + 0.5)) / vec2<f32>(params.size), OFF_SCREEN, q.x < 0.0);
            }
        } else if (!still) {
            let d = pixel_ray(gid.xy).d;
            let q = reproject_centered(prev, v.jitter, prev.origin + d);
            motion = select((q - (vec2<f32>(px) + 0.5)) / vec2<f32>(params.size), OFF_SCREEN, q.x < 0.0);
        }
    }
    // Check edit boxes in uniform control flow (not inside the divergent `liquid_surf` branches)
    // so llvmpipe keeps `edits.boxes[2u * i]`'s descriptor uniform across shoreline workgroups.
    if (edits.count > 0u) {
        for (var i = 0u; i < edits.count; i++) {
            let lo = vec3<f32>(edits.boxes[2u * i].xyz - 1);
            let hi = vec3<f32>(edits.boxes[2u * i + 1u].xyz + 2);
            if ((liquid_surf && all(p_surf >= lo) && all(p_surf <= hi))
                || (rec.found && all(rec.p >= lo) && all(rec.p <= hi))) {
                reactive = 1.0;
                edit = 1.0;
                break;
            }
        }
    }
    if (rec.translucent) {
        let layer = textureLoad(in_layer, px, 0);
        reactive = max(reactive, min(1.0, (1.0 - layer.w) * in_tuning.reactive_translucent));
    }
    if (clouds_bsm_active() && clouds.bsm_prev_origin.w > 0.5 && (rec.found || liquid_surf)) {
        let p_hit = select(rec.p, p_surf, liquid_surf);
        let p_cur_m = cloud_world_m_from_voxel(p_hit, params.voxel_size, clouds.bsm_right.w);
        let p_prev_m = cloud_world_m_from_voxel(p_hit, params.voxel_size, clouds.bsm_prev_right.w);
        let t_cur = cloud_bsm_transmittance(cloud_bsm_in, p_cur_m);
        let t_prev = cloud_bsm_transmittance_prev(cloud_bsm_prev_in, p_prev_m);
        let shadow_edge = smoothstep(0.04, 0.25, abs(t_cur - t_prev));
        reactive = max(reactive, shadow_edge * 0.85);
    }
    if ((weather.info.x & WEATHER_FLAG_FLASH) != 0u) {
        let flash_delta = abs(weather.precip_params.y - weather.flash.w);
        if (flash_delta > 0.01) {
            var open_f = 1.0;
            if (liquid_surf) {
                open_f = weather_fall_sample(p_surf, vec3<f32>(0.0, 0.0, 1.0)).x;
            } else if (rec.found) {
                open_f = weather_fall_sample(rec.p, rec.n).x;
            }
            if (open_f > 0.1) {
                let w_flash = smoothstep(0.01, 0.15, flash_delta) * open_f;
                reactive = max(reactive, clamp(w_flash, 0.0, 1.0));
            }
        }
    }
    textureStore(depth_out, px, vec4<f32>(depth, 0.0, 0.0, 0.0));
    textureStore(motion_out, px, vec4<f32>(motion, 0.0, 0.0));
    textureStore(reactive_out, px, vec4<f32>(reactive, 0.0, edit, 0.0));
}
