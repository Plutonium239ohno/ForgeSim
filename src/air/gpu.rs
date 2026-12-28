//! The air step on the GPU: everything between gathering the world's gas
//! into the air grid and handing it back (the faces' flows, the pressure
//! equations, the coarser grids, the solve, the push, the gas's shares,
//! what each cell is left with: `flow`'s work, in `gpu.wgsl`), in one
//! submission. Up go the air grid's cells and faces as gathered (about 60
//! bytes a cell), back come the faces' flows and what each cell is left
//! with (24).
//!
//! The CPU's buffers stay the truth (the GPU's are worked out afresh each
//! step from them), so the CPU can take over at any step.

use super::*;
use crate::airgpu::{self, Cmd, Device, Pipe, Solver};
use std::sync::atomic::Ordering::Relaxed;

/// The kernels, in `gpu.wgsl` (their index: `Pipe::Air`).
pub const KERNELS: [&str; 10] = ["k_faces", "k_assemble", "k_groups", "k_agg", "k_coarse_eq", "k_correct", "k_balance", "k_settle", "k_limit", "k_carry"];
const FACES: usize = 0;
const ASSEMBLE: usize = 1;
const GROUPS: usize = 2;
const AGG: usize = 3;
const COARSE_EQ: usize = 4;
const CORRECT: usize = 5;
const BALANCE: usize = 6;
const SETTLE: usize = 7;
const LIMIT: usize = 8;
const CARRY: usize = 9;

/// Passes settling the shares, at most (even: the answer ends in sh0).
const SETTLE_PASSES: usize = 12;

/// The constants the kernels share with the CPU's code.
pub fn header() -> String {
    format!(
        "const GAMMA: f32 = {GAMMA:?};\nconst P_MIN: f32 = {P_MIN:?};\nconst P_MAX: f32 = {P_MAX:?};\nconst RHO_MIN: f32 = {RHO_MIN:?};\nconst BUOYANCY: f32 = {BUOYANCY:?};\nconst TURBINE_DRAG: f32 = {TURBINE_DRAG:?};\nconst F_OPEN: u32 = {F_OPEN}u;\nconst F_POWDER: u32 = {F_POWDER}u;\nconst F_VAPOUR: u32 = {F_VAPOUR}u;\nconst F_FAN: u32 = {F_FAN}u;\nconst F_TURBINE: u32 = {F_TURBINE}u;\nconst F_SEALED: u32 = {F_SEALED}u;\nconst CT: u32 = {CT}u;\n"
    )
}

/// Fields of the parameter block (u32 indices into A: see the shader).
#[allow(dead_code)]
mod af {
    pub const W: usize = 0;
    pub const H: usize = 1;
    pub const TW: usize = 2;
    pub const WRAP: usize = 3;
    pub const VOID: usize = 4;
    pub const HEAT: usize = 5;
    pub const N: usize = 6;
    pub const NX: usize = 7;
    pub const NY: usize = 8;
    pub const HE0: usize = 9;
    pub const K: usize = 10;
    pub const STW: usize = 11;
    pub const STH: usize = 12;
    // B: 13..37.
    pub const G: usize = 13;
    // U: 38..42; F: 43..51.
    pub const CF: usize = 38;
    pub const CE0: usize = 43;
    pub const DT: usize = 52;
    pub const DAMP: usize = 53;
    pub const POROUS: usize = 54;
    pub const FAN_ACC: usize = 55;
    pub const FAN_SPEED: usize = 56;
    pub const VMAX: usize = 57;
    pub const A0: usize = 58;
    pub const KD: usize = 59;
    pub const O2_AMB: usize = 60;
    pub const STOL: usize = 61;
    pub const FINE: usize = 62;
    pub const COARSE: usize = 70;
    pub const END: usize = 77;
}

/// Offsets (floats) of the air grid's arrays in B, in the order of the
/// shader's A.
#[derive(Clone, Copy, Default)]
struct Lay {
    g: u32,
    p: u32,
    tg: u32,
    o2: u32,
    soot: u32,
    phi: u32,
    grav: u32,
    fan: u32,
    ax: u32,
    ay: u32,
    fu: u32,
    fv: u32,
    nfu: u32,
    nfv: u32,
    bu: u32,
    bv: u32,
    qpx: u32,
    qpy: u32,
    qfx: u32,
    qfy: u32,
    sh0: u32,
    sh1: u32,
    bal: u32,
    lam: u32,
    out: u32,
    /// Each cell's four faces' gas out (right after `out`: the shader
    /// finds it there).
    mf: u32,
}

/// A world's air step on the GPU.
pub struct Gpu {
    w: usize,
    h: usize,
    solver: Solver,
    lay: Lay,
    /// Offsets in U: flags, tiles, tiles moved (two), groups.
    u_cf: u32,
    u_tiles: u32,
    u_mv: [u32; 2],
    u_grp: u32,
    tw: usize,
    th: usize,
    stw: usize,
    sth: usize,
    b: wgpu::Buffer,
    u: wgpu::Buffer,
    c: wgpu::Buffer,
    stage: wgpu::Buffer,
    uni: wgpu::Buffer,
    group: wgpu::BindGroup,
    /// The blocks: the base, per coarser grid (its coarsening), per
    /// settling pass, and for what comes after the settling.
    nblocks: usize,
    /// The solve's blocks' wrap flag, as last set.
    wrap: Option<bool>,
    /// The air grid's shape as last sent up (open shares, gravity, fans,
    /// faces' open shares: φ to ay in B), to send only what changed.
    fixed: Vec<f32>,
}

/// A slot for a world's GPU air (not copied with the world: a copy makes
/// its own).
#[derive(Default)]
pub struct Slot(Option<Box<Gpu>>);

impl Clone for Slot {
    fn clone(&self) -> Self {
        Slot(None)
    }
}

/// What a step needs from the CPU besides the air grid.
pub struct Step<'a> {
    /// Tiles (of the world's TILE cells): 1 awake, 2 worked on.
    pub tiles: &'a [u32],
    pub dt: f32,
    pub push: &'a flow::Push,
    pub wrap: bool,
    pub void: bool,
    /// The pressure solve's coupling scale, the push's, the outside's
    /// oxygen; the solve's most iterations.
    pub a0: f32,
    pub kd: f32,
    pub o2_amb: f32,
    pub most: usize,
}

fn groups_for(threads: usize) -> [u32; 2] {
    let wg = threads.div_ceil(256).max(1);
    if wg <= 65535 {
        [wg as u32, 1]
    } else {
        let x = 32768usize;
        [x as u32, wg.div_ceil(x) as u32]
    }
}

impl Gpu {
    fn new(d: &Device, w: usize, h: usize, tw: usize, th: usize) -> Gpu {
        let dims = airgpu::grid_sizes(w, h);
        let solver = Solver::new(d, &dims);
        let n = w * h;
        let (nx, ny) = ((w + 1) * h, w * (h + 1));
        let mut off = 0u32;
        let mut take = |k: usize| {
            let o = off;
            off += k as u32;
            o
        };
        let lay = Lay {
            g: take(n),
            p: take(n),
            tg: take(n),
            o2: take(n),
            soot: take(n),
            phi: take(n),
            grav: take(2 * n),
            fan: take(2 * n),
            ax: take(nx),
            ay: take(ny),
            fu: take(nx),
            fv: take(ny),
            out: take(4 * n),
            mf: take(4 * n),
            nfu: take(nx),
            nfv: take(ny),
            bu: take(nx),
            bv: take(ny),
            qpx: take(4 * nx),
            qpy: take(4 * ny),
            qfx: take(4 * nx),
            qfy: take(4 * ny),
            sh0: take(3 * n),
            sh1: take(3 * n),
            bal: take(8 * n),
            lam: take(n),
        };
        // (The shader finds the faces' gas out right after `out`.)
        debug_assert_eq!(lay.mf, lay.out + 4 * n as u32);
        let bsize = off as u64 * 4;
        let (stw, sth) = (w.div_ceil(32), h.div_ceil(32));
        let mut uoff = 0u32;
        let mut utake = |k: usize| {
            let o = uoff;
            uoff += k as u32;
            o
        };
        let u_cf = utake(n.div_ceil(4));
        let u_tiles = utake(tw * th);
        let u_mv = [utake(stw * sth), utake(stw * sth)];
        let u_grp = utake(dims.get(1).map_or(1, |&(a, b)| a * b));
        let usize_ = uoff as u64 * 4;
        let dev = &d.device;
        let mk = |usage: wgpu::BufferUsages, size: u64| dev.create_buffer(&wgpu::BufferDescriptor { label: None, size: size.max(16), usage, mapped_at_creation: false });
        let st = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC;
        let b = mk(st, bsize);
        let u = mk(st, usize_);
        let c = mk(st, SETTLE_PASSES as u64 * 4);
        // Back: the faces' flows and what each cell is left with, then the
        // solve's scalars, then the settling's counters.
        let back = (nx + ny + 8 * n + 8 + airgpu::MOST) as u64 * 4 + SETTLE_PASSES as u64 * 4;
        let stage = mk(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, back);
        let nblocks = 1 + (dims.len() - 1) + SETTLE_PASSES + 1;
        let uni = mk(wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, nblocks as u64 * airgpu::AIR_BLOCK);
        let group = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &d.air_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &uni, offset: 0, size: wgpu::BufferSize::new(airgpu::AIR_BLOCK) }) },
                wgpu::BindGroupEntry { binding: 1, resource: solver.f.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: solver.ag.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: b.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: u.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: c.as_entire_binding() },
            ],
        });
        Gpu { w, h, solver, lay, u_cf, u_tiles, u_mv, u_grp, tw, th, stw, sth, b, u, c, stage, uni, group, nblocks, wrap: None, fixed: Vec::new() }
    }

    /// The parameter blocks for this step.
    fn blocks(&self, s: &Step, heat: bool) -> Vec<u8> {
        let (w, h) = (self.w, self.h);
        let l = &self.lay;
        let sv = &self.solver;
        let l0 = sv.lv[0];
        let mut base = [0u32; 128];
        let ints = [w, h, self.tw, s.wrap as usize, s.void as usize, heat as usize, w * h, (w + 1) * h, w * (h + 1), w.div_ceil(2), 0, self.stw, self.sth];
        for (k, v) in ints.iter().enumerate() {
            base[af::W + k] = *v as u32;
        }
        let offs = [l.g, l.p, l.tg, l.o2, l.soot, l.phi, l.grav, l.fan, l.ax, l.ay, l.fu, l.fv, l.nfu, l.nfv, l.bu, l.bv, l.qpx, l.qpy, l.qfx, l.qfy, l.sh0, l.sh1, l.bal, l.lam, l.out];
        base[af::G..af::G + offs.len()].copy_from_slice(&offs);
        base[af::CF..af::CF + 5].copy_from_slice(&[self.u_cf, self.u_tiles, self.u_mv[0], self.u_mv[1], self.u_grp]);
        base[af::CE0..af::CE0 + 9].copy_from_slice(&[l0.ce, l0.cs, l0.rest, l0.mass, l0.b, sv.xg, sv.vdx, sv.sxo, sv.syo]);
        let p = s.push;
        let fl = [s.dt, p.damp, p.porous, p.fan_acc, p.fan_speed, p.vmax, s.a0, s.kd, s.o2_amb, SHARE_TOL];
        for (k, v) in fl.iter().enumerate() {
            base[af::DT + k] = v.to_bits();
        }
        debug_assert!(af::END <= 128);
        let mut out: Vec<[u32; 128]> = vec![base];
        for k in 1..sv.lv.len() {
            let (f, c) = (sv.lv[k - 1], sv.lv[k]);
            let mut b = base;
            b[af::FINE..af::FINE + 8].copy_from_slice(&[f.w, f.h, f.he, f.ce, f.cs, f.rest, f.mass, f.agg]);
            b[af::COARSE..af::COARSE + 7].copy_from_slice(&[c.w, c.h, c.he, c.ce, c.cs, c.rest, c.mass]);
            out.push(b);
        }
        for k in 0..=SETTLE_PASSES {
            let mut b = base;
            b[af::K] = k as u32;
            out.push(b);
        }
        debug_assert_eq!(out.len(), self.nblocks);
        let mut bytes = vec![0u8; out.len() * airgpu::AIR_BLOCK as usize];
        for (k, b) in out.iter().enumerate() {
            bytes[k * airgpu::AIR_BLOCK as usize..k * airgpu::AIR_BLOCK as usize + 512].copy_from_slice(bytemuck::cast_slice(b));
        }
        bytes
    }

    /// The dispatches before the solve: the faces, the equations, the
    /// coarser grids.
    fn before(&self, c: &mut Vec<Cmd>) {
        let (w, h) = (self.w, self.h);
        let faces = groups_for((w + 1) * h + w * (h + 1));
        c.push(Cmd { pipe: Pipe::Air(FACES), block: 0, groups: faces, tag: "faces" });
        c.push(Cmd { pipe: Pipe::Air(ASSEMBLE), block: 0, groups: groups_for(w * h), tag: "assemble" });
        let lv = &self.solver.lv;
        for k in 1..lv.len() {
            let (f, cc) = (lv[k - 1], lv[k]);
            let block = k as u32;
            c.push(Cmd { pipe: Pipe::Air(GROUPS), block, groups: groups_for((cc.w * cc.h) as usize), tag: "groups" });
            c.push(Cmd { pipe: Pipe::Air(AGG), block, groups: groups_for((f.w * f.h) as usize), tag: "agg" });
            c.push(Cmd { pipe: Pipe::Air(COARSE_EQ), block, groups: groups_for((cc.w * cc.h) as usize), tag: "coarse eq" });
        }
    }

    /// The dispatches after the solve: the push, the shares, what's left.
    fn after(&self, c: &mut Vec<Cmd>) {
        let (w, h) = (self.w, self.h);
        let first_settle = self.solver.lv.len() as u32;
        c.push(Cmd { pipe: Pipe::Air(CORRECT), block: 0, groups: groups_for((w + 1) * h + w * (h + 1)), tag: "correct" });
        c.push(Cmd { pipe: Pipe::Air(BALANCE), block: 0, groups: groups_for(w * h), tag: "balance" });
        for k in 0..SETTLE_PASSES {
            c.push(Cmd { pipe: Pipe::Air(SETTLE), block: first_settle + k as u32, groups: [self.stw as u32, self.sth as u32], tag: "settle" });
        }
        let last = first_settle + SETTLE_PASSES as u32;
        c.push(Cmd { pipe: Pipe::Air(LIMIT), block: last, groups: groups_for(w * h), tag: "limit" });
        c.push(Cmd { pipe: Pipe::Air(CARRY), block: last, groups: groups_for(w * h), tag: "carry" });
    }

    /// Submit dispatches, copy back, wait. Returns (the solve's history of
    /// its largest residual, whether it's done, the settling's passes).
    /// Send a round of work off (its results read by `collect`).
    fn submit(&self, d: &Device, cmds: &[Cmd]) {
        let t0 = std::time::Instant::now();
        let mut enc = d.device.create_command_encoder(&Default::default());
        enc.clear_buffer(&self.c, 0, None);
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
            airgpu::record(d, &self.solver, &self.group, &mut pass, cmds);
        }
        let (n, nx, ny) = (self.w * self.h, (self.w + 1) * self.h, self.w * (self.h + 1));
        let flows = (nx + ny + 8 * n) as u64 * 4;
        enc.copy_buffer_to_buffer(&self.b, self.lay.fu as u64 * 4, &self.stage, 0, flows);
        let scal = (8 + airgpu::MOST) as u64 * 4;
        enc.copy_buffer_to_buffer(&self.solver.f, self.solver.scal as u64 * 4, &self.stage, flows, scal);
        enc.copy_buffer_to_buffer(&self.c, 0, &self.stage, flows + scal, SETTLE_PASSES as u64 * 4);
        d.queue.submit([enc.finish()]);
        self.stage.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        airgpu::add(1, t0);
    }

    /// Wait for the round sent off, and read its results: the faces' flows,
    /// the cells' shares, the solve's history, whether it's done, and the
    /// settling's passes.
    fn collect(&self, d: &Device, fu: &mut [f32], fv: &mut [f32], out: &mut [[f32; 4]], mf: &mut [[f32; 4]]) -> (Vec<f32>, bool, usize) {
        let (n, nx, ny) = (self.w * self.h, (self.w + 1) * self.h, self.w * (self.h + 1));
        let t1 = std::time::Instant::now();
        let slice = self.stage.slice(..);
        let _ = d.device.poll(wgpu::PollType::wait_indefinitely());
        airgpu::add(2, t1);
        let t2 = std::time::Instant::now();
        let got = {
            let data = slice.get_mapped_range().expect("mapped");
            let all: &[f32] = bytemuck::cast_slice(&data);
            fu.copy_from_slice(&all[..nx]);
            fv.copy_from_slice(&all[nx..nx + ny]);
            out.copy_from_slice(bytemuck::cast_slice(&all[nx + ny..nx + ny + 4 * n]));
            mf.copy_from_slice(bytemuck::cast_slice(&all[nx + ny + 4 * n..nx + ny + 8 * n]));
            let sc = &all[nx + ny + 8 * n..];
            let iters = (sc[3] as usize).min(airgpu::MOST);
            let done = sc[4] != 0.0;
            let counts: &[u32] = bytemuck::cast_slice(&sc[8 + airgpu::MOST..8 + airgpu::MOST + SETTLE_PASSES]);
            let passes = counts.iter().position(|&c| c == 0).map_or(SETTLE_PASSES, |k| k + 1);
            (sc[8..8 + iters].to_vec(), done, passes)
        };
        self.stage.unmap();
        airgpu::add(3, t2);
        got
    }
}

/// Work sent off to the GPU, to be waited for by `finish`.
pub struct Pending {
    cmds: Vec<Cmd>,
    issued: usize,
    most: usize,
}

/// The air step's work on the air grid, sent off to the GPU: `co` as
/// gathered and the faces' flows `fu`, `fv` go up. None if there's no GPU
/// (the CPU does it). The CPU is free till `finish`.
pub fn begin(slot: &mut Slot, co: &coarse::Coarse, fu: &[f32], fv: &[f32], s: &Step, heat: bool) -> Option<Pending> {
    if crate::airmg::cpu_only() {
        return None;
    }
    let d = airgpu::device()?;
    let (w, h) = (co.w, co.h);
    let (tw, th) = (w.div_ceil(CT), h.div_ceil(CT));
    if !slot.0.as_ref().is_some_and(|g| g.w == w && g.h == h && g.tw == tw && g.th == th) {
        slot.0 = Some(Box::new(Gpu::new(d, w, h, tw, th)));
    }
    let g = slot.0.as_mut().unwrap();
    let t0 = std::time::Instant::now();
    let q = &d.queue;
    let l = g.lay;
    // The air grid up: what changes every step (g to soot, and the faces'
    // flows) in stretches of B, filled by all the threads straight into
    // the queue's staging memory; its shape (φ to ay) only where it
    // changed since it was last sent.
    let up = |q: &wgpu::Queue, at: u32, srcs: &[&[f32]]| -> Option<()> {
        let total: usize = srcs.iter().map(|s| s.len()).sum();
        let mut view = q.write_buffer_with(&g.b, at as u64 * 4, wgpu::BufferSize::new(total as u64 * 4)?)?;
        let mut rest = view.slice(..);
        let mut parts = Vec::with_capacity(srcs.len());
        for &src in srcs {
            let (a, b) = rest.split_at(src.len() * 4);
            parts.push((a, src));
            rest = b;
        }
        parts.into_par_iter().for_each(|(mut dst, src)| dst.copy_from_slice(bytemuck::cast_slice(src)));
        Some(())
    };
    debug_assert_eq!(l.g as usize + co.g.len() * 5, l.phi as usize);
    up(q, l.g, &[&co.g, &co.p, &co.tg, &co.o2, &co.soot])?;
    up(q, l.fu, &[fu, fv])?;
    {
        let shape: [&[f32]; 5] = [&co.phi, bytemuck::cast_slice(&co.grav), bytemuck::cast_slice(&co.fan), &co.ax, &co.ay];
        let total: usize = shape.iter().map(|s| s.len()).sum();
        debug_assert_eq!(l.phi as usize + total, l.fu as usize);
        let fresh = g.fixed.len() != total;
        if fresh {
            g.fixed = shape.concat();
            q.write_buffer(&g.b, l.phi as u64 * 4, bytemuck::cast_slice(&g.fixed));
        } else {
            // (Compared a chunk at a time, side by side; the chunks that
            // differ sent, runs of them together.)
            const CHUNK: usize = 1024;
            let mut offs = Vec::with_capacity(shape.len());
            let mut o = 0;
            for s in shape {
                offs.push(o);
                o += s.len();
            }
            let fixed = &mut g.fixed;
            let changed: Vec<bool> = fixed
                .par_chunks_mut(CHUNK)
                .enumerate()
                .map(|(c, dst)| {
                    let a = c * CHUNK;
                    let mut diff = false;
                    for (k, s) in shape.iter().enumerate() {
                        let (s0, s1) = (offs[k], offs[k] + s.len());
                        let (lo, hi) = (a.max(s0), (a + dst.len()).min(s1));
                        if lo < hi {
                            let src = &s[lo - s0..hi - s0];
                            let d = &mut dst[lo - a..hi - a];
                            if d != src {
                                d.copy_from_slice(src);
                                diff = true;
                            }
                        }
                    }
                    diff
                })
                .collect();
            let mut c = 0;
            while c < changed.len() {
                if !changed[c] {
                    c += 1;
                    continue;
                }
                let start = c;
                while c < changed.len() && changed[c] {
                    c += 1;
                }
                let (a, b) = (start * CHUNK, (c * CHUNK).min(total));
                q.write_buffer(&g.b, (l.phi as usize + a) as u64 * 4, bytemuck::cast_slice(&g.fixed[a..b]));
            }
        }
    }
    // (Flags as bytes, padded to whole words.)
    let mut cf = co.cf.clone();
    cf.resize(cf.len().div_ceil(4) * 4, 0);
    q.write_buffer(&g.u, g.u_cf as u64 * 4, &cf);
    q.write_buffer(&g.u, g.u_tiles as u64 * 4, bytemuck::cast_slice(s.tiles));
    q.write_buffer(&g.uni, 0, &g.blocks(s, heat));
    if g.wrap != Some(s.wrap) {
        g.solver.set_wrap(d, s.wrap);
        g.wrap = Some(s.wrap);
    }
    g.solver.reset(d, SOLVE_TOL);
    airgpu::add(0, t0);
    airgpu::TIMES[5].fetch_add(1, Relaxed);
    let most = s.most.min(airgpu::MOST);
    let want = g.solver.want(most);
    let mut cmds = Vec::new();
    g.before(&mut cmds);
    g.solver.commands(0, want, &mut cmds);
    g.after(&mut cmds);
    if std::env::var_os("FORGE_GPU_PROFILE").is_some() {
        airgpu::profile(d, &g.solver, &g.group, &cmds);
    }
    airgpu::TIMES[4].fetch_add(1, Relaxed);
    g.submit(d, &cmds);
    Some(Pending { cmds, issued: want, most })
}

/// Wait for the work `begin` sent off: the faces' flows `fu`, `fv`
/// updated, each cell's gas, heat, oxygen and smoke shares left into
/// `out`. Returns the solve's iterations and the settling's passes, or
/// None if the GPU failed (the CPU does it; `fu`, `fv` may be lost).
pub fn finish(slot: &mut Slot, p: Pending, fu: &mut [f32], fv: &mut [f32], out: &mut [[f32; 4]], mf: &mut [[f32; 4]]) -> Option<(usize, usize)> {
    let d = airgpu::device()?;
    let g = slot.0.as_mut()?;
    let Pending { mut cmds, mut issued, most } = p;
    loop {
        let (hist, done, passes) = g.collect(d, fu, fv, out, mf);
        if d.failed.load(Relaxed) {
            return None;
        }
        let k = hist.len();
        if done || k >= most || !hist.last().is_some_and(|m| m.is_finite()) {
            g.solver.last = k;
            return Some((k, passes));
        }
        // More iterations, then all that comes after the solve again.
        let want = (k / 2).max(3).min(most - k);
        cmds.clear();
        g.solver.commands(issued, want, &mut cmds);
        g.after(&mut cmds);
        issued += want;
        airgpu::TIMES[4].fetch_add(1, Relaxed);
        g.submit(d, &cmds);
    }
}
