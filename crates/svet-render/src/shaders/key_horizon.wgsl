// Column-map horizon tangent helpers for ambient sky occlusion (`pair.wgsl` and `shade.wgsl`).
// Direct sun horizon walks were retired in Plan 0156 Phase 3 (ADR-0122).

const SEED_LIFT: f32 = f32(COLUMN_CELL) + 0.5;
const COLUMN_KEY_STEPS: u32 = 12u;
const COLUMN_KEY_D0: f32 = 4.0;
const COLUMN_KEY_D1: f32 = 512.0;
const COLUMN_KEY_REFINE: u32 = 8u;
const COLUMN_MIPS: u32 = 6u;

fn column_cell_height(c: vec2<i32>) -> f32 {
    let x = c * COLUMN_CELL;
    let lo = params.window_min.xy * 64;
    let hi = (params.window_min.xy + params.window_size.xy) * 64;
    if (any(x < lo) || any(x >= hi)) {
        return 3.0e38;
    }
    let k = vec2<i32>(x.x >> 6u, x.y >> 6u);
    let tile = wrap_rel2(k - params.window_min.xy, window_min_mod().xy, params.window_size.xy);
    let top = textureLoad(column_map, tile * COLUMN_CELLS + (x - k * 64) / COLUMN_CELL, 0).x;
    return column_height(top);
}

fn column_cell_entry(q: vec2<f32>, u: vec2<f32>, c: vec2<i32>) -> f32 {
    let lo = vec2<f32>(c * COLUMN_CELL);
    let near = select(lo + f32(COLUMN_CELL), lo, u > vec2<f32>(0.0));
    let t = select(vec2<f32>(-3.0e38), (near - q) / u, abs(u) > vec2<f32>(1.0e-6));
    return max(t.x, t.y);
}

fn column_key_ratio() -> f32 {
    return pow(COLUMN_KEY_D1 / COLUMN_KEY_D0, 1.0 / f32(COLUMN_KEY_STEPS - 1u));
}

// Horizon tangent over the near column map from `q` along horizontal unit `u` (`pair.wgsl`
// ambient sky occlusion).
fn column_horizon_tan(q: vec3<f32>, u: vec2<f32>, skip_out: bool) -> f32 {
    var tan_h = -3.0e38;
    let ratio = column_key_ratio();
    var d = COLUMN_KEY_D0;
    var d_prev = f32(COLUMN_CELL);
    var best = -3.0e38;
    var seg = vec2<f32>(0.0, -1.0);
    for (var k = 0u; k < COLUMN_KEY_STEPS; k++) {
        let c = vec2<i32>(floor((q.xy + u * d) / f32(COLUMN_CELL)));
        let h = column_cell_height(c);
        if (h > 1.0e38) {
            if (!skip_out) {
                break;
            }
        } else {
            let entry = column_cell_entry(q.xy, u, c);
            let t = max(entry, 0.5);
            tan_h = max(tan_h, (h - q.z) / t);
            let score = (h - q.z) / d_prev;
            if (score > best) {
                best = score;
                seg = vec2<f32>(d_prev, d);
            }
        }
        d_prev = d;
        d *= ratio;
    }
    if (seg.y > seg.x) {
        var c = vec2<i32>(floor((q.xy + u * seg.x) / f32(COLUMN_CELL)));
        let s = vec2<i32>(sign(u));
        for (var i = 0u; i < COLUMN_KEY_REFINE; i++) {
            let t = column_cell_entry(q.xy, u, c);
            if (t >= seg.y) {
                break;
            }
            let h = column_cell_height(c);
            if (h > 1.0e38) {
                break;
            }
            if (t > 0.5) {
                tan_h = max(tan_h, (h - q.z) / t);
            }
            let far = vec2<f32>(c * COLUMN_CELL) + select(vec2<f32>(0.0), vec2<f32>(f32(COLUMN_CELL)), u > vec2<f32>(0.0));
            let tx = select(vec2<f32>(3.0e38), (far - q.xy) / u, abs(u) > vec2<f32>(1.0e-6));
            c += select(vec2<i32>(0, s.y), vec2<i32>(s.x, 0), tx.x <= tx.y);
        }
    }
    return tan_h;
}

// Whether point `q` lies under its own near map cell's top.
fn under_own_column(q: vec3<f32>) -> bool {
    let own = column_cell_height(vec2<i32>(floor(q.xy / f32(COLUMN_CELL))));
    return own < 1.0e38 && own > q.z;
}
