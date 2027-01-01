//! Chemistry: molten metals mixing into alloys, oil refining and cracking,
//! lithium in water.

use crate::alloy;
use crate::mat::{self, *};
use crate::world::World;

/// A cell has just changed material by melting, boiling, freezing or
/// condensing (from `from`): set up its per-material extra.
pub fn changed(w: &mut World, i: usize, from: Mat) {
    let to = w.mat[i];
    // A melted oxide or ceramic remembers what it was, through boiling and
    // back, and freezes back to it.
    let old = w.aux[i];
    if crate::volatile::is_volatile(from) && crate::volatile::is_volatile(to) {
        return;
    }
    match (from, to) {
        (ROCK_VAPOUR, MELT) | (MELT, ROCK_VAPOUR) => return,
        (CRUSHED, MELT) => {
            let (src, a) = crate::minerals::crushed_from(old);
            w.aux[i] = crate::ore::melt_aux(src, a);
            return;
        }
        (_, MELT) => {
            w.aux[i] = crate::ore::melt_aux(from, old);
            return;
        }
        (MELT, _) => {
            // (`transitions` sent it to what it was.)
            w.aux[i] = crate::ore::melt_frozen_aux(old);
            return;
        }
        _ => {}
    }
    // A solution boiled or frozen off: what was in it stays behind.
    if crate::solution::is_solution(from) && !crate::solution::is_solution(to) {
        crate::solution::dried(w, i, from);
        return;
    }
    if !(mat::is_alloy(from) && mat::is_alloy(to)) {
        w.aux[i] = 0;
    }
    if to == OIL_VAPOUR {
        w.aux[i] = match from {
            GASOLINE => 0,
            KEROSENE => 1,
            DIESEL => 2,
            // Crude: a mix of fractions, and a heavy residue stays behind.
            _ => {
                let r = w.rng.f32();
                if r < 0.25 {
                    w.mat[i] = TAR;
                    0
                } else if r < 0.6 {
                    0
                } else if r < 0.82 {
                    1
                } else {
                    2
                }
            }
        };
    }
}

/// Mass fractions of the metals in a (molten) metal or alloy cell.
pub(crate) fn fractions(w: &World, i: usize) -> [f32; NMETALS] {
    let mut f = [0.0; NMETALS];
    let m = w.mat[i];
    if mat::is_alloy(m) {
        for (k, &p) in w.alloys.get(w.aux[i]).comp.iter().enumerate() {
            f[k] = p as f32 / alloy::UNITS as f32;
        }
    } else if let Some(k) = mat::get(m).metal {
        f[k] = 1.0;
    }
    f
}

/// Heat stored towards boiling (`latent`) is kept when a melt's make-up
/// changes, but no more than the new make-up needs to boil (none for a
/// pure metal far from boiling): the rest went off with the vapour.
/// Otherwise it would all come back at once as heat (copper left by hot
/// brass shooting past 2000 K).
fn keep_boiling_heat(w: &mut World, i: usize) {
    if w.latent[i] <= 0.0 {
        return;
    }
    let most = match w.mat[i] {
        MOLTEN_ALLOY => w.alloy_boils(i).map_or(0.0, |(k, _, f)| METAL_BOIL[k].1 * f * w.mass(i) * 0.95),
        _ => 0.0,
    };
    w.latent[i] = w.latent[i].min(most);
}

/// Molten alloy at i has the heat to boil out its metal that boils first
/// (its share, k, of the cell): as many cells as that share become the
/// metal's vapour, and the rest are left without it (on average: this
/// cell, at random, goes one way or the other).
pub fn boil_out(w: &mut World, i: usize) {
    let Some((k, _, share)) = w.alloy_boils(i) else { return };
    w.mark(i);
    if w.rng.chance(share) {
        w.mat[i] = metal_vapour(k);
        w.aux[i] = 0;
        return;
    }
    let mut f = fractions(w, i);
    f[k] = 0.0;
    let comp = alloy::quantize(&f, w.rng.f32());
    match alloy::pure(&comp) {
        Some(k) => {
            w.mat[i] = metal_molten(k);
            w.aux[i] = 0;
        }
        None => w.aux[i] = w.alloys.id(comp),
    }
}

fn same_metal(w: &World, a: usize, b: usize) -> bool {
    w.mat[a] == w.mat[b] && (!mat::is_alloy(w.mat[a]) || w.aux[a] == w.aux[b])
}

/// Two touching molten metals stir together: both become their mixture.
fn mix(w: &mut World, i: usize, j: usize) {
    let (mi, mj) = (w.mass(i), w.mass(j));
    let (fi, fj) = (fractions(w, i), fractions(w, j));
    let mut f = [0.0; NMETALS];
    for k in 0..NMETALS {
        f[k] = (fi[k] * mi + fj[k] * mj) / (mi + mj);
    }
    let r = w.rng.f32();
    let comp = alloy::quantize(&f, r);
    let (m, aux) = match alloy::pure(&comp) {
        Some(k) => (metal_molten(k), 0),
        None => (MOLTEN_ALLOY, w.alloys.id(comp)),
    };
    let e = w.cap(i) * w.t[i] + w.cap(j) * w.t[j];
    let stored = (w.latent[i].max(0.0) + w.latent[j].max(0.0)) * 0.5;
    for c in [i, j] {
        w.mark(c);
        w.mat[c] = m;
        w.aux[c] = aux;
        w.latent[c] = w.latent[c].min(0.0) + stored;
        keep_boiling_heat(w, c);
    }
    let t = e / (w.cap(i) + w.cap(j));
    w.t[i] = t;
    w.t[j] = t;
}

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];


pub fn step(w: &mut World, dh: f32) {
    let n = w.mat.len();
    let mut blasts: Vec<(usize, Blast)> = Vec::new();
    let _ = n;
    // ---- The gases mixed in the air ----
    // (The cells holding any that react picked out side by side first: of
    // the many empty cells awake, few.)
    // (Where the air's other gases are; anywhere, if the atmosphere is
    // one that reacts, as carbon dioxide does.)
    // (Gases as particles: none in the air, theirs the cells' reactions.)
    if w.gas_flows() {
        let tiles = if crate::airchem::in_atmosphere(w) { None } else { crate::air::gas_tiles(w) };
        for i in w.awake_where_par_in(tiles, |i| crate::airchem::active(w, i)) {
            crate::airchem::step(w, i, dh);
        }
    }
    w.each_awake(|w, i| {
        let m = w.mat[i];
        // ---- Liquids seeping into powders they react with ----
        if mat::lite()[m as usize].kind == mat::Kind::Liquid && crate::acid::seep(w, i, dh) && w.mat[i] != m {
            return;
        }
        // (The air's gases: after, below.)
        if m == EMPTY {
            return;
        }
        if m < METAL0 && m != OIL_VAPOUR && m != TAR && m != MOLTEN_ALLOY && !((m == COKE || m == CHARCOAL) && w.aux[i] > 0) && !(m == SAND && w.t[i] > 1420.0) && !(m == MOLTEN_GLASS && w.t[i] > 2040.0) && !(m == STEAM && w.t[i] > 700.0) {
            return;
        }
        let (x, y) = (i % w.w, i / w.w);
        // ---- Molten metals mix ----
        if mat::is_molten_metal(m) {
            for (dx, dy) in N4 {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && mat::is_molten_metal(w.mat[j])
                    && !same_metal(w, i, j)
                    && { w.mark(i); w.rng.chance(0.5) }
                {
                    mix(w, i, j);
                }
            }
            // Lead burning out of it in air (cupellation).
            if crate::ore::cupels(w.mat[i]) {
                crate::ore::cupel(w, i, dh);
            }
            return;
        }
        match m {
            // ---- Thermites: a metal taking a less reactive one's oxygen ----
            _ if crate::ore::is_oxide(m) && crate::ore::thermite(w, i) => {}
            // ---- Gas chemistry, furnace gases, sulfur ----
            _ if crate::reactions::reacts(m) && crate::reactions::react(w, i, dh) => {}
            // ---- Cracking: heavy oil breaks into lighter above ~450 °C ----
            // Tar into heavy oil vapour (and coke), each fraction into the
            // next lighter, gasoline into cracked gas (propane, methane,
            // hydrogen). The vapour made mixes into the air about it,
            // thinning its oxygen: a cracker fills with its own vapour, too
            // rich to burn (see `fire`), instead of every wisp catching as
            // it comes off.
            TAR | OIL_VAPOUR => {
                let t = w.t[i];
                let gasoline = m == OIL_VAPOUR && w.aux[i] == 0;
                let start = if gasoline { 820.0 } else { 720.0 };
                if t < start {
                    return;
                }
                w.mark(i);
                let rate = 0.01 * ((t - start) / 100.0).min(4.0);
                if !w.rng.chance(rate * dh) {
                    return;
                }
                let r = w.rng.f32();
                if m == TAR {
                    if r < 0.3 {
                        w.set(i, COKE, t);
                    } else {
                        w.set_aux(i, OIL_VAPOUR, t, 2);
                    }
                } else if gasoline {
                    let gas = if r < 0.55 { PROPANE } else if r < 0.85 { METHANE } else { HYDROGEN };
                    w.set(i, gas, t);
                } else {
                    w.aux[i] -= 1;
                    if r < 0.05 {
                        w.set(i, COKE, t);
                    } else if r < 0.3 {
                        // Some comes off as gas beside it.
                        let gas = if r < 0.15 { HYDROGEN } else if r < 0.24 { METHANE } else { PROPANE };
                        let (dx, dy) = N4[w.rng.below(4)];
                        if let Some(j) = w.nb(x, y, dx, dy)
                            && w.mat[j] == EMPTY
                        {
                            w.set(j, gas, t);
                        }
                    }
                }
                vapour_mixes_in(w, x, y);
            }
            // ---- Dissolving, solutions evening out, crystals ----
            _ if crate::ore::reacts(m) && crate::ore::react(w, i, dh) => {}
            CHLORINE | HCL_GAS | NH4CL => crate::electro::gas(w, i, dh),
            _ if crate::volatile::is_volatile(m) && crate::volatile::react(w, i, dh) => {}
            _ if crate::volatile::burns(m) && crate::volatile::burn(w, i, dh) => {}
            _ if crate::acid::reacts(m) && crate::acid::react(w, i, dh) => {}
            _ if crate::solution::is_solution(m) || crate::solution::is_crystal(m) => crate::solution::step(w, i, dh),
            // ---- Alkali metals + water → hydroxide + hydrogen + heat ----
            // (Lithium fizzes, sodium skates and hisses, potassium bursts
            // into flame, calcium bubbles slowly.)
            _ if water_reaction(m).is_some() => {
                let (rate, per_kg) = water_reaction(m).unwrap_or_default();
                for (dx, dy) in N4 {
                    let Some(j) = w.nb(x, y, dx, dy) else { continue };
                    // Water, or the metal's own hydroxide already made in
                    // it (still mostly water: sodium in lye goes on).
                    let Some(k) = mat::metal_or_powder(m) else { break };
                    let own = crate::salts::Pair::metal(k, crate::salts::an::HYDROXIDE);
                    let had = match crate::solution::ions_at(w, j) {
                        Some((p, n)) if p == own => n,
                        _ if w.mat[j] == WATER => 0.0,
                        _ => continue,
                    };
                    w.mark(i);
                    if !w.rng.chance((rate * dh).min(1.0)) {
                        continue;
                    }
                    let used = 0.2f32.min(w.fuel[i]);
                    let heat = per_kg * used * w.mass(i);
                    // Hydrogen off, and the metal's hydroxide in the water
                    // (2 Na + 2 H₂O → 2 NaOH + H₂): lye for sodium, potash
                    // lye for potassium, lime water for calcium (most of
                    // it settling out as slaked lime).
                    let Some(k) = mat::metal_or_powder(m) else { break };
                    let p = crate::salts::Pair::metal(k, crate::salts::an::HYDROXIDE);
                    let mol = used * METALS[k].rho / METAL_BOIL[k].2;
                    let eq = mol * crate::salts::charge(p.c) as f32 / 1000.0;
                    // (The heat shared with the water, which it boils: all
                    // of it in the metal set it burning in the air.)
                    let tj = w.t[j].max(373.15);
                    w.t[j] = tj;
                    crate::solution::write(w, j, p, had + eq);
                    let cj = w.cap(j);
                    w.t[j] += 0.6 * heat / cj.max(1e-9);
                    let ci = w.cap(i);
                    w.t[i] += 0.4 * heat / ci;
                    w.fuel[i] -= used;
                    let ti = w.t[i];
                    // (Half a mole of hydrogen an equivalent: mol × 500
                    // here gave a thousand times that, some hundred
                    // thousand atmospheres' worth from a cell of
                    // potassium, the air round it 30 000 K.)
                    crate::salts::put_gas(w, i, false, HYDROGEN, eq * 500.0, ti);
                    if w.fuel[i] <= 0.01 {
                        w.clear_cell(i);
                        break;
                    }
                }
            }
            _ => react(w, i, m, x, y, dh, &mut blasts),
        }
    });
    for (i, b) in blasts {
        if mat::blast(w.mat[i]).is_some() {
            explode(w, i, b);
        }
    }
}

/// Gas (a vapour cell is VAPOUR_GAS cells' worth) made at (x, y) mixes
/// into the open cells about it: their oxygen is thinned by as much.
fn vapour_mixes_in(w: &mut World, x: usize, y: usize) {
    let mut open = [0usize; 8];
    let mut n = 0;
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
        if let Some(j) = w.nb(x, y, dx, dy)
            && w.mat[j] == EMPTY
        {
            open[n] = j;
            n += 1;
        }
    }
    let keep = n as f32 / (n as f32 + crate::world::VAPOUR_GAS);
    for &j in &open[..n] {
        w.o2[j] *= keep;
    }
}

fn touching(w: &World, x: usize, y: usize, f: impl Fn(Mat) -> bool) -> Option<usize> {
    N4.iter().find_map(|&(dx, dy)| w.nb(x, y, dx, dy).filter(|&j| f(w.mat[j])))
}

/// Air with oxygen in it next to the cell.
fn airy(w: &World, x: usize, y: usize) -> f32 {
    N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).map(|j| w.air_o2(j)).fold(0.0, f32::max)
}

fn is_carbon(m: Mat) -> bool {
    matches!(m, CHARCOAL | COKE | COAL)
}

/// Oxides, thermite, fuses, gunpowder, gases that carry oxygen, and
/// explosives going off (gathered in `blasts`).
fn react(w: &mut World, i: usize, m: Mat, x: usize, y: usize, dh: f32, blasts: &mut Vec<(usize, Blast)>) {
    let t = w.t[i];
    match m {
        // ---- Iron: rusts in wet air, grows scale when hot in air ----
        // (Powdered too: all surface, it rusts the same way.)
        _ if m == IRON || Some(m) == powdered(IRON) => {
            let o2 = airy(w, x, y);
            if o2 > 0.05 && t > 900.0 {
                w.mark(i);
                if w.rng.chance((4e-4 * dh * o2 / 0.21).min(1.0)) {
                    w.set(i, WUSTITE, t);
                }
            } else if t < 373.0 && touching(w, x, y, |n| n == WATER).is_some() {
                // Water carries dissolved oxygen; at the waterline (air
                // too) it rusts fastest.
                w.mark(i);
                let rate = if o2 > 0.05 { 6e-4 } else { 1.5e-4 };
                if w.rng.chance((rate * dh).min(1.0)) {
                    w.set(i, HEMATITE, t);
                }
            }
        }
        // ---- Iron ore on hot carbon gives the iron back (a bloomery) ----
        HEMATITE | MAGNETITE | WUSTITE => {
            if t < 1100.0 {
                return;
            }
            let Some(c) = touching(w, x, y, is_carbon) else { return };
            w.mark(i);
            let rate = 0.01 * ((t - 1100.0) / 300.0).min(2.0);
            if w.rng.chance((rate * dh).min(1.0)) {
                // Taking the oxygen away costs heat; the carbon goes off
                // with it as carbon dioxide.
                let tn = t - 150.0;
                w.set(i, if tn > 1811.0 { MOLTEN_IRON } else { IRON }, tn);
                if w.rng.chance(0.5) {
                    let tc = w.t[c];
                    w.set(c, CO2, tc);
                }
            }
        }
        // ---- Thermite: aluminium takes the oxygen from rust, white hot ----
        THERMITE => {
            if t < 1470.0 {
                return;
            }
            w.mark(i);
            if !w.rng.chance(0.35) {
                return;
            }
            let out = if w.rng.chance(0.45) { MOLTEN_IRON } else { ALUMINA };
            w.set(i, out, 2800.0);
            for (dx, dy) in N4 {
                if let Some(j) = w.nb(x, y, dx, dy) {
                    if w.mat[j] == THERMITE {
                        w.mark(j);
                        w.t[j] = w.t[j].max(1500.0);
                    } else if w.mat[j] == EMPTY && w.rng.chance(0.3) {
                        w.set(j, FIRE, 2500.0);
                    }
                }
            }
        }
        // ---- Fuse: burns along at a steady pace, air or not ----
        FUSE => {
            let lit = w.fuel[i] < 1.0;
            if !lit {
                if t > 500.0 || touching(w, x, y, |n| n == FIRE).is_some() {
                    w.mark(i);
                    w.fuel[i] = 0.999;
                }
                return;
            }
            w.mark(i);
            w.fuel[i] -= 0.08;
            w.t[i] = w.t[i].max(1100.0);
            for (dx, dy) in N4 {
                let Some(j) = w.nb(x, y, dx, dy) else { continue };
                match w.mat[j] {
                    FUSE if w.fuel[i] < 0.5 && w.fuel[j] >= 1.0 => {
                        w.mark(j);
                        w.fuel[j] = 0.999
                    }
                    EMPTY if w.rng.chance(0.08) => w.set(j, FIRE, 1300.0),
                    n if mat::blast(n).is_some() || n == THERMITE => {
                        w.mark(j);
                        w.t[j] = w.t[j].max(1500.0)
                    }
                    _ => {}
                }
            }
            if w.fuel[i] <= 0.0 {
                if w.rng.chance(0.3) { w.set(i, ASH, 900.0) } else { w.clear_cell(i) }
            }
        }
        // ---- Pure oxygen: keeps its own cell rich, until it's used up ----
        OXYGEN => {
            let want = (1.0 - w.o2[i]).max(0.0);
            let take = want.min(w.fuel[i] * 4.0);
            if take > 0.0 {
                w.mark(i);
            }
            w.o2[i] += take;
            w.fuel[i] -= take / 4.0;
            if w.fuel[i] <= 0.01 {
                w.clear_cell(i);
            }
        }
        _ => {
            if let Some(b) = mat::blast(m) {
                let fire = touching(w, x, y, |n| n == FIRE).is_some();
                if t > b.trigger || (fire && m == GUNPOWDER) {
                    if b.radius == 0.0 {
                        deflagrate(w, i, x, y, b);
                    } else {
                        blasts.push((i, b));
                    }
                }
            }
        }
    }
}

/// Gunpowder going off: a flash of fire that lights the grains around it.
fn deflagrate(w: &mut World, i: usize, x: usize, y: usize, b: Blast) {
    let t = (w.t[i] + b.heat / 1000.0).min(2400.0);
    w.set(i, FIRE, t);
    if w.gas_active() {
        w.gt[i] = w.gt[i].max(t);
    }
    w.soot[i] = (w.soot[i] + 0.15).min(1.0);
    for (dx, dy) in [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)] {
        let Some(j) = w.nb(x, y, dx, dy) else { continue };
        w.mark(j);
        if w.mat[j] == GUNPOWDER {
            w.t[j] = w.t[j].max(700.0);
        } else if w.mat[j] != EMPTY && mat::get(w.mat[j]).device.is_none() {
            w.t[j] += 40.0;
        }
        // A puff outwards.
        if w.open_mask.get(j).copied().unwrap_or(false) {
            w.u[j] += dx as f32 * 40.0;
            w.v[j] += dy as f32 * 40.0;
        }
    }
}

/// An explosive cell detonating: a fireball, heat, brittle things shattered
/// to powder, loose things thrown outwards, other explosives set off.
pub fn explode(w: &mut World, c: usize, b: Blast) {
    let (cx, cy) = ((c % w.w) as i32, (c / w.w) as i32);
    w.set(c, FIRE, 3000.0);
    if w.gas_active() {
        w.gt[c] = 3000.0;
    }
    let r = b.radius;
    let ri = r.ceil() as i32;
    let mut cells: Vec<(f32, usize, f32, f32)> = Vec::with_capacity(((2 * ri + 1) * (2 * ri + 1)) as usize);
    for dy in -ri..=ri {
        for dx in -ri..=ri {
            let d = ((dx * dx + dy * dy) as f32).sqrt();
            if d > r || d == 0.0 {
                continue;
            }
            if let Some(j) = w.nb(cx as usize, cy as usize, dx, dy) {
                cells.push((d, j, dx as f32 / d, dy as f32 / d));
            }
        }
    }
    // Outermost first, so what's further in can be thrown into the room
    // made.
    cells.sort_by(|a, b| b.0.total_cmp(&a.0));
    let gas = w.gas_active();
    for (d, j, ux, uy) in cells {
        w.mark(j);
        let f = 1.0 - d / r;
        let m = w.mat[j];
        let x = mat::get(m);
        if x.device.is_some() {
            continue;
        }
        if m == EMPTY {
            if f > 0.45 && w.rng.chance(0.6) {
                w.set(j, FIRE, 2200.0 + 800.0 * f);
            }
            if gas {
                w.set_gt(j, w.gt[j].max(300.0 + 2500.0 * f));
            }
            w.soot[j] = (w.soot[j] + 0.35 * f).min(1.0);
            continue;
        }
        if let Some(bj) = mat::blast(m) {
            // Set off by the blast.
            if f > 0.15 {
                w.t[j] = w.t[j].max(bj.trigger + 100.0);
            }
            continue;
        }
        if !mat::insulated(m) {
            w.t[j] += 500.0 * f * f;
        }
        // Brittle solids shatter near the blast.
        let mut kind = x.kind;
        if kind == Kind::Solid
            && x.metal.is_none()
            && f > 0.35
            && w.rng.chance(f)
            && let Some(p) = powdered(m)
        {
            w.mat[j] = p;
            kind = Kind::Powder;
        }
        if matches!(kind, Kind::Powder | Kind::Liquid | Kind::Gas) {
            fling(w, j, ux, uy, ((r - d) * 1.2).round() as usize);
        }
    }
}

/// Throw cell j up to n cells along (ux, uy), through empty space.
fn fling(w: &mut World, j: usize, ux: f32, uy: f32, n: usize) {
    let (mut px, mut py) = ((j % w.w) as f32 + 0.5, (j / w.w) as f32 + 0.5);
    let mut at = j;
    for _ in 0..n {
        let (nx, ny) = (px + ux, py + uy);
        let (dx, dy) = ((nx.floor() - px.floor()) as i32, (ny.floor() - py.floor()) as i32);
        let Some(k) = w.nb(at % w.w, at / w.w, dx, dy) else { break };
        if k != at {
            if w.mat[k] != EMPTY {
                break;
            }
            w.swap_cells(at, k);
            at = k;
        }
        px = nx;
        py = ny;
    }
    w.moved[at] = w.frame;
}

/// How fast a metal (or its powder) reacts with water that touches it
/// (chance per second), and the heat per kg of metal (J/kg), if it does.
fn water_reaction(m: Mat) -> Option<(f32, f32)> {
    let base = unpowdered(m).unwrap_or(m);
    match mat::get(base).metal? {
        3 => Some((0.05, 32e6)),
        k if k == mat::OLD_METALS => Some((0.2, 8.0e6)),
        k if k == mat::OLD_METALS + 1 => Some((0.6, 5.0e6)),
        k if k == mat::OLD_METALS + 2 => Some((0.01, 10e6)),
        // Caesium explodes in water; barium and strontium bubble, faster
        // than calcium.
        k => {
            static T: std::sync::LazyLock<[Option<(f32, f32)>; mat::NMETALS]> = std::sync::LazyLock::new(|| {
                std::array::from_fn(|k| match METALS[k].symbol {
                    "Cs" => Some((1.0, 1.47e6)),
                    "Ba" => Some((0.03, 2.8e6)),
                    "Sr" => Some((0.02, 4.5e6)),
                    _ => None,
                })
            });
            T[k]
        }
    }
}
