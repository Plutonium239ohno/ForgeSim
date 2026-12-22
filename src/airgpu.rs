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
    matvec: wgpu::ComputePipeline,
    fin_alpha: wgpu::ComputePipeline,
    update: wgpu::ComputePipeline,
    dots: wgpu::ComputePipeline,
    fin_beta: wgpu::ComputePipeline,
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
    let pipes = Pipes {
        down: pipe("k_down"),
        up: pipe("k_up"),
        tail: pipe("k_tail"),
        matvec: pipe("k_matvec"),
        fin_alpha: pipe("k_fin_alpha"),
        update: pipe("k_update"),
        dots: pipe("k_dots"),
        fin_beta: pipe("k_fin_beta"),
        direction: pipe("k_direction"),
    };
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
    // Offsets of the solve's vectors, the wrapped edges' couplings, the
    // scalars and the partial sums.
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
    // Parameter blocks: per grid above the tail, smoothing before and
    // after the coarse correction, and restriction; then the solve's.
    b_pre: Vec<u32>,

    b_post: Vec<u32>,
    b_cg: u32,
    b_cg_first: u32,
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

impl Solver {
    fn new(d: &Device, levels: &[Level]) -> Solver {
        let dims: Vec<(usize, usize)> = levels.iter().map(|l| (l.w, l.h)).collect();
        let n = levels[0].w * levels[0].h;
        let nwg = n.div_ceil(WG);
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
        let vr = take(n);
        let vz = take(n);
        let vd = take(n);
        let vq = take(n);
        let vo = take(n);
        let vdx = take(n);
        let sxo = take(levels[0].h);
        let syo = take(levels[0].w);
        let scal = take(8 + MOST + 8);
        let part = take(3 * nwg);
        let total = off as usize;
        // The tail: the most grids from the coarsest up whose cells fit
        // in its shared memory together.
        let tail = {
            let mut k = levels.len() - 1;
            let mut sum = levels[k].w * levels[k].h;
            while k > 0 && sum + levels[k - 1].w * levels[k - 1].h <= TAIL_CELLS {
                k -= 1;
                sum += levels[k].w * levels[k].h;
            }
            k
        };
        // The finest grid's cycle works in the solve's vectors: b = r, its
        // answer z (left in y, or in x if the tail does it all).
        let mut lv_cycle = lv.clone();
        lv_cycle[0].b = vr;
        if tail == 0 {
            lv_cycle[0].x = vz;
        } else {
            lv_cycle[0].y = vz;
        }
        // Each grid's answer from the cycle: in y above the tail, x in it.
        let answer = |k: usize| if k < tail { lv_cycle[k].y } else { lv_cycle[k].x };

        let dev = &d.device;
        let mk = |usage: wgpu::BufferUsages, size: u64| dev.create_buffer(&wgpu::BufferDescriptor { label: None, size: size.max(16), usage, mapped_at_creation: false });
        let f = mk(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC, total as u64 * 4);
        let ag = mk(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, agg.max(1) as u64 * 4);
        let lvb = mk(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, (lv.len() * 9 * 4) as u64);
        let stage = mk(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, ((n + 8 + MOST) * 4) as u64);
        let flat: Vec<u32> = lv_cycle.iter().flat_map(|l| [l.w, l.h, l.he, l.ce, l.cs, l.rest, l.x, l.b, l.agg]).collect();
        d.queue.write_buffer(&lvb, 0, bytemuck::cast_slice(&flat));

        // The parameter blocks.
        let base = |b: &mut [u32; 64]| {
            b[20] = n as u32;
            b[21] = vr;
            b[22] = vz;
            b[23] = vd;
            b[24] = vq;
            b[25] = vo;
            b[26] = vdx;
            b[27] = scal;
            b[28] = part;
            b[29] = nwg as u32;
            b[30] = sxo;
            b[31] = syo;
            // b[32]: wrap, set per solve (see `blocks_wrap`).
            b[33] = tail as u32;
            b[34] = levels.len() as u32;
            b[35] = PRE;
            b[36] = POST;
            b[37] = COARSEST_SWEEPS;
            b[38] = COARSEST_OMEGA.to_bits();
            b[19] = 1.0f32.to_bits();
            b[41] = 1.0f32.to_bits();
            b[42] = TAIL_SWEEPS;
            b[43] = TAIL_SWEEPS;
        };
        let set_fine = |b: &mut [u32; 64], l: &Lv| {
            b[..9].copy_from_slice(&[l.w, l.h, l.he, l.ce, l.cs, l.rest, l.x, l.b, l.agg]);
        };
        let set_coarse = |b: &mut [u32; 64], l: &Lv| {
            b[9..17].copy_from_slice(&[l.w, l.h, l.he, l.ce, l.cs, l.rest, l.x, l.b]);
        };
        let mut blocks: Vec<[u32; 64]> = Vec::new();
        let mut push = |b: [u32; 64]| {
            blocks.push(b);
            (blocks.len() - 1) as u32
        };
        let (mut b_pre, mut b_post) = (Vec::new(), Vec::new());
        for k in 0..tail {
            let mut b = [0u32; 64];
            base(&mut b);
            set_fine(&mut b, &lv_cycle[k]);
            set_coarse(&mut b, &lv_cycle[k + 1]);
            b[39] = lv_cycle[k].y;
            let _ = push(b);
            b[18] = 1;
            b[40] = PRE;
            b_pre.push(push(b));
            b[18] = 0;
            b[40] = POST;
            b[15] = answer(k + 1);
            b_post.push(push(b));
        }
        let mut b = [0u32; 64];
        base(&mut b);
        set_fine(&mut b, &lv_cycle[0]);
        let b_cg = push(b);
        b[18] = 1;
        let b_cg_first = push(b);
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
        Solver { dims, lv, tail, n, nwg, vr, vdx, sxo, syo, scal, f, ag, stage, uni, group, b_pre, b_post, b_cg, b_cg_first, last: 4 }
    }

    /// The wrap flag in every block (it can change with the settings).
    fn set_wrap(&self, d: &Device, wrap: bool) {
        let nb = self.uni.size() / BLOCK;
        for k in 0..nb {
            d.queue.write_buffer(&self.uni, k * BLOCK + 32 * 4, bytemuck::cast_slice(&[wrap as u32]));
        }
    }

    /// The dispatches of a V-cycle on the finest grid's r, into z.
    fn cycle(&self, out: &mut Vec<Cmd>) {
        let tiles = |w: usize, h: usize| [w.div_ceil(32) as u32, h.div_ceil(32) as u32];
        for k in 0..self.tail {
            let (w, h) = self.dims[k];
            out.push(Cmd { pipe: K::Down, block: self.b_pre[k], groups: tiles(w, h), tag: "down" });
        }
        out.push(Cmd { pipe: K::Tail, block: self.b_cg, groups: [1, 1], tag: "tail" });
        for k in (0..self.tail).rev() {
            let (w, h) = self.dims[k];
            out.push(Cmd { pipe: K::Up, block: self.b_post[k], groups: tiles(w, h), tag: "up" });
        }
    }

    /// The dispatches of a round: `first` starts the solve; then `iters`
    /// iterations.
    fn commands(&self, first: bool, iters: usize) -> Vec<Cmd> {
        let g1 = [self.nwg as u32, 1];
        let one = [1, 1];
        let mut c = Vec::new();
        if first {
            self.cycle(&mut c);
            c.push(Cmd { pipe: K::Dots, block: self.b_cg, groups: g1, tag: "dots" });
            c.push(Cmd { pipe: K::FinBeta, block: self.b_cg_first, groups: one, tag: "fin" });
            c.push(Cmd { pipe: K::Direction, block: self.b_cg_first, groups: g1, tag: "dir" });
        }
        for _ in 0..iters {
            c.push(Cmd { pipe: K::Matvec, block: self.b_cg, groups: g1, tag: "matvec" });
            c.push(Cmd { pipe: K::FinAlpha, block: self.b_cg, groups: one, tag: "fin" });
            c.push(Cmd { pipe: K::Update, block: self.b_cg, groups: g1, tag: "update" });
            self.cycle(&mut c);
            c.push(Cmd { pipe: K::Dots, block: self.b_cg, groups: g1, tag: "dots" });
            c.push(Cmd { pipe: K::FinBeta, block: self.b_cg, groups: one, tag: "fin" });
            c.push(Cmd { pipe: K::Direction, block: self.b_cg, groups: g1, tag: "dir" });
        }
        c
    }

    /// One round (see `commands`). Returns the history of max |r| (per
    /// iteration so far) and dx.
    fn round(&self, d: &Device, first: bool, iters: usize) -> (Vec<f32>, Vec<f32>) {
        let cmds = self.commands(first, iters);
        let mut enc = d.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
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
        let cmds = self.commands(true, iters);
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
    Matvec,
    FinAlpha,
    Update,
    Dots,
    FinBeta,
    Direction,
}

impl Pipes {
    fn get(&self, k: K) -> &wgpu::ComputePipeline {
        match k {
            K::Down => &self.down,
            K::Up => &self.up,
            K::Tail => &self.tail,
            K::Matvec => &self.matvec,
            K::FinAlpha => &self.fin_alpha,
            K::Update => &self.update,
            K::Dots => &self.dots,
            K::FinBeta => &self.fin_beta,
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
    // Not done; the tolerance.
    put(s.scal + 4, &[0.0, tol]);
    put(s.sxo, &levels[0].seam_x);
    put(s.syo, &levels[0].seam_y);
    let most = most.min(MOST);
    // (Well over the last: iterations past convergence cost next to
    // nothing — each kernel sees it's done and stops — while a second
    // round costs a wait.)
    let mut want = (s.last + s.last / 4 + 3).clamp(2, most);
    let mut first = true;
    add(2, t0);
    TIMES[5].fetch_add(1, Relaxed);
    loop {
        TIMES[4].fetch_add(1, Relaxed);
        if first && std::env::var_os("FORGE_GPU_PROFILE").is_some() {
            s.profile(d, want);
            q.write_buffer(&s.f, (s.scal as u64 + 4) * 4, bytemuck::cast_slice(&[0.0f32]));
        }
        let tr = std::time::Instant::now();
        let (hist, dx) = s.round(d, first, want);
        add(3, tr);
        first = false;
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
