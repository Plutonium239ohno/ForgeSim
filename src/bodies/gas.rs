//! The gas around bodies: sealed spaces and their pressure, the push of the
//! open air, the work a body does on the gas (and the gas on it), and gas
//! evened out as a body sweeps through it.

use super::*;

/// How far (cells) the gas beyond a liquid or a powder lying on a body
/// is looked for.
pub(super) const THROUGH: i32 = 24;

/// The gas a body's face at cell j (outward along dx, dy) meets: j itself
/// if it's gas, or the gas beyond a layer of liquid or powder lying on the
/// face (it can't be squeezed: it passes the push on, and the room the
/// body makes or takes). (Seen past only as gas, fuel poured onto a
/// piston's crown hid the cylinder from it: the charge was taken for open
/// air, squeezed without warming and let out cooling, colder every turn.)
pub(super) fn gas_beyond(w: &World, j: usize, dx: i32, dy: i32) -> Option<usize> {
    let mut k = j;
    for _ in 0..THROUGH {
        if w.body[k] != 0 {
            return None;
        }
        let m = w.mat[k];
        if gas_open(m) {
            return Some(k);
        }
        if !matches!(mat::get(m).kind, Kind::Liquid | Kind::Powder) {
            return None;
        }
        k = w.nb(k % w.w, k / w.w, dx, dy)?;
    }
    None
}

/// Gas spaces smaller than this (cells) aren't held sealed.
pub(super) const SEALED_MIN: usize = 40;

/// The biggest gas space that can be sealed (cells): any bigger is the
/// room around.
pub(super) const SEALED_MAX: usize = 15_000;

/// The gas in each sealed space warms as bodies squeeze it and cools as
/// they let it out (T·V^0.4 stays the same): the same law the push on the
/// bodies followed, so the heat the gas loses is the work it did.
pub(super) fn adiabatic(w: &mut World, dv: &[f32]) {
    if dv.iter().all(|&d| d == 0.0) || w.label.len() != w.mat.len() {
        return;
    }
    let cells = std::mem::take(&mut w.bodies.sealed_cells);
    // How much gas each space has (a space with next to none, a vacuum
    // drawn behind a piston, isn't warmed by being squeezed: there's
    // nothing in it to warm).
    let nr = w.bodies.regions.len();
    let mut gas = vec![(0.0f32, 0.0f32); nr];
    for &i in &cells {
        let i = i as usize;
        if let Some(g) = gas.get_mut(w.label[i] as usize) {
            g.0 += w.gd[i].max(0.0);
            g.1 += 1.0;
        }
    }
    let f: Vec<f32> = w
        .bodies
        .regions
        .iter()
        .zip(dv)
        .zip(&gas)
        .map(|((&(_, v0), &d), &(g, n))| {
            if v0 <= 0.0 || n <= 0.0 || g < 0.02 * n {
                return 1.0;
            }
            // (Still sealed at the end of the step, it expanded all the
            // way: a port that opens is seen to next step, by `pressure`.)
            // (Squeezed to less than half in one go, it's a sliver the
            // body is crushing: its gas is pushed aside as the body covers
            // it, `squeeze`. Taken as squeezed to a tenth, 2.5 times as
            // hot each go, a one-cell sliver beside a fast piston came to
            // millions of K over a step's goes and set off everything
            // about it.)
            (v0 / (v0 + d).max(0.5 * v0)).powf(0.4)
        })
        .collect();
    for &i in &cells {
        let i = i as usize;
        if !w.sealed[i] {
            continue;
        }
        let Some(&k) = f.get(w.label[i] as usize) else { continue };
        if k == 1.0 {
            continue;
        }
        // Its pressure now (so a port opening next step lets it down from
        // here, not from where it started this step).
        w.pr[i] *= k.powf(1.4 / 0.4);
        if mat::get(w.mat[i]).kind == Kind::Gas {
            w.t[i] *= k;
        } else {
            w.gt[i] *= k;
            if w.mat[i] == EMPTY {
                w.t[i] = w.gt[i];
            }
        }
    }
    w.bodies.sealed_cells = cells;
}

/// Gas pressure: every connected gas space that is sealed off (not open to
/// a void edge, and not the bulk of the world) has the pressure of an ideal
/// gas, from how much gas is in it, how hot it is and how much room it has.
/// Within it the pressure is even (the gas denser where colder). Open
/// spaces stay at one atmosphere.
///
/// The air in a sealed space is kept track of (a body moving in squeezes
/// it, moving out leaves room); each vapour cell (steam, fuel vapour)
/// counts as VAPOUR_GAS cells' worth of gas, so boiling in a closed vessel
/// raises the pressure and condensing lets it fall. Cells newly opened
/// (burnt, melted, a liquid moved off) start at the space's pressure.
pub fn pressure(w: &mut World) {
    let n = w.mat.len();
    if w.settings.atmosphere.is_vacuum() {
        w.pr.fill(0.0);
        w.bodies.regions.clear();
        return;
    }
    let amb = w.settings.ambient;
    let void = w.settings.edges == Edges::Void;
    let mut label = std::mem::take(&mut w.label);
    if label.len() != n {
        label.clear();
        label.resize(n, 0);
        w.bodies.labelled.clear();
    } else {
        for &i in &w.bodies.labelled {
            label[i as usize] = 0;
        }
    }
    let old_labelled = std::mem::take(&mut w.bodies.labelled);
    let old_sealed = std::mem::take(&mut w.bodies.sealed_cells);
    let stray = std::mem::take(&mut w.bodies.stray_sealed);
    let mut labelled: Vec<u32> = Vec::with_capacity(old_labelled.len());
    let mut sealed_cells: Vec<u32> = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    let mut region: Vec<u32> = Vec::new();
    let mut next = 0u32;
    let mut regions: Vec<(f32, f32)> = vec![(1.0, 0.0)];
    let mut pockets: Vec<bool> = vec![false];
    let mut any_sealed = false;
    let mut opened: Vec<(u32, f32, f32)> = Vec::new();
    // Only the gas spaces that touch a body matter (and a space bigger
    // than SEALED_MAX is the room: open).
    let mut seeds: Vec<usize> = Vec::new();
    for b in w.bodies.list.iter().filter(|b| b.layer == 0) {
        seeds.extend(faces(w, &b.stamped, b.id).filter_map(|f| gas_beyond(w, f.j, f.dx, f.dy)));
    }
    for s in seeds {
        if label[s] != 0 {
            continue;
        }
        next += 1;
        regions.push((1.0, 0.0));
        pockets.push(false);
        region.clear();
        stack.clear();
        stack.push(s as u32);
        label[s] = next;
        labelled.push(s as u32);
        let mut escapes = false;
        while let Some(i) = stack.pop() {
            let i = i as usize;
            region.push(i as u32);
            if region.len() >= SEALED_MAX {
                escapes = true;
                region.append(&mut stack);
                break;
            }
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                match w.nb(x, y, dx, dy) {
                    Some(j) => {
                        if mat::gas_open(w.mat[j]) {
                            // Once it's found to be open, only gas that was
                            // sealed in last step still needs seeing to (let
                            // down to one atmosphere); the rest of the room is
                            // open anyway.
                            if label[j] == 0 && (!escapes || w.sealed[j]) {
                                label[j] = next;
                                labelled.push(j as u32);
                                stack.push(j as u32);
                            } else if label[j] != next && label[j] != 0 {
                                // Joins a space already found to be the room.
                                escapes = true;
                            }
                        }
                    }
                    None => escapes |= void,
                }
            }
        }
        // A pocket only a few cells big (air caught under a puddle, in a
        // crack beside a wheel) leaks (to the air step's). A
        // space open to the room keeps the gas it has: the air step lets it
        // out (a puff from an opened port) or draws air in.
        // (A space already sealed stays so however small it's squeezed:
        // an engine's charge at the top of its stroke. Let go as a pocket
        // that kept its heat as it opened out, it pushed the piston back
        // down harder than it had held it up: an engine with nothing in
        // it wound itself up.)
        let was_sealed = 2 * region.iter().filter(|&&i| w.sealed[i as usize]).count() >= region.len();
        if !escapes && region.len() < SEALED_MIN && !was_sealed {
            // A closed pocket too small to hold sealed: not sealed (the
            // air step's), but no gas comes into it from nowhere. Room in
            // it is empty till its gas spreads in (as in a sealed space).
            // (Room beside a piston, filled at the pocket's pressure as
            // the piston slid, was carried up into the cylinder by the
            // notches in its wall: a cylinder drawn down filled up, and
            // its gas warmed as it was squeezed again.)
            pockets[next as usize] = true;
            let cells: Vec<usize> = region.iter().map(|&i| i as usize).collect();
            let (mut moles, mut heat) = (0.0f64, 0.0f64);
            for &i in &cells {
                if w.gd[i] < 0.0 {
                    w.gd[i] = 0.0;
                }
                moles += w.gd[i] as f64;
                heat += w.gd[i] as f64 * w.t_gas_or_vapour(i).max(1.0) as f64;
                if w.sealed[i] {
                    w.mark(i);
                }
                w.sealed[i] = false;
            }
            if moles > 0.0 {
                settle(w, &cells, moles, heat / (cells.len() as f64 * amb as f64));
            }
            continue;
        }
        if escapes {
            for &i in &region {
                let i = i as usize;
                if escapes && w.sealed[i] {
                    // Sealed until now and just opened (a port uncovered):
                    // it evens out with the air it opens onto at once (see
                    // below), gas and heat kept: drawn down below one
                    // atmosphere, it draws that air in; under pressure, it
                    // blows down into it. (Through a real port that takes a
                    // millisecond or so; the air step's slowed sound would
                    // choke the port and leave it for a good part of a
                    // turn.) Room in it with no gas yet stays empty.
                    if w.gd[i] < 0.0 {
                        w.gd[i] = 0.0;
                    }
                    opened.push((i as u32, 0.0, 0.0));
                } else if w.gd[i] < 0.0 {
                    // Newly open onto the room: the air around fills it.
                    w.gd[i] = w.pr[i].max(0.0) * amb / w.t_gas_or_vapour(i).max(1.0);
                }
                if w.sealed[i] {
                    w.mark(i);
                }
                w.sealed[i] = false;
            }
            continue;
        }
        // Sealed: the gas in it is kept track of. Cells newly opened (with
        // no gas yet) are room, except vapour just boiled off a liquid:
        // VAPOUR_GAS times the space's pressure's worth (boiling in a
        // closed vessel builds pressure).
        let (mut moles, mut heat) = (0.0f64, 0.0f64);
        let (mut p_old, mut n_old) = (0.0f64, 0.0f64);
        for &i in &region {
            let i = i as usize;
            if w.gd[i] >= 0.0 {
                moles += w.gd[i] as f64;
                heat += w.gd[i] as f64 * w.t_gas_or_vapour(i).max(1.0) as f64;
                p_old += w.pr[i] as f64;
                n_old += 1.0;
            }
        }
        let p_was = if n_old > 0.0 { p_old / n_old } else { 1.0 };
        for &i in &region {
            let i = i as usize;
            if w.gd[i] < 0.0 {
                if mat::get(w.mat[i]).kind == Kind::Gas {
                    // Vapour just boiled off a liquid: its gas comes from the
                    // liquid. (Anything else newly open, a valve opened onto
                    // the space, a cell burnt away, is room with no gas in it:
                    // the space's pressure falls. Given the space's pressure, a
                    // valve opening onto a squeezed charge made gas from
                    // nothing, every turn.)
                    let t = w.t_gas_or_vapour(i).max(1.0) as f64;
                    // (VAPOUR_GAS times the space's pressure, up to one
                    // atmosphere's: uncapped it compounded, a pocket sealed
                    // under cracking tar going to 400 atm.)
                    let born = p_was.min(1.0) * amb as f64 / t * VAPOUR_GAS as f64;
                    w.gd[i] = born as f32;
                    moles += born;
                    heat += born * t;
                } else {
                    w.gd[i] = 0.0;
                }
            }
        }
        // Its gas and heat even through it: one pressure, P·V the heat
        // (see `settle`).
        let cells: Vec<usize> = region.iter().map(|&i| i as usize).collect();
        let mut p = (heat / (cells.len() as f64 * amb as f64)) as f32;
        // Only the pores of a powder (a bed under a liquid, say): gas
        // squeezed into them bubbles out through what covers them, so they
        // hold no more than an atmosphere. (Kept, a coke bed under cracking
        // tar took a share of every bubble of vapour that touched it, and
        // went to 90 atm.)
        if p > 1.0 && cells.iter().all(|&i| mat::get(w.mat[i]).kind == Kind::Powder) {
            moles /= p as f64;
            p = 1.0;
        }
        regions[next as usize] = (p, region.len() as f32 * VOL);
        if moles > 0.0 {
            settle(w, &cells, moles, p as f64);
        } else {
            for &i in &cells {
                w.gd[i] = 0.0;
                w.pr[i] = 0.0;
            }
        }
        for &i in &cells {
            if !w.sealed[i] {
                w.mark(i);
            }
            w.sealed[i] = true;
            sealed_cells.push(i as u32);
        }
        any_sealed = true;
    }
    // Everywhere else: not sealed (the air step's). (Only cells sealed
    // before can be.)
    for &i in old_sealed.iter().chain(&stray).chain(&old_labelled) {
        if label[i as usize] == 0 {
            w.sealed[i as usize] = false;
        }
    }
    w.bodies.labelled = labelled;
    w.bodies.sealed_cells = sealed_cells;
    w.bodies.had_sealed = any_sealed;
    w.label = label;
    w.bodies.regions = regions;
    w.bodies.pockets = pockets;
    if !opened.is_empty() {
        even_out(w, &opened, &[]);
    }
}

/// Gravity and gas pressure on each body (and drag in liquids).
/// The open air's push on a body is felt above or below one atmosphere by
/// more than this (atm): a body's own wake (the gas it shoves aside, not
/// yet spread) is no push on it.
pub(super) fn open_band() -> f32 {
    0.05
}

/// The open air's pressure against a body's face at gas cell j: the mean
/// over j and the open gas cells around it (a jet or blast is broad; a
/// one-cell spike of gas a body just shoved aside is its own wake).
pub(super) fn open_p(w: &World, j: usize) -> f32 {
    let (x, y) = ((j % w.w) as i32, (j / w.w) as i32);
    let (mut s, mut n) = (0.0f32, 0.0f32);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (xx, yy) = (x + dx, y + dy);
            if xx < 0 || yy < 0 || xx >= w.w as i32 || yy >= w.h as i32 {
                continue;
            }
            let k = yy as usize * w.w + xx as usize;
            if w.body[k] == 0 && !w.sealed[k] && w.gd[k] >= 0.0 && mat::gas_open(w.mat[k]) {
                s += w.pr[k];
                n += 1.0;
            }
        }
    }
    if n > 0.0 { s / n } else { w.pr[j] }
}

pub(super) fn forces(w: &mut World) {
    let mut list = std::mem::take(&mut w.bodies.list);
    for b in list.iter_mut() {
        let (gx, gy) = w.gravity_at(
            b.pos.x.clamp(0.0, w.w as f32 - 1.0) as usize,
            b.pos.y.clamp(0.0, w.h as f32 - 1.0) as usize,
        );
        b.force = v2(gx, gy).mul(9.81 * b.mass);
        b.torque = 0.0;
        b.gas.clear();
        if b.layer > 0 {
            // A parts layer: no air or liquids.
            b.drag = 0.0;
            continue;
        }
        let mut wet = 0.0;
        let mut n_faces = 0.0;
        for f in faces(w, &b.stamped, b.id) {
            n_faces += 1.0;
            if mat::get(w.mat[f.j]).kind == Kind::Liquid {
                wet += 1.0;
            }
            // (Through a liquid or powder lying on it: see `gas_beyond`.)
            let Some(j) = gas_beyond(w, f.j, f.dx, f.dy) else {
                continue;
            };
            // The gas pushes on this face, into the body: a sealed space's
            // push is worked out as the body moves (solve); the open air's
            // (a jet's, a blast's) from its pressure now (above or below
            // the atmosphere's all round): `open_push`, after the body has
            // moved.
            if !w.sealed[j] || w.label.len() != w.mat.len() {
                continue;
            }
            let (a, m) = (f.inward(), f.moment(b.pos));
            let lab = w.label[j];
            match b.gas.iter_mut().find(|g| g.0 == lab) {
                Some(g) => {
                    g.1 = g.1.add(a);
                    g.2 += m;
                }
                None => b.gas.push((lab, a, m)),
            }
        }
        b.drag = if n_faces > 0.0 { wet / n_faces } else { 0.0 };
        // Buoyancy, roughly: the liquid it's in holds up as much of its
        // volume as its faces are wet.
        if wet > 0.0 {
            b.force = b
                .force
                .sub(v2(gx, gy).mul(9.81 * 1000.0 * VOL * b.cells.len() as f32 * b.drag));
        }
    }
    w.bodies.list = list;
}

/// The open air's push on each body (a jet's, a blast's: its pressure
/// above or below the atmosphere's all round), given as the go ends, from
/// the air as the body has left it. (Taken from the air as the go began,
/// the push a body built up ahead of itself in one go was felt in the
/// next, when it might be going the other way: a piston turning about at
/// the end of its stroke was pushed back by its own wake, every stroke,
/// and an engine with nothing in it wound itself up.)
pub(super) fn open_push(w: &mut World, h: f32) {
    if w.label.len() != w.mat.len() || w.settings.atmosphere.is_vacuum() {
        return;
    }
    let band = open_band();
    let mut list = std::mem::take(&mut w.bodies.list);
    let mut seeds: Vec<u32> = Vec::new();
    let mut pushed = Vec::new();
    for b in list.iter_mut().filter(|b| b.layer == 0) {
        let (mut f, mut t) = (v2(0.0, 0.0), 0.0f32);
        seeds.clear();
        for face in faces(w, &b.stamped, b.id) {
            let j = face.j;
            if w.body[j] != 0 || w.sealed[j] || !gas_open(w.mat[j]) {
                continue;
            }
            let d = (open_p(w, j) - 1.0).clamp(-1.0, 50.0);
            let g = (d.abs() - band).max(0.0).copysign(d) * ATM * w.settings.pressure;
            if g == 0.0 {
                continue;
            }
            f = f.add(face.inward().mul(g));
            t += face.moment(b.pos) * g;
            seeds.push(j as u32);
        }
        if seeds.is_empty() {
            continue;
        }
        let dv = f.mul(h / (b.mass * DX));
        b.vel = b.vel.add(along(b.axis(), dv));
        let turns = !b.upright && b.axis().is_none();
        if turns {
            b.omega += h * t / (b.inertia * DX * DX);
        }
        let f = along(b.axis(), f);
        pushed.push((b.id, f, if turns { t } else { 0.0 }, seeds.clone()));
    }
    w.bodies.list = list;
    w.bodies.pushed = pushed;
}

/// The work the open air's push did on each body as it moved this go
/// comes out of the gas that pushed (put into it, if the body pushed the
/// air back): the air can move a body only by spending its own heat, as a
/// jet does. (Given free, the push a piston met on the way up and on the
/// way down didn't come out even: an engine with nothing in it wound
/// itself up. Charged by the speed it gave, not the distance it moved
/// the body, a body pushed against a wall drained the air beside it every
/// go.)
pub(super) fn pay_open(w: &mut World, from: &[(V2, f32)]) {
    let pushed = std::mem::take(&mut w.bodies.pushed);
    if !w.settings.gas_heat || w.settings.atmosphere.is_vacuum() {
        return;
    }
    let amb = w.settings.ambient;
    for (id, f, t, seeds) in pushed {
        let Some(k) = w.bodies.list.iter().position(|b| b.id == id) else { continue };
        let Some(&(p0, a0)) = from.get(k) else { continue };
        let b = &w.bodies.list[k];
        let d = b.pos.sub(p0).mul(DX);
        let work = f.x * d.x + f.y * d.y + t * (b.angle - a0);
        if work == 0.0 {
            continue;
        }
        // In the gas's units (amount × K): heat = p·V/(γ−1).
        let de = -work * 0.4 * amb / (ATM * w.settings.pressure * VOL);
        let seeds: Vec<usize> = seeds.into_iter().map(|i| i as usize).collect();
        spread_heat(w, &seeds, de);
    }
    pay_ambient(w, from);
}

/// The atmosphere's share of the work a body's faces do on the open air:
/// one atmosphere times the room each face swept into it (taken back
/// where a face drew away from it). A body feels only the pressure above
/// or below one atmosphere, while a sealed space behind it spends its
/// whole P·dV as it expands; the rest, pushing back the air ahead, went
/// nowhere. The air the body pushed out of a vent then cooled by the
/// expansion it does as it leaves, without the work that pushed it out:
/// the open side of a piston chilled tens of K a stroke, and the air
/// blown out of a tube was well below freezing.
pub(super) fn pay_ambient(w: &mut World, from: &[(V2, f32)]) {
    let amb = w.settings.ambient;
    let mut warm: Vec<usize> = Vec::new();
    let mut cool: Vec<usize> = Vec::new();
    for k in 0..w.bodies.list.len() {
        let b = &w.bodies.list[k];
        if b.layer != 0 {
            continue;
        }
        let Some(&(p0, a0)) = from.get(k) else { continue };
        let moved = b.pos.sub(p0);
        let turned = b.angle - a0;
        if moved.len() < 1e-4 && turned.abs() < 1e-6 {
            continue;
        }
        let (pos, angle, id) = (b.pos, b.angle, b.id);
        let (mut up, mut down) = (0.0f32, 0.0f32);
        warm.clear();
        cool.clear();
        for f in faces(w, &w.bodies.list[k].stamped, id) {
            let Some(g) = gas_beyond(w, f.j, f.dx, f.dy) else { continue };
            if w.sealed[g] {
                continue;
            }
            // The face's own sweep (cells, along its outward normal).
            let at = f.at();
            let was = p0.add(at.sub(pos).rot(a0 - angle));
            let s = at.sub(was).dot(v2(f.dx as f32, f.dy as f32));
            if s > 0.0 {
                up += s;
                warm.push(g);
            } else if s < 0.0 {
                down -= s;
                cool.push(g);
            }
        }
        // In the gas's units (amount × K): P·V/(γ−1) is the heat, so one
        // atmosphere over a cell's room is 0.4·amb.
        if up > 0.0 {
            let seeds = std::mem::take(&mut warm);
            spread_heat(w, &seeds, 0.4 * amb * up);
            warm = seeds;
        }
        if down > 0.0 {
            let seeds = std::mem::take(&mut cool);
            spread_heat(w, &seeds, -0.4 * amb * down);
            cool = seeds;
        }
    }
}

/// How many cells of gas the heat a body gives the open air (or takes
/// from it) is shared through.
pub(super) const SPREAD: usize = 400;

/// Heat de (gas amount × K) given to (or, negative, taken from) the open
/// gas about `seeds`: the nearest SPREAD cells of it, each warmed alike.
/// (Into the cells touching a piston alone, the work it does pumping air
/// through a vent made them thousands of K: a cell of air holds next to
/// no heat.)
pub(super) fn spread_heat(w: &mut World, seeds: &[usize], de: f32) {
    let open = |w: &World, j: usize| w.body[j] == 0 && !w.sealed[j] && w.gd[j] >= 0.0 && gas_open(w.mat[j]);
    w.seen_tick = w.seen_tick.wrapping_add(1).max(1);
    if w.seen_tick == 1 {
        w.seen.fill(0);
    }
    let st = w.seen_tick;
    let mut cells: Vec<usize> = Vec::with_capacity(SPREAD);
    for &j in seeds {
        if w.seen[j] != st && open(w, j) {
            w.seen[j] = st;
            cells.push(j);
        }
    }
    let mut k = 0;
    while k < cells.len() && cells.len() < SPREAD {
        let i = cells[k];
        k += 1;
        let (x, y) = (i % w.w, i / w.w);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(j) = w.nb(x, y, dx, dy)
                && w.seen[j] != st
                && open(w, j)
            {
                w.seen[j] = st;
                cells.push(j);
            }
        }
    }
    let g: f32 = cells.iter().map(|&j| w.gd[j]).sum();
    // (Next to no gas: a vacuum drawn behind a piston. The push on the
    // body is reckoned against a whole atmosphere, the other side's; paid
    // to the wisps of gas here, they came to tens of thousands of K.)
    if g <= 1e-6 || g < 0.05 * cells.len() as f32 {
        return;
    }
    let dt = de / g;
    let amb = w.settings.ambient;
    for &j in &cells {
        if w.gd[j] <= 0.0 {
            continue;
        }
        let t0 = w.t_gas_or_vapour(j).max(1.0);
        // (No more than a squeeze to half could do in one go.)
        let t1 = (t0 + dt).clamp(0.5 * t0, 1.32 * t0);
        set_gas_t(w, j, t1);
        w.pr[j] = w.gd[j] * t1 / amb;
    }
}

/// The push of the sealed gas on each body, with the bodies where they are
/// now (each space squeezed or let out adiabatically since the step began,
/// so the work the gas does on a body over a stroke is right however big
/// the steps). `atm`: what a pressure of 1 is (Pa).
pub(super) fn gas_push(list: &[Body], start: &[(V2, f32)], regions: &[(f32, f32)], amb: f32, atm: f32) -> Vec<(V2, f32)> {
    let dv = volume_change(list, start, regions.len());
    let p: Vec<f32> = regions
        .iter()
        .zip(&dv)
        .map(|(&(p0, v0), &d)| if v0 > 0.0 { p0 * (v0 / (v0 + d).max(0.1 * v0)).powf(1.4) } else { amb })
        .collect();
    list.iter()
        .map(|b| {
            let (mut f, mut t) = (v2(0.0, 0.0), 0.0);
            for &(lab, a, m) in &b.gas {
                let g = (p.get(lab as usize).copied().unwrap_or(amb) - amb) * atm;
                f = f.add(a.mul(g));
                t += m * g;
            }
            (f, t)
        })
        .collect()
}

/// How much each sealed gas space has grown since `start` (m³).
pub(super) fn volume_change(list: &[Body], start: &[(V2, f32)], n: usize) -> Vec<f32> {
    let mut dv = vec![0.0f32; n];
    for (b, &(p0, a0)) in list.iter().zip(start) {
        let (d, da) = (b.pos.sub(p0).mul(DX), b.angle - a0);
        for &(lab, a, m) in &b.gas {
            if let Some(x) = dv.get_mut(lab as usize) {
                *x += a.dot(d) + m * da;
            }
        }
    }
    dv
}

/// The gas in cell i pushed into cell j, mixed with j's. (Outside a
/// sealed space, `even_out` then spreads it through the space about; in a
/// sealed space `pressure` does.)
pub(super) fn squeeze(w: &mut World, i: usize, j: usize) {
    let (gi, gj) = (w.gd[i].max(0.0), w.gd[j].max(0.0));
    let g = gi + gj;
    if !w.sealed[j] && gi > 0.0 {
        w.bodies.shoved.push((j as u32, gi, w.t_gas_or_vapour(i)));
    }
    // (Mixed by amount, sealed space or not: its heat is the sum of
    // theirs. Added to a sealed space at that space's temperature, cold
    // gas swept into a hot space came out hot: heat from nowhere.)
    if g > 0.0 && w.settings.gas_heat {
        let ti = w.t_gas_or_vapour(i).max(1.0);
        let tj = w.t_gas_or_vapour(j).max(1.0);
        set_gas_t(w, j, (gi * ti + gj * tj) / g);
    }
    w.gd[j] = g;
    w.pr[j] = g * w.t_gas_or_vapour(j).max(1.0) / w.settings.ambient;
}

/// How far (cells) the push or pull of a moving body on the open gas
/// evens out within one go, and at most how many cells.
pub(super) const EVEN_REACH: u16 = 40;

pub(super) const EVEN_MAX: usize = 40_000;

/// Sound is far faster than anything here moves (the slowed sound of the
/// air step isn't, so it can't be left to that): the gas a body pushed
/// aside this step, and the room it left, even out at once through the
/// open space about it, out to EVEN_REACH. Each connected pocket of that
/// space comes to one pressure, its gas and its heat kept (`settle`); the
/// room left behind fills from the pocket it opens onto, if any (not from
/// across the body). A piston a whole stroke a step spreads its cylinder's
/// charge evenly, as a real one does, instead of packing the gas it sweeps
/// into one hot thin layer against its crown. A sealed space just opened (a
/// port uncovered) evens out with the air it opens onto the same way.
pub(super) fn even_out(w: &mut World, shoved: &[(u32, f32, f32)], refilled: &[usize]) {
    let amb = w.settings.ambient;
    // The room left behind: nothing in it yet.
    for &i in refilled {
        w.gd[i] = 0.0;
    }
    let open = |w: &World, j: usize| w.body[j] == 0 && w.gd[j] >= 0.0 && !w.sealed[j] && mat::gas_open(w.mat[j]);
    let mut seeds: Vec<usize> = shoved.iter().map(|s| s.0 as usize).chain(refilled.iter().copied()).filter(|&j| open(w, j)).collect();
    if seeds.is_empty() {
        return;
    }
    let n = w.mat.len();
    let mut mark = std::mem::take(&mut w.bodies.even_mark);
    let mut depth = std::mem::take(&mut w.bodies.even_depth);
    if mark.len() != n {
        mark = vec![0; n];
        depth = vec![0; n];
        w.bodies.even_tick = 0;
    }
    if w.bodies.even_tick > u32::MAX - 8 {
        mark.fill(0);
        w.bodies.even_tick = 0;
    }
    let reach = w.bodies.even_tick + 3;
    let done = reach + 1;
    let room = reach + 2;
    w.bodies.even_tick = room;
    // (Marks: reach / done for cells in reach, `room` kept apart in a
    // list: the room left behind.)
    let is_room = |i: usize, rooms: &[usize]| rooms.binary_search(&i).is_ok();
    let mut rooms: Vec<usize> = refilled.to_vec();
    rooms.sort_unstable();
    rooms.dedup();
    seeds.sort_unstable();
    seeds.dedup();
    // The space within reach (by steps through open gas from where the
    // body touched it), then its connected pockets.
    let mut q: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let mut count = 0usize;
    for &j in &seeds {
        mark[j] = reach;
        depth[j] = 0;
        q.push_back(j);
        count += 1;
    }
    while let Some(i) = q.pop_front() {
        let d = depth[i];
        if d >= EVEN_REACH || count >= EVEN_MAX {
            continue;
        }
        let (x, y) = (i % w.w, i / w.w);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(j) = w.nb(x, y, dx, dy)
                && mark[j] != reach
                && open(w, j)
            {
                mark[j] = reach;
                depth[j] = d + 1;
                q.push_back(j);
                count += 1;
            }
        }
    }
    let mut pocket: Vec<usize> = Vec::new();
    for &s0 in &seeds {
        if mark[s0] != reach {
            continue;
        }
        pocket.clear();
        mark[s0] = done;
        pocket.push(s0);
        let mut k = 0;
        while k < pocket.len() {
            let i = pocket[k];
            k += 1;
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && mark[j] == reach
                {
                    mark[j] = done;
                    pocket.push(j);
                }
            }
        }
        let (mut m, mut e) = (0.0f64, 0.0f64);
        for &i in &pocket {
            if is_room(i, &rooms) {
                continue;
            }
            let a = w.gd[i].max(0.0) as f64;
            m += a;
            e += a * w.t_gas_or_vapour(i).max(1.0) as f64;
        }
        if m <= 1e-9 {
            continue;
        }
        // Its gas and heat spread through the room it has now: P·V, the
        // heat, kept. (The work a body does on the open air, or it on the
        // body, is the air's push on it: `open_push`. Given to the gas
        // here as well, as P·dV, it came back over a turn as more than it
        // cost: an engine with nothing in it wound itself up.)
        let p1 = e / (pocket.len() as f64 * amb as f64);
        settle(w, &pocket, m, p1);
    }
    w.bodies.even_mark = mark;
    w.bodies.even_depth = depth;
}

/// Gas amount m spread through `cells` at one pressure p (atm): each
/// cell's gas keeps its warmth relative to the rest (a cell with next to
/// no gas, or none, takes the mean), all scaled together so the amount
/// comes to m. The heat is then p·amb per cell, whatever the
/// temperatures were: a space evens out keeping both its gas and its heat. (Shared out by 1/T alone, a nearly
/// empty cell drawn down to a few kelvin took most of a space's gas when
/// it joined it, and the space's heat with it; or, refilled, made gas.)
pub(super) fn settle(w: &mut World, cells: &[usize], m: f64, p: f64) {
    if cells.is_empty() || m <= 0.0 {
        return;
    }
    let amb = w.settings.ambient as f64;
    let n = cells.len() as f64;
    // Each cell's own temperature counts by how much gas it has: a cell
    // with next to none (or none) takes the mean of the rest. (Not warmed
    // by how far it's squeezed either: kept warm, or warmed, a wisp beside
    // a piston ratcheted up to thousands of K, a little every stroke.)
    let (mut e, mut mm) = (0.0f64, 0.0f64);
    for &i in cells {
        let a = (w.gd[i] as f64).max(0.0);
        e += a * w.t_gas_or_vapour(i).max(1.0) as f64;
        mm += a;
    }
    let t_mean = if mm > 0.0 { e / mm } else { p * amb * n / m };
    let c = 0.25 * m / n;
    let mut inv = 0.0f64;
    let rel: Vec<f64> = cells
        .iter()
        .map(|&i| {
            let a = (w.gd[i] as f64).max(0.0);
            let t = w.t_gas_or_vapour(i).max(1.0) as f64;
            let r = (a * t + c * t_mean) / (a + c);
            inv += 1.0 / r;
            r
        })
        .collect();
    // Σ p·amb/(s·rel) = m.
    let s = p * amb * inv / m;
    for (&i, &r) in cells.iter().zip(&rel) {
        let t = (r * s).max(1.0);
        set_gas_t(w, i, t as f32);
        w.gd[i] = (p * amb / t) as f32;
        w.pr[i] = p as f32;
    }
}

/// A cell's gas temperature (a vapour's is its own; empty space's matter
/// is its gas).
pub(super) fn set_gas_t(w: &mut World, i: usize, t: f32) {
    if mat::get(w.mat[i]).kind == Kind::Gas {
        w.t[i] = t;
    } else {
        w.gt[i] = t;
        if w.mat[i] == EMPTY {
            w.t[i] = t;
        }
    }
}
