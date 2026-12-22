// The air's pressure solve on the GPU: conjugate gradients (flexible),
// each direction from a multigrid V-cycle, on the grids `airmg` builds.
//
// Everything lives in one buffer of floats (F: each grid's couplings, the
// rest of its diagonals, x and b; the solve's vectors; partial sums and
// scalars), the coarse-cell maps in another (AG), the tail's grids'
// layout in LV. Each dispatch is told where by its block of parameters
// (P, at a dynamic offset).
//
// An equation is rest_i·x_i + Σ_j c_ij·(x_i − x_j) = b_i (j over the
// neighbours with equations): in this form f32 keeps what the usual one
// (d_i·x_i − Σ c_ij·x_j, d_i tens of thousands of times the rest) loses.
// rest < 0: no equation (x held at 0).
//
// An iteration is eight dispatches: on the finest grid, `k_down` (the
// step along the last direction — α from the last partial sums — then
// the cycle's smoothing and restriction), down the larger grids, the tail
// (all the small grids, one workgroup), up the larger grids, `k_up` on
// the finest (with r·z and z·(r − r_last) by tiles), and `k_direction`
// (β, the new direction d and q = A·d = A·z + β·q, and d·q by
// workgroups). The residual alternates between two vectors (so tiles
// reading their neighbours' while it is being written read the last).

const NONE: u32 = 0xffffffffu;
const OWN: u32 = 0xfffffffeu;
const WG: u32 = 256u;

// Scalars (at p.scal): iterations done, done (once the residual is
// within tol: every kernel after does nothing), and the history of the
// largest residual.
const S_ITER: u32 = 3u;
const S_DONE: u32 = 4u;
const S_TOL: u32 = 5u;
const S_HIST: u32 = 8u;

struct P {
    // A grid, and (for restriction and prolongation) the next coarser.
    w: u32, h: u32, he: u32, ce: u32, cs: u32, rest: u32, x: u32, b: u32,
    agg: u32,
    cw: u32, ch: u32, che: u32, cce: u32, ccs: u32, crest: u32, cx: u32,
    cb: u32,
    // Where smoothing after the coarse correction writes; sweeps; their
    // over-relaxation.
    y: u32, sweeps: u32, omega: f32,
    // The solve's vectors on the finest grid (n cells): the cycle's
    // answer z, direction d, q = A·d, the answer dx; the residual as it
    // was (rold) and as this iteration leaves it (b).
    n: u32, vz: u32, vd: u32, vq: u32, vdx: u32, rold: u32,
    scal: u32,
    // Partial sums: d·q by workgroups (nwg), and by tiles (ntl): the
    // largest residual, z·(r − r_last), r·z as it was (rza) and new (rzb).
    nwg: u32, ntl: u32, pdq: u32, pmax: u32, pzr: u32, rza: u32, rzb: u32,
    // k_down: also the step along the last direction. k_up: also the dot
    // products. k_direction: the first (β = 0).
    step: u32, dots: u32, first: u32,
    // Couplings across wrapped edges (by row, by column), if wrap != 0.
    sxo: u32, syo: u32, wrap: u32,
    // The grids the tail does (tail..nlev, in LV), its sweeps before and
    // after, and on the coarsest (and their over-relaxation).
    tail: u32, nlev: u32, tpre: u32, tpost: u32, csweeps: u32, comega: f32,
    // The start (`k_start`): the first guess, the right-hand side, where
    // the first residual goes, and its largest by workgroups.
    xg: u32, b0: u32, r0: u32, pm0: u32,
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

// Sums (and a max) over the workgroup.
var<workgroup> ra: array<f32, 256>;
var<workgroup> rb: array<f32, 256>;
var<workgroup> rc: array<f32, 256>;

fn reduce3(t: u32) {
    for (var st = WG / 2u; st > 0u; st >>= 1u) {
        if (t < st) {
            ra[t] += ra[t + st];
            rb[t] += rb[t + st];
            rc[t] = max(rc[t], rc[t + st]);
        }
        workgroupBarrier();
    }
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
// joined from next door, all within the region). On the finest grid,
// first the step along the last direction: r = rold − α·q (the cycle's b,
// and the new residual, kept for the tile's own cells), dx += α·d.
//
// Up (`k_up`): from x plus the coarse grid's answer (at p.cx), black
// then red (so the cycle stays symmetric), into y. On the finest grid,
// then the tile's r·z and z·(r − rold).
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

// α = r·z / d·q from the last partial sums (0 if it broke down).
fn alpha_of(t: u32) -> f32 {
    var dq = 0.0;
    var rz = 0.0;
    for (var k = t; k < p.nwg; k += WG) { dq += F[p.pdq + k]; }
    for (var k = t; k < p.ntl; k += WG) { rz += F[p.rza + k]; }
    ra[t] = dq;
    rb[t] = rz;
    rc[t] = 0.0;
    workgroupBarrier();
    reduce3(t);
    let a = select(0.0, rb[0] / ra[0], ra[0] > 0.0 && rb[0] > 0.0);
    workgroupBarrier();
    return a;
}

fn tile_load(l: L, c: L, ox: i32, oy: i32, post: bool, step: bool, alpha: f32, t: u32) {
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
                if (step) {
                    bv = F[p.rold + i] - alpha * F[p.vq + i];
                } else {
                    bv = F[l.b + i];
                }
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
                        xv += F[c.x + at(c, tx, ty)];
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

// The tile's own cells (in the grid): their region index and layout index.
fn own_cell(l: L, ox: i32, oy: i32, k: u32) -> vec3<u32> {
    let lx = H + k % T;
    let ly = H + k / T;
    let gx = ox + i32(lx);
    let gy = oy + i32(ly);
    if (gx >= i32(l.w) || gy >= i32(l.h)) { return vec3<u32>(0u, 0u, 0u); }
    return vec3<u32>(1u, ly * R + lx, at(l, u32(gx), u32(gy)));
}

fn tile_store(l: L, out: u32, ox: i32, oy: i32, t: u32) {
    for (var k = t; k < T * T; k += WG) {
        let c = own_cell(l, ox, oy, k);
        if (c.x != 0u) { F[out + c.z] = sx[c.y]; }
    }
}

@compute @workgroup_size(16, 16)
fn k_down(@builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) li: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    if (finished(t)) { return; }
    let l = fine_of_p();
    let c = coarse_of_p();
    let ox = i32(wg.x * T) - i32(H);
    let oy = i32(wg.y * T) - i32(H);
    let step = p.step != 0u;
    var alpha = 0.0;
    if (step) { alpha = alpha_of(t); }
    tile_load(l, c, ox, oy, false, step, alpha, t);
    if (step) {
        // The new residual and answer for the tile's own cells; its
        // largest residual.
        var m = 0.0;
        for (var k = t; k < T * T; k += WG) {
            let q = own_cell(l, ox, oy, k);
            if (q.x != 0u) {
                F[l.b + q.z] = sb[q.y];
                F[p.vdx + q.z] += alpha * F[p.vd + q.z];
                m = max(m, abs(sb[q.y]));
            }
        }
        ra[t] = 0.0;
        rb[t] = 0.0;
        rc[t] = m;
        workgroupBarrier();
        reduce3(t);
        if (t == 0u) { F[p.pmax + wg.y * nw.x + wg.x] = rc[0]; }
    }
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
fn k_up(@builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    if (finished(t)) { return; }
    let l = fine_of_p();
    let c = coarse_of_p();
    let ox = i32(wg.x * T) - i32(H);
    let oy = i32(wg.y * T) - i32(H);
    tile_load(l, c, ox, oy, true, false, 0.0, t);
    tile_sweeps(p.sweeps, true, p.omega, ox + oy, t);
    tile_store(l, p.y, ox, oy, t);
    if (p.dots != 0u) {
        var zr = 0.0;
        var rz = 0.0;
        for (var k = t; k < T * T; k += WG) {
            let q = own_cell(l, ox, oy, k);
            if (q.x != 0u) {
                let z = sx[q.y];
                let r = sb[q.y];
                zr += z * (r - F[p.rold + q.z]);
                rz += z * r;
            }
        }
        ra[t] = zr;
        rb[t] = rz;
        rc[t] = 0.0;
        workgroupBarrier();
        reduce3(t);
        if (t == 0u) {
            let tile = wg.y * nw.x + wg.x;
            F[p.pzr + tile] = ra[0];
            F[p.rzb + tile] = rb[0];
        }
    }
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
            tx[fso + i] += tx[so + at(c, ax, ay)];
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

// ---- The direction ----

// β = z·(r − rold) / rold·zold (Polak–Ribière, ≥ 0; 0 the first time), from
// the tiles' sums; the largest residual into the history (and done, if
// within tol); then d = z + β·d, q = A·z + β·q (= A·d), and the
// workgroup's d·q.
@compute @workgroup_size(256)
fn k_direction(@builtin(global_invocation_id) g: vec3<u32>, @builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>) {
    if (finished(t)) { return; }
    var zr = 0.0;
    var rzo = 0.0;
    var m = 0.0;
    let first = p.first != 0u;
    for (var k = t; k < p.ntl; k += WG) {
        zr += F[p.pzr + k];
        rzo += F[p.rza + k];
    }
    // (The largest residual: the step's, or at the start the first's.)
    let mn = select(p.ntl, p.nwg, first);
    let mo = select(p.pmax, p.pm0, first);
    for (var k = t; k < mn; k += WG) { m = max(m, F[mo + k]); }
    ra[t] = zr;
    rb[t] = rzo;
    rc[t] = m;
    workgroupBarrier();
    reduce3(t);
    let beta = select(select(0.0, max(ra[0] / rb[0], 0.0), rb[0] > 0.0), 0.0, first);
    if (t == 0u && wg.x == 0u) {
        if (first) {
            if (rc[0] <= F[p.scal + S_TOL]) { F[p.scal + S_DONE] = 1.0; }
        } else {
            let k = u32(F[p.scal + S_ITER]);
            F[p.scal + S_HIST + k] = rc[0];
            F[p.scal + S_ITER] = f32(k + 1u);
            if (rc[0] <= F[p.scal + S_TOL]) { F[p.scal + S_DONE] = 1.0; }
        }
    }
    workgroupBarrier();
    let i = g.x;
    let l = fine_of_p();
    var s = 0.0;
    if (i < p.n) {
        var az = 0.0;
        if (F[l.rest + i] >= 0.0) {
            let c = xy_of(l, i);
            az = apply(l, c.x, c.y, i, p.vz);
            if (p.wrap != 0u) {
                if (c.x == 0u && l.w > 1u) { az -= F[p.sxo + c.y] * F[p.vz + at(l, l.w - 1u, c.y)]; }
                if (c.x == l.w - 1u && l.w > 1u) { az -= F[p.sxo + c.y] * F[p.vz + at(l, 0u, c.y)]; }
                if (c.y == 0u && l.h > 1u) { az -= F[p.syo + c.x] * F[p.vz + at(l, c.x, l.h - 1u)]; }
                if (c.y == l.h - 1u && l.h > 1u) { az -= F[p.syo + c.x] * F[p.vz + at(l, c.x, 0u)]; }
            }
        }
        let z = F[p.vz + i];
        var d = z;
        var q = az;
        if (first) {
            F[p.vdx + i] = 0.0;
        } else {
            d += beta * F[p.vd + i];
            q += beta * F[p.vq + i];
        }
        F[p.vd + i] = d;
        F[p.vq + i] = q;
        s = d * q;
    }
    ra[t] = s;
    rb[t] = 0.0;
    rc[t] = 0.0;
    workgroupBarrier();
    reduce3(t);
    if (t == 0u) { F[p.pdq + wg.x] = ra[0]; }
}

// ---- The start ----

// The first residual, b − A·x (x the first guess, at p.xg; wrapped edges'
// couplings too), into p.r0, and its largest by workgroups; the answer's
// change dx from 0.
@compute @workgroup_size(256)
fn k_start(@builtin(global_invocation_id) g: vec3<u32>, @builtin(local_invocation_index) t: u32, @builtin(workgroup_id) wg: vec3<u32>) {
    let i = g.x;
    let l = fine_of_p();
    var m = 0.0;
    if (i < p.n) {
        var r = 0.0;
        if (F[l.rest + i] >= 0.0) {
            let c = xy_of(l, i);
            var ax = apply(l, c.x, c.y, i, p.xg);
            if (p.wrap != 0u) {
                if (c.x == 0u && l.w > 1u) { ax -= F[p.sxo + c.y] * F[p.xg + at(l, l.w - 1u, c.y)]; }
                if (c.x == l.w - 1u && l.w > 1u) { ax -= F[p.sxo + c.y] * F[p.xg + at(l, 0u, c.y)]; }
                if (c.y == 0u && l.h > 1u) { ax -= F[p.syo + c.x] * F[p.xg + at(l, c.x, l.h - 1u)]; }
                if (c.y == l.h - 1u && l.h > 1u) { ax -= F[p.syo + c.x] * F[p.xg + at(l, c.x, 0u)]; }
            }
            r = F[p.b0 + i] - ax;
        }
        F[p.r0 + i] = r;
        F[p.vdx + i] = 0.0;
        m = abs(r);
    }
    ra[t] = 0.0;
    rb[t] = 0.0;
    rc[t] = m;
    workgroupBarrier();
    reduce3(t);
    if (t == 0u) { F[p.pm0 + wg.x] = rc[0]; }
}
