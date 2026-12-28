// Tier 3 GPU micro-rubble ballistic simulation, mirror.wgsl bitmask collision, floor sleeping
// and dirty-edit AABB wake-up (`ADR-0138`, `Plan 0196` Phase 1).
//
// Composed after `common.wgsl`, `mirror.wgsl` and `lod_origin_camera.wgsl`.
//
// Bindings, group 0: world mirror (`params`, `brick_pool0..3`, `chunk_records`, `chunk_table`).
// Bindings, group 2 (pass's own):
//   0  uniform  rubble   RubbleStepUniform (dt, gravity, drag, ring counts, wake AABBs)
//   1  storage  chips    read_write array<Chip> (64 B per chip LRU ring)

struct Chip {
    pos: vec3<f32>,
    half: f32,
    vel: vec3<f32>,
    flags: u32,
    rot_q: vec4<f32>,
    ang_vel: vec3<f32>,
    mat_and_age: u32,
};

struct RubbleStepUniform {
    // [dt_s, gravity_voxels_s2, air_drag_per_s, voxel_size_m]
    sim: vec4<f32>,
    // [capacity, populated, _pad0, _pad1]
    ring: vec4<u32>,
    // [wake_count, frame, wake_all, _pad]
    wake_meta: vec4<u32>,
    // Up to RUBBLE_MAX_WAKE_BOXES pairs of [min, max] world voxel coordinates.
    wake_boxes: array<vec4<i32>, 32>,
};

@group(2) @binding(0) var<uniform> rubble: RubbleStepUniform;
@group(2) @binding(1) var<storage, read_write> chips: array<Chip>;

const RUBBLE_RESTITUTION_THRESH: f32 = 2.5;
const RUBBLE_SLEEP_LIN_THRESH2: f32 = 0.64; // (0.8 vox/s)^2
const RUBBLE_SLEEP_ANG_THRESH2: f32 = 2.25; // (1.5 rad/s)^2
const RUBBLE_SLEEP_FRAMES: u32 = 8u;

fn quat_mul(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    );
}

fn quat_rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

fn quat_from_to(from_dir: vec3<f32>, to_dir: vec3<f32>) -> vec4<f32> {
    let c = cross(from_dir, to_dir);
    let d = dot(from_dir, to_dir);
    if (d < -0.999) {
        let ortho = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(from_dir.x) > 0.9);
        return vec4<f32>(normalize(cross(from_dir, ortho)), 0.0);
    }
    return normalize(vec4<f32>(c, 1.0 + d));
}

// Gently aligns the nearest local cube face axis toward the floor normal `n` so resting bricks
// settle flat on their faces while preserving their scatter yaw.
fn align_cube_to_normal(q: vec4<f32>, n: vec3<f32>, blend: f32) -> vec4<f32> {
    let ax = quat_rotate(q, vec3<f32>(1.0, 0.0, 0.0));
    let ay = quat_rotate(q, vec3<f32>(0.0, 1.0, 0.0));
    let az = quat_rotate(q, vec3<f32>(0.0, 0.0, 1.0));
    let dx = dot(ax, n);
    let dy = dot(ay, n);
    let dz = dot(az, n);
    var best = select(-ax, ax, dx >= 0.0);
    var best_d = abs(dx);
    if (abs(dy) > best_d) {
        best = select(-ay, ay, dy >= 0.0);
        best_d = abs(dy);
    }
    if (abs(dz) > best_d) {
        best = select(-az, az, dz >= 0.0);
    }
    let dq = quat_from_to(best, n);
    let aligned = normalize(quat_mul(dq, q));
    let s = select(aligned, -aligned, dot(q, aligned) < 0.0);
    return normalize(mix(q, s, blend));
}

fn in_mirror_window(pos: vec3<f32>) -> bool {
    let v = vec3<i32>(floor(pos));
    let chunk = floor_div(v, 64);
    let rel = chunk - params.window_min;
    return all(rel >= vec3<i32>(0)) && all(rel < params.window_size);
}

fn chip_woken_by_edits(pos: vec3<f32>, half: f32) -> bool {
    if (rubble.wake_meta.z != 0u) {
        return true;
    }
    let count = min(rubble.wake_meta.x, RUBBLE_MAX_WAKE_BOXES);
    let pad = vec3<f32>(half + 0.25);
    for (var i = 0u; i < count; i++) {
        let lo = vec3<f32>(rubble.wake_boxes[2u * i].xyz) - pad;
        let hi = vec3<f32>(rubble.wake_boxes[2u * i + 1u].xyz) + vec3<f32>(1.0) + pad;
        if (all(pos >= lo) && all(pos <= hi)) {
            return true;
        }
    }
    return false;
}

@compute @workgroup_size(64, 1, 1)
fn rubble_step(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if (idx >= rubble.ring.y || idx >= rubble.ring.x) {
        return;
    }
    var chip = chips[idx];
    if ((chip.flags & CHIP_ALIVE) == 0u) {
        return;
    }

    // Clear chips that have scrolled outside the active mirror window instead of reading
    // wrapped toroidal chunks.
    if (!in_mirror_window(chip.pos)) {
        chip.flags = 0u;
        chips[idx] = chip;
        return;
    }

    // Sleeping chips perform zero brick-mask reads unless an edit AABB touches them.
    if ((chip.flags & CHIP_SLEEPING) != 0u) {
        if (!chip_woken_by_edits(chip.pos, chip.half)) {
            return;
        }
        chip.flags = chip.flags & ~(CHIP_SLEEPING | 0xFF000000u);
    }

    let dt = rubble.sim.x;
    if (dt <= 0.0) {
        chips[idx] = chip;
        return;
    }

    let gravity = rubble.sim.y;
    let air_drag = rubble.sim.z;
    let h = chip.half;
    let restitution = f32((chip.flags >> 8u) & 0xFFu) * (1.0 / 256.0);
    let friction = f32((chip.flags >> 16u) & 0xFFu) * (1.0 / 256.0);

    var pos = chip.pos;
    var vel = chip.vel;
    var rot_q = chip.rot_q;
    var ang_vel = chip.ang_vel;

    let step_dist = length(vel) * dt + 0.5 * gravity * dt * dt;
    let n_sub = clamp(u32(ceil(step_dist / max(h * 0.5, 0.125))), 1u, 4u);
    let sub_dt = dt / f32(n_sub);

    var supported = false;
    var support_n = vec3<f32>(0.0, 0.0, 1.0);

    for (var s = 0u; s < n_sub; s++) {
        let prev_pos = pos;
        vel.z -= gravity * sub_dt;
        vel *= max(0.0, 1.0 - air_drag * sub_dt);
        pos += vel * sub_dt;

        // Deepest-first closest-point resolution against overlapping solid voxels in
        // [floor(pos - h) .. floor(pos + h)] avoids seam snags and guarantees 0 penetration.
        var hit_any = false;
        var hit_n = vec3<f32>(0.0, 0.0, 1.0);
        var hit_v = vec3<i32>(0);
        for (var iter = 0u; iter < 3u; iter++) {
            let lo = vec3<i32>(floor(pos - vec3<f32>(h)));
            let hi = vec3<i32>(floor(pos + vec3<f32>(h) - vec3<f32>(1e-5)));
            var best_d2 = h * h;
            var best_found = false;
            var best_v = vec3<i32>(0);
            var best_diff = vec3<f32>(0.0);

            for (var vz = lo.z; vz <= hi.z; vz++) {
                for (var vy = lo.y; vy <= hi.y; vy++) {
                    for (var vx = lo.x; vx <= hi.x; vx++) {
                        let v = vec3<i32>(vx, vy, vz);
                        if (!mirror_solid_at(v)) {
                            continue;
                        }
                        let vmin = vec3<f32>(v);
                        let q = clamp(pos, vmin, vmin + vec3<f32>(1.0));
                        let diff = pos - q;
                        let d2 = dot(diff, diff);
                        if (d2 < best_d2) {
                            best_d2 = d2;
                            best_found = true;
                            best_v = v;
                            best_diff = diff;
                        }
                    }
                }
            }

            if (!best_found) {
                break;
            }

            var n_push: vec3<f32>;
            var pen: f32;
            if (best_d2 > 1e-10) {
                let d = sqrt(best_d2);
                n_push = best_diff / d;
                pen = h - d;
            } else {
                let back = prev_pos - pos;
                let bl = dot(back, back);
                n_push = select(vec3<f32>(0.0, 0.0, 1.0), back * inverseSqrt(bl), bl > 1e-10);
                pen = h + 0.55;
            }
            pos += n_push * pen;
            if (n_push.z > 0.999) {
                pos.z = max(pos.z, f32(best_v.z + 1) + h);
            }
            if (!hit_any) {
                hit_any = true;
                hit_n = n_push;
                hit_v = best_v;
            }
        }

        if (hit_any) {
            // Derive bounce normal from mirror.wgsl's 3x3x3 occupancy-mask gradient when it
            // agrees with the depenetration hemisphere (falls back cleanly on 1-voxel bridges).
            let grad_n = gradient27_lookup(hit_v, hit_n);
            let n = select(hit_n, grad_n, dot(grad_n, hit_n) > 0.25);

            let vn = dot(vel, n);
            if (vn < 0.0) {
                let eff_e = select(0.0, restitution, -vn >= RUBBLE_RESTITUTION_THRESH);
                let jn = -(1.0 + eff_e) * vn;
                vel += n * jn;

                let vt = vel - n * dot(vel, n);
                let vt_len = length(vt);
                let jt_max = friction * jn;
                if (vt_len > 1e-5) {
                    vel -= (vt / vt_len) * min(vt_len, jt_max);
                } else {
                    vel -= vt;
                }

                // Tumble/rolling coupling damped by surface friction.
                let roll_w = cross(n, vt) / max(h, 0.1);
                ang_vel = mix(ang_vel, roll_w, 0.35) * max(0.0, 1.0 - friction * 0.55);
            }

            if (n.z > 0.5) {
                supported = true;
                support_n = n;
            }
        }

        // Integrate orientation quaternion and gentle angular damping.
        let w_len = length(ang_vel);
        if (w_len > 1e-4) {
            let half_angle = 0.5 * w_len * sub_dt;
            let axis = ang_vel / w_len;
            let dq = vec4<f32>(axis * sin(half_angle), cos(half_angle));
            rot_q = normalize(quat_mul(dq, rot_q));
        }
        ang_vel *= max(0.0, 1.0 - 0.6 * sub_dt);
        if (supported && abs(vel.z) < 4.0) {
            rot_q = align_cube_to_normal(rot_q, support_n, min(1.0, 10.0 * sub_dt));
        }
    }

    // Confirm support even when resting without velocity-driven collision this substep.
    if (!supported) {
        let under = vec3<i32>(floor(pos - vec3<f32>(0.0, 0.0, h + 0.05)));
        supported = mirror_solid_at(under);
    }

    // Saturating frame age in high 16 bits of mat_and_age.
    let mat_id = chip.mat_and_age & 0xFFFFu;
    let age = min((chip.mat_and_age >> 16u) + 1u, 0xFFFFu);
    chip.mat_and_age = mat_id | (age << 16u);

    var sleep_count = (chip.flags >> 24u) & 0xFFu;
    let lin2 = dot(vel, vel);
    let ang2 = dot(ang_vel, ang_vel);
    if (supported && lin2 < RUBBLE_SLEEP_LIN_THRESH2 && ang2 < RUBBLE_SLEEP_ANG_THRESH2) {
        vel *= 0.5;
        ang_vel *= 0.5;
        sleep_count = min(sleep_count + 1u, 255u);
        if (sleep_count >= RUBBLE_SLEEP_FRAMES) {
            vel = vec3<f32>(0.0);
            ang_vel = vec3<f32>(0.0);
            chip.flags = (chip.flags & 0x00FFFFFFu) | CHIP_SLEEPING | (sleep_count << 24u);
        } else {
            chip.flags = (chip.flags & 0x00FFFFFFu) | (sleep_count << 24u);
        }
    } else {
        chip.flags = chip.flags & 0x00FFFFFFu;
    }

    if (!in_mirror_window(pos)) {
        chip.flags = 0u;
    }
    chip.pos = pos;
    chip.vel = vel;
    chip.rot_q = rot_q;
    chip.ang_vel = ang_vel;
    chips[idx] = chip;
}
