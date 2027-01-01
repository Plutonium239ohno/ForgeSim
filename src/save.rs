//! Saving and loading worlds: a small binary file with the settings and
//! every cell (and the alloys in use, and the moving objects and their
//! axles: older saves just end before these).

use crate::alloy::Comp;
use crate::mat::NMETALS;
use crate::world::{P_RANGE, SOUND_RANGE, Atmosphere, Edges, Gravity, Settings, World};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 6] = b"FORGE5";
/// Before materials were two bytes.
const MAGIC_4: &[u8; 6] = b"FORGE4";
/// Before solutions kept their amount in `fuel` (and layers saved it).
const MAGIC_3: &[u8; 6] = b"FORGE3";
/// Before metal salts knew their acid.
const MAGIC_2: &[u8; 6] = b"FORGE2";
/// Saves from before the second block of metals: alloys hold 14 metals.
const MAGIC_1: &[u8; 6] = b"FORGE1";
/// Marks the gas section (older saves end before it).
const GAS: &[u8; 4] = b"GAS1";
/// Marks the settings added since (ambient pressure, speed of sound).
const SET: &[u8; 4] = b"SET1";
/// Marks the air's other gases (cells whose mix isn't the atmosphere's).
const SPC: &[u8; 4] = b"SPC1";
/// Marks the settings added after those: gases as flows or particles.
const SE2: &[u8; 4] = b"SET2";

/// Where saves go: $XDG_DATA_HOME/forge-sim/saves (or ~/.local/share/...;
/// on Windows %APPDATA%\forge-sim\saves).
pub fn dir() -> PathBuf {
    let appdata = if cfg!(windows) { std::env::var_os("APPDATA").filter(|v| !v.is_empty()) } else { None };
    let base = appdata.or_else(|| std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty())).map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        home.join(".local/share")
    });
    base.join("forge-sim/saves")
}

/// Saves, newest first.
pub fn list() -> Vec<PathBuf> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir())
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "forge"))
                .map(|p| (p.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// A new file name from the date and time (UTC).
pub fn new_path() -> PathBuf {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    // Civil date from days since 1970 (H. Hinnant's algorithm).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    dir().join(format!("{y:04}-{m:02}-{d:02} {:02}.{:02}.{:02}.forge", rem / 3600, rem / 60 % 60, rem % 60))
}

/// A name made safe for a file's (no slashes, nothing hidden).
pub fn clean(name: &str) -> String {
    let s: String = name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { '-' } else { c }).collect();
    s.trim().trim_start_matches('.').trim().chars().take(60).collect()
}

/// Where a save of this name goes.
pub fn path_for(name: &str) -> PathBuf {
    dir().join(format!("{}.forge", clean(name)))
}

/// What a save's list entry shows, read without loading it: its size,
/// atmosphere and age, and its cells' materials and temperatures.
pub struct Peek {
    pub w: usize,
    pub h: usize,
    pub atmosphere: Atmosphere,
    /// Simulated time (s).
    pub time: f64,
    pub mat: Vec<crate::mat::Mat>,
    pub t: Vec<f32>,
}

/// Read just the start of a save (the header, materials, temperatures).
pub fn peek(path: &Path) -> io::Result<Peek> {
    let mut f = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut head = [0u8; 35];
    f.read_exact(&mut head)?;
    if ![MAGIC, MAGIC_4, MAGIC_3, MAGIC_2, MAGIC_1].iter().any(|m| &head[..6] == *m) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a Forge Sim save"));
    }
    let u = |k: usize| u32::from_le_bytes(head[k..k + 4].try_into().unwrap()) as usize;
    let (w, h) = (u(6), u(10));
    if w == 0 || h == 0 || w * h > 50_000_000 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad size"));
    }
    let atmosphere = Atmosphere::ALL[(head[16] as usize).min(Atmosphere::ALL.len() - 1)];
    let time = f64::from_le_bytes(head[27..35].try_into().unwrap());
    let wide = &head[..6] == MAGIC;
    let mut raw = vec![0u8; w * h * if wide { 2 } else { 1 }];
    f.read_exact(&mut raw)?;
    let mat = if wide { raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() } else { raw.iter().map(|&b| b as crate::mat::Mat).collect() };
    let mut raw = vec![0u8; w * h * 4];
    f.read_exact(&mut raw)?;
    let t = raw.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    Ok(Peek { w, h, atmosphere, time, mat, t })
}

/// The name to show for a save.
pub fn name(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn put<W: Write>(o: &mut W, b: &[u8]) -> io::Result<()> {
    o.write_all(b)
}

pub fn save(w: &World, path: &Path) -> io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut o = Vec::with_capacity(w.mat.len() * 30);
    put(&mut o, MAGIC)?;
    put(&mut o, &(w.w as u32).to_le_bytes())?;
    put(&mut o, &(w.h as u32).to_le_bytes())?;
    let s = &w.settings;
    let gi = Gravity::ALL.iter().position(|&g| g == s.gravity).unwrap_or(0) as u8;
    let ei = Edges::ALL.iter().position(|&e| e == s.edges).unwrap_or(0) as u8;
    let ai = Atmosphere::ALL.iter().position(|&a| a == s.atmosphere).unwrap_or(0) as u8;
    put(&mut o, &[gi, ei, ai, s.gas_heat as u8, s.radiation as u8])?;
    put(&mut o, &s.ambient.to_le_bytes())?;
    put(&mut o, &s.heat_speed.to_le_bytes())?;
    put(&mut o, &w.time.to_le_bytes())?;
    for m in &w.mat {
        put(&mut o, &m.to_le_bytes())?;
    }
    for v in [&w.t, &w.latent, &w.fuel, &w.gt, &w.o2, &w.soot] {
        for x in v.iter() {
            put(&mut o, &x.to_le_bytes())?;
        }
    }
    for x in &w.aux {
        put(&mut o, &x.to_le_bytes())?;
    }
    put(&mut o, &(w.alloys.list.len() as u32).to_le_bytes())?;
    // (How many metals each make-up has.)
    o.push(NMETALS as u8);
    for a in &w.alloys.list {
        put(&mut o, &a.comp)?;
    }
    // Moving objects: which cells are whose, then the objects and axles.
    let owned: Vec<(u32, u16)> = w.body.iter().enumerate().filter(|&(_, &b)| b != 0).map(|(i, &b)| (i as u32, b)).collect();
    put(&mut o, &(owned.len() as u32).to_le_bytes())?;
    for (i, b) in owned {
        put(&mut o, &i.to_le_bytes())?;
        put(&mut o, &b.to_le_bytes())?;
    }
    crate::bodies::write(&w.bodies, &mut o);
    // Parts layers: their cells.
    o.push(w.layers.len() as u8);
    for l in &w.layers {
        let cells = l.cells();
        o.extend_from_slice(&(cells.len() as u32).to_le_bytes());
        for (i, m, a, t, b) in cells {
            o.extend_from_slice(&i.to_le_bytes());
            o.extend_from_slice(&m.to_le_bytes());
            o.extend_from_slice(&a.to_le_bytes());
            o.extend_from_slice(&t.to_le_bytes());
            o.extend_from_slice(&b.to_le_bytes());
            o.extend_from_slice(&l.fuel[i as usize].to_le_bytes());
        }
    }
    // Virtual wires.
    o.extend_from_slice(&(w.links.len() as u32).to_le_bytes());
    for l in &w.links {
        for e in [l.from, l.to] {
            o.push(e.layer);
            o.extend_from_slice(&e.cell.to_le_bytes());
        }
        o.push(l.flip as u8);
    }
    // The gas: how much is in each cell and how it is moving. (Rebuilt
    // at one atmosphere, a charge squeezed or heated in a cylinder came
    // back at one atmosphere and its piston jumped.)
    o.extend_from_slice(GAS);
    for v in [&w.gd, &w.u, &w.v] {
        for x in v.iter() {
            o.extend_from_slice(&x.to_le_bytes());
        }
    }
    o.extend_from_slice(SET);
    o.extend_from_slice(&s.pressure.to_le_bytes());
    o.extend_from_slice(&s.sound.to_le_bytes());
    // The air's other gases: [how many gases, cells] then each cell and
    // its shares.
    o.extend_from_slice(SPC);
    let cells = w.sp.odd_cells();
    o.push(crate::gases::NS as u8);
    o.extend_from_slice(&(cells.len() as u32).to_le_bytes());
    for i in cells {
        o.extend_from_slice(&(i as u32).to_le_bytes());
        for x in w.sp.mix(i) {
            o.extend_from_slice(&x.to_le_bytes());
        }
    }
    o.extend_from_slice(SE2);
    o.push(s.gas_flow as u8);
    // (Written aside, then moved over: a crash never leaves half a save,
    // and a save replaced is whole till the new one is.)
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, o)?;
    std::fs::rename(&tmp, path)
}

struct Rd<'a>(&'a [u8]);

impl Rd<'_> {
    fn take(&mut self, n: usize) -> io::Result<&[u8]> {
        if self.0.len() < n {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "save file cut short"));
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

/// Load a save (at its own size).
pub fn load(path: &Path, seed: u64) -> io::Result<World> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.read_to_end(&mut bytes)?;
    let mut r = Rd(&bytes);
    // (Version: 5 now.)
    let (old, version) = match r.take(6)? {
        m if m == MAGIC => (false, 5),
        m if m == MAGIC_4 => (false, 4),
        m if m == MAGIC_3 => (false, 3),
        m if m == MAGIC_2 => (false, 2),
        m if m == MAGIC_1 => (true, 1),
        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "not a Forge Sim save")),
    };
    let (ww, hh) = (r.u32()? as usize, r.u32()? as usize);
    if ww == 0 || hh == 0 || ww * hh > 50_000_000 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad size"));
    }
    let f = r.take(5)?.to_vec();
    let mut s = Settings {
        gravity: Gravity::ALL[(f[0] as usize).min(2)],
        edges: Edges::ALL[(f[1] as usize).min(2)],
        atmosphere: Atmosphere::ALL[(f[2] as usize).min(5)],
        gas_heat: f[3] != 0,
        radiation: f[4] != 0,
        ..Settings::default()
    };
    s.ambient = r.f32()?;
    s.heat_speed = r.f32()?;
    let time = f64::from_le_bytes(r.take(8)?.try_into().unwrap());
    let mut w = World::new(ww, hh, s, seed);
    w.time = time;
    let n = ww * hh;
    let count = crate::mat::count() as crate::mat::Mat;
    let wide = version >= 5;
    if wide {
        for (m, c) in w.mat.iter_mut().zip(r.take(n * 2)?.chunks_exact(2)) {
            *m = u16::from_le_bytes([c[0], c[1]]);
        }
    } else {
        for (m, &b) in w.mat.iter_mut().zip(r.take(n)?) {
            *m = b as crate::mat::Mat;
        }
    }
    for m in w.mat.iter_mut() {
        if *m >= count {
            *m = 0;
        }
    }
    for k in 0..6 {
        let raw = r.take(n * 4)?;
        let v = match k {
            0 => &mut w.t,
            1 => &mut w.latent,
            2 => &mut w.fuel,
            3 => &mut w.gt,
            4 => &mut w.o2,
            _ => &mut w.soot,
        };
        for (x, c) in v.iter_mut().zip(raw.chunks_exact(4)) {
            *x = f32::from_le_bytes(c.try_into().unwrap());
        }
    }
    let raw = r.take(n * 2)?;
    for (x, c) in w.aux.iter_mut().zip(raw.chunks_exact(2)) {
        *x = u16::from_le_bytes(c.try_into().unwrap());
    }
    if version < 4 {
        for i in 0..n {
            if let Some((a, f)) = crate::solution::upgrade(w.mat[i], w.aux[i], version) {
                w.aux[i] = a;
                if let Some(f) = f {
                    w.fuel[i] = f;
                }
            }
        }
    }
    let na = r.u32()? as usize;
    let nm = if old { crate::mat::OLD_METALS } else { r.take(1)?[0] as usize };
    for _ in 0..na {
        // (Metals this build doesn't know are dropped.)
        let mut c: Comp = [0; NMETALS];
        for (k, &x) in r.take(nm)?.iter().enumerate().take(NMETALS) {
            c[k] = x;
        }
        w.alloys.id(c);
    }
    if !r.0.is_empty() {
        let k = r.u32()? as usize;
        for _ in 0..k {
            let i = r.u32()? as usize;
            let b = u16::from_le_bytes(r.take(2)?.try_into().unwrap());
            if i < n {
                w.body[i] = b;
            }
        }
        let mut gas: &[u8] = &[];
        let mut rest = r.0;
        w.bodies = crate::bodies::read(&mut rest, wide).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad moving objects"))?;
        let mut r = Rd(rest);
        if !r.0.is_empty() {
            let nl = r.take(1)?[0] as usize;
            let amb = w.settings.ambient;
            for k in 0..nl {
                let nc = r.u32()? as usize;
                let mut cells = Vec::with_capacity(nc.min(n));
                let mut fuels = Vec::with_capacity(nc.min(n));
                for _ in 0..nc {
                    let i = r.u32()?;
                    let m: crate::mat::Mat = if wide { u16::from_le_bytes(r.take(2)?.try_into().unwrap()) } else { r.take(1)?[0] as crate::mat::Mat };
                    let mut a = u16::from_le_bytes(r.take(2)?.try_into().unwrap());
                    let t = r.f32()?;
                    let b = u16::from_le_bytes(r.take(2)?.try_into().unwrap());
                    let mut f = if version >= 4 { Some(r.f32()?) } else { None };
                    if version < 4
                        && let Some((a2, f2)) = crate::solution::upgrade(m, a, version)
                    {
                        a = a2;
                        f = f2;
                    }
                    if m < count && (i as usize) < n {
                        cells.push((i, m, a, t, b));
                        fuels.push((i as usize, f));
                    }
                }
                if let Some(l) = w.layers.get_mut(k) {
                    l.set_cells(&cells, amb);
                    for (i, f) in fuels {
                        if let Some(f) = f {
                            l.fuel[i] = f;
                        }
                    }
                }
            }
            if !r.0.is_empty() {
                use crate::signals::{End, Link};
                let nk = r.u32()? as usize;
                for _ in 0..nk.min(1 << 20) {
                    let mut end = || -> io::Result<End> {
                        let layer = r.take(1)?[0];
                        Ok(End { layer: layer.min(crate::world::LAYERS as u8 - 1), cell: r.u32()? })
                    };
                    let (from, to) = (end()?, end()?);
                    let flip = r.take(1)?[0] != 0;
                    if (from.cell as usize) < n && (to.cell as usize) < n {
                        w.links.push(Link { from, to, flip });
                    }
                }
                gas = r.0;
            }
        }
        crate::bodies::reindex(&mut w);
        for i in 0..n {
            w.gd[i] = w.settings.ambient / w.t_gas_or_vapour(i).max(1.0);
        }
        let rest = gas.get(4 + 12 * n..).unwrap_or(&[]);
        if rest.len() >= 12 && &rest[..4] == SET {
            let f = |k: usize| f32::from_le_bytes(rest[k..k + 4].try_into().unwrap());
            let (p, c) = (f(4), f(8));
            if p.is_finite() && p > 0.0 {
                w.settings.pressure = p.clamp(P_RANGE.0, P_RANGE.1);
            }
            if c.is_finite() && c > 0.0 {
                w.settings.sound = c.clamp(SOUND_RANGE.0, SOUND_RANGE.1);
            }
            let sp = &rest[12..];
            if sp.len() >= 9 && &sp[..4] == SPC {
                let k = sp[4] as usize;
                let nc = u32::from_le_bytes(sp[5..9].try_into().unwrap()) as usize;
                let rec = 4 + 4 * k;
                let body = &sp[9..];
                // (Saved before gases as particles were: as flows.)
                if let Some(se) = body.get(nc * rec..)
                    && se.len() >= 5
                    && &se[..4] == SE2
                {
                    w.settings.gas_flow = se[4] != 0;
                }
                if body.len() >= nc * rec {
                    for r in body[..nc * rec].chunks_exact(rec) {
                        let i = u32::from_le_bytes(r[..4].try_into().unwrap()) as usize;
                        if i >= n {
                            continue;
                        }
                        let mut x = [0.0f32; crate::gases::NS];
                        for (q, c) in r[4..].chunks_exact(4).enumerate().take(crate::gases::NS) {
                            x[q] = f32::from_le_bytes(c.try_into().unwrap()).clamp(0.0, 1.0);
                        }
                        w.sp.put(i, &x);
                    }
                }
            }
        }
        if gas.len() >= 4 + 12 * n && &gas[..4] == GAS {
            let raw = &gas[4..];
            for (k, v) in [&mut w.gd, &mut w.u, &mut w.v].into_iter().enumerate() {
                for (x, c) in v.iter_mut().zip(raw[k * 4 * n..(k + 1) * 4 * n].chunks_exact(4)) {
                    *x = f32::from_le_bytes(c.try_into().unwrap());
                }
            }
            // The air step's record of which cells are open, as they
            // are: on its first step it would take every open cell for
            // newly opened and fill it at one atmosphere.
            let lite = crate::mat::lite();
            w.open_mask = w.mat.iter().map(|&m| lite[m as usize].open).collect();
        }
        let amb = w.settings.ambient;
        for i in 0..n {
            if w.gd[i] >= 0.0 {
                w.pr[i] = w.gd[i] * w.t_gas_or_vapour(i).max(1.0) / amb;
            }
        }
    }
    Ok(w)
}
