//! Chemistry: molten metals mixing into alloys, oil refining and cracking,
//! lithium in water.

use crate::alloy;
use crate::mat::{self, *};
use crate::world::World;

/// A cell has just changed material by melting, boiling, freezing or
/// condensing (from `from`): set up its per-material extra.
pub fn changed(w: &mut World, i: usize, from: Mat) {
    let to = w.mat[i];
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
fn fractions(w: &World, i: usize) -> [f32; NMETALS] {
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
    for c in [i, j] {
        w.mat[c] = m;
        w.aux[c] = aux;
    }
    let t = e / (w.cap(i) + w.cap(j));
    w.t[i] = t;
    w.t[j] = t;
}

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

pub fn step(w: &mut World, dh: f32) {
    let n = w.mat.len();
    for i in 0..n {
        let m = w.mat[i];
        if m < METAL0 && m != OIL_VAPOUR && m != TAR && m != MOLTEN_ALLOY {
            continue;
        }
        let (x, y) = (i % w.w, i / w.w);
        // ---- Molten metals mix ----
        if mat::is_molten_metal(m) {
            for (dx, dy) in N4 {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && mat::is_molten_metal(w.mat[j])
                    && !same_metal(w, i, j)
                    && w.rng.chance(0.5)
                {
                    mix(w, i, j);
                }
            }
            continue;
        }
        match m {
            // ---- Cracking: heavy oil breaks into lighter above ~450 °C ----
            TAR | OIL_VAPOUR => {
                let t = w.t[i];
                if t < 720.0 || (m == OIL_VAPOUR && w.aux[i] == 0) {
                    continue;
                }
                let rate = 0.01 * ((t - 720.0) / 100.0).min(4.0);
                if !w.rng.chance(rate * dh) {
                    continue;
                }
                if m == TAR {
                    if w.rng.chance(0.3) {
                        w.set(i, COKE, t);
                    } else {
                        w.set_aux(i, OIL_VAPOUR, t, 2);
                    }
                } else {
                    w.aux[i] -= 1;
                    let r = w.rng.f32();
                    if r < 0.05 {
                        w.set(i, COKE, t);
                    } else if r < 0.2 {
                        // Some comes off as hydrogen.
                        let (dx, dy) = N4[w.rng.below(4)];
                        if let Some(j) = w.nb(x, y, dx, dy)
                            && w.mat[j] == EMPTY
                        {
                            w.set(j, HYDROGEN, t);
                        }
                    }
                }
            }
            // ---- Lithium + water → lithium hydroxide + hydrogen + heat ----
            _ if mat::get(m).metal == Some(3) => {
                for (dx, dy) in N4 {
                    let Some(j) = w.nb(x, y, dx, dy) else { continue };
                    if w.mat[j] != WATER || !w.rng.chance((0.05 * dh).min(1.0)) {
                        continue;
                    }
                    let used = 0.2f32.min(w.fuel[i]);
                    let heat = 32e6 * used * w.mass(i);
                    let tj = w.t[j].max(373.15);
                    w.set(j, HYDROGEN, tj);
                    let ci = w.cap(i);
                    w.t[i] += heat / ci;
                    w.fuel[i] -= used;
                    if w.fuel[i] <= 0.01 {
                        let t = w.t[i];
                        w.set(i, ASH, t);
                        break;
                    }
                }
            }
            _ => {}
        }
    }
}
