// The air's pressure solve on the GPU: conjugate gradients (flexible),
// each direction from a multigrid V-cycle, on the grids `airmg` builds.
//
// Everything lives in one buffer of floats (F: each grid's couplings, the
// rest of its diagonals, x and b; the solve's vectors; scalars), the
// coarse-cell maps in another (AG). Each dispatch is told where by its
// block of parameters (P, at a dynamic offset).
//
// An equation is rest_i·x_i + Σ_j c_ij·(x_i − x_j) = b_i (j over the
// neighbours with equations): in this form f32 keeps what the usual one
// (d_i·x_i − Σ c_ij·x_j, d_i tens of thousands of times the rest) loses.
// rest < 0: no equation (x held at 0).

const NONE: u32 = 0xffffffffu;
const OWN: u32 = 0xfffffffeu;
const WG: u32 = 256u;

// Scalars (at p.scal).
const S_RZ: u32 = 0u;
const S_ALPHA: u32 = 1u;
const S_BETA: u32 = 2u;
const S_ITER: u32 = 3u;
// Set once the residual is within S_TOL: every kernel after does nothing.
const S_DONE: u32 = 4u;
const S_TOL: u32 = 5u;
const S_HIST: u32 = 8u;

struct P {
    // A grid, and (for restrict and prolong) the next coarser.
    w: u32, h: u32, he: u32, ce: u32, cs: u32, rest: u32, x: u32, b: u32,
    agg: u32,
    cw: u32, ch: u32, che: u32, cce: u32, ccs: u32, crest: u32, cx: u32,
    cb: u32,
    color: u32, first: u32, omega: f32,
    // The solve's vectors on the finest grid (n cells): residual, the
    // cycle's answer, direction, A·direction, last residual, the answer.
    n: u32, vr: u32, vz: u32, vd: u32, vq: u32, vo: u32, vdx: u32,
    scal: u32, part: u32, nwg: u32,
    // Couplings across wrapped edges (by row, by column), if wrap != 0.
    sxo: u32, syo: u32, wrap: u32,
    // The grids the one-workgroup tail does (tail..nlev, in LV), its
    // sweeps before and after, and on the coarsest.
    tail: u32, nlev: u32, pre: u32, post: u32, csweeps: u32, comega: f32,
    // Where a tile's smoothing writes (see `k_smooth`), and its sweeps.
    y: u32, sweeps: u32,
    // The coarse corrections scaled by (aggregates' piecewise-constant
    // corrections fall short), and the tail's own sweeps.
    over: f32, tpre: u32, tpost: u32,
};

@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var<storage, read_write> F: array<f32>;
@group(0) @binding(2) var<storage, read> AG: array<u32>;
@group(0) @binding(3) var<storage, read> LV: array<u32>;

var<workgroup> wdone: u32;

// Whether the solve has converged (uniform across the workgroup).
fn finished(t: u32) -> bool {
    if (t == 0u) { wdone = select(0u, 1u, F[p.scal + S_DONE] != 0.0); }
    return workgroupUniformLoad(&wdone) != 0u;
}

struct L { w: u32, h: u32, he: u32, ce: u32, cs: u32, rest: u32, x: u32, b: u32, agg: u32 };

fn fine_of_p() -> L {
    return L(p.w, p.h, p.he, p.ce, p.cs, p.rest, p.x, p.b, p.agg);
}
fn coarse_of_p() -> L {
    return L(p.cw, p.ch, p.che, p.cce, p.ccs, p.crest, p.cx, p.cb, 0u);
}
fn level(l: u32) -> L {
    let o = l * 9u;
    return L(LV[o], LV[o + 1u], LV[o + 2u], LV[o + 3u], LV[o + 4u], LV[o + 5u], LV[o + 6u], LV[o + 7u], LV[o + 8u]);
}

// Where cell (x, y) is kept (each row: its even cells, then its odd).
fn at(l: L, x: u32, y: u32) -> u32 {
    return y * l.w + select(l.he + (x >> 1u), x >> 1u, (x & 1u) == 0u);
}
// And back.
fn xy_of(l: L, i: u32) -> vec2<u32> {
    let y = i / l.w;
    let k = i - y * l.w;
    return vec2<u32>(select(2u * (k - l.he) + 1u, 2u * k, k < l.he), y);
}

// (A·v)_i for cell i at (x, y), which has an equation; v at offset vo.
fn apply(l: L, x: u32, y: u32, i: u32, vo: u32) -> f32 {
    let vi = F[vo + i];
    var s = F[l.rest + i] * vi;
    if (x + 1u < l.w) {
        let j = at(l, x + 1u, y);
        if (F[l.rest + j] >= 0.0) { s += F[l.ce + i] * (vi - F[vo + j]); }
    }
    if (x > 0u) {
        let j = at(l, x - 1u, y);
        if (F[l.rest + j] >= 0.0) { s += F[l.ce + j] * (vi - F[vo + j]); }
    }
    if (y + 1u < l.h) {
        let j = i + l.w;
        if (F[l.rest + j] >= 0.0) { s += F[l.cs + i] * (vi - F[vo + j]); }
    }
    if (y > 0u) {
        let j = i - l.w;
        if (F[l.rest + j] >= 0.0) { s += F[l.cs + j] * (vi - F[vo + j]); }
    }
    return s;
}

fn diag(l: L, x: u32, y: u32, i: u32) -> f32 {
    var d = F[l.rest + i];
    if (x + 1u < l.w) {
        if (F[l.rest + at(l, x + 1u, y)] >= 0.0) { d += F[l.ce + i]; }
    }
    if (x > 0u) {
        let j = at(l, x - 1u, y);
        if (F[l.rest + j] >= 0.0) { d += F[l.ce + j]; }
    }
    if (y + 1u < l.h) {
        if (F[l.rest + i + l.w] >= 0.0) { d += F[l.cs + i]; }
    }
    if (y > 0u) {
        let j = i - l.w;
        if (F[l.rest + j] >= 0.0) { d += F[l.cs + j]; }
    }
    return d;
}

// ---- One grid, many workgroups ----
//
// By tiles: each workgroup takes a T×T tile and H cells about it into
// shared memory — x, b, the couplings (0 to or from a cell without an
// equation), rest, the diagonal (−1: no equation), the coarse-cell map —
// and does all its sweeps there (red-black Gauss-Seidel; the ring at the
// region's edge held), keeping only its own tile: one read and one write
// of the grid for all the sweeps. (Neighbouring tiles sweep the cells
// they share each their own way: a seam no wider than any smoother
// leaves.)
//
// Down (`k_down`): from x = 0, red then black, into x; then each cell's
// residual, and each of the tile's 16×16 coarse cells' b (one a thread:
// the residuals of the fine cells that make it up, its own and any
// joined from next door, all within the region).
//
// Up (`k_up`): from x plus the coarse grid's answer (at p.cx), black
// then red (so the cycle stays symmetric), into y.
const T: u32 = 32u;
const H: u32 = 3u;
const R: u32 = 38u;
const RR: u32 = 1444u;
var<workgroup> sx: array<f32, 1444>;
var<workgroup> sb: array<f32, 1444>;
var<workgroup> sce: array<f32, 1444>;
var<workgroup> scs: array<f32, 1444>;
var<workgroup> srest: array<f32, 1444>;
var<workgroup> sd: array<f32, 1444>;
var<workgroup> sag: array<u32, 1444>;

fn tile_load(l: L, c: L, ox: i32, oy: i32, post: bool, t: u32) {
    for (var k = t; k < RR; k += WG) {
        let gx = ox + i32(k % R);
        let gy = oy + i32(k / R);
        var xv = 0.0;
        var bv = 0.0;
        var ce = 0.0;
        var cs = 0.0;
        var rs = -1.0;
        var a = NONE;
        if (gx >= 0 && gy >= 0 && gx < i32(l.w) && gy < i32(l.h)) {
            let x = u32(gx);
            let y = u32(gy);
            let i = at(l, x, y);
            rs = F[l.rest + i];
            if (rs >= 0.0) {
                bv = F[l.b + i];
                a = AG[l.agg + i];
                if (x + 1u < l.w) { ce = F[l.ce + i]; }
                if (y + 1u < l.h) { cs = F[l.cs + i]; }
                if (post) {
                    xv = F[l.x + i];
                    if (a != NONE) {
                        var tx = x >> 1u;
                        var ty = y >> 1u;
                        if (a != OWN) {
                            tx = a & 0xffffu;
                            ty = a >> 16u;
                        }
                        xv += p.over * F[c.x + at(c, tx, ty)];
                    }
                }
            }
        }
        sx[k] = xv;
        sb[k] = bv;
        sce[k] = ce;
        scs[k] = cs;
        srest[k] = rs;
        sag[k] = a;
    }
    workgroupBarrier();
    // Couplings only between cells with equations; the diagonals.
    for (var k = t; k < RR; k += WG) {
        let lx = k % R;
        let ly = k / R;
        if (srest[k] < 0.0) {
            sce[k] = 0.0;
            scs[k] = 0.0;
        } else {
            if (lx + 1u >= R || srest[k + 1u] < 0.0) { sce[k] = 0.0; }
            if (ly + 1u >= R || srest[k + R] < 0.0) { scs[k] = 0.0; }
        }
    }
    workgroupBarrier();
    for (var k = t; k < RR; k += WG) {
        let lx = k % R;
        let ly = k / R;
        var d = srest[k];
        if (d >= 0.0) {
            d += sce[k] + scs[k];
            if (lx > 0u) { d += sce[k - 1u]; }
            if (ly > 0u) { d += scs[k - R]; }
        }
        sd[k] = d;
    }
    workgroupBarrier();
}

// b − A·x at region cell k (not on the region's edge; 0 without an equation).
fn tile_resid(k: u32) -> f32 {
    if (sd[k] < 0.0) { return 0.0; }
    let xi = sx[k];
    return sb[k] - srest[k] * xi - sce[k] * (xi - sx[k + 1u]) - sce[k - 1u] * (xi - sx[k - 1u]) - scs[k] * (xi - sx[k + R]) - scs[k - R] * (xi - sx[k - R]);
}

fn tile_sweeps(sweeps: u32, post: bool, om: f32, oxy: i32, t: u32) {
    for (var s = 0u; s < sweeps; s++) {
        for (var half = 0u; half < 2u; half++) {
            let color = select(half, 1u - half, post);
            for (var k = t; k < RR; k += WG) {
                let lx = k % R;
                let ly = k / R;
                if (lx == 0u || ly == 0u || lx == R - 1u || ly == R - 1u) { continue; }
                if (u32((oxy + i32(lx + ly)) & 1) != color) { continue; }
                let d = sd[k];
                if (d < 0.0) { continue; }
                sx[k] += om * tile_resid(k) / d;
            }
            workgroupBarrier();
        }
    }
}

fn tile_store(l: L, out: u32, ox: i32, oy: i32, t: u32) {
    for (var k = t; k < T * T; k += WG) {
        let lx = H + k % T;
        let ly = H + k / T;
        let gx = ox + i32(lx);
        let gy = oy + i32(ly);
        if (gx < i32(l.w) && gy < i32(l.h)) {
            F[out + at(l, u32(gx), u32(gy))] = sx[ly * R + lx];
        }
    }
}

@compute @workgroup_size(16, 16)
fn k_down(@builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) li: vec3<u32>) {
    if (finished(t)) { return; }
    let l = fine_of_p();
    let c = coarse_of_p();
    let ox = i32(wg.x * T) - i32(H);
    let oy = i32(wg.y * T) - i32(H);
    tile_load(l, c, ox, oy, false, t);
    tile_sweeps(p.sweeps, false, p.omega, ox + oy, t);
    tile_store(l, l.x, ox, oy, t);
    // Residuals (in place of b), for the coarse cells' b.
    for (var k = t; k < RR; k += WG) {
        let lx = k % R;
        let ly = k / R;
        var r = 0.0;
        if (lx > 0u && ly > 0u && lx < R - 1u && ly < R - 1u) { r = tile_resid(k); }
        sb[k] = r;
    }
    workgroupBarrier();
    let cx = wg.x * 16u + li.x;
    let cy = wg.y * 16u + li.y;
    if (cx < c.w && cy < c.h) {
        var s = 0.0;
        for (var dy = 0u; dy < 4u; dy++) {
            for (var dx = 0u; dx < 4u; dx++) {
                // Region coordinates of fine cell (2cx − 1 + dx, 2cy − 1 + dy).
                let lx = 2u * li.x + H - 1u + dx;
                let ly = 2u * li.y + H - 1u + dy;
                let k = ly * R + lx;
                let a = sag[k];
                if (a == NONE) { continue; }
                let fx = u32(ox + i32(lx));
                let fy = u32(oy + i32(ly));
                var tx = fx >> 1u;
                var ty = fy >> 1u;
                if (a != OWN) {
                    tx = a & 0xffffu;
                    ty = a >> 16u;
                }
                if (tx == cx && ty == cy) { s += sb[k]; }
            }
        }
        F[c.b + at(c, cx, cy)] = s;
    }
}

@compute @workgroup_size(16, 16)
fn k_up(@builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>) {
    if (finished(t)) { return; }
    let l = fine_of_p();
    let c = coarse_of_p();
    let ox = i32(wg.x * T) - i32(H);
    let oy = i32(wg.y * T) - i32(H);
    tile_load(l, c, ox, oy, true, t);
    tile_sweeps(p.sweeps, true, p.omega, ox + oy, t);
    tile_store(l, p.y, ox, oy, t);
}

// ---- The small grids: the rest of the V-cycle in one workgroup ----
//
// All of them (TAIL cells at most) in shared memory: x, b, the couplings
// (masked as above), rest and the diagonal (−1: no equation), each grid's
// from `so` on, in its layout. Only the top grid's b comes in and its x
// goes out.

const TAIL: u32 = 2040u;
var<workgroup> tx: array<f32, 2040>;
var<workgroup> tb: array<f32, 2040>;
var<workgroup> tce: array<f32, 2040>;
var<workgroup> tcs: array<f32, 2040>;
var<workgroup> trest: array<f32, 2040>;
var<workgroup> td: array<f32, 2040>;

// b − A·x at cell i (x, y) of a grid from `so`.
fn t_resid(l: L, so: u32, x: u32, y: u32, i: u32) -> f32 {
    let k = so + i;
    let xi = tx[k];
    var r = tb[k] - trest[k] * xi;
    if (x + 1u < l.w) { r -= tce[k] * (xi - tx[so + at(l, x + 1u, y)]); }
    if (x > 0u) {
        let j = so + at(l, x - 1u, y);
        r -= tce[j] * (xi - tx[j]);
    }
    if (y + 1u < l.h) { r -= tcs[k] * (xi - tx[k + l.w]); }
    if (y > 0u) { r -= tcs[k - l.w] * (xi - tx[k - l.w]); }
    return r;
}

fn t_sweep(l: L, so: u32, color: u32, om: f32, t: u32) {
    let hw = (l.w + 1u) / 2u;
    let np = hw * l.h;
    for (var k = t; k < np; k += WG) {
        let y = k / hw;
        let x = 2u * (k % hw) + ((y + color) & 1u);
        if (x >= l.w) { continue; }
        let i = at(l, x, y);
        let d = td[so + i];
        if (d < 0.0) { continue; }
        tx[so + i] += om * t_resid(l, so, x, y, i) / d;
    }
}

@compute @workgroup_size(256)
fn k_tail(@builtin(local_invocation_index) t: u32) {
    if (finished(t)) { return; }
    let last = p.nlev - 1u;
    // In: the grids' equations, x = 0, the top grid's b.
    var so = 0u;
    for (var l = p.tail; l <= last; l++) {
        let g = level(l);
        let n = g.w * g.h;
        for (var i = t; i < n; i += WG) {
            let c = xy_of(g, i);
            let rs = F[g.rest + i];
            var ce = 0.0;
            var cs = 0.0;
            if (rs >= 0.0) {
                if (c.x + 1u < g.w && F[g.rest + at(g, c.x + 1u, c.y)] >= 0.0) { ce = F[g.ce + i]; }
                if (c.y + 1u < g.h && F[g.rest + i + g.w] >= 0.0) { cs = F[g.cs + i]; }
            }
            trest[so + i] = rs;
            tce[so + i] = ce;
            tcs[so + i] = cs;
            tx[so + i] = 0.0;
            tb[so + i] = select(0.0, F[g.b + i], l == p.tail);
        }
        so += n;
    }
    workgroupBarrier();
    so = 0u;
    for (var l = p.tail; l <= last; l++) {
        let g = level(l);
        let n = g.w * g.h;
        for (var i = t; i < n; i += WG) {
            let k = so + i;
            var d = trest[k];
            if (d >= 0.0) {
                let c = xy_of(g, i);
                d += tce[k] + tcs[k];
                if (c.x > 0u) { d += tce[so + at(g, c.x - 1u, c.y)]; }
                if (c.y > 0u) { d += tcs[k - g.w]; }
            }
            td[k] = d;
        }
        so += n;
    }
    workgroupBarrier();
    // Down: smooth, then the next grid's b.
    so = 0u;
    for (var l = p.tail; l < last; l++) {
        let f = level(l);
        let c = level(l + 1u);
        let nf = f.w * f.h;
        for (var s = 0u; s < p.tpre; s++) {
            t_sweep(f, so, 0u, p.omega, t);
            workgroupBarrier();
            t_sweep(f, so, 1u, p.omega, t);
            workgroupBarrier();
        }
        let nc = c.w * c.h;
        for (var k = t; k < nc; k += WG) {
            let cx = k % c.w;
            let cy = k / c.w;
            var r = 0.0;
            let x0 = select(0u, 2u * cx - 1u, cx > 0u);
            let y0 = select(0u, 2u * cy - 1u, cy > 0u);
            let x1 = min(2u * cx + 3u, f.w);
            let y1 = min(2u * cy + 3u, f.h);
            for (var fy = y0; fy < y1; fy++) {
                for (var fx = x0; fx < x1; fx++) {
                    let i = at(f, fx, fy);
                    if (td[so + i] < 0.0) { continue; }
                    let a = AG[f.agg + i];
                    if (a == NONE) { continue; }
                    var ax = fx >> 1u;
                    var ay = fy >> 1u;
                    if (a != OWN) {
                        ax = a & 0xffffu;
                        ay = a >> 16u;
                    }
                    if (ax == cx && ay == cy) { r += t_resid(f, so, fx, fy, i); }
                }
            }
            tb[so + nf + at(c, cx, cy)] = r;
        }
        workgroupBarrier();
        so += nf;
    }
    // The coarsest: sweeps.
    let cl = level(last);
    for (var s = 0u; s < p.csweeps; s++) {
        t_sweep(cl, so, 0u, p.comega, t);
        workgroupBarrier();
        t_sweep(cl, so, 1u, p.comega, t);
        workgroupBarrier();
    }
    // Up: the coarse answer added, then smooth (colours the other way).
    for (var l = last; l > p.tail; l--) {
        let f = level(l - 1u);
        let c = level(l);
        let nf = f.w * f.h;
        let fso = so - nf;
        for (var i = t; i < nf; i += WG) {
            if (td[fso + i] < 0.0) { continue; }
            let a = AG[f.agg + i];
            if (a == NONE) { continue; }
            let q = xy_of(f, i);
            var ax = q.x >> 1u;
            var ay = q.y >> 1u;
            if (a != OWN) {
                ax = a & 0xffffu;
                ay = a >> 16u;
            }
            tx[fso + i] += p.over * tx[so + at(c, ax, ay)];
        }
        workgroupBarrier();
        for (var s = 0u; s < p.tpost; s++) {
            t_sweep(f, fso, 1u, p.omega, t);
            workgroupBarrier();
            t_sweep(f, fso, 0u, p.omega, t);
            workgroupBarrier();
        }
        so = fso;
    }
    // Out: the top grid's x.
    let g = level(p.tail);
    let n = g.w * g.h;
    for (var i = t; i < n; i += WG) {
        F[g.x + i] = tx[i];
    }
}

// ---- Conjugate gradients on the finest grid ----

var<workgroup> sh_a: array<f32, 256>;
var<workgroup> sh_b: array<f32, 256>;
var<workgroup> sh_c: array<f32, 256>;

fn sum_a(t: u32) {
    for (var st = WG / 2u; st > 0u; st >>= 1u) {
        if (t < st) { sh_a[t] += sh_a[t + st]; }
        workgroupBarrier();
    }
}

// q = A·d (with the wrapped edges' couplings), and each workgroup's d·q.
@compute @workgroup_size(256)
fn k_matvec(@builtin(global_invocation_id) g: vec3<u32>, @builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>) {
    if (finished(t)) { return; }
    let i = g.x;
    let l = fine_of_p();
    var s = 0.0;
    if (i < p.n) {
        var q = 0.0;
        if (F[l.rest + i] >= 0.0) {
            let c = xy_of(l, i);
            q = apply(l, c.x, c.y, i, p.vd);
            if (p.wrap != 0u) {
                if (c.x == 0u && l.w > 1u) { q -= F[p.sxo + c.y] * F[p.vd + at(l, l.w - 1u, c.y)]; }
                if (c.x == l.w - 1u && l.w > 1u) { q -= F[p.sxo + c.y] * F[p.vd + at(l, 0u, c.y)]; }
                if (c.y == 0u && l.h > 1u) { q -= F[p.syo + c.x] * F[p.vd + at(l, c.x, l.h - 1u)]; }
                if (c.y == l.h - 1u && l.h > 1u) { q -= F[p.syo + c.x] * F[p.vd + at(l, c.x, 0u)]; }
            }
        }
        F[p.vq + i] = q;
        s = q * F[p.vd + i];
    }
    sh_a[t] = s;
    workgroupBarrier();
    sum_a(t);
    if (t == 0u) { F[p.part + wg.x] = sh_a[0]; }
}

// α = r·z / d·q (0 if the iteration broke down).
@compute @workgroup_size(256)
fn k_fin_alpha(@builtin(local_invocation_index) t: u32) {
    if (finished(t)) { return; }
    var s = 0.0;
    for (var k = t; k < p.nwg; k += WG) { s += F[p.part + k]; }
    sh_a[t] = s;
    workgroupBarrier();
    sum_a(t);
    if (t == 0u) {
        let dq = sh_a[0];
        let rz = F[p.scal + S_RZ];
        F[p.scal + S_ALPHA] = select(0.0, rz / dq, dq > 0.0 && rz > 0.0);
    }
}

// x += α·d, r −= α·q (the last r kept), and each workgroup's max |r|.
@compute @workgroup_size(256)
fn k_update(@builtin(global_invocation_id) g: vec3<u32>, @builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>) {
    if (finished(t)) { return; }
    let i = g.x;
    var m = 0.0;
    if (i < p.n) {
        let a = F[p.scal + S_ALPHA];
        let r = F[p.vr + i];
        F[p.vo + i] = r;
        F[p.vdx + i] += a * F[p.vd + i];
        let rn = r - a * F[p.vq + i];
        F[p.vr + i] = rn;
        m = abs(rn);
    }
    sh_a[t] = m;
    workgroupBarrier();
    for (var st = WG / 2u; st > 0u; st >>= 1u) {
        if (t < st) { sh_a[t] = max(sh_a[t], sh_a[t + st]); }
        workgroupBarrier();
    }
    if (t == 0u) { F[p.part + wg.x] = sh_a[0]; }
}

// Each workgroup's z·(r − r_last) and r·z.
@compute @workgroup_size(256)
fn k_dots(@builtin(global_invocation_id) g: vec3<u32>, @builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>) {
    if (finished(t)) { return; }
    let i = g.x;
    var a = 0.0;
    var b = 0.0;
    if (i < p.n) {
        let z = F[p.vz + i];
        let r = F[p.vr + i];
        a = z * (r - F[p.vo + i]);
        b = z * r;
    }
    sh_a[t] = a;
    sh_b[t] = b;
    workgroupBarrier();
    for (var st = WG / 2u; st > 0u; st >>= 1u) {
        if (t < st) {
            sh_a[t] += sh_a[t + st];
            sh_b[t] += sh_b[t + st];
        }
        workgroupBarrier();
    }
    if (t == 0u) {
        F[p.part + p.nwg + wg.x] = sh_a[0];
        F[p.part + 2u * p.nwg + wg.x] = sh_b[0];
    }
}

// β (Polak–Ribière, ≥ 0), the new r·z, and this iteration's max |r| into
// the history. First: no last iteration (β = 0, the count from 0).
@compute @workgroup_size(256)
fn k_fin_beta(@builtin(local_invocation_index) t: u32) {
    if (finished(t)) { return; }
    var m = 0.0;
    var a = 0.0;
    var b = 0.0;
    for (var k = t; k < p.nwg; k += WG) {
        m = max(m, F[p.part + k]);
        a += F[p.part + p.nwg + k];
        b += F[p.part + 2u * p.nwg + k];
    }
    sh_a[t] = a;
    sh_b[t] = b;
    sh_c[t] = m;
    workgroupBarrier();
    for (var st = WG / 2u; st > 0u; st >>= 1u) {
        if (t < st) {
            sh_a[t] += sh_a[t + st];
            sh_b[t] += sh_b[t + st];
            sh_c[t] = max(sh_c[t], sh_c[t + st]);
        }
        workgroupBarrier();
    }
    if (t == 0u) {
        if (p.first != 0u) {
            F[p.scal + S_BETA] = 0.0;
            F[p.scal + S_ITER] = 0.0;
        } else {
            let rz = F[p.scal + S_RZ];
            F[p.scal + S_BETA] = select(0.0, max(sh_a[0] / rz, 0.0), rz > 0.0);
            let k = u32(F[p.scal + S_ITER]);
            F[p.scal + S_HIST + k] = sh_c[0];
            F[p.scal + S_ITER] = f32(k + 1u);
            if (sh_c[0] <= F[p.scal + S_TOL]) { F[p.scal + S_DONE] = 1.0; }
        }
        F[p.scal + S_RZ] = sh_b[0];
    }
}

// d = z + β·d (first: d = z, and the answer from 0).
@compute @workgroup_size(256)
fn k_direction(@builtin(global_invocation_id) g: vec3<u32>, @builtin(local_invocation_index) t: u32) {
    if (finished(t)) { return; }
    let i = g.x;
    if (i >= p.n) { return; }
    if (p.first != 0u) {
        F[p.vd + i] = F[p.vz + i];
        F[p.vdx + i] = 0.0;
        F[p.vo + i] = 0.0;
    } else {
        F[p.vd + i] = F[p.vz + i] + F[p.scal + S_BETA] * F[p.vd + i];
    }
}
