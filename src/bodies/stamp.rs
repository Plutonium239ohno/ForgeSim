//! Bodies in the grid: lifted out and stamped back each go, the matter and
//! gas they cover moved aside, and the room they leave refilled.

use super::*;

/// Read each body's cells back from the grid (temperatures, burning...);
/// a cell that has melted, burnt, shattered or been painted over leaves
/// the body.
pub(super) fn sync(w: &mut World) {
    let mut gone: Vec<u16> = Vec::new();
    let mut list = std::mem::take(&mut w.bodies.list);
    for b in list.iter_mut() {
        let mut dead = vec![false; b.cells.len()];
        let mut seen = vec![false; b.cells.len()];
        let mut any_dead = false;
        for &(i, k) in &b.stamped {
            let (i, k) = (i as usize, k as usize);
            // (Its layer's cells: the world's, or a layer's.)
            let (body, mats, ts, latents, fuels, auxs) = if b.layer > 0 {
                let l = &mut w.layers[b.layer as usize - 1];
                (&mut l.body, &l.mat, &l.t, &l.latent, &l.fuel, &l.aux)
            } else {
                (&mut w.body, &w.mat, &w.t, &w.latent, &w.fuel, &w.aux)
            };
            if body[i] != b.id {
                // Painted over or erased.
                dead[k] = true;
                any_dead = true;
                continue;
            }
            let m = mats[i];
            if m != b.cells[k].mat && mat::get(m).kind != Kind::Solid {
                // Melted, burnt, shattered: it stays in the world, free.
                body[i] = 0;
                dead[k] = true;
                any_dead = true;
                continue;
            }
            let c = &mut b.cells[k];
            if !seen[k] {
                seen[k] = true;
                c.mat = m;
                c.t = ts[i];
                c.latent = latents[i];
                c.fuel = fuels[i];
                c.aux = auxs[i];
            } else {
                // Stamped twice (turned): average the temperature.
                c.t = 0.5 * (c.t + ts[i]);
            }
        }
        if any_dead {
            // Cells that were hidden (not stamped) stay alive.
            let stamped_alive: Vec<(u32, u32)> = b
                .stamped
                .iter()
                .copied()
                .filter(|&(_, k)| !dead[k as usize])
                .collect();
            let mut remap = vec![u32::MAX; b.cells.len()];
            let mut cells = Vec::with_capacity(b.cells.len());
            for (k, c) in b.cells.drain(..).enumerate() {
                if !dead[k] {
                    remap[k] = cells.len() as u32;
                    cells.push(c);
                }
            }
            b.cells = cells;
            b.stamped = stamped_alive
                .into_iter()
                .map(|(i, k)| (i, remap[k as usize]))
                .collect();
            if b.cells.is_empty() {
                gone.push(b.id);
            } else {
                b.rebuild();
            }
        }
    }
    list.retain(|b| !gone.contains(&b.id));
    w.bodies.list = list;
    w.bodies
        .joints
        .retain(|j| !gone.contains(&j.a) && !gone.contains(&j.b));
}

/// Lift every body out of the grid and stamp it back at its new pose:
/// loose matter in the way is pushed aside, gas squeezed into its
/// neighbours (and warmed by the work), room left behind filled with gas
/// (cooled by the expansion).
///
/// A body on the world goes from where it was (`from`: its pose when the
/// step began) to where it is a cell at a time, clearing its way at each:
/// nothing it passes over is left behind it. What it pushes aside goes to
/// the nearest room it can get to round the body, never through it; with
/// no such room (water shut in under a piston) the body stops where it
/// last had room.
pub(super) fn restamp(w: &mut World, from: &[(V2, f32)]) {
    w.bodies.shoved.clear();
    // Lift.
    let mut vacated: Vec<usize> = Vec::new();
    let list = std::mem::take(&mut w.bodies.list);
    for b in &list {
        if b.layer > 0 {
            let l = &mut w.layers[b.layer as usize - 1];
            for &(i, _) in &b.stamped {
                let i = i as usize;
                if l.body[i] == b.id {
                    l.body[i] = 0;
                    l.mat[i] = EMPTY;
                    l.aux[i] = 0;
                    l.latent[i] = 0.0;
                    l.fuel[i] = 1.0;
                    l.act.mark(i);
                }
            }
            continue;
        }
        for &(i, _) in &b.stamped {
            let i = i as usize;
            if w.body[i] == b.id {
                w.mark(i);
                w.body[i] = 0;
                w.mat[i] = EMPTY;
                w.latent[i] = 0.0;
                w.fuel[i] = 1.0;
                w.aux[i] = 0;
                w.u[i] = 0.0;
                w.v[i] = 0.0;
                w.gd[i] = 0.0;
                // (Empty, its temperature is its gas's: left at the body's,
                // a vacuum drawn behind a piston read as the piston's
                // temperature, or colder, in the heat view and to sensors.)
                w.t[i] = w.gt[i];
                vacated.push(i);
            }
        }
    }
    let mut list = list;
    for (bi, b) in list.iter_mut().enumerate() {
        b.stamped.clear();
        if b.layer > 0 {
            swept_contacts(w, b, from.get(bi).copied());
            let tick = next_tick(w);
            let cand = cover(w, b, tick);
            let (ww, wh) = (w.w, w.h);
            let l = &mut w.layers[b.layer as usize - 1];
            for (i, k) in cand {
                if l.mat[i] != EMPTY {
                    if l.mat[i] == mat::CONTACT && l.body[i] == 0 {
                        w.contact_hits.push(crate::signals::hit(b.layer, i));
                    }
                    // Liquid, powder or vapour: pushed aside to the nearest
                    // room on its layer (or gone, with none).
                    let kind = mat::get(l.mat[i]).kind;
                    if l.body[i] != 0 || kind == Kind::Solid {
                        continue;
                    }
                    let near = layer_room(l, ww, wh, i);
                    match near {
                        Some(j) => {
                            l.mat.swap(i, j);
                            l.t.swap(i, j);
                            l.aux.swap(i, j);
                            l.latent.swap(i, j);
                            l.fuel.swap(i, j);
                            l.act.mark(j);
                        }
                        None => l.clear_cell(i),
                    }
                }
                let c = &b.cells[k];
                l.mat[i] = c.mat;
                l.aux[i] = c.aux;
                l.t[i] = c.t;
                l.latent[i] = c.latent;
                l.fuel[i] = c.fuel;
                l.body[i] = b.id;
                l.act.mark(i);
                b.stamped.push((i as u32, k as u32));
            }
            continue;
        }
        // The way from where it was to where it is, a cell at a time.
        let (p1, a1) = (b.pos, b.angle);
        let (p0, a0) = from.get(bi).copied().unwrap_or((p1, a1));
        let travel = p1.sub(p0).len() + (a1 - a0).abs() * b.reach();
        let n = ((travel / 0.8).ceil() as usize).clamp(1, 32);
        let mut ok = (p0, a0);
        let mut blocked = false;
        for s in 1..=n {
            let t = s as f32 / n as f32;
            b.pos = p0.add(p1.sub(p0).mul(t));
            b.angle = a0 + (a1 - a0) * t;
            let tick = next_tick(w);
            let cand = cover(w, b, tick);
            if !make_room(w, &cand, tick) {
                blocked = true;
                break;
            }
            for &(i, _) in &cand {
                if w.mat[i] == mat::SPARK {
                    w.spark_hits.push(i as u32);
                }
                if w.mat[i] == mat::CONTACT {
                    w.contact_hits.push(crate::signals::hit(0, i));
                }
                if w.body[i] != 0 || is_solid_static(w, i) || !gas_open(w.mat[i]) {
                    continue;
                }
                // The gas here is squeezed into a neighbour (warming as
                // it's squeezed: see `adiabatic`).
                if w.gd[i] > 0.0
                    && let Some(j) = gas_dest(w, i, tick)
                {
                    squeeze(w, i, j);
                }
                w.gd[i] = 0.0;
                if s < n {
                    // Passed over: filled in again behind it below.
                    vacated.push(i);
                }
            }
            ok = (b.pos, b.angle);
        }
        (b.pos, b.angle) = ok;
        if blocked {
            // Up against what can't give: it stops.
            b.vel = v2(0.0, 0.0);
            b.omega = 0.0;
        }
        let tick = next_tick(w);
        let cand = cover(w, b, tick);
        for (i, k) in cand {
            if w.body[i] != 0 || is_solid_static(w, i) {
                // Another body, or the world: it's in the way (the contacts
                // push it out by next step).
                continue;
            }
            let m = w.mat[i];
            if m != EMPTY {
                // (Only if something landed here since its way was cleared:
                // another body's push.)
                match free_near(w, i, tick) {
                    Some(j) => w.swap_cells(i, j),
                    None => w.clear_cell(i),
                }
            }
            if w.gd[i] > 0.0
                && gas_open(w.mat[i])
                && let Some(j) = gas_dest(w, i, tick)
            {
                squeeze(w, i, j);
            }
            let c = &b.cells[k];
            w.mark(i);
            w.mat[i] = c.mat;
            w.t[i] = c.t;
            w.latent[i] = c.latent;
            w.fuel[i] = c.fuel;
            w.aux[i] = c.aux;
            w.gd[i] = -1.0;
            w.body[i] = b.id;
            b.stamped.push((i as u32, k as u32));
        }
    }

    // Room left behind: open, with no gas of its own yet (the space's
    // pressure falls, and the gas cools as it spreads: see `adiabatic`).
    // (In from the gas beside it, row by row: a body that moved several
    // cells leaves a band, all of it part of the space it opened onto.)
    // (A cell passed over in several of the sweep's sub-poses is listed
    // once per pose: once each here.)
    let mut todo: Vec<usize> = vacated.into_iter().filter(|&i| w.body[i] == 0 && mat::gas_open(w.mat[i])).collect();
    {
        let mut once = std::collections::HashSet::new();
        todo.retain(|&i| once.insert(i));
    }
    // (Marked until filled in.)
    w.seen_tick = w.seen_tick.wrapping_add(1).max(1);
    if w.seen_tick == 1 {
        w.seen.fill(0);
    }
    let vt = w.seen_tick;
    for &i in &todo {
        w.seen[i] = vt;
    }
    let vac_mark = |w: &World, j: usize| w.seen[j] == vt;
    let mut refilled: Vec<usize> = Vec::new();
    // (Row by row until none is left that touches gas: a body can move
    // further in a step than any fixed number of rows, and a band left
    // unfilled would count as newly opened, and be given gas from nowhere
    // at the space's pressure.)
    loop {
        let before = todo.len();
        let mut later = Vec::new();
        for &i in &todo {
            let (x, y) = (i % w.w, i / w.w);
            // It joins the space it opens onto: a sealed one if it
            // touches one, else the room, else a small pocket. (Taken from
            // whichever neighbour came first, a row left by a piston beside
            // a notch in its cylinder's wall came out as the notch's, not
            // sealed, and was filled from the air around: a cylinder drawn
            // down filled up with gas from nowhere.)
            let pocket = |w: &World, j: usize| w.label.get(j).is_some_and(|&l| w.bodies.pockets.get(l as usize).copied().unwrap_or(false));
            let rank = |w: &World, j: usize| if w.sealed[j] { 0 } else if !pocket(w, j) { 1 } else { 2 };
            let (mut s, mut n, mut from) = (0.0, 0.0, None::<usize>);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && w.body[j] == 0
                    && w.gd[j] >= 0.0
                    && !vac_mark(w, j)
                    && mat::gas_open(w.mat[j])
                {
                    s += w.gt[j];
                    n += 1.0;
                    if from.is_none_or(|f| rank(w, j) < rank(w, f)) {
                        from = Some(j);
                    }
                }
            }
            let Some(j) = from else {
                later.push(i);
                continue;
            };
            w.gt[i] = s / n;
            if w.mat[i] == EMPTY {
                w.t[i] = w.gt[i];
            }
            w.seen[i] = 0;
            if w.sealed[i] != w.sealed[j] {
                w.mark(i);
            }
            w.sealed[i] = w.sealed[j];
            if w.sealed[i] {
                w.bodies.stray_sealed.push(i as u32);
            }
            w.pr[i] = w.pr[j];
            if pocket(w, j) {
                // A small closed pocket: empty till its gas spreads in.
                w.gd[i] = 0.0;
            } else if !w.sealed[j] {
                // Open to the room: the air around fills it at once.
                w.gd[i] = w.pr[j] * w.settings.ambient / w.t_gas_or_vapour(i).max(1.0);
                refilled.push(i);
            }
        }
        todo = later;
        if todo.is_empty() || todo.len() == before {
            break;
        }
    }
    // Whatever is left touches no gas: an ordinary new opening.
    for i in todo {
        w.gt[i] = w.settings.ambient;
        if w.mat[i] == EMPTY {
            w.t[i] = w.gt[i];
        }
        w.gd[i] = -1.0;
    }
    // The gas a body pushed aside, and the room it left, even out
    // through the space about it (see `even_out`).
    let shoved = std::mem::take(&mut w.bodies.shoved);
    even_out(w, &shoved, &refilled);
    w.bodies.shoved = shoved;
    w.bodies.list = list;
}

/// A fresh mark for the cells a body is about to cover.
pub(super) fn next_tick(w: &mut World) -> u32 {
    w.claim_tick = w.claim_tick.wrapping_add(1).max(1);
    if w.claim_tick == 1 {
        w.claim.fill(0);
    }
    w.claim_tick
}

/// The grid cells body b covers where it is now (each with the cell of
/// the body there), marked with `tick`.
/// Contacts on a parts layer that a body brushed on its way from where it
/// was (a cam at speed can sweep past a contact between one go and the
/// next): it touched one if, at some point along the way, it covered a
/// cell beside it.
pub(super) fn swept_contacts(w: &mut World, b: &Body, from: Option<(V2, f32)>) {
    let Some((p0, a0)) = from else { return };
    let (p1, a1) = (b.pos, b.angle);
    let reach = b.reach();
    let travel = p1.sub(p0).len() + (a1 - a0).abs() * reach;
    if travel < 0.5 {
        return;
    }
    let near: Vec<usize> = w
        .sensors
        .iter()
        .filter(|e| e.layer == b.layer && w.mat_at(**e) == mat::CONTACT)
        .map(|e| e.cell as usize)
        .filter(|&i| {
            let c = v2((i % w.w) as f32 + 0.5, (i / w.w) as f32 + 0.5);
            c.sub(p0).len().min(c.sub(p1).len()) < reach + travel + 2.0
        })
        .collect();
    if near.is_empty() {
        return;
    }
    let n = ((travel / 0.8).ceil() as usize).clamp(1, 256);
    for &i in &near {
        let c = v2((i % w.w) as f32 + 0.5, (i / w.w) as f32 + 0.5);
        for s in 1..n {
            let t = s as f32 / n as f32;
            let pos = p0.add(p1.sub(p0).mul(t));
            let angle = a0 + (a1 - a0) * t;
            let hit = crate::devices::DIRS.iter().any(|&(dx, dy)| {
                let q = c.add(v2(dx as f32, dy as f32)).sub(pos).rot(-angle).add(b.com);
                b.cell_at(q.x.floor() as i32, q.y.floor() as i32).is_some()
            });
            if hit {
                w.contact_hits.push(crate::signals::hit(b.layer, i));
                break;
            }
        }
    }
}

pub(super) fn cover(w: &mut World, b: &Body, tick: u32) -> Vec<(usize, usize)> {
    // Where its layout lands, by sampling back from the grid.
    let corners = [v2(0.0, 0.0), v2(b.lw as f32, 0.0), v2(0.0, b.lh as f32), v2(b.lw as f32, b.lh as f32)].map(|q| b.to_world(q));
    let lo = |f: fn(&V2) -> f32| corners.iter().map(f).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
    let x0 = lo(|p| p.x);
    let y0 = lo(|p| p.y);
    let x1 = corners.iter().map(|p| p.x).fold(f32::MIN, f32::max).ceil().min(w.w as f32) as i32;
    let y1 = corners.iter().map(|p| p.y).fold(f32::MIN, f32::max).ceil().min(w.h as f32) as i32;
    let mut cand = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let q = b.to_local(v2(x as f32 + 0.5, y as f32 + 0.5));
            if let Some(k) = b.cell_at(q.x.floor() as i32, q.y.floor() as i32) {
                let i = w.idx(x as usize, y as usize);
                cand.push((i, k));
                w.claim[i] = tick;
            }
        }
    }
    cand
}

/// How many cells a search for room may look through.
pub(super) const ROOM_SEARCH: usize = 6000;

/// Clear the loose matter out of the cells a body is about to cover
/// (marked `tick`): each to the nearest empty cell it could get to round
/// the body (through empty space, liquids, powders: never through the
/// body, walls or other bodies). False, moving nothing, if there isn't
/// room for the liquids and powders (they can't be squeezed); a vapour
/// with nowhere to go is squeezed into the gas (lost).
pub(super) fn make_room(w: &mut World, cand: &[(usize, usize)], tick: u32) -> bool {
    let mut solid: Vec<usize> = Vec::new();
    let mut vapour: Vec<usize> = Vec::new();
    for &(i, _) in cand {
        let m = w.mat[i];
        if m == EMPTY || w.body[i] != 0 || is_solid_static(w, i) {
            continue;
        }
        if mat::get(m).kind == Kind::Gas {
            vapour.push(i);
        } else {
            solid.push(i);
        }
    }
    if solid.is_empty() && vapour.is_empty() {
        return true;
    }
    // A vapour in a known gas space is scattered through it (a gas
    // squeezed stays mixed, not shovelled up against a wall).
    let lab_known = w.label.len() == w.mat.len();
    let mut rest = Vec::new();
    for i in vapour {
        if lab_known && w.label[i] != 0
            && let Some(j) = scatter(w, i, tick) {
                w.swap_cells(i, j);
                continue;
            }
        rest.push(i);
    }
    let vapour = rest;
    let need = solid.len() + vapour.len();
    if need == 0 {
        return true;
    }
    // Out from all of them at once, nearest room first.
    w.seen_tick = w.seen_tick.wrapping_add(1).max(1);
    if w.seen_tick == 1 {
        w.seen.fill(0);
    }
    let st = w.seen_tick;
    let mut queue: Vec<u32> = Vec::with_capacity(256);
    for &i in solid.iter().chain(&vapour) {
        w.seen[i] = st;
        queue.push(i as u32);
    }
    let mut room: Vec<usize> = Vec::new();
    let mut head = 0;
    while head < queue.len() && room.len() < need && queue.len() < ROOM_SEARCH {
        let i = queue[head] as usize;
        head += 1;
        let (x, y) = (i % w.w, i / w.w);
        for (dx, dy) in [(0, -1), (1, 0), (-1, 0), (0, 1)] {
            let Some(j) = w.nb(x, y, dx, dy) else { continue };
            if w.seen[j] == st {
                continue;
            }
            w.seen[j] = st;
            if w.claim[j] == tick || w.body[j] != 0 || is_solid_static(w, j) {
                continue;
            }
            if w.mat[j] == EMPTY {
                room.push(j);
            }
            queue.push(j as u32);
        }
    }
    if room.len() < solid.len() {
        return false;
    }
    let mut room = room.into_iter();
    for i in solid.into_iter().chain(vapour) {
        match room.next() {
            Some(j) => w.swap_cells(i, j),
            None => w.clear_cell(i),
        }
    }
    true
}

/// Where gas squeezed out of cell i by a body goes: the nearest open cell
/// (within 8) that isn't being covered.
pub(super) fn gas_dest(w: &World, i: usize, tick: u32) -> Option<usize> {
    let (x, y) = ((i % w.w) as i32, (i / w.w) as i32);
    for r in 1..=8i32 {
        let mut best: Option<(usize, i32)> = None;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                let Some(j) = w.nb(x as usize, y as usize, dx, dy) else {
                    continue;
                };
                // Into the same gas space only (not through a wall): the
                // same sealed space, or the open air. (An open space is
                // only partly labelled, `pressure`; by label alone, gas
                // ahead of a body could go nowhere, and was lost: the body
                // drew itself on into the hole it left.)
                let same = w.label.len() != w.mat.len() || w.label[j] == w.label[i] || (!w.sealed[i] && !w.sealed[j]);
                if same
                    && w.body[j] == 0
                    && w.claim[j] != tick
                    && w.gd[j] >= 0.0
                    && gas_open(w.mat[j])
                {
                    let d = dx * dx + dy * dy;
                    if best.is_none_or(|(_, bd)| d < bd) {
                        best = Some((j, d));
                    }
                }
            }
        }
        if let Some((j, _)) = best {
            return Some(j);
        }
    }
    None
}

/// A random empty cell in the same gas space as i, within 16 cells.
pub(super) fn scatter(w: &mut World, i: usize, tick: u32) -> Option<usize> {
    let lab = if w.label.len() == w.mat.len() { w.label[i] } else { 0 };
    let (x, y) = (i % w.w, i / w.w);
    for _ in 0..24 {
        let dx = (w.rng.f32() * 33.0) as i32 - 16;
        let dy = (w.rng.f32() * 33.0) as i32 - 16;
        let Some(j) = w.nb(x, y, dx, dy) else { continue };
        if w.mat[j] == EMPTY && w.body[j] == 0 && w.claim[j] != tick && (lab == 0 || w.label[j] == lab) {
            return Some(j);
        }
    }
    None
}

/// The nearest empty cell to i (within 4 cells) not taken by the body
/// being stamped.
pub(super) fn free_near(w: &World, i: usize, tick: u32) -> Option<usize> {
    let (x, y) = ((i % w.w) as i32, (i / w.w) as i32);
    for r in 1..=4i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                let Some(j) = w.nb(x as usize, y as usize, dx, dy) else {
                    continue;
                };
                if w.mat[j] == EMPTY && w.body[j] == 0 && w.claim[j] != tick {
                    return Some(j);
                }
            }
        }
    }
    None
}

/// The nearest empty cell to i on a layer (within a few cells).
fn layer_room(l: &crate::world::Layer, w: usize, h: usize, i: usize) -> Option<usize> {
    let (x, y) = ((i % w) as i32, (i / w) as i32);
    for r in 1..=4i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if l.mat[j] == EMPTY && l.body[j] == 0 {
                    return Some(j);
                }
            }
        }
    }
    None
}
