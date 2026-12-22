//! The air's pressure solve on the GPU (Vulkan, through wgpu): the same
//! equations and coarse grids as `airmg` (built there, on the CPU, each
//! step), solved by conjugate gradients with a multigrid V-cycle entirely
//! on the GPU (see `airgpu.wgsl`), the scalars kept there too: a round of
//! iterations is one submission and one readback.
//!
//! At the air grid's size a GPU's time goes mostly in starting each
//! dispatch, so the cycle's small grids are done in a single dispatch by
//! one workgroup, and each step guesses how many iterations it needs (as
//! many as the last, and one more) so as to wait on the GPU once.
//!
//! No GPU (or FORGE_AIR_CPU set): the CPU solves, as before.

use crate::airmg::Level;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Time in the solve's parts (ns, summed; for `profile`): see `PARTS`.
pub static TIMES: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
pub const PARTS: [&str; 6] = ["coarsen", "residual", "upload", "gpu wait", "rounds", "solves"];

pub(crate) fn add(k: usize, since: std::time::Instant) {
    TIMES[k].fetch_add(since.elapsed().as_nanos() as u64, Relaxed);
}
use std::sync::OnceLock;

/// Cells the one-workgroup tail of the cycle holds (its grids', summed:
/// TAIL in the shader).
const TAIL_CELLS: usize = 2040;
/// Shared memory a workgroup needs (the tiles': 7 arrays of 38² cells).
const SHARED: u32 = 7 * 1444 * 4;
/// Smoothing sweeps before and after each coarse correction, and on the
/// coarsest grid (and their over-relaxation).
const PRE: u32 = 3;
const POST: u32 = 3;
const COARSEST_SWEEPS: u32 = 6;
/// Sweeps before and after on the tail's grids.
const TAIL_SWEEPS: u32 = 2;
const COARSEST_OMEGA: f32 = 1.5;
/// Most iterations in a round (the history the scalars keep).
const MOST: usize = 400;
/// Parameter blocks: 256 bytes each (the dynamic offset's alignment).
const BLOCK: u64 = 256;
const WG: usize = 256;

/// The device, its queue and the pipelines (one for the program, shared
/// by every world).
struct Device {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    pipes: Pipes,
    /// Set if the device reported an error: the CPU solves from then on.
    failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

struct Pipes {
    down: wgpu::ComputePipeline,
    up: wgpu::ComputePipeline,
    tail: wgpu::ComputePipeline,
    direction: wgpu::ComputePipeline,
}

fn device() -> Option<&'static Device> {
    static D: OnceLock<Option<Device>> = OnceLock::new();
    D.get_or_init(|| {
        if std::env::var_os("FORGE_AIR_CPU").is_some() {
            return None;
        }
        let d = open();
        if d.is_none() {
            eprintln!("forge-sim: no GPU for the air's pressure solve; using the CPU");
        }
        d
    })
    .as_ref()
    .filter(|d| !d.failed.load(std::sync::atomic::Ordering::Relaxed))
}

fn open() -> Option<Device> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN | wgpu::Backends::METAL | wgpu::Backends::DX12, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).ok()?;
    // (A software rasteriser is no faster than the CPU's own solve.)
    if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
        return None;
    }
    let mut limits = wgpu::Limits::default();
    let al = adapter.limits();
    limits.max_storage_buffer_binding_size = al.max_storage_buffer_binding_size;
    limits.max_buffer_size = al.max_buffer_size;
    if al.max_compute_workgroup_storage_size < SHARED {
        return None;
    }
    limits.max_compute_workgroup_storage_size = al.max_compute_workgroup_storage_size;
    let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, required_features: features, ..Default::default() })).ok()?;
    let failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let f = failed.clone();
        device.on_uncaptured_error(std::sync::Arc::new(move |e| {
            eprintln!("forge-sim: GPU error in the air's solve ({e}); using the CPU");
            f.store(true, std::sync::atomic::Ordering::Relaxed);
        }));
    }
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("air solve"), source: wgpu::ShaderSource::Wgsl(include_str!("airgpu.wgsl").into()) });
    let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(BLOCK) },
                count: None,
            },
            storage(1, false),
            storage(2, true),
            storage(3, true),
        ],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
    let pipe = |name: &str| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(name), layout: Some(&pl), module: &module, entry_point: Some(name), compilation_options: Default::default(), cache: None })
    };
    let pipes = Pipes { down: pipe("k_down"), up: pipe("k_up"), tail: pipe("k_tail"), direction: pipe("k_direction") };
    if failed.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    Some(Device { device, queue, layout, pipes, failed })
}

/// Whether the GPU solves (there is one, and it hasn't failed).
pub fn available() -> bool {
    device().is_some()
}

/// Where a grid's arrays are (offsets in floats into F; agg into AG).
#[derive(Clone, Copy, Default)]
struct Lv {
    w: u32,
    h: u32,
    he: u32,
    ce: u32,
    cs: u32,
    rest: u32,
    x: u32,
    b: u32,
    agg: u32,
    /// Where smoothing after the coarse correction leaves its answer.
    y: u32,
}

/// A world's buffers on the GPU, laid out for its grids' sizes.
pub struct Solver {
    dims: Vec<(usize, usize)>,
    lv: Vec<Lv>,
    tail: usize,
    n: usize,
    nwg: usize,
    // Offsets of the residual (the first of the two it alternates
    // between), the answer, the wrapped edges' couplings, the scalars.
    vr: u32,
    vdx: u32,
    sxo: u32,
    syo: u32,
    scal: u32,
    f: wgpu::Buffer,
    ag: wgpu::Buffer,
    stage: wgpu::Buffer,
    uni: wgpu::Buffer,
    group: wgpu::BindGroup,
    // Parameter blocks: per grid between the finest and the tail,
    // smoothing down and up; the tail's; and the finest grid's down, up
    // and direction, for the start and for even and odd iterations.
    b_down: Vec<u32>,
    b_up: Vec<u32>,
    b_tail: u32,
    b_fine: [[u32; 3]; 3],
    /// Iterations the last solve took.
    last: usize,
}

/// A slot for a world's solver (not copied with the world: a copy makes
/// its own when it solves).
#[derive(Default)]
pub struct Slot(pub Option<Box<Solver>>);

impl Clone for Slot {
    fn clone(&self) -> Self {
        Slot(None)
    }
}

/// Parameter block fields (u32 indices into P: see the shader).
mod pf {
    pub const COARSE: usize = 9;
    pub const Y: usize = 17;
    pub const SWEEPS: usize = 18;
    pub const OMEGA: usize = 19;
    pub const N: usize = 20;
    pub const VZ: usize = 21;
    pub const VD: usize = 22;
    pub const VQ: usize = 23;
    pub const VDX: usize = 24;
    pub const ROLD: usize = 25;
    pub const SCAL: usize = 26;
    pub const NWG: usize = 27;
    pub const NTL: usize = 28;
    pub const PDQ: usize = 29;
    pub const PMAX: usize = 30;
    pub const PZR: usize = 31;
    pub const RZA: usize = 32;
    pub const RZB: usize = 33;
    pub const STEP: usize = 34;
    pub const DOTS: usize = 35;
    pub const FIRST: usize = 36;
    pub const SXO: usize = 37;
    pub const SYO: usize = 38;
    pub const WRAP: usize = 39;
    pub const TAIL: usize = 40;
    pub const NLEV: usize = 41;
    pub const TPRE: usize = 42;
    pub const TPOST: usize = 43;
    pub const CSWEEPS: usize = 44;
    pub const COMEGA: usize = 45;
}

fn tiles(w: usize, h: usize) -> [u32; 2] {
    [w.div_ceil(32) as u32, h.div_ceil(32) as u32]
}

impl Solver {
    fn new(d: &Device, levels: &[Level]) -> Solver {
        let dims: Vec<(usize, usize)> = levels.iter().map(|l| (l.w, l.h)).collect();
        let n = levels[0].w * levels[0].h;
        let nwg = n.div_ceil(WG);
        let [tx, ty] = tiles(levels[0].w, levels[0].h);
        let ntl = (tx * ty) as usize;
        let mut off = 0u32;
        let mut take = |k: usize| {
            let o = off;
            off += k as u32;
            o
        };
        let mut lv = Vec::new();
        let mut agg = 0u32;
        for (k, l) in levels.iter().enumerate() {
            let c = l.w * l.h;
            let v = Lv { w: l.w as u32, h: l.h as u32, he: l.he as u32, ce: take(c), cs: take(c), rest: take(c), x: take(c), b: take(c), agg, y: take(c) };
            if k + 1 < levels.len() {
                agg += c as u32;
            }
            lv.push(v);
        }
        let rv = [take(n), take(n)];
        let vz = take(n);
        let vd = take(n);
        let vq = take(n);
        let vdx = take(n);
        let sxo = take(levels[0].h);
        let syo = take(levels[0].w);
        let scal = take(8 + MOST + 8);
        let pdq = take(nwg);
        let pmax = take(ntl);
        let pzr = take(ntl);
        let rz = [take(ntl), take(ntl)];
        let total = off as usize;
        // The tail: the most grids from the coarsest up whose cells fit
        // in its shared memory together (never the finest: its kernels do
        // the conjugate gradients' work too).
        let tail = {
            let mut k = levels.len() - 1;
            let mut sum = levels[k].w * levels[k].h;
            while k > 1 && sum + levels[k - 1].w * levels[k - 1].h <= TAIL_CELLS {
                k -= 1;
                sum += levels[k].w * levels[k].h;
            }
            k
        };
        // Each grid's answer from the cycle: in y above the tail, x in it.
        let answer = |k: usize| if k < tail { lv[k].y } else { lv[k].x };

        let dev = &d.device;
        let mk = |usage: wgpu::BufferUsages, size: u64| dev.create_buffer(&wgpu::BufferDescriptor { label: None, size: size.max(16), usage, mapped_at_creation: false });
        let f = mk(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC, total as u64 * 4);
        let ag = mk(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, agg.max(1) as u64 * 4);
        let lvb = mk(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, (lv.len() * 9 * 4) as u64);
        let stage = mk(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, ((n + 8 + MOST) * 4) as u64);
        let flat: Vec<u32> = lv.iter().flat_map(|l| [l.w, l.h, l.he, l.ce, l.cs, l.rest, l.x, l.b, l.agg]).collect();
        d.queue.write_buffer(&lvb, 0, bytemuck::cast_slice(&flat));

        // The parameter blocks.
        let mut base = [0u32; 64];
        for (k, v) in [
            (pf::OMEGA, 1.0f32.to_bits()),
            (pf::N, n as u32),
            (pf::VZ, vz),
            (pf::VD, vd),
            (pf::VQ, vq),
            (pf::VDX, vdx),
            (pf::SCAL, scal),
            (pf::NWG, nwg as u32),
            (pf::NTL, ntl as u32),
            (pf::PDQ, pdq),
            (pf::PMAX, pmax),
            (pf::PZR, pzr),
            (pf::SXO, sxo),
            (pf::SYO, syo),
            (pf::TAIL, tail as u32),
            (pf::NLEV, levels.len() as u32),
            (pf::TPRE, TAIL_SWEEPS),
            (pf::TPOST, TAIL_SWEEPS),
            (pf::CSWEEPS, COARSEST_SWEEPS),
            (pf::COMEGA, COARSEST_OMEGA.to_bits()),
        ] {
            base[k] = v;
        }
        let grid = |b: &mut [u32; 64], at: usize, l: &Lv| b[at..at + 8].copy_from_slice(&[l.w, l.h, l.he, l.ce, l.cs, l.rest, l.x, l.b]);
        let mut blocks: Vec<[u32; 64]> = Vec::new();
        let mut push = |b: [u32; 64]| {
            blocks.push(b);
            (blocks.len() - 1) as u32
        };
        // A grid's down and up blocks (b_in: where its b is).
        let pair = |k: usize, b_in: u32| {
            let mut b = base;
            let mut l = lv[k];
            l.b = b_in;
            grid(&mut b, 0, &l);
            b[8] = l.agg;
            grid(&mut b, pf::COARSE, &lv[k + 1]);
            b[pf::Y] = if k == 0 { vz } else { l.y };
            let mut down = b;
            down[pf::SWEEPS] = PRE;
            let mut up = b;
            up[pf::SWEEPS] = POST;
            up[pf::COARSE + 6] = answer(k + 1);
            (down, up)
        };
        let (mut b_down, mut b_up) = (Vec::new(), Vec::new());
        for k in 1..tail {
            let (dn, up) = pair(k, lv[k].b);
            b_down.push(push(dn));
            b_up.push(push(up));
        }
        let b_tail = push(base);
        // The finest grid: [start, even, odd] × [down, up, direction]. At
        // the start the residual is rv[0]; iteration k steps from rv[k % 2]
        // into rv[(k + 1) % 2], r·z from rz[k % 2] into rz[(k + 1) % 2].
        let mut b_fine = [[0u32; 3]; 3];
        for (m, bf) in b_fine.iter_mut().enumerate() {
            let (rold, rnew, rza, rzb) = match m {
                0 => (rv[0], rv[0], rz[1], rz[0]),
                1 => (rv[0], rv[1], rz[0], rz[1]),
                _ => (rv[1], rv[0], rz[1], rz[0]),
            };
            let (mut dn, mut up) = pair(0, rnew);
            for b in [&mut dn, &mut up] {
                b[pf::ROLD] = rold;
                b[pf::RZA] = rza;
                b[pf::RZB] = rzb;
            }
            dn[pf::STEP] = (m > 0) as u32;
            up[pf::DOTS] = 1;
            let mut dir = dn;
            dir[pf::STEP] = 0;
            dir[pf::FIRST] = (m == 0) as u32;
            *bf = [push(dn), push(up), push(dir)];
        }
        let uni = mk(wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, blocks.len() as u64 * BLOCK);
        let mut bytes = vec![0u8; blocks.len() * BLOCK as usize];
        for (k, b) in blocks.iter().enumerate() {
            bytes[k * BLOCK as usize..(k + 1) * BLOCK as usize].copy_from_slice(bytemuck::cast_slice(b));
        }
        d.queue.write_buffer(&uni, 0, &bytes);
        let group = dev.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &d.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &uni, offset: 0, size: wgpu::BufferSize::new(BLOCK) }) },
                wgpu::BindGroupEntry { binding: 1, resource: f.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: ag.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: lvb.as_entire_binding() },
            ],
        });
        // (lvb is kept alive by the bind group.)
        Solver { dims, lv, tail, n, nwg, vr: rv[0], vdx, sxo, syo, scal, f, ag, stage, uni, group, b_down, b_up, b_tail, b_fine, last: 4 }
    }

    /// The wrap flag in every block (it can change with the settings).
    fn set_wrap(&self, d: &Device, wrap: bool) {
        let nb = self.uni.size() / BLOCK;
        for k in 0..nb {
            d.queue.write_buffer(&self.uni, k * BLOCK + pf::WRAP as u64 * 4, bytemuck::cast_slice(&[wrap as u32]));
        }
    }

    /// The dispatches of a round: from iteration `from` (0: the start, the
    /// first cycle and direction), `iters` iterations.
    fn commands(&self, from: usize, iters: usize) -> Vec<Cmd> {
        let mut c = Vec::new();
        let (w, h) = self.dims[0];
        let start = (from == 0).then_some(0);
        for m in start.into_iter().chain((from..from + iters).map(|i| 1 + i % 2)) {
            let [dn, up, dir] = self.b_fine[m];
            c.push(Cmd { pipe: K::Down, block: dn, groups: tiles(w, h), tag: "down 0" });
            for k in 1..self.tail {
                let (w, h) = self.dims[k];
                c.push(Cmd { pipe: K::Down, block: self.b_down[k - 1], groups: tiles(w, h), tag: "down" });
            }
            c.push(Cmd { pipe: K::Tail, block: self.b_tail, groups: [1, 1], tag: "tail" });
            for k in (1..self.tail).rev() {
                let (w, h) = self.dims[k];
                c.push(Cmd { pipe: K::Up, block: self.b_up[k - 1], groups: tiles(w, h), tag: "up" });
            }
            c.push(Cmd { pipe: K::Up, block: up, groups: tiles(w, h), tag: "up 0" });
            c.push(Cmd { pipe: K::Direction, block: dir, groups: [self.nwg as u32, 1], tag: "dir" });
        }
        c
    }

    /// One round (see `commands`). Returns the history of max |r| (per
    /// iteration so far) and dx.
    fn round(&self, d: &Device, from: usize, iters: usize) -> (Vec<f32>, Vec<f32>) {
        let cmds = self.commands(from, iters);
        let mut enc = d.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: None });
            let mut last: Option<K> = None;
            for c in &cmds {
                if last != Some(c.pipe) {
                    pass.set_pipeline(d.pipes.get(c.pipe));
                    last = Some(c.pipe);
                }
                pass.set_bind_group(0, &self.group, &[(c.block as u64 * BLOCK) as u32]);
                pass.dispatch_workgroups(c.groups[0], c.groups[1], 1);
            }
        }
        let n = self.n as u64;
        enc.copy_buffer_to_buffer(&self.f, self.vdx as u64 * 4, &self.stage, 0, n * 4);
        enc.copy_buffer_to_buffer(&self.f, self.scal as u64 * 4, &self.stage, n * 4, (8 + MOST) as u64 * 4);
        d.queue.submit([enc.finish()]);
        let slice = self.stage.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = d.device.poll(wgpu::PollType::wait_indefinitely());
        let (hist, dx) = {
            let data = slice.get_mapped_range().expect("mapped");
            let all: &[f32] = bytemuck::cast_slice(&data);
            let sc = &all[self.n..];
            let done = (sc[3] as usize).min(MOST);
            (sc[8..8 + done].to_vec(), all[..self.n].to_vec())
        };
        self.stage.unmap();
        (hist, dx)
    }

    /// Each dispatch of a round timed on the GPU (each in a pass of its
    /// own), summed by kind: for tuning (FORGE_GPU_PROFILE).
    fn profile(&self, d: &Device, iters: usize) {
        if !d.device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            eprintln!("no timestamp queries");
            return;
        }
        let cmds = self.commands(0, iters);
        let nq = (cmds.len() * 2) as u32;
        let qs = d.device.create_query_set(&wgpu::QuerySetDescriptor { label: None, ty: wgpu::QueryType::Timestamp, count: nq });
        let res = d.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: nq as u64 * 8, usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let rd = d.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: nq as u64 * 8, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let mut enc = d.device.create_command_encoder(&Default::default());
        for (k, c) in cmds.iter().enumerate() {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: Some(wgpu::ComputePassTimestampWrites { query_set: &qs, beginning_of_pass_write_index: Some(2 * k as u32), end_of_pass_write_index: Some(2 * k as u32 + 1) }) });
            pass.set_pipeline(d.pipes.get(c.pipe));
            pass.set_bind_group(0, &self.group, &[(c.block as u64 * BLOCK) as u32]);
            pass.dispatch_workgroups(c.groups[0], c.groups[1], 1);
        }
        enc.resolve_query_set(&qs, 0..nq, &res, 0);
        enc.copy_buffer_to_buffer(&res, 0, &rd, 0, nq as u64 * 8);
        d.queue.submit([enc.finish()]);
        rd.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = d.device.poll(wgpu::PollType::wait_indefinitely());
        let period = d.queue.get_timestamp_period() as f64;
        let data = rd.slice(..).get_mapped_range().expect("mapped");
        let ts: &[u64] = bytemuck::cast_slice(&data);
        let mut by: Vec<(String, f64, usize)> = Vec::new();
        for (k, c) in cmds.iter().enumerate() {
            let us = ts[2 * k + 1].saturating_sub(ts[2 * k]) as f64 * period / 1000.0;
            let tag = format!("{} {}x{}", c.tag, c.groups[0], c.groups[1]);
            match by.iter_mut().find(|e| e.0 == tag) {
                Some(e) => {
                    e.1 += us;
                    e.2 += 1;
                }
                None => by.push((tag, us, 1)),
            }
        }
        let total: f64 = by.iter().map(|e| e.1).sum();
        eprintln!("GPU time over {iters} iterations: {:.3} ms", total / 1000.0);
        for (t, us, n) in by {
            eprintln!("  {t:24} {n:4}× {:8.1} µs each", us / n as f64);
        }
    }
}

/// A kernel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum K {
    Down,
    Up,
    Tail,
    Direction,
}

impl Pipes {
    fn get(&self, k: K) -> &wgpu::ComputePipeline {
        match k {
            K::Down => &self.down,
            K::Up => &self.up,
            K::Tail => &self.tail,
            K::Direction => &self.direction,
        }
    }
}

/// A dispatch: its kernel, parameter block, workgroups (and a name).
struct Cmd {
    pipe: K,
    block: u32,
    groups: [u32; 2],
    tag: &'static str,
}

/// Solve on the GPU: the grids' equations as `airmg` left them (coarse
/// grids built, their `agg` maps), `r0` the residual of the first guess.
/// The answer's change into levels[0].dx. Returns the iterations and the
/// largest residual left, or None if there is no GPU (the caller solves).
pub fn solve(slot: &mut Slot, levels: &mut [Level], r0: &[f32], wrap: bool, most: usize, tol: f32) -> Option<(usize, f32)> {
    let d = device()?;
    let fits = slot.0.as_ref().is_some_and(|s| s.dims.len() == levels.len() && s.dims.iter().zip(levels.iter()).all(|(&(w, h), l)| w == l.w && h == l.h));
    if !fits {
        slot.0 = Some(Box::new(Solver::new(d, levels)));
    }
    let s = slot.0.as_mut().unwrap();
    let t0 = std::time::Instant::now();
    s.set_wrap(d, wrap);
    // The equations up.
    let q = &d.queue;
    let put = |o: u32, v: &[f32]| q.write_buffer(&s.f, o as u64 * 4, bytemuck::cast_slice(v));
    for (k, (l, v)) in levels.iter().zip(&s.lv).enumerate() {
        put(v.ce, &l.ce);
        put(v.cs, &l.cs);
        put(v.rest, &l.rest);
        if k + 1 < levels.len() {
            q.write_buffer(&s.ag, v.agg as u64 * 4, bytemuck::cast_slice(&l.agg));
        }
    }
    put(s.vr, r0);
    // No iterations, not done; the tolerance.
    put(s.scal + 3, &[0.0, 0.0, tol]);
    put(s.sxo, &levels[0].seam_x);
    put(s.syo, &levels[0].seam_y);
    let most = most.min(MOST);
    // (Well over the last: iterations past convergence cost next to
    // nothing — each kernel sees it's done and stops — while a second
    // round costs a wait.)
    let mut want = (s.last + s.last / 4 + 3).clamp(2, most);
    let mut issued = 0;
    add(2, t0);
    TIMES[5].fetch_add(1, Relaxed);
    loop {
        TIMES[4].fetch_add(1, Relaxed);
        if issued == 0 && std::env::var_os("FORGE_GPU_PROFILE").is_some() {
            s.profile(d, want);
            q.write_buffer(&s.f, s.vr as u64 * 4, bytemuck::cast_slice(r0));
            q.write_buffer(&s.f, (s.scal as u64 + 3) * 4, bytemuck::cast_slice(&[0.0f32, 0.0]));
        }
        let tr = std::time::Instant::now();
        let (hist, dx) = s.round(d, issued, want);
        add(3, tr);
        issued += want;
        let done = hist.len();
        let hit = hist.iter().position(|&m| m <= tol);
        if d.failed.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        if hit.is_some() || done >= most || !hist.last().is_some_and(|m| m.is_finite()) {
            let k = hit.map_or(done, |k| k + 1);
            s.last = k;
            levels[0].dx.copy_from_slice(&dx);
            return Some((done, hist.last().copied().unwrap_or(0.0)));
        }
        want = (done / 2).max(3).min(most - done);
    }
}
