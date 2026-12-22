//! The air on the GPU (Vulkan, through wgpu): the device, and the
//! pressure solve — conjugate gradients with a multigrid V-cycle, on grids
//! `air::gpu` fills in on the GPU each step (see `airgpu.wgsl`), the
//! scalars kept there too. The air step's own kernels (`air/gpu.wgsl`)
//! share its buffers and its submissions: a step is one submission and one
//! readback (two if the solve needs more iterations than it guessed).
//!
//! At the air grid's size a GPU's time goes mostly in starting each
//! dispatch, so the cycle's small grids are done in a single dispatch by
//! one workgroup, and each step guesses how many iterations it needs (as
//! many as the last, and more) so as to wait on the GPU once.
//!
//! No GPU (or FORGE_AIR_CPU set): the CPU does the air, as before.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Time in the GPU air step's parts (ns, summed; for `profile`): see
/// `PARTS`.
pub static TIMES: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
pub const PARTS: [&str; 6] = ["upload", "encode", "gpu wait", "download", "rounds", "steps"];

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
pub(crate) const MOST: usize = 400;
/// Parameter blocks: 256 bytes each (the dynamic offset's alignment).
const BLOCK: u64 = 256;
const WG: usize = 256;

/// The device, its queue and the pipelines (one for the program, shared
/// by every world).
pub(crate) struct Device {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    pipes: Pipes,
    /// The air step's kernels and their layout (see `air::gpu`).
    pub air_layout: wgpu::BindGroupLayout,
    pub air: Vec<wgpu::ComputePipeline>,
    /// Set if the device reported an error: the CPU does the air from then
    /// on.
    pub failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

struct Pipes {
    down: wgpu::ComputePipeline,
    up: wgpu::ComputePipeline,
    tail: wgpu::ComputePipeline,
    direction: wgpu::ComputePipeline,
    start: wgpu::ComputePipeline,
}

pub(crate) fn device() -> Option<&'static Device> {
    static D: OnceLock<Option<Device>> = OnceLock::new();
    D.get_or_init(|| {
        if std::env::var_os("FORGE_AIR_CPU").is_some() {
            return None;
        }
        let d = open();
        if d.is_none() {
            eprintln!("forge-sim: no GPU for the air; using the CPU");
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
            eprintln!("forge-sim: GPU error in the air ({e}); using the CPU");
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
    let pipes = Pipes { down: pipe("k_down"), up: pipe("k_up"), tail: pipe("k_tail"), direction: pipe("k_direction"), start: pipe("k_start") };
    // The air step's kernels.
    let air_src = crate::air::gpu_header() + include_str!("air/gpu.wgsl");
    let air_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("air step"), source: wgpu::ShaderSource::Wgsl(air_src.into()) });
    let air_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(AIR_BLOCK) },
                count: None,
            },
            storage(1, false),
            storage(2, false),
            storage(3, false),
            storage(4, false),
            storage(5, false),
        ],
    });
    let apl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&air_layout)], immediate_size: 0 });
    let air = crate::air::GPU_KERNELS
        .iter()
        .map(|name| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(name), layout: Some(&apl), module: &air_module, entry_point: Some(name), compilation_options: Default::default(), cache: None }))
        .collect();
    if failed.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    Some(Device { device, queue, layout, pipes, air_layout, air, failed })
}

/// Whether the GPU does the air (there is one, and it hasn't failed).
pub fn available() -> bool {
    device().is_some()
}

/// The air step's parameter blocks: 512 bytes each.
pub(crate) const AIR_BLOCK: u64 = 512;

/// Where a grid's arrays are (offsets in floats into F; agg into AG).
#[derive(Clone, Copy, Default)]
pub(crate) struct Lv {
    pub w: u32,
    pub h: u32,
    pub he: u32,
    pub ce: u32,
    pub cs: u32,
    pub rest: u32,
    /// What isn't coupling (for the coarser grids' equations).
    pub mass: u32,
    pub x: u32,
    /// The right-hand side (the finest grid's: the equations' own; the
    /// cycle works on the residual).
    pub b: u32,
    pub agg: u32,
    /// Where smoothing after the coarse correction leaves its answer.
    pub y: u32,
}

/// The pressure solve's buffers on the GPU, laid out for the grids' sizes.
pub(crate) struct Solver {
    pub lv: Vec<Lv>,
    tail: usize,
    nwg: usize,
    /// The first guess, the answer's change, wrapped edges' couplings and
    /// the scalars (offsets into F).
    pub xg: u32,
    pub vdx: u32,
    pub sxo: u32,
    pub syo: u32,
    pub scal: u32,
    pub f: wgpu::Buffer,
    pub ag: wgpu::Buffer,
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
    pub last: usize,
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
    pub const XG: usize = 46;
    pub const B0: usize = 47;
    pub const R0: usize = 48;
    pub const PM0: usize = 49;
}

pub(crate) fn tiles(w: usize, h: usize) -> [u32; 2] {
    [w.div_ceil(32) as u32, h.div_ceil(32) as u32]
}

/// The grids' sizes for a finest grid w × h (as `airmg::Mg::fit`: halved
/// till no side is over 6, at least two grids).
pub(crate) fn grid_sizes(w: usize, h: usize) -> Vec<(usize, usize)> {
    let mut v = vec![(w, h)];
    let (mut cw, mut ch) = (w, h);
    while cw.max(ch) > 6 || (v.len() == 1 && cw.max(ch) > 1) {
        cw = cw.div_ceil(2);
        ch = ch.div_ceil(2);
        v.push((cw, ch));
    }
    v
}

impl Solver {
    pub fn new(d: &Device, dims: &[(usize, usize)]) -> Solver {
        let (w0, h0) = dims[0];
        let n = w0 * h0;
        let nwg = n.div_ceil(WG);
        let [tx, ty] = tiles(w0, h0);
        let ntl = (tx * ty) as usize;
        let mut off = 0u32;
        let mut take = |k: usize| {
            let o = off;
            off += k as u32;
            o
        };
        let mut lv = Vec::new();
        let mut agg = 0u32;
        for (k, &(w, h)) in dims.iter().enumerate() {
            let c = w * h;
            let v = Lv { w: w as u32, h: h as u32, he: w.div_ceil(2) as u32, ce: take(c), cs: take(c), rest: take(c), mass: take(c), x: take(c), b: take(c), agg, y: take(c) };
            if k + 1 < dims.len() {
                agg += c as u32;
            }
            lv.push(v);
        }
        let rv = [take(n), take(n)];
        let vz = take(n);
        let vd = take(n);
        let vq = take(n);
        let vdx = take(n);
        let xg = take(n);
        let sxo = take(h0);
        let syo = take(w0);
        let scal = take(8 + MOST + 8);
        let pdq = take(nwg);
        let pm0 = take(nwg);
        let pmax = take(ntl);
        let pzr = take(ntl);
        let rz = [take(ntl), take(ntl)];
        let total = off as usize;
        // The tail: the most grids from the coarsest up whose cells fit
        // in its shared memory together (never the finest: its kernels do
        // the conjugate gradients' work too).
        let tail = {
            let mut k = dims.len() - 1;
            let mut sum = dims[k].0 * dims[k].1;
            while k > 1 && sum + dims[k - 1].0 * dims[k - 1].1 <= TAIL_CELLS {
                k -= 1;
                sum += dims[k].0 * dims[k].1;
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
            (pf::NLEV, dims.len() as u32),
            (pf::TPRE, TAIL_SWEEPS),
            (pf::TPOST, TAIL_SWEEPS),
            (pf::CSWEEPS, COARSEST_SWEEPS),
            (pf::COMEGA, COARSEST_OMEGA.to_bits()),
            (pf::XG, xg),
            (pf::B0, lv[0].b),
            (pf::R0, rv[0]),
            (pf::PM0, pm0),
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
        Solver { lv, tail, nwg, xg, vdx, sxo, syo, scal, f, ag, uni, group, b_down, b_up, b_tail, b_fine, last: 4 }
    }

    /// The wrap flag in every block (it can change with the settings).
    pub fn set_wrap(&self, d: &Device, wrap: bool) {
        let nb = self.uni.size() / BLOCK;
        for k in 0..nb {
            d.queue.write_buffer(&self.uni, k * BLOCK + pf::WRAP as u64 * 4, bytemuck::cast_slice(&[wrap as u32]));
        }
    }

    /// A solve's start: no iterations, not done; the tolerance.
    pub fn reset(&self, d: &Device, tol: f32) {
        d.queue.write_buffer(&self.f, (self.scal as u64 + 3) * 4, bytemuck::cast_slice(&[0.0f32, 0.0, tol]));
    }

    /// The dispatches of a round: from iteration `from` (0: the start —
    /// the first residual, the first cycle and direction), `iters`
    /// iterations.
    pub fn commands(&self, from: usize, iters: usize, c: &mut Vec<Cmd>) {
        let (w, h) = (self.lv[0].w as usize, self.lv[0].h as usize);
        if from == 0 {
            c.push(Cmd { pipe: Pipe::Solve(K::Start), block: self.b_fine[0][0], groups: [self.nwg as u32, 1], tag: "start" });
        }
        let start = (from == 0).then_some(0);
        for m in start.into_iter().chain((from..from + iters).map(|i| 1 + i % 2)) {
            let [dn, up, dir] = self.b_fine[m];
            c.push(Cmd { pipe: Pipe::Solve(K::Down), block: dn, groups: tiles(w, h), tag: "down 0" });
            for k in 1..self.tail {
                let (w, h) = (self.lv[k].w as usize, self.lv[k].h as usize);
                c.push(Cmd { pipe: Pipe::Solve(K::Down), block: self.b_down[k - 1], groups: tiles(w, h), tag: "down" });
            }
            c.push(Cmd { pipe: Pipe::Solve(K::Tail), block: self.b_tail, groups: [1, 1], tag: "tail" });
            for k in (1..self.tail).rev() {
                let (w, h) = (self.lv[k].w as usize, self.lv[k].h as usize);
                c.push(Cmd { pipe: Pipe::Solve(K::Up), block: self.b_up[k - 1], groups: tiles(w, h), tag: "up" });
            }
            c.push(Cmd { pipe: Pipe::Solve(K::Up), block: up, groups: tiles(w, h), tag: "up 0" });
            c.push(Cmd { pipe: Pipe::Solve(K::Direction), block: dir, groups: [self.nwg as u32, 1], tag: "dir" });
        }
    }

    /// How many iterations to ask for, at most `most`: well over the last
    /// (iterations past convergence cost next to nothing — each kernel
    /// sees it's done and stops — while a second round costs a wait).
    pub fn want(&self, most: usize) -> usize {
        (self.last + self.last / 2 + 4).clamp(2, most.min(MOST))
    }
}

/// A solve kernel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum K {
    Down,
    Up,
    Tail,
    Direction,
    Start,
}

impl Pipes {
    fn get(&self, k: K) -> &wgpu::ComputePipeline {
        match k {
            K::Down => &self.down,
            K::Up => &self.up,
            K::Tail => &self.tail,
            K::Direction => &self.direction,
            K::Start => &self.start,
        }
    }
}

/// A kernel: the solve's, or the air step's (by its index in
/// `air::GPU_KERNELS`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Pipe {
    Solve(K),
    Air(usize),
}

/// A dispatch: its kernel, parameter block, workgroups (and a name).
pub(crate) struct Cmd {
    pub pipe: Pipe,
    pub block: u32,
    pub groups: [u32; 2],
    pub tag: &'static str,
}

/// Record dispatches into a pass (the air step's with `air`, its bind
/// group).
pub(crate) fn record(d: &Device, s: &Solver, air: &wgpu::BindGroup, pass: &mut wgpu::ComputePass, cmds: &[Cmd]) {
    let mut last: Option<Pipe> = None;
    for c in cmds {
        if last != Some(c.pipe) {
            match c.pipe {
                Pipe::Solve(k) => pass.set_pipeline(d.pipes.get(k)),
                Pipe::Air(k) => pass.set_pipeline(&d.air[k]),
            }
            last = Some(c.pipe);
        }
        match c.pipe {
            Pipe::Solve(_) => pass.set_bind_group(0, &s.group, &[(c.block as u64 * BLOCK) as u32]),
            Pipe::Air(_) => pass.set_bind_group(0, air, &[(c.block as u64 * AIR_BLOCK) as u32]),
        }
        pass.dispatch_workgroups(c.groups[0], c.groups[1], 1);
    }
}

/// Each dispatch timed on the GPU (each in a pass of its own), summed by
/// kind: for tuning (FORGE_GPU_PROFILE).
pub(crate) fn profile(d: &Device, s: &Solver, air: &wgpu::BindGroup, cmds: &[Cmd]) {
    if !d.device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
        eprintln!("no timestamp queries");
        return;
    }
    let nq = (cmds.len() * 2) as u32;
    let qs = d.device.create_query_set(&wgpu::QuerySetDescriptor { label: None, ty: wgpu::QueryType::Timestamp, count: nq });
    let res = d.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: nq as u64 * 8, usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
    let rd = d.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: nq as u64 * 8, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let mut enc = d.device.create_command_encoder(&Default::default());
    for (k, c) in cmds.iter().enumerate() {
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: Some(wgpu::ComputePassTimestampWrites { query_set: &qs, beginning_of_pass_write_index: Some(2 * k as u32), end_of_pass_write_index: Some(2 * k as u32 + 1) }) });
        record(d, s, air, &mut pass, std::slice::from_ref(c));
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
    eprintln!("GPU time, {} dispatches: {:.3} ms", cmds.len(), total / 1000.0);
    for (t, us, n) in by {
        eprintln!("  {t:24} {n:4}× {:8.1} µs each", us / n as f64);
    }
}
