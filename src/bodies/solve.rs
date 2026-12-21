//! Moving the bodies: position-based dynamics in substeps, with contacts
//! against the world and each other, and axles.

use super::*;

/// Pose and mass of a body while solving.
#[derive(Clone, Copy)]
pub(super) struct St {
    pos: V2,
    angle: f32,
    /// Inverse mass, and the line a piston slides along (it can't move
    /// any other way).
    im: f32,
    axis: Option<V2>,
    ii: f32,
}

pub(super) fn apply(s: &mut St, r: V2, p: V2, sign: f32) {
    s.pos = s.pos.add(along(s.axis, p).mul(s.im * sign));
    s.angle += sign * r.cross(p) * s.ii;
}

pub(super) fn weight(s: &St, r: V2, n: V2) -> f32 {
    let c = r.cross(n);
    lin_weight(s.axis, n) * s.im + c * c * s.ii
}

/// The part of a push `p` along a piston's line (all of it if free).
#[inline]
pub(super) fn along(axis: Option<V2>, p: V2) -> V2 {
    match axis {
        Some(a) => a.mul(a.dot(p)),
        None => p,
    }
}

/// How much of a push along unit `n` moves a body (as a share of a free
/// one's).
#[inline]
pub(super) fn lin_weight(axis: Option<V2>, n: V2) -> f32 {
    match axis {
        Some(a) => a.dot(n).powi(2),
        None => 1.0,
    }
}

/// Move the bodies through one step; returns how much each sealed gas space
/// grew (m³; negative: squeezed), and where each body was when it began.
/// (At least `min_sub` substeps: MIN_SUBSTEPS over a whole step.)
pub(super) fn solve(w: &mut World, dt: f32, frozen: bool, min_sub: usize) -> (Vec<f32>, Vec<(V2, f32)>) {
    let mut list = std::mem::take(&mut w.bodies.list);
    // Frozen (paused, one body held): no gas pushes.
    let regions = if frozen { Vec::new() } else { std::mem::take(&mut w.bodies.regions) };
    let grab = w.bodies.grab;
    let still = |id: u16| frozen && grab.is_none_or(|g| g.id != id);
    let amb = if w.settings.atmosphere.is_vacuum() { 0.0 } else { 1.0 };
    // Keep angles small (a wheel turning for minutes would otherwise lose
    // the precision to tell one substep's turn from the next).
    for b in list.iter_mut() {
        let wrap = (b.angle / std::f32::consts::TAU).round() * std::f32::consts::TAU;
        b.angle -= wrap;
        b.prev_angle -= wrap;
    }
    let start: Vec<(V2, f32)> = list.iter().map(|b| (b.pos, b.angle)).collect();
    // A sealed space's room counted in whole cells goes up and down in
    // steps as a body slides a fraction of a cell; its gas would push in
    // steps too (and a piston on it never settle: the steps put energy in).
    // Its true room: the body's faces are where the body is, not where its
    // cells were drawn.
    let mut regions = regions;
    if !regions.is_empty() {
        let mut extra = vec![0.0f32; regions.len()];
        for b in &list {
            let d = b.stamp_offset().mul(DX);
            if d.x == 0.0 && d.y == 0.0 {
                continue;
            }
            for &(lab, a, _) in &b.gas {
                if let Some(e) = extra.get_mut(lab as usize) {
                    *e += a.dot(d);
                }
            }
        }
        for (r, e) in regions.iter_mut().zip(extra) {
            if r.1 > 0.0 && e != 0.0 {
                let v = (r.1 + e).max(0.5 * r.1);
                *r = (r.0 * r.1 / v, v);
            }
        }
    }
    let push0 = gas_push(&list, &start, &regions, amb);
    // How fast the fastest point goes (this step's forces included).
    let fastest = list
        .iter()
        .zip(&push0)
        .map(|(b, &(f, t))| {
            let v = b.vel.len() + b.force.add(f).len() / (b.mass * DX) * dt;
            let om = b.omega.abs() + ((b.torque + t) / (b.inertia * DX * DX)).abs() * dt;
            v + om * b.reach()
        })
        .fold(0.0, f32::max);
    // A held body may be carried fast.
    let fastest = match grab.and_then(|g| Some((g, list.iter().find(|b| b.id == g.id)?))) {
        Some((g, b)) => fastest.max(b.to_world(g.at).sub(g.to).len() / dt + ang_diff(g.angle, b.angle).abs() * b.reach() / dt),
        None => fastest,
    };
    let substeps = ((fastest * dt / MAX_STEP).ceil() as usize).clamp(min_sub.max(1), MAX_SUBSTEPS);
    let h = dt / substeps as f32;
    let joints = w.bodies.joints.clone();
    let idx = |id: u16, list: &[Body]| list.iter().position(|b| b.id == id);
    let ji: Vec<(usize, Option<usize>)> = joints
        .iter()
        .filter_map(|j| {
            Some((
                idx(j.a, &list)?,
                if j.b == 0 {
                    None
                } else {
                    Some(idx(j.b, &list)?)
                },
            ))
        })
        .collect();
    let pairs: Vec<(u16, u16)> = joints.iter().map(|j| (j.a, j.b)).collect();
    let joined = |a: u16, b: u16| {
        pairs
            .iter()
            .any(|&(x, y)| (x == a && y == b) || (x == b && y == a))
    };
    let reach: Vec<f32> = list.iter().map(|b| b.reach()).collect();
    // Only the corners that could meet something this step are checked:
    // what's in the way within reach of each body (its reach plus how far
    // anything near it can move this step), and of its corners those at a
    // distance from its centre that could get there.
    let margin: Vec<(f32, f32)> = list
        .iter()
        .zip(&push0)
        .map(|(b, &(f, t))| {
            let v = b.vel.len() + b.force.add(f).len() / (b.mass * DX) * dt;
            let om = b.omega.abs() + ((b.torque + t) / (b.inertia * DX * DX)).abs() * dt;
            let held = grab.is_some_and(|g| g.id == b.id);
            // How far its centre can move, and its farthest point.
            let lin = if held { (v * dt).max(MAX_STEP * substeps as f32) } else { v * dt };
            (lin, lin + om * b.reach() * dt)
        })
        .collect();
    let corners: Vec<Vec<V2>> = list
        .iter()
        .enumerate()
        .map(|(k, b)| {
            // (Turning doesn't change how far a corner is from the centre.)
            let others = list.iter().zip(&margin).filter(|(o, _)| o.id != b.id && o.layer == b.layer).map(|(_, m)| m.1).fold(0.0, f32::max);
            let m = margin[k].0 + others + 2.0;
            let r = reach[k] + m;
            let (mut dmin, mut dmax) = (f32::MAX, f32::MIN);
            let (x0, x1) = (((b.pos.x - r).floor() as i32).max(-1), ((b.pos.x + r).ceil() as i32).min(w.w as i32));
            let (y0, y1) = (((b.pos.y - r).floor() as i32).max(-1), ((b.pos.y + r).ceil() as i32).min(w.h as i32));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let d = v2(x as f32 + 0.5, y as f32 + 0.5).sub(b.pos).len();
                    if d <= r && obstacle(w, x, y, b.id, &joined, b.layer).is_some() {
                        dmin = dmin.min(d);
                        dmax = dmax.max(d);
                    }
                }
            }
            if dmin > dmax {
                return Vec::new();
            }
            let (lo, hi) = (dmin - m - 1.5, dmax + m + 1.5);
            open_corners(b).into_iter().filter(|c| (lo..=hi).contains(&c.len())).collect()
        })
        .collect();
    let bands: Vec<Option<(f32, f32)>> = list.iter().map(|b| b.axis().map(|ax| band(b, ax))).collect();
    // The energy the bodies may have at the end: what they had, and the
    // work of what pushed them (the gas, gravity, motors). Axles and
    // contacts only take energy away; worked through in substeps, with the
    // gas pushing hard on a piston on a crank, they gave it, a little each
    // substep (an engine with nothing in it wound itself up).
    let ke_start = kinetic(&list);
    let mut work = 0.0f64;
    for _ in 0..substeps {
        let push = gas_push(&list, &start, &regions, amb);
        // ---- Integrate ----
        for (k, b) in list.iter_mut().enumerate() {
            b.prev_pos = b.pos;
            b.prev_angle = b.angle;
            if still(b.id) {
                b.vel = v2(0.0, 0.0);
                b.omega = 0.0;
                continue;
            }
            let (gf, gt) = push[k];
            b.vel = b.vel.add(b.force.add(gf).mul(h / (b.mass * DX)));
            if let Some(a) = b.axis() {
                b.vel = along(Some(a), b.vel);
            } else {
                b.omega += h * (b.torque + gt) / (b.inertia * DX * DX);
            }
            // Air drag (slight), liquids (more); a piston's seal.
            let damp = 1.0 - h * (0.05 + 8.0 * b.drag + if b.upright { SEAL } else { 0.0 });
            b.vel = b.vel.mul(damp.max(0.0));
            if b.upright {
                let (v, slow) = (b.vel.len(), SEAL_GRIP * h);
                b.vel = if v <= slow { v2(0.0, 0.0) } else { b.vel.mul((v - slow) / v) };
            }
            b.omega *= (1.0 - h * (0.05 + 8.0 * b.drag)).max(0.0);
            // Hard speed limits, only against runaway (the substeps are
            // chosen so nothing comes near them).
            let vmax = 2.5 * MAX_STEP / h;
            let l = b.vel.len();
            if l > vmax {
                b.vel = b.vel.mul(vmax / l);
            }
            let wmax = vmax / reach[k].max(1.0);
            b.omega = b.omega.clamp(-wmax, wmax);
            b.pos = b.pos.add(b.vel.mul(h));
            b.angle += b.omega * h;
        }
        let mut st: Vec<St> = list
            .iter()
            .map(|b| St {
                pos: b.pos,
                angle: b.angle,
                im: if still(b.id) { 0.0 } else { 1.0 / b.mass },
                axis: b.axis(),
                ii: if b.upright || still(b.id) { 0.0 } else { 1.0 / b.inertia },
            })
            .collect();
        // Axles and contacts, in turns (each pass undoes a little of the
        // other's work, so a few rounds settle both).
        // Held with the mouse: carried (at most MAX_STEP a substep, so it
        // can't jump through a wall; the contacts after have the last word).
        if let Some(g) = grab
            && let Some(k) = idx(g.id, &list)
        {
            let b = &list[k];
            let pinned = joints.iter().any(|j| j.a == g.id || j.b == g.id);
            if pinned || b.upright {
                // Pull the held point towards the mouse.
                let p = b.to_world_at(g.at, st[k].pos, st[k].angle);
                let d = g.to.sub(p);
                let c = d.len();
                if c > 1e-4 {
                    let n = d.mul(1.0 / c);
                    let r = p.sub(st[k].pos);
                    let wsum = weight(&st[k], r, n);
                    apply(&mut st[k], r, n.mul(c.min(MAX_STEP) / wsum.max(1e-12)), 1.0);
                }
            } else {
                let turn = ang_diff(g.angle, b.prev_angle);
                let reach = reach[k].max(1.0);
                let angle = b.prev_angle + turn.clamp(-MAX_STEP / reach, MAX_STEP / reach);
                // Where the centre goes for the held point to be at `to`.
                let pos = g.to.sub(g.at.sub(b.com).rot(angle));
                let d = pos.sub(b.prev_pos);
                let l = d.len();
                st[k].pos = b.prev_pos.add(if l > MAX_STEP { d.mul(MAX_STEP / l) } else { d });
                st[k].angle = angle;
            }
        }
        let mut touching: Vec<Touch> = Vec::new();
        for round in 0..4 {
            solve_joints(&list, &joints, &ji, &mut st, 2);
            // Nothing touching in the first round: the axles' small
            // corrections after it won't bring anything into contact
            // before the next substep looks again.
            if round > 0 && touching.is_empty() {
                continue;
            }
            touching.clear();
            solve_contacts(w, &list, &corners, &bands, &mut st, &joined, &mut touching);
        }
        solve_joints(&list, &joints, &ji, &mut st, 3);
        // ---- Back to speeds ----
        for (k, b) in list.iter_mut().enumerate() {
            b.pos = st[k].pos;
            b.angle = st[k].angle;
            b.vel = b.pos.sub(b.prev_pos).mul(1.0 / h);
            b.omega = if b.upright { 0.0 } else { (b.angle - b.prev_angle) / h };
            // Held on an axle: it doesn't swing about.
            if grab.is_some_and(|g| g.id == b.id) && joints.iter().any(|j| j.a == b.id || j.b == b.id) {
                b.vel = b.vel.mul(1.0 - (6.0 * h).min(0.5));
                b.omega *= 1.0 - (6.0 * h).min(0.5);
            }
        }
        for (k, b) in list.iter().enumerate() {
            if still(b.id) {
                continue;
            }
            let (gf, gt) = push[k];
            let f = b.force.add(gf);
            let d = b.pos.sub(b.prev_pos).mul(DX);
            work += (f.x * d.x + f.y * d.y) as f64;
            if !b.upright && b.axis().is_none() {
                work += ((b.torque + gt) * (b.angle - b.prev_angle)) as f64;
            }
        }
        // No bounce: pushing a body out of what it ran into mustn't send
        // it flying away (that would make energy).
        for t in &touching {
            let vel_at = |k: usize, r: V2| list[k].vel.add(v2(-r.y, r.x).mul(list[k].omega));
            let vn = vel_at(t.a, t.ra).sub(t.b.map_or(v2(0.0, 0.0), |k| vel_at(k, t.rb))).dot(t.n);
            if vn <= 0.0 {
                continue;
            }
            let ii = |k: usize| if list[k].upright { 0.0 } else { 1.0 / list[k].inertia };
            let lin = |k: usize| lin_weight(list[k].axis(), t.n) / list[k].mass;
            let wa = lin(t.a) + t.ra.cross(t.n).powi(2) * ii(t.a);
            let wb = t.b.map_or(0.0, |k| lin(k) + t.rb.cross(t.n).powi(2) * ii(k));
            let (iia, iib) = (ii(t.a), t.b.map_or(0.0, ii));
            let j = vn / (wa + wb);
            let (ra, rb) = (t.ra, t.rb);
            let ba = &mut list[t.a];
            ba.vel = ba.vel.sub(along(ba.axis(), t.n).mul(j / ba.mass));
            ba.omega -= ra.cross(t.n) * j * iia;
            if let Some(k) = t.b {
                let bb = &mut list[k];
                bb.vel = bb.vel.add(along(bb.axis(), t.n).mul(j / bb.mass));
                bb.omega += rb.cross(t.n) * j * iib;
            }
        }
        // ---- Axles rub a little (a bearing's friction, AXLE_GRIP):
        // a wheel let go coasts to a stop rather than rocking for ever ----
        for (j, &(ia, ib)) in joints.iter().zip(&ji) {
            if j.motor.is_some() {
                continue;
            }
            let ii = |k: usize| if list[k].upright || still(list[k].id) { 0.0 } else { 1.0 / list[k].inertia };
            let (iia, iib) = (ii(ia), ib.map_or(0.0, ii));
            if iia + iib == 0.0 {
                continue;
            }
            let rel = list[ia].omega - ib.map_or(0.0, |k| list[k].omega);
            // (The more it carries, the harder its pin is pressed.)
            let load = list[ia].mass + ib.map_or(0.0, |k| list[k].mass);
            let max = AXLE_GRIP * load * 9.81 * DX * h / (DX * DX);
            let imp = (rel / (iia + iib)).clamp(-max, max);
            list[ia].omega -= imp * iia;
            if let Some(k) = ib {
                list[k].omega += imp * iib;
            }
        }
        // ---- Motors: drive the turning speed (with limited torque) ----
        let ke_m = kinetic(&list);
        for (j, &(ia, ib)) in joints.iter().zip(&ji) {
            let Some(target) = j.motor else { continue };
            let rel = list[ia].omega - ib.map_or(0.0, |k| list[k].omega);
            let err = target - rel;
            let (iia, iib) = (
                1.0 / list[ia].inertia,
                ib.map_or(0.0, |k| 1.0 / list[k].inertia),
            );
            // Up to ~2 N·m of torque.
            let max = 2.0 * h / (DX * DX);
            let imp = (err / (iia + iib)).clamp(-max, max);
            list[ia].omega += imp * iia;
            if let Some(k) = ib {
                list[k].omega -= imp * iib;
            }
        }
        work += kinetic(&list) - ke_m;
    }
    let ke_end = kinetic(&list);
    let allowed = (ke_start + work).max(0.0);
    if grab.is_none() && ke_end > allowed + 1e-9 {
        let k = (allowed / ke_end).sqrt() as f32;
        for b in list.iter_mut() {
            b.vel = b.vel.mul(k);
            b.omega *= k;
        }
    }
    let dv = volume_change(&list, &start, regions.len());
    w.bodies.list = list;
    if !frozen {
        w.bodies.regions = regions;
    }
    (dv, start)
}

/// The bodies' energy of motion (J).
pub(super) fn kinetic(list: &[Body]) -> f64 {
    list.iter()
        .map(|b| {
            let v = b.vel.mul(DX);
            0.5 * b.mass as f64 * (v.x as f64 * v.x as f64 + v.y as f64 * v.y as f64) + 0.5 * (b.inertia * DX * DX) as f64 * (b.omega as f64).powi(2)
        })
        .sum()
}

/// A contact found this substep: body a (index) against b (index, or the
/// world), at offsets ra / rb from their centres, pushed out along n.
pub(super) struct Touch {
    a: usize,
    b: Option<usize>,
    ra: V2,
    rb: V2,
    n: V2,
}

/// Push bodies' corners out of what they've run into (the world, powders a
/// little, other bodies not on the same axle), with friction.
/// The corners of a body's cells that can touch things (those on an open
/// side), in its own layout, less its centre of mass.
pub(super) fn open_corners(a: &Body) -> Vec<V2> {
    let mut v = Vec::new();
    for &bk in &a.boundary {
        let c = &a.cells[bk as usize];
        let cc = v2(c.ix as f32 + 0.5, c.iy as f32 + 0.5);
        for (ox, oy) in [(-0.45, -0.45), (0.45, -0.45), (-0.45, 0.45), (0.45, 0.45)] {
            let side_x = if ox < 0.0 { -1 } else { 1 };
            let side_y = if oy < 0.0 { -1 } else { 1 };
            if a.cell_at(c.ix + side_x, c.iy).is_some() && a.cell_at(c.ix, c.iy + side_y).is_some() {
                continue;
            }
            v.push(v2(cc.x + ox, cc.y + oy).sub(a.com));
        }
    }
    v
}

pub(super) fn solve_contacts(w: &World, list: &[Body], corners: &[Vec<V2>], bands: &[Option<(f32, f32)>], st: &mut [St], joined: &dyn Fn(u16, u16) -> bool, touching: &mut Vec<Touch>) {
    let nb = list.len();
        for ka in 0..nb {
            let a = &list[ka];
            // The pose turns every corner the same way (worked out again
            // only when a contact has turned the body).
            let (mut ang, (mut sn, mut cs)) = (st[ka].angle, st[ka].angle.sin_cos());
            for &d in &corners[ka] {
                if st[ka].angle != ang {
                    ang = st[ka].angle;
                    (sn, cs) = ang.sin_cos();
                }
                let q = d.add(a.com);
                let p = st[ka].pos.add(v2(d.x * cs - d.y * sn, d.x * sn + d.y * cs));
                    let (cx, cy) = (p.x.floor() as i32, p.y.floor() as i32);
                    let Some((other, soft)) = obstacle(w, cx, cy, a.id, joined, a.layer) else {
                        continue;
                    };
                    // A piston only meets what's in the band it sweeps: the
                    // rest is its cylinder's wall, its rail keeps it off that
                    // (so a piston drawn to fit its cylinder slides in it,
                    // even on a slant, where the wall is a staircase whose
                    // steps its corners would catch on).
                    if let (Some(ax), Some((lo, hi))) = (st[ka].axis, bands[ka]) {
                        let d = v2(cx as f32 + 0.5, cy as f32 + 0.5).sub(st[ka].pos).dot(v2(-ax.y, ax.x));
                        if d < lo - 0.35 || d > hi + 0.35 {
                            continue;
                        }
                    }
                    // Out of the obstacle cell by its nearest open side.
                    let p_was = a.to_world_at(q, a.prev_pos, a.prev_angle);
                    let (n, out) = way_out(w, cx, cy, p, p_was, other, a.id, joined, st[ka].pos.sub(p), a.layer);
                    let depth = (out.min(1.0) + 0.002) * if soft { 0.3 } else { 1.0 };
                    let ra = p.sub(st[ka].pos);
                    let ob = if other != 0 {
                        list.iter().position(|b| b.id == other)
                    } else {
                        None
                    };
                    let rb = ob.map(|k| p.sub(st[k].pos)).unwrap_or_default();
                    let wsum = weight(&st[ka], ra, n) + ob.map_or(0.0, |k| weight(&st[k], rb, n));
                    let imp = n.mul(depth / wsum.max(1e-12));
                    apply(&mut st[ka], ra, imp, 1.0);
                    if let Some(k) = ob {
                        apply(&mut st[k], rb, imp, -1.0);
                    }
                    touching.push(Touch { a: ka, b: ob, ra, rb, n });
                    // Friction: hold back sliding along the contact.
                    let pa_new = a.to_world_at(q, st[ka].pos, st[ka].angle);
                    let pa_old = a.to_world_at(q, a.prev_pos, a.prev_angle);
                    let mut slide = pa_new.sub(pa_old);
                    if let Some(k) = ob {
                        let bq = list[k].to_local(p);
                        let pb_new = list[k].to_world_at(bq, st[k].pos, st[k].angle);
                        let pb_old = list[k].to_world_at(bq, list[k].prev_pos, list[k].prev_angle);
                        slide = slide.sub(pb_new.sub(pb_old));
                    }
                    let tang = slide.sub(n.mul(slide.dot(n)));
                    let tl = tang.len();
                    if tl > 1e-6 {
                        let t = tang.mul(1.0 / tl);
                        let ra = pa_new.sub(st[ka].pos);
                        let wsum = weight(&st[ka], ra, t)
                            + ob.map_or(0.0, |k| weight(&st[k], pa_new.sub(st[k].pos), t));
                        let imp = t.mul(-(tl * FRICTION).min(depth * 2.0) / wsum.max(1e-12));
                        apply(&mut st[ka], ra, imp, 1.0);
                        if let Some(k) = ob {
                            let rb = pa_new.sub(st[k].pos);
                            apply(&mut st[k], rb, imp, -1.0);
                        }
                    }
                }
            }
}

/// The band a piston sweeps along its line: how far its cells' centres
/// reach to either side of its centre, across the line (cells).
pub(super) fn band(b: &Body, ax: V2) -> (f32, f32) {
    let across = v2(-ax.y, ax.x);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for c in &b.cells {
        let r = v2(c.ix as f32 + 0.5, c.iy as f32 + 0.5).sub(b.com).rot(b.angle);
        let d = r.dot(across);
        lo = lo.min(d);
        hi = hi.max(d);
    }
    (lo, hi)
}

/// Pull axle pins together (a few passes).
pub(super) fn solve_joints(
    list: &[Body],
    joints: &[Joint],
    ji: &[(usize, Option<usize>)],
    st: &mut [St],
    passes: usize,
) {
    for _ in 0..passes {
        for (j, &(ia, ib)) in joints.iter().zip(ji.iter()) {
            let a = &list[ia];
            let pa = a.to_world_at(j.la, st[ia].pos, st[ia].angle);
            let (pb, sb) = match ib {
                Some(ib) => (
                    list[ib].to_world_at(j.lb, st[ib].pos, st[ib].angle),
                    Some(st[ib]),
                ),
                None => (j.lb, None),
            };
            let d = pa.sub(pb);
            let c = d.len();
            if c < 1e-6 {
                continue;
            }
            let n = d.mul(1.0 / c);
            let ra = pa.sub(st[ia].pos);
            let rb = sb.map(|s| pb.sub(s.pos)).unwrap_or_default();
            let wsum = weight(&st[ia], ra, n) + sb.map_or(0.0, |s| weight(&s, rb, n));
            let p = n.mul(-c / wsum.max(1e-12));
            apply(&mut st[ia], ra, p, 1.0);
            if let Some(ib) = ib {
                apply(&mut st[ib], rb, p, -1.0);
            }
        }
    }
}

/// What's in grid cell (x, y) for a body `me`: None (free), or an
/// obstacle (0 = the world, else another body) and whether it gives
/// (a powder).
pub(super) fn obstacle(
    w: &World,
    x: i32,
    y: i32,
    me: u16,
    joined: &dyn Fn(u16, u16) -> bool,
    layer: u8,
) -> Option<(u16, bool)> {
    if x < 0 || y < 0 || x >= w.w as i32 || y >= w.h as i32 {
        return if w.settings.edges == Edges::Wrap {
            None
        } else {
            Some((0, false))
        };
    }
    let i = w.idx(x as usize, y as usize);
    if layer > 0 {
        let l = &w.layers[layer as usize - 1];
        let b = l.body[i];
        return match b {
            _ if b == me => None,
            0 if crate::signals::passed_over(l.mat[i]) => None,
            0 if l.mat[i] != EMPTY => Some((0, false)),
            0 => None,
            _ if joined(me, b) => None,
            _ => Some((b, false)),
        };
    }
    let b = w.body[i];
    if b == me {
        return None;
    }
    if b != 0 {
        return if joined(me, b) {
            None
        } else {
            Some((b, false))
        };
    }
    match mat::get(w.mat[i]).kind {
        // Bodies pass over spark plug wire and contacts (a cam brushing
        // them).
        _ if crate::signals::passed_over(w.mat[i]) => None,
        Kind::Solid => Some((0, false)),
        Kind::Powder => Some((0, true)),
        _ => None,
    }
}

/// The shortest way out of obstacle cell (x, y) for point p: through the
/// nearest of its sides that has free space beyond (a direction, and how
/// far). Failing that, towards the free corners, or back into the body.
#[allow(clippy::too_many_arguments)]
pub(super) fn way_out(w: &World, x: i32, y: i32, p: V2, p_was: V2, other: u16, me: u16, joined: &dyn Fn(u16, u16) -> bool, inward: V2, layer: u8) -> (V2, f32) {
    let free = |dx: i32, dy: i32| match obstacle(w, x + dx, y + dy, me, joined, layer) {
        Some((o, _)) => !(o == other || other == 0),
        None => true,
    };
    let (fx, fy) = (p.x - x as f32, p.y - y as f32);
    let (ox, oy) = (p_was.x - x as f32, p_was.y - y as f32);
    // Back out the way it came in: through a side it crossed this substep
    // (so a corner sliding past a ledge isn't flipped onto the ledge).
    let mut best: Option<(V2, f32)> = None;
    for (dx, dy, d, came) in [(1, 0, 1.0 - fx, ox >= 1.0), (-1, 0, fx, ox <= 0.0), (0, 1, 1.0 - fy, oy >= 1.0), (0, -1, fy, oy <= 0.0)] {
        if came && free(dx, dy) && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((v2(dx as f32, dy as f32), d));
        }
    }
    if let Some(b) = best {
        return b;
    }
    for (dx, dy, d) in [(1, 0, 1.0 - fx), (-1, 0, fx), (0, 1, 1.0 - fy), (0, -1, fy)] {
        if free(dx, dy) && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((v2(dx as f32, dy as f32), d));
        }
    }
    if let Some(b) = best {
        return b;
    }
    let n = open_dir(w, x, y, other, me, joined, inward, layer);
    (n, 1.0)
}

/// The way out of an obstacle cell: towards its free neighbours.
pub(super) fn open_dir(
    w: &World,
    x: i32,
    y: i32,
    other: u16,
    me: u16,
    joined: &dyn Fn(u16, u16) -> bool,
    inward: V2,
    layer: u8,
) -> V2 {
    let mut n = v2(0.0, 0.0);
    for (dx, dy) in [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ] {
        let blocked = match obstacle(w, x + dx, y + dy, me, joined, layer) {
            Some((o, _)) => o == other || other == 0,
            None => false,
        };
        if !blocked {
            let d = v2(dx as f32, dy as f32);
            n = n.add(d.mul(1.0 / d.len()));
        }
    }
    let l = n.len();
    if l > 1e-3 {
        // Snap near-axis normals to the axis (flat floors stay flat).
        let n = n.mul(1.0 / l);
        if n.x.abs() < 0.3 {
            return v2(0.0, n.y.signum());
        }
        if n.y.abs() < 0.3 {
            return v2(n.x.signum(), 0.0);
        }
        n
    } else {
        let l = inward.len();
        if l > 1e-3 {
            inward.mul(1.0 / l)
        } else {
            v2(0.0, -1.0)
        }
    }
}
