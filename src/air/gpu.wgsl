// The air step on the GPU, on the air grid (see `air::gpu`): the same work
// as `flow` (each function here is named after its counterpart there, and
// does as it does), between the gathering of the world's gas into the air
// grid and its handing back, which stay on the CPU.
//
// The constants (GAMMA, P_MIN, the F_ flags...) are put in front of this
// from the Rust ones.
//
// Buffers: F, the pressure solve's (its grids' equations, written here,
// and its answer); AG, its coarse-cell maps (written here); B, the air
// grid's values (floats); U, its flags and tile masks; C, counters.

struct A {
    // The air grid; tiles a row (of CT cells); wrapped edges; a void
    // outside; gas heat; cells, x-faces, y-faces; even cells a row; the
    // settling's pass (k); its tiles (of 32 cells) a row and a column.
    w: u32, h: u32, tw: u32, wrap: u32, void_: u32, heat: u32, n: u32, nx: u32,
    ny: u32, he0: u32, k: u32, stw: u32, sth: u32,
    // Where in B: the cells' gas, pressure, temperature, oxygen, smoke,
    // open share, gravity, fans (2 each); the faces' open shares and
    // flows; the flows carried and their give; the faces' [H, k, P̄, a]
    // and [A, Q, P̄, a]; the shares (two, alternating); the balances;
    // the limits; what each cell is left with.
    g: u32, p: u32, tg: u32, o2: u32, soot: u32, phi: u32, grav: u32, fan: u32,
    ax: u32, ay: u32, fu: u32, fv: u32, nfu: u32, nfv: u32, bu: u32, bv: u32,
    qpx: u32, qpy: u32, qfx: u32, qfy: u32, sh0: u32, sh1: u32, bal: u32, lam: u32,
    outp: u32,
    // Where in U: the cells' flags (bytes), the tiles' (1: awake, 2: in
    // the spans worked on), the settling's tiles moved (two), the coarse
    // cells' groups.
    cf: u32, tiles: u32, mv0: u32, mv1: u32, grp: u32,
    // Where in F: the finest grid's couplings, rest, mass, right-hand
    // side, first guess, the answer's change; wrapped edges' couplings.
    ce0: u32, cs0: u32, rest0: u32, mass0: u32, b0: u32, xg: u32, dx: u32, sxo: u32,
    syo: u32,
    dt: f32, damp: f32, porous: f32, fan_acc: f32, fan_speed: f32, vmax: f32, a0: f32,
    kd: f32, o2_amb: f32, stol: f32,
    // Coarsening: a grid and the next coarser.
    fw: u32, fh: u32, fhe: u32, fce: u32, fcs: u32, frest: u32, fmass: u32, fagg: u32,
    cw: u32, ch: u32, che: u32, cce: u32, ccs: u32, crest: u32, cmass: u32,
};

@group(0) @binding(0) var<uniform> a: A;
@group(0) @binding(1) var<storage, read_write> F: array<f32>;
@group(0) @binding(2) var<storage, read_write> AG: array<u32>;
@group(0) @binding(3) var<storage, read_write> B: array<f32>;
@group(0) @binding(4) var<storage, read_write> U: array<u32>;
@group(0) @binding(5) var<storage, read_write> C: array<atomic<u32>>;

const NO_CELL: u32 = 0xffffffffu;
const OWN: u32 = 0xfffffffeu;
// Sides that aren't cells.
const OUT: i32 = -1;
const WALL: i32 = -2;

// ---- The grid ----

fn cfl(i: u32) -> u32 {
    return (U[a.cf + (i >> 2u)] >> ((i & 3u) * 8u)) & 0xffu;
}
fn flows(i: u32) -> bool {
    return (cfl(i) & (F_OPEN | F_SEALED)) == F_OPEN;
}
fn tile_of(i: u32) -> u32 {
    let y = i / a.w;
    let x = i - y * a.w;
    return (y / CT) * a.tw + x / CT;
}
fn awake(i: u32) -> bool {
    return (U[a.tiles + tile_of(i)] & 1u) != 0u;
}
// In the spans worked on (awake, or asleep beside it).
fn inspan(i: u32) -> bool {
    return (U[a.tiles + tile_of(i)] & 2u) != 0u;
}
fn wrapped() -> bool {
    return a.wrap != 0u;
}
fn edge() -> i32 {
    return select(WALL, OUT, a.void_ != 0u);
}
fn xf(x: u32, y: u32) -> u32 {
    return y * (a.w + 1u) + x;
}
fn yf(x: u32, y: u32) -> u32 {
    return y * a.w + x;
}
fn xsides(x: u32, y: u32) -> vec2<i32> {
    let row = y * a.w;
    var l = edge();
    if (x > 0u) { l = i32(row + x - 1u); } else if (wrapped()) { l = i32(row + a.w - 1u); }
    var r = edge();
    if (x < a.w) { r = i32(row + x); } else if (wrapped()) { r = i32(row); }
    return vec2<i32>(l, r);
}
fn ysides(x: u32, y: u32) -> vec2<i32> {
    var u = edge();
    if (y > 0u) { u = i32((y - 1u) * a.w + x); } else if (wrapped()) { u = i32((a.h - 1u) * a.w + x); }
    var d = edge();
    if (y < a.h) { d = i32(y * a.w + x); } else if (wrapped()) { d = i32(x); }
    return vec2<i32>(u, d);
}
fn nxt(i: u32, dx: i32, dy: i32) -> i32 {
    let w = i32(a.w);
    let h = i32(a.h);
    let x = i32(i % a.w) + dx;
    let y = i32(i / a.w) + dy;
    if (x >= 0 && y >= 0 && x < w && y < h) { return y * w + x; }
    if (wrapped()) { return ((y % h + h) % h) * w + ((x % w + w) % w); }
    return edge();
}
fn ok(s: i32) -> bool {
    if (s >= 0) { return flows(u32(s)); }
    return s == OUT;
}
fn live(sa: i32, sb: i32) -> bool {
    let aw = (sa >= 0 && awake(u32(sa))) || (sb >= 0 && awake(u32(sb)));
    return ok(sa) && ok(sb) && aw && !(sa == OUT && sb == OUT);
}
fn alpha(along_x: bool, f: u32) -> f32 {
    return select(B[a.ay + f], B[a.ax + f], along_x);
}
fn qv(s: i32) -> vec4<f32> {
    if (s >= 0) {
        let i = u32(s);
        let g = B[a.g + i];
        return vec4<f32>(g, B[a.p + i], B[a.o2 + i] * g, B[a.soot + i] * g);
    }
    return vec4<f32>(1.0, 1.0, a.o2_amb, 0.0);
}
fn rho(sa: i32, sb: i32) -> f32 {
    return max(0.5 * (qv(sa).x + qv(sb).x), RHO_MIN);
}
fn temp(s: i32) -> f32 {
    if (s >= 0) { return B[a.tg + u32(s)]; }
    return 1.0;
}
fn pv(s: i32) -> f32 {
    if (s >= 0) { return B[a.p + u32(s)]; }
    return 1.0;
}
fn qp(along_x: bool, f: u32) -> vec4<f32> {
    let o = select(a.qpy, a.qpx, along_x) + 4u * f;
    return vec4<f32>(B[o], B[o + 1u], B[o + 2u], B[o + 3u]);
}
fn qf(along_x: bool, f: u32) -> vec4<f32> {
    let o = select(a.qfy, a.qfx, along_x) + 4u * f;
    return vec4<f32>(B[o], B[o + 1u], B[o + 2u], B[o + 3u]);
}
fn put4(o: u32, v: vec4<f32>) {
    B[o] = v.x;
    B[o + 1u] = v.y;
    B[o + 2u] = v.z;
    B[o + 3u] = v.w;
}

// A cell's four faces: is it an x-face, which, the sides across it, and
// +1 if flow along the axis leaves the cell through it.
struct Face { is_x: bool, f: u32, sa: i32, sb: i32, o: f32 };
fn face_of(x: u32, y: u32, d: u32) -> Face {
    let xr = select(x + 1u, 0u, wrapped() && x + 1u == a.w);
    let yb = select(y + 1u, 0u, wrapped() && y + 1u == a.h);
    switch d {
        case 0u: {
            let s = xsides(x, y);
            return Face(true, xf(x, y), s.x, s.y, -1.0);
        }
        case 1u: {
            let s = xsides(xr, y);
            return Face(true, xf(xr, y), s.x, s.y, 1.0);
        }
        case 2u: {
            let s = ysides(x, y);
            return Face(false, yf(x, y), s.x, s.y, -1.0);
        }
        default: {
            let s = ysides(x, yb);
            return Face(false, yf(x, yb), s.x, s.y, 1.0);
        }
    }
}

// Where cell (x, y) is in the solve's layout (each row its even cells,
// then its odd).
fn sx(x: u32, he: u32) -> u32 {
    return select(he + (x >> 1u), x >> 1u, (x & 1u) == 0u);
}

// One index for a 2D dispatch of 256-wide workgroups.
fn flat(g: vec3<u32>, nw: vec3<u32>) -> u32 {
    return g.y * nw.x * 256u + g.x;
}

// ---- The faces: carried along and pushed, and what they'll carry ----

fn van_leer(x: f32, y: f32) -> f32 {
    return select(0.0, 2.0 * x * y / (x + y), x * y > 0.0);
}

fn carried_heat(up: i32, dn: i32, c: f32, dx: i32, dy: i32) -> f32 {
    if (up < 0) { return 1.0; }
    let i = u32(up);
    let pu = B[a.p + i];
    if (c <= 1.0) {
        let back = nxt(i, -dx, -dy);
        let pb = select(pu, pv(back), ok(back));
        return pu + 0.5 * (1.0 - c) * van_leer(pu - pb, pv(dn) - pu);
    }
    var sum = 0.0;
    var len = 0.0;
    var left = c;
    var s = up;
    for (var n = 0u; n < 100000u; n++) {
        let take = select(min(left, 1.0), left, s == OUT);
        sum += take * pv(s);
        len += take;
        left -= take;
        if (left <= 0.0 || s < 0) { break; }
        let nx = nxt(u32(s), -dx, -dy);
        if (!ok(nx)) { break; }
        s = nx;
    }
    return sum / len;
}

fn fu_at(x: i32, y: i32) -> f32 {
    var xx = x;
    var yy = y;
    let w = i32(a.w);
    let h = i32(a.h);
    if (wrapped()) {
        xx = (x % w + w) % w;
        yy = (y % h + h) % h;
    } else {
        xx = clamp(x, 0, w);
        yy = clamp(y, 0, h - 1);
    }
    return B[a.fu + xf(u32(xx), u32(yy))];
}
fn fv_at(x: i32, y: i32) -> f32 {
    var xx = x;
    var yy = y;
    let w = i32(a.w);
    let h = i32(a.h);
    if (wrapped()) {
        xx = (x % w + w) % w;
        yy = (y % h + h) % h;
    } else {
        xx = clamp(x, 0, w - 1);
        yy = clamp(y, 0, h);
    }
    return B[a.fv + yf(u32(xx), u32(yy))];
}
fn sample_x(px: f32, py: f32) -> f32 {
    let fx = px;
    let fy = py - 0.5;
    let x0 = floor(fx);
    let y0 = floor(fy);
    let tx = fx - x0;
    let ty = fy - y0;
    let ix = i32(x0);
    let iy = i32(y0);
    let p0 = fu_at(ix, iy) * (1.0 - tx) + fu_at(ix + 1, iy) * tx;
    let p1 = fu_at(ix, iy + 1) * (1.0 - tx) + fu_at(ix + 1, iy + 1) * tx;
    return p0 * (1.0 - ty) + p1 * ty;
}
fn sample_y(px: f32, py: f32) -> f32 {
    let fx = px - 0.5;
    let fy = py;
    let x0 = floor(fx);
    let y0 = floor(fy);
    let tx = fx - x0;
    let ty = fy - y0;
    let ix = i32(x0);
    let iy = i32(y0);
    let p0 = fv_at(ix, iy) * (1.0 - tx) + fv_at(ix + 1, iy) * tx;
    let p1 = fv_at(ix, iy + 1) * (1.0 - tx) + fv_at(ix + 1, iy + 1) * tx;
    return p0 * (1.0 - ty) + p1 * ty;
}

fn trace(x: f32, y: f32, dx: f32, dy: f32) -> vec2<f32> {
    let l = max(abs(dx), abs(dy));
    if (l <= 0.5) { return vec2<f32>(x + dx, y + dy); }
    let n = ceil(l);
    let sx_ = dx / n;
    let sy_ = dy / n;
    var px = x;
    var py = y;
    let wf = f32(a.w);
    let hf = f32(a.h);
    for (var k = 0u; k < u32(n); k++) {
        let qx = px + sx_;
        let qy = py + sy_;
        var cx = qx;
        var cy = qy;
        if (wrapped()) {
            cx = qx - floor(qx / wf) * wf;
            cy = qy - floor(qy / hf) * hf;
            // (Rounding can land on the far edge itself.)
            if (cx >= wf) { cx = 0.0; }
            if (cy >= hf) { cy = 0.0; }
        }
        if (cx < 0.0 || cy < 0.0 || cx >= wf || cy >= hf) { break; }
        let i = min(u32(cy), a.h - 1u) * a.w + min(u32(cx), a.w - 1u);
        if (!flows(i)) { break; }
        px = qx;
        py = qy;
    }
    return vec2<f32>(px, py);
}

fn grav_at(sa: i32, sb: i32) -> vec2<f32> {
    var g = vec2<f32>(0.0);
    var n = 0.0;
    if (sa >= 0) {
        g += vec2<f32>(B[a.grav + 2u * u32(sa)], B[a.grav + 2u * u32(sa) + 1u]);
        n += 1.0;
    }
    if (sb >= 0) {
        g += vec2<f32>(B[a.grav + 2u * u32(sb)], B[a.grav + 2u * u32(sb) + 1u]);
        n += 1.0;
    }
    return select(vec2<f32>(0.0), g / n, n > 0.0);
}

// The forces on a face's flow: (the flow, its give β).
fn forces(sa: i32, sb: i32, u0: f32, along_x: bool) -> vec2<f32> {
    var u = u0 * a.damp;
    if (a.heat != 0u) {
        let gg = grav_at(sa, sb);
        let g = select(gg.y, gg.x, along_x);
        if (g != 0.0) {
            let t = 0.5 * (temp(sa) + temp(sb));
            u -= g * BUOYANCY * (t - 1.0) / max(t, 1e-3) * a.dt;
        }
    }
    var beta = 1.0;
    var fan = 0.0;
    var across = false;
    var turbine = false;
    for (var k = 0u; k < 2u; k++) {
        let s = select(sb, sa, k == 0u);
        if (s < 0) { continue; }
        let i = u32(s);
        let f = cfl(i);
        if ((f & F_POWDER) != 0u) { beta = min(beta, a.porous); }
        if ((f & F_FAN) != 0u) {
            let d = B[a.fan + 2u * i + select(1u, 0u, along_x)];
            if (d != 0.0) { fan += 0.5 * a.fan_acc * d; } else { across = true; }
        }
        if ((f & F_TURBINE) != 0u) { turbine = true; }
    }
    u *= beta;
    if (across) { u *= 0.5; }
    if (fan != 0.0) {
        let r = rho(sa, sb);
        let a_ = abs(fan) / r;
        let s = sign(fan);
        let kk = a_ * a.dt / a.fan_speed;
        u = s * (s * u + a_ * a.dt) / (1.0 + kk);
        beta /= 1.0 + kk;
    }
    if (turbine) {
        u *= 1.0 - TURBINE_DRAG;
        beta *= 1.0 - TURBINE_DRAG;
    }
    return vec2<f32>(clamp(u, -a.vmax, a.vmax), beta);
}

// Whether x-face (x, y) is worked on (a cell beside it in the spans), and
// y-face (x, y). (Wrapped round, the last face is the first's.)
fn xface_in(x: u32, y: u32) -> bool {
    if (x < a.w && inspan(y * a.w + x)) { return true; }
    if (x > 0u && inspan(y * a.w + x - 1u)) { return true; }
    return wrapped() && x == 0u && inspan(y * a.w + a.w - 1u);
}
fn yface_in(x: u32, y: u32) -> bool {
    if (y < a.h && inspan(y * a.w + x)) { return true; }
    if (y > 0u && inspan((y - 1u) * a.w + x)) { return true; }
    return wrapped() && y == 0u && inspan((a.h - 1u) * a.w + x);
}

// A face's flow carried along and pushed, its give, and [H, k, P̄, a]
// (`predict` and `prep_faces`). t: x-faces, then y-faces.
@compute @workgroup_size(256)
fn k_faces(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let t = flat(gid, nw);
    if (t >= a.nx + a.ny) { return; }
    let along_x = t < a.nx;
    var x: u32;
    var y: u32;
    var f: u32;
    if (along_x) {
        f = t;
        y = f / (a.w + 1u);
        x = f - y * (a.w + 1u);
        if (wrapped() && x == a.w) { x = 0u; }
        if (!xface_in(x, y)) { return; }
    } else {
        f = t - a.nx;
        y = f / a.w;
        x = f - y * a.w;
        if (wrapped() && y == a.h) { y = 0u; }
        if (!yface_in(x, y)) { return; }
    }
    let fe = select(yf(x, y), xf(x, y), along_x);
    let s = select(ysides(x, y), xsides(x, y), along_x);
    var un = 0.0;
    var beta = 0.0;
    var q = vec4<f32>(0.0);
    if (live(s.x, s.y) && alpha(along_x, fe) != 0.0) {
        var u = 0.0;
        var v = 0.0;
        var n = 0.0;
        var px: f32;
        var py: f32;
        if (along_x) {
            u = B[a.fu + fe];
            // The flow across, from the four y-faces about it.
            if (x > 0u) {
                v += B[a.fv + yf(x - 1u, y)] + B[a.fv + yf(x - 1u, y + 1u)];
                n += 2.0;
            } else if (wrapped()) {
                v += B[a.fv + yf(a.w - 1u, y)] + B[a.fv + yf(a.w - 1u, y + 1u)];
                n += 2.0;
            }
            if (x < a.w) {
                v += B[a.fv + yf(x, y)] + B[a.fv + yf(x, y + 1u)];
                n += 2.0;
            } else if (wrapped()) {
                v += B[a.fv + yf(0u, y)] + B[a.fv + yf(0u, y + 1u)];
                n += 2.0;
            }
            px = f32(x);
            py = f32(y) + 0.5;
        } else {
            v = B[a.fv + fe];
            // (Here u is the flow along the face, v across it.)
            if (y > 0u) {
                u += B[a.fu + xf(x, y - 1u)] + B[a.fu + xf(x + 1u, y - 1u)];
                n += 2.0;
            } else if (wrapped()) {
                u += B[a.fu + xf(x, a.h - 1u)] + B[a.fu + xf(x + 1u, a.h - 1u)];
                n += 2.0;
            }
            if (y < a.h) {
                u += B[a.fu + xf(x, y)] + B[a.fu + xf(x + 1u, y)];
                n += 2.0;
            } else if (wrapped()) {
                u += B[a.fu + xf(x, 0u)] + B[a.fu + xf(x + 1u, 0u)];
                n += 2.0;
            }
            px = f32(x) + 0.5;
            py = f32(y);
        }
        var own: f32;
        if (along_x) {
            v = select(0.0, v / n, n > 0.0);
            own = u;
        } else {
            u = select(0.0, u / n, n > 0.0);
            own = v;
        }
        var cn = own;
        if ((abs(u) + abs(v)) * a.dt >= 1e-3) {
            let pt = trace(px, py, -u * a.dt, -v * a.dt);
            cn = select(sample_y(pt.x, pt.y), sample_x(pt.x, pt.y), along_x);
        }
        let fb = forces(s.x, s.y, cn, along_x);
        un = fb.x;
        beta = fb.y;
        // What it will carry (`prep_faces`).
        let pb = max(0.5 * (qv(s.x).y + qv(s.y).y), P_MIN);
        var hf = 0.0;
        if (un != 0.0) {
            if (beta < 1.0) {
                hf = pb;
            } else {
                let dx = select(0, 1, along_x);
                let dy = select(1, 0, along_x);
                let cr = abs(un) * a.dt;
                if (un > 0.0) { hf = carried_heat(s.x, s.y, cr, dx, dy); } else { hf = carried_heat(s.y, s.x, cr, -dx, -dy); }
            }
        }
        let k = select(0.0, beta / rho(s.x, s.y), beta > 0.0);
        q = vec4<f32>(hf, k, pb, alpha(along_x, fe) * a.a0 * k * pb);
    }
    if (along_x) {
        B[a.nfu + f] = un;
        B[a.bu + f] = beta;
        put4(a.qpx + 4u * f, q);
    } else {
        B[a.nfv + f] = un;
        B[a.bv + f] = beta;
        put4(a.qpy + 4u * f, q);
    }
}

// ---- The pressure equations (`assemble`) ----

fn has_eq(j: u32) -> bool {
    return flows(j) && inspan(j);
}

@compute @workgroup_size(256)
fn k_assemble(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let i = flat(gid, nw);
    if (i >= a.n) { return; }
    let y = i / a.w;
    let x = i - y * a.w;
    let k = y * a.w + sx(x, a.he0);
    // Couplings across wrapped edges.
    if (x == 0u) {
        var s = 0.0;
        if (wrapped() && a.w > 1u && has_eq(y * a.w) && has_eq(y * a.w + a.w - 1u)) { s = qp(true, xf(0u, y)).w; }
        F[a.sxo + y] = s;
    }
    if (y == 0u) {
        var s = 0.0;
        if (wrapped() && a.h > 1u && has_eq(x) && has_eq((a.h - 1u) * a.w + x)) { s = qp(false, yf(x, 0u)).w; }
        F[a.syo + x] = s;
    }
    if (!inspan(i)) {
        F[a.ce0 + k] = 0.0;
        F[a.cs0 + k] = 0.0;
        F[a.rest0 + k] = -1.0;
        F[a.mass0 + k] = 0.0;
        F[a.b0 + k] = 0.0;
        F[a.xg + k] = 0.0;
        return;
    }
    F[a.ce0 + k] = select(0.0, qp(true, xf(x + 1u, y)).w, x + 1u < a.w);
    F[a.cs0 + k] = select(0.0, qp(false, yf(x, y + 1u)).w, y + 1u < a.h);
    let fl = flows(i);
    F[a.xg + k] = select(0.0, B[a.p + i] - 1.0, fl);
    if (!fl) {
        F[a.rest0 + k] = -1.0;
        F[a.mass0 + k] = 0.0;
        F[a.b0 + k] = 0.0;
        return;
    }
    let p = max(B[a.p + i], P_MIN);
    let phi = B[a.phi + i];
    var lag = 0.0;
    var flux = 0.0;
    var rs = phi;
    for (var d = 0u; d < 4u; d++) {
        let fc = face_of(x, y, d);
        let u = select(B[a.nfv + fc.f], B[a.nfu + fc.f], fc.is_x);
        let q = qp(fc.is_x, fc.f);
        let a_ = q.w;
        if (a_ == 0.0 && u == 0.0) { continue; }
        let other = select(fc.sa, fc.sb, fc.o > 0.0);
        var wr: bool;
        if (fc.is_x) {
            wr = (fc.o < 0.0 && x == 0u) || (fc.o > 0.0 && x + 1u == a.w);
        } else {
            wr = (fc.o < 0.0 && y == 0u) || (fc.o > 0.0 && y + 1u == a.h);
        }
        let other_eq = other >= 0 && has_eq(u32(other));
        if (wr && other >= 0 && !other_eq) { lag += a_ * (B[a.p + u32(other)] - 1.0); }
        if (wr || !other_eq) { rs += a_; }
        flux += fc.o * u * alpha(fc.is_x, fc.f) * (q.x + (GAMMA - 1.0) * q.z);
    }
    F[a.b0 + k] = phi * (p - 1.0) - a.dt * flux + lag;
    F[a.mass0 + k] = phi;
    F[a.rest0 + k] = rs;
}

// ---- The coarser grids (`airmg::aggregate`, `coarse_equations`) ----

fn fat(x: u32, y: u32) -> u32 {
    return y * a.fw + sx(x, a.fhe);
}
fn cat(x: u32, y: u32) -> u32 {
    return y * a.cw + sx(x, a.che);
}
// Fine cell q (0: top left, 1: top right, 2: bottom left, 3: bottom right)
// of coarse cell (cx, cy), if it has an equation (its layout index), or −1.
fn fcell(cx: u32, cy: u32, q: u32) -> i32 {
    let x = 2u * cx + (q & 1u);
    let y = 2u * cy + (q >> 1u);
    if (x < a.fw && y < a.fh) {
        let k = fat(x, y);
        if (F[a.frest + k] >= 0.0) { return i32(k); }
    }
    return -1;
}

// Each coarse cell's groups of its four (joined to each other): which are
// its own (the largest group: bits 0-3), and each one's group (4 bits
// each from bit 4; 15: none).
@compute @workgroup_size(256)
fn k_groups(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let ci = flat(gid, nw);
    if (ci >= a.cw * a.ch) { return; }
    let cy = ci / a.cw;
    let cx = ci - cy * a.cw;
    var c: array<i32, 4>;
    for (var q = 0u; q < 4u; q++) { c[q] = fcell(cx, cy, q); }
    var root = array<u32, 4>(0u, 1u, 2u, 3u);
    var pa = array<u32, 4>(0u, 2u, 0u, 1u);
    var pb = array<u32, 4>(1u, 3u, 2u, 3u);
    for (var e = 0u; e < 4u; e++) {
        let ka = c[pa[e]];
        if (ka < 0 || c[pb[e]] < 0) { continue; }
        let cpl = select(F[a.fcs + u32(ka)], F[a.fce + u32(ka)], e < 2u);
        if (cpl > 0.0) {
            var ra = pa[e];
            while (root[ra] != ra) { ra = root[ra]; }
            var rb = pb[e];
            while (root[rb] != rb) { rb = root[rb]; }
            if (ra != rb) { root[rb] = ra; }
        }
    }
    var id = array<u32, 4>(15u, 15u, 15u, 15u);
    var size = array<u32, 4>(0u, 0u, 0u, 0u);
    for (var q = 0u; q < 4u; q++) {
        if (c[q] >= 0) {
            var r = q;
            while (root[r] != r) { r = root[r]; }
            id[q] = r;
            size[r] += 1u;
        }
    }
    var best = 0u;
    for (var r = 1u; r < 4u; r++) {
        if (size[r] > size[best]) { best = r; }
    }
    var word = 0u;
    for (var q = 0u; q < 4u; q++) {
        if (id[q] == best && size[best] > 0u) { word |= 1u << q; }
        word |= id[q] << (4u + 4u * q);
    }
    U[a.grp + ci] = word;
}

fn own_of(cx: u32, cy: u32, x: u32, y: u32) -> bool {
    let q = (x & 1u) | ((y & 1u) << 1u);
    return (U[a.grp + cy * a.cw + cx] & (1u << q)) != 0u;
}

// Each fine cell's coarse cell: the one over it, or (walled off from that
// one's own) the one next door its whole group opens onto most.
@compute @workgroup_size(256)
fn k_agg(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let i = flat(gid, nw);
    if (i >= a.fw * a.fh) { return; }
    let y = i / a.fw;
    let x = i - y * a.fw;
    let k = fat(x, y);
    if (F[a.frest + k] < 0.0) {
        AG[a.fagg + k] = NO_CELL;
        return;
    }
    let cx = x / 2u;
    let cy = y / 2u;
    if (own_of(cx, cy, x, y)) {
        AG[a.fagg + k] = OWN;
        return;
    }
    let word = U[a.grp + cy * a.cw + cx];
    let me = (word >> (4u + 4u * ((x & 1u) | ((y & 1u) << 1u)))) & 15u;
    var best_s = 0.0;
    var best = NO_CELL;
    var dxs = array<i32, 4>(1, -1, 0, 0);
    var dys = array<i32, 4>(0, 0, 1, -1);
    for (var e = 0u; e < 4u; e++) {
        let dx = dxs[e];
        let dy = dys[e];
        let ncx = i32(cx) + dx;
        let ncy = i32(cy) + dy;
        if (ncx < 0 || ncy < 0 || ncx >= i32(a.cw) || ncy >= i32(a.ch)) { continue; }
        var sum = 0.0;
        var all = true;
        for (var q = 0u; q < 4u; q++) {
            if (((word >> (4u + 4u * q)) & 15u) != me) { continue; }
            let mx = 2u * cx + (q & 1u);
            let my = 2u * cy + (q >> 1u);
            let ox = i32(mx) + dx;
            let oy = i32(my) + dy;
            if (ox < 0 || oy < 0 || ox / 2 != ncx || oy / 2 != ncy) {
                all = false;
                break;
            }
            if (u32(ox) >= a.fw || u32(oy) >= a.fh) { continue; }
            let j = fat(u32(ox), u32(oy));
            if (F[a.frest + j] < 0.0 || !own_of(u32(ncx), u32(ncy), u32(ox), u32(oy))) { continue; }
            let mk = fat(mx, my);
            if (e == 0u) { sum += F[a.fce + mk]; } else if (e == 1u) { sum += F[a.fce + j]; } else if (e == 2u) { sum += F[a.fcs + mk]; } else { sum += F[a.fcs + j]; }
        }
        if (all && sum > best_s) {
            best_s = sum;
            best = (u32(ncy) << 16u) | u32(ncx);
        }
    }
    AG[a.fagg + k] = best;
}

// A fine cell's coarse cell (packed: y << 16 | x), or NO_CELL.
fn coarse_of(g: u32, x: u32, y: u32) -> u32 {
    if (g == NO_CELL) { return NO_CELL; }
    if (g == OWN) { return ((y / 2u) << 16u) | (x / 2u); }
    return g;
}

// Each coarse cell's equation: its cells' masses summed, their couplings
// (to other coarse cells, held cells and the outside) halved.
@compute @workgroup_size(256)
fn k_coarse_eq(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let ci = flat(gid, nw);
    if (ci >= a.cw * a.ch) { return; }
    let cy = ci / a.cw;
    let cx = ci - cy * a.cw;
    let me = (cy << 16u) | cx;
    var ce = 0.0;
    var cs = 0.0;
    var mass = 0.0;
    var held = 0.0;
    var any = false;
    let y0 = max(i32(2u * cy) - 1, 0);
    let y1 = min(2u * cy + 3u, a.fh);
    let x0 = max(i32(2u * cx) - 1, 0);
    let x1 = min(2u * cx + 3u, a.fw);
    for (var y = u32(y0); y < y1; y++) {
        for (var x = u32(x0); x < x1; x++) {
            let k = fat(x, y);
            if (F[a.frest + k] < 0.0) { continue; }
            if (coarse_of(AG[a.fagg + k], x, y) != me) { continue; }
            any = true;
            mass += F[a.fmass + k];
            held += 0.5 * max(F[a.frest + k] - F[a.fmass + k], 0.0);
            for (var e = 0u; e < 4u; e++) {
                var j: u32;
                var nx = x;
                var ny = y;
                var cpl: f32;
                if (e == 0u) {
                    if (x + 1u >= a.fw) { continue; }
                    nx = x + 1u;
                    j = fat(nx, ny);
                    cpl = F[a.fce + k];
                } else if (e == 1u) {
                    if (x == 0u) { continue; }
                    nx = x - 1u;
                    j = fat(nx, ny);
                    cpl = F[a.fce + j];
                } else if (e == 2u) {
                    if (y + 1u >= a.fh) { continue; }
                    ny = y + 1u;
                    j = fat(nx, ny);
                    cpl = F[a.fcs + k];
                } else {
                    if (y == 0u) { continue; }
                    ny = y - 1u;
                    j = fat(nx, ny);
                    cpl = F[a.fcs + j];
                }
                if (F[a.frest + j] < 0.0) { continue; }
                let o = coarse_of(AG[a.fagg + j], nx, ny);
                if (o == NO_CELL) {
                    held += 0.5 * cpl;
                    continue;
                }
                if (o == me) { continue; }
                let jx = o & 0xffffu;
                let jy = o >> 16u;
                if (jy == cy && jx == cx + 1u) {
                    ce += 0.5 * cpl;
                } else if (jx == cx && jy == cy + 1u) {
                    cs += 0.5 * cpl;
                } else if (!((jy == cy && jx + 1u == cx) || (jx == cx && jy + 1u == cy))) {
                    held += 0.5 * cpl;
                }
            }
        }
    }
    let l = cat(cx, cy);
    F[a.cce + l] = ce;
    F[a.ccs + l] = cs;
    F[a.cmass + l] = mass;
    F[a.crest + l] = select(-1.0, mass + held, any);
}

// ---- After the solve: the faces pushed, and what they carry ----

fn pat(s: i32) -> vec2<f32> {
    if (s >= 0) {
        let i = u32(s);
        let y = i / a.w;
        let k = y * a.w + sx(i - y * a.w, a.he0);
        return vec2<f32>(F[a.xg + k], F[a.dx + k]);
    }
    return vec2<f32>(0.0);
}
fn p_ok(v: vec2<f32>) -> bool {
    let p = 1.0 + v.x + v.y;
    return p >= P_MIN && p <= P_MAX;
}

// `correct` and `face_fluxes`.
@compute @workgroup_size(256)
fn k_correct(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let t = flat(gid, nw);
    if (t >= a.nx + a.ny) { return; }
    let along_x = t < a.nx;
    var x: u32;
    var y: u32;
    var f: u32;
    if (along_x) {
        f = t;
        y = f / (a.w + 1u);
        x = f - y * (a.w + 1u);
        if (wrapped() && x == a.w) { x = 0u; }
        if (!xface_in(x, y)) { return; }
    } else {
        f = t - a.nx;
        y = f / a.w;
        x = f - y * a.w;
        if (wrapped() && y == a.h) { y = 0u; }
        if (!yface_in(x, y)) { return; }
    }
    let fe = select(yf(x, y), xf(x, y), along_x);
    let s = select(ysides(x, y), xsides(x, y), along_x);
    let q = qp(along_x, fe);
    let us = select(B[a.nfv + fe], B[a.nfu + fe], along_x);
    var u = us;
    if (q.y != 0.0) {
        let pa = pat(s.x);
        let pb = pat(s.y);
        var dp: f32;
        if (p_ok(pa) && p_ok(pb)) {
            dp = (pb.x - pa.x) + (pb.y - pa.y);
        } else {
            dp = clamp(1.0 + pb.x + pb.y, P_MIN, P_MAX) - clamp(1.0 + pa.x + pa.y, P_MIN, P_MAX);
        }
        u = us - a.kd * q.y * dp;
    }
    var o = vec4<f32>(0.0);
    let al = alpha(along_x, fe);
    if (live(s.x, s.y) && al > 0.0) {
        let carried = al * (us * q.x + (u - us) * q.z);
        o = vec4<f32>(carried, carried + al * u * (GAMMA - 1.0) * q.z, q.z, q.w);
    }
    if (along_x) {
        B[a.fu + f] = u;
        put4(a.qfx + 4u * f, o);
    } else {
        B[a.fv + f] = u;
        put4(a.qfy + 4u * f, o);
    }
}

// ---- The gas's shares ----

fn shares(s: i32) -> vec3<f32> {
    if (s >= 0) {
        let i = u32(s);
        return vec3<f32>(B[a.g + i] / max(B[a.p + i], P_MIN), B[a.o2 + i], B[a.soot + i]);
    }
    return vec3<f32>(1.0, a.o2_amb, 0.0);
}

fn sample_shares(px: f32, py: f32, home: u32) -> vec3<f32> {
    let fx = px - 0.5;
    let fy = py - 0.5;
    let x0 = floor(fx);
    let y0 = floor(fy);
    let tx = fx - x0;
    let ty = fy - y0;
    let w = i32(a.w);
    let h = i32(a.h);
    var sum = vec3<f32>(0.0);
    var wt = 0.0;
    for (var c = 0u; c < 4u; c++) {
        let dx = i32(c & 1u);
        let dy = i32(c >> 1u);
        let k = select(1.0 - tx, tx, dx == 1) * select(1.0 - ty, ty, dy == 1);
        if (k <= 0.0) { continue; }
        var x = i32(x0) + dx;
        var y = i32(y0) + dy;
        if (wrapped()) {
            x = (x % w + w) % w;
            y = (y % h + h) % h;
        }
        var side: i32;
        if (x < 0 || y < 0 || x >= w || y >= h) {
            if (a.void_ == 0u) { continue; }
            side = OUT;
        } else {
            let i = u32(y * w + x);
            if (!flows(i)) { continue; }
            side = i32(i);
        }
        sum += k * shares(side);
        wt += k;
    }
    if (wt <= 1e-6) { return shares(i32(home)); }
    return sum / wt;
}

fn sh_get(o: u32, i: u32) -> vec3<f32> {
    return vec3<f32>(B[o + 3u * i], B[o + 3u * i + 1u], B[o + 3u * i + 2u]);
}
fn sh_put(o: u32, i: u32, v: vec3<f32>) {
    B[o + 3u * i] = v.x;
    B[o + 3u * i + 1u] = v.y;
    B[o + 3u * i + 2u] = v.z;
}

// Each flowing cell's shares as first guessed (`shares_after`, into sh0)
// and its gas balance (`settle_shares`): [what it keeps and what comes in
// from outside (gas, oxygen, smoke), its heat after plus what leaves it,
// what comes in from each neighbour (heat carried)].
@compute @workgroup_size(256)
fn k_balance(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let i = flat(gid, nw);
    if (i >= a.n) { return; }
    let bo = a.bal + 8u * i;
    B[bo + 3u] = 0.0;
    if (!inspan(i) || !flows(i)) { return; }
    let y = i / a.w;
    let x = i - y * a.w;
    // The guess: back along the flow.
    let u = clamp(0.5 * (B[a.fu + xf(x, y)] + B[a.fu + xf(x + 1u, y)]), -a.vmax, a.vmax);
    let v = clamp(0.5 * (B[a.fv + yf(x, y)] + B[a.fv + yf(x, y + 1u)]), -a.vmax, a.vmax);
    var guess: vec3<f32>;
    if ((abs(u) + abs(v)) * a.dt < 1e-3) {
        guess = shares(i32(i));
    } else {
        let pt = trace(f32(x) + 0.5, f32(y) + 0.5, -u * a.dt, -v * a.dt);
        guess = sample_shares(pt.x, pt.y, i);
    }
    sh_put(a.sh0, i, guess);
    // The heat after the step (`heat_after`).
    var q = 0.0;
    for (var d = 0u; d < 4u; d++) {
        let fc = face_of(x, y, d);
        q -= a.dt * fc.o * qf(fc.is_x, fc.f).y;
    }
    let phi = B[a.phi + i];
    let pn = max(B[a.p + i] + q / phi, P_MIN);
    let g = B[a.g + i];
    var kc = vec3<f32>(phi * g, phi * g * B[a.o2 + i], phi * g * B[a.soot + i]);
    var den = phi * pn;
    var wv = vec4<f32>(0.0);
    for (var d = 0u; d < 4u; d++) {
        let fc = face_of(x, y, d);
        let fl = fc.o * a.dt * qf(fc.is_x, fc.f).x;
        if (fl > 0.0) {
            den += fl;
        } else if (fl < 0.0) {
            let side = select(fc.sa, fc.sb, fc.o > 0.0);
            if (side >= 0) {
                wv[d] = -fl;
            } else {
                let qs = shares(side);
                let m = -fl * qs.x;
                kc += vec3<f32>(m, m * qs.y, m * qs.z);
            }
        }
    }
    B[bo] = kc.x;
    B[bo + 1u] = kc.y;
    B[bo + 2u] = kc.z;
    B[bo + 3u] = den;
    B[bo + 4u] = wv.x;
    B[bo + 5u] = wv.y;
    B[bo + 6u] = wv.z;
    B[bo + 7u] = wv.w;
}

// The shares settled toward the balances (`settle_shares`): by tiles of
// 32×32 cells, each pass a round of Gauss-Seidel sweeps in shared memory —
// along x both ways (a thread a row: the even rows, then the odd, so none
// reads a row being written), then along y both ways (columns likewise) —
// the cells about the tile as they stood. A tile works only if one about
// it moved last pass. Passes alternate between sh0 and sh1; once none
// moves, the rest copy.
const ST: u32 = 32u;
// The tile's shares (gas per heat, oxygen, smoke) with the ring of cells
// about it (34 × 34, in rows of 35), and its balances (32 × 32, in rows of
// 33): rows padded so the threads, each on its own row, don't all read one
// bank of shared memory at once. (The ring read from shared memory too: a
// thread reaching out to global memory held up all the rest each cell.)
const SR: u32 = 35u;
const BR: u32 = 33u;
var<workgroup> s_r: array<f32, 1190>;
var<workgroup> s_o: array<f32, 1190>;
var<workgroup> s_s: array<f32, 1190>;
var<workgroup> s_k0: array<f32, 1056>;
var<workgroup> s_k1: array<f32, 1056>;
var<workgroup> s_k2: array<f32, 1056>;
var<workgroup> s_den: array<f32, 1056>;
var<workgroup> s_w0: array<f32, 1056>;
var<workgroup> s_w1: array<f32, 1056>;
var<workgroup> s_w2: array<f32, 1056>;
var<workgroup> s_w3: array<f32, 1056>;
var<workgroup> smoved: array<f32, 32>;
var<workgroup> srun: u32;

// Where tile cell (x, y) (−1 to 32: the ring too) is among the shares.
fn sidx(x: i32, y: i32) -> u32 {
    return u32(y + 1) * SR + u32(x + 1);
}

// What comes in across one face (weight wd) from tile cell (x, y): [gas,
// oxygen, smoke].
fn inflow(wd: f32, x: i32, y: i32) -> vec3<f32> {
    if (wd == 0.0) { return vec3<f32>(0.0); }
    let j = sidx(x, y);
    let m = wd * s_r[j];
    return vec3<f32>(m, m * s_o[j], m * s_s[j]);
}

fn settle_one(lx: u32, ly: u32) -> f32 {
    let k = ly * BR + lx;
    let den = s_den[k];
    if (den <= 0.0) { return 0.0; }
    let x = i32(lx);
    let y = i32(ly);
    let g = vec3<f32>(s_k0[k], s_k1[k], s_k2[k]) + inflow(s_w0[k], x - 1, y) + inflow(s_w1[k], x + 1, y) + inflow(s_w2[k], x, y - 1) + inflow(s_w3[k], x, y + 1);
    if (g.x <= 1e-9) { return 0.0; }
    let j = sidx(x, y);
    let r = g.x / den;
    let moved = abs(r - s_r[j]) / max(s_r[j], 1e-6);
    s_r[j] = r;
    s_o[j] = g.y / g.x;
    s_s[j] = g.z / g.x;
    return moved;
}

@compute @workgroup_size(32)
fn k_settle(@builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>) {
    let tx0 = wg.x * ST;
    let ty0 = wg.y * ST;
    let tile = wg.y * a.stw + wg.x;
    let src = select(a.sh0, a.sh1, (a.k & 1u) == 1u);
    let dst = select(a.sh1, a.sh0, (a.k & 1u) == 1u);
    let mv_last = select(a.mv0, a.mv1, (a.k & 1u) == 1u);
    let mv_now = select(a.mv1, a.mv0, (a.k & 1u) == 1u);
    if (t == 0u) {
        // Work if this is the first pass, or (something still moving) a
        // tile about it moved last pass. (Nothing moving: nothing to do at
        // all, 2; the answer stays where it is: see `final_sh`.)
        var run = 1u;
        if (a.k > 0u) {
            run = 0u;
            if (atomicLoad(&C[a.k - 1u]) == 0u) {
                run = 2u;
            } else {
                for (var dy = -1; dy <= 1; dy++) {
                    for (var dx = -1; dx <= 1; dx++) {
                        var x = i32(wg.x) + dx;
                        var y = i32(wg.y) + dy;
                        if (wrapped()) {
                            x = (x % i32(a.stw) + i32(a.stw)) % i32(a.stw);
                            y = (y % i32(a.sth) + i32(a.sth)) % i32(a.sth);
                        }
                        if (x >= 0 && y >= 0 && x < i32(a.stw) && y < i32(a.sth) && U[mv_last + u32(y) * a.stw + u32(x)] != 0u) { run = 1u; }
                    }
                }
            }
        }
        srun = run;
    }
    let run = workgroupUniformLoad(&srun);
    if (run == 2u) { return; }
    // The shares in, the ring's too (wrapped round, or none past the edge).
    let w = i32(a.w);
    let h = i32(a.h);
    for (var k = t; k < 34u * 34u; k += 32u) {
        let x = i32(k % 34u) - 1;
        let y = i32(k / 34u) - 1;
        var gx = i32(tx0) + x;
        var gy = i32(ty0) + y;
        if (wrapped()) {
            gx = (gx % w + w) % w;
            gy = (gy % h + h) % h;
        }
        var v = vec3<f32>(1.0, 0.0, 0.0);
        if (gx >= 0 && gy >= 0 && gx < w && gy < h) { v = sh_get(src, u32(gy * w + gx)); }
        let j = sidx(x, y);
        s_r[j] = v.x;
        s_o[j] = v.y;
        s_s[j] = v.z;
    }
    // The balances (if it works; cells past the grid's edge, none).
    for (var k = t; k < ST * ST; k += 32u) {
        let lx = k % ST;
        let ly = k / ST;
        let gx = tx0 + lx;
        let gy = ty0 + ly;
        var kc = vec4<f32>(0.0);
        var wv = vec4<f32>(0.0);
        if (run == 1u && gx < a.w && gy < a.h) {
            let bo = a.bal + 8u * (gy * a.w + gx);
            kc = vec4<f32>(B[bo], B[bo + 1u], B[bo + 2u], B[bo + 3u]);
            wv = vec4<f32>(B[bo + 4u], B[bo + 5u], B[bo + 6u], B[bo + 7u]);
        }
        let j = ly * BR + lx;
        s_k0[j] = kc.x;
        s_k1[j] = kc.y;
        s_k2[j] = kc.z;
        s_den[j] = kc.w;
        s_w0[j] = wv.x;
        s_w1[j] = wv.y;
        s_w2[j] = wv.z;
        s_w3[j] = wv.w;
    }
    workgroupBarrier();
    var m = 0.0;
    if (run == 1u) {
        // (Thread t: row or column 2t, then 2t + 1; 16 at a time.)
        let mine = t < ST / 2u;
        for (var dir = 0u; dir < 4u; dir++) {
            for (var ph = 0u; ph < 2u; ph++) {
                if (mine) {
                    let line = 2u * t + ph;
                    for (var s = 0u; s < ST; s++) {
                        let along = select(s, ST - 1u - s, (dir & 1u) == 1u);
                        if (dir < 2u) {
                            m = max(m, settle_one(along, line));
                        } else {
                            m = max(m, settle_one(line, along));
                        }
                    }
                }
                workgroupBarrier();
            }
        }
    }
    smoved[t] = m;
    workgroupBarrier();
    for (var k = t; k < ST * ST; k += 32u) {
        let gx = tx0 + k % ST;
        let gy = ty0 + k / ST;
        let j = sidx(i32(k % ST), i32(k / ST));
        if (gx < a.w && gy < a.h) { sh_put(dst, gy * a.w + gx, vec3<f32>(s_r[j], s_o[j], s_s[j])); }
    }
    if (t == 0u) {
        var mm = 0.0;
        for (var k = 0u; k < 32u; k++) { mm = max(mm, smoved[k]); }
        let moved = run == 1u && mm > a.stol;
        U[mv_now + tile] = select(0u, 1u, moved);
        if (moved) { atomicAdd(&C[a.k], 1u); }
    }
}

// ---- What each cell is left with ----

// The gas crossing a face (heat flux `fl`) from the side it leaves, and
// the shares it carries.
fn gas_side(sa: i32, sb: i32, fl: f32, shf: u32) -> vec3<f32> {
    let s = select(sb, sa, fl > 0.0);
    if (s >= 0) { return sh_get(shf, u32(s)); }
    return shares(s);
}

// Where the settled shares are: after the passes that worked (pass k
// writes sh1 if k is even, sh0 if odd; once a pass moves nothing, those
// after it do nothing).
fn final_sh() -> u32 {
    var ran = a.k;
    for (var k = 0u; k < a.k; k++) {
        if (atomicLoad(&C[k]) == 0u) {
            ran = k + 1u;
            break;
        }
    }
    return select(a.sh0, a.sh1, (ran & 1u) == 1u);
}

// Each cell's share of the gas leaving it that leaves (`limit`).
@compute @workgroup_size(256)
fn k_limit(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let i = flat(gid, nw);
    if (i >= a.n || !inspan(i)) { return; }
    B[a.lam + i] = 1.0;
    if (!flows(i)) { return; }
    let y = i / a.w;
    let x = i - y * a.w;
    let shf = final_sh();
    var inn = 0.0;
    var out = 0.0;
    for (var d = 0u; d < 4u; d++) {
        let fc = face_of(x, y, d);
        let fl = qf(fc.is_x, fc.f).x;
        if (fl == 0.0) { continue; }
        let m = -fc.o * a.dt * fl * gas_side(fc.sa, fc.sb, fl, shf).x;
        if (m > 0.0) { inn += m; } else { out -= m; }
    }
    let g = B[a.g + i] * B[a.phi + i];
    let floor_ = 0.02 * g + 1e-5;
    if (out > 0.0 && g + inn - out < floor_) {
        B[a.lam + i] = clamp((g + inn - floor_) / out, 0.0, 1.0);
    }
}

// Each cell's gas, heat, oxygen and smoke after the step (`carry`): out,
// as [gas, heat, oxygen share, smoke share].
@compute @workgroup_size(256)
fn k_carry(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let i = flat(gid, nw);
    if (i >= a.n || !inspan(i) || !flows(i)) { return; }
    let y = i / a.w;
    let x = i - y * a.w;
    let shf = final_sh();
    var d = vec4<f32>(0.0);
    // (And the gas out through each face, for the air's other gases: see
    // `spread`. Right after `out`.)
    var mo = vec4<f32>(0.0);
    for (var e = 0u; e < 4u; e++) {
        let fc = face_of(x, y, e);
        let fx = qf(fc.is_x, fc.f);
        d.y -= a.dt * fc.o * fx.y;
        if (fx.x == 0.0) { continue; }
        let s = gas_side(fc.sa, fc.sb, fx.x, shf);
        let up = select(fc.sb, fc.sa, fx.x > 0.0);
        let l = select(1.0, B[a.lam + u32(max(up, 0))], up >= 0);
        let m = a.dt * fc.o * l * fx.x * s.x;
        mo[e] = m;
        d.x -= m;
        d.z -= m * s.y;
        d.w -= m * s.z;
    }
    put4(a.outp + 4u * a.n + 4u * i, mo);
    let q = qv(i32(i));
    let k = 1.0 / B[a.phi + i];
    let r = q + k * d;
    let g = max(r.x, 1e-6);
    put4(a.outp + 4u * i, vec4<f32>(g, max(r.y, 0.0), clamp(r.z / g, 0.0, 1.0), clamp(r.w / g, 0.0, 1.0)));
}
