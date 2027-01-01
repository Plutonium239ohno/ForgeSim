//! What's under the mouse, for the hover tooltip.

use super::*;

/// What's in a cell, for the hover tooltip: on the layer being edited
/// (all of it, as for the world), and in a line each what's at the same
/// place on the other layers (seen from the world: what's inside).
pub(super) fn hover(w: &mut World, app: &App, i: usize) -> Vec<String> {
    let e = w.edit;
    let mut v = on_layer(w, e, |w| describe(w, app, i, e));
    for k in 0..=w.layers.len() as u8 {
        if k == e || w.mat_on(k, i) == EMPTY {
            continue;
        }
        let what = on_layer(w, k, |w| format!("{}  {}", w.name(i), app.fmt_t(w.t[i])));
        v.push(format!("{}: {what}", ui::LAYER_NAMES[k as usize]));
    }
    v
}

/// f run with layer k's cells in the world's place.
fn on_layer<T>(w: &mut World, k: u8, f: impl FnOnce(&mut World) -> T) -> T {
    if k > 0 {
        w.swap_slice(k);
    }
    let r = f(w);
    if k > 0 {
        w.swap_slice(k);
    }
    r
}

/// What's in cell i (of layer `layer`, its cells in the world's place).
fn describe(w: &World, app: &App, i: usize, layer: u8) -> Vec<String> {
    let mut v = Vec::new();
    let m = w.mat[i];
    let gas_line = || {
        if w.settings.atmosphere.is_vacuum() {
            "Vacuum".to_string()
        } else {
            let s = (w.u[i] * w.u[i] + w.v[i] * w.v[i]).sqrt() * mat::DX * 100.0;
            let mut l = format!("{}  {} · O₂ {:.0} %", w.settings.atmosphere.name(), app.fmt_t(w.gt[i]), w.o2[i] * 100.0);
            // The other gases in it, the most first.
            let amb = forge_sim::world::ambient_mix(w.settings.atmosphere);
            let mut gs: Vec<(usize, f32)> = (0..forge_sim::gases::NS).map(|k| (k, w.sp.get(i, k))).filter(|&(k, f)| f >= 0.005 && (f - amb[k]).abs() >= 0.005).collect();
            gs.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (k, f) in gs.into_iter().take(3) {
                l += &format!(" · {} {:.0} %", forge_sim::gases::formula(k), f * 100.0);
            }
            if let Some((name, f)) = forge_sim::gases::dew_of(w, i) {
                l += &format!(" · {name} dew {:.0} %", f * 100.0);
            }
            if s >= 0.5 {
                l += &format!(" · {s:.0} cm/s");
            }
            if w.soot[i] > 0.02 {
                l += &format!(" · smoke {:.0} %", w.soot[i] * 100.0);
            }
            if w.sealed.get(i).copied().unwrap_or(false) {
                l += &format!(" · sealed, {:.2} atm", w.pr[i] * w.settings.pressure);
            } else if (w.pr[i] - 1.0).abs() >= 0.005 {
                l += &format!(" · {:.2} atm", w.pr[i] * w.settings.pressure);
            }
            l
        }
    };
    if m == EMPTY {
        v.push(gas_line());
        return v;
    }
    let x = mat::get(m);
    v.push(format!("{}  {}", w.name(i), app.fmt_t(w.t[i])));
    if mat::is_alloy(m) {
        v.push(alloy::describe(&w.alloys.get(w.aux[i]).comp));
    }
    let (up, down) = w.transitions(i);
    if w.latent[i] > 0.0
        && let Some(u) = up
    {
        v.push(format!("{:.0} % of the way to {}", 100.0 * w.latent[i] / (u.latent * w.mass(i)), mat::get(u.to).name.to_lowercase()));
    }
    if w.latent[i] < 0.0
        && let Some(d) = down
    {
        v.push(format!("{:.0} % of the way to {}", 100.0 * -w.latent[i] / (d.latent * w.mass(i)), mat::get(d.to).name.to_lowercase()));
    }
    if x.burn.is_some()
        && w.fuel[i] < 1.0
        && !matches!(m, mat::LITHIUM | mat::SODIUM | mat::POTASSIUM | mat::CALCIUM)
    {
        v.push(format!("burning: {:.0} % left", w.fuel[i] * 100.0));
    }
    match m {
        mat::SPAWNER => v.push(if w.aux[i] == 0 { "makes: (touch it with something)".into() } else { format!("makes {}", mat::get(w.aux[i] as mat::Mat).name.to_lowercase()) }),
        mat::HEATER | mat::COOLER => v.push(format!("holds {}", app.fmt_t((w.aux[i] & !signals::OFF) as f32))),
        mat::DETECTOR | mat::AIR_THERMOMETER => v.push(format!("on above {}", app.fmt_t((w.aux[i] & !signals::LIT) as f32))),
        mat::PRESSURE_SENSOR => v.push(format!("on above {:.2} atm", (w.aux[i] & !signals::LIT) as f32 / 100.0)),
        mat::FLOW_SENSOR => v.push(format!("on above {} cm/s", w.aux[i] & !signals::LIT)),
        mat::CHECK_VALVE | mat::CHECK_OPEN => v.push(format!("lets by {}{}", ["→", "↓", "←", "↑"][(w.aux[i] & 3) as usize], if m == mat::CHECK_OPEN { ", open" } else { ", shut" })),
        mat::HOT_FILTER => v.push(format!("passes above {}", app.fmt_t(w.aux[i] as f32))),
        mat::COLD_FILTER => v.push(format!("passes below {}", app.fmt_t(w.aux[i] as f32))),
        mat::ONLY_FILTER => v.push(if w.aux[i] == 0 { "passes: (the first thing to try)".into() } else { format!("passes only {}", mat::get(w.aux[i] as mat::Mat).name.to_lowercase()) }),
        mat::CLOCK => v.push(format!("every {:.2} s", (w.aux[i] & !signals::LIT) as f32 / 60.0)),
        mat::VALVE => v.push("closed".into()),
        mat::VALVE_OPEN => v.push("open".into()),
        mat::FAN | mat::PUMP => v.push(["→", "↓", "←", "↑"][(w.aux[i] & 3) as usize].to_string()),
        mat::TURBINE => v.push(fmt_power(w.power[i])),
        _ => {}
    }
    if signals::is_sensor(m) {
        v.push(if signals::lit(m, w.aux[i]) { "on".into() } else { "off".into() });
    }
    if signals::is_switched(m) && w.aux[i] & signals::OFF != 0 && !matches!(m, mat::SPARK | mat::VALVE | mat::VALVE_OPEN) {
        v.push("switched off".into());
    }
    let here = |e: signals::End| e.layer == layer && e.cell as usize == i;
    let wired = w.links.iter().filter(|l| here(l.from) || here(l.to)).count();
    if wired > 0 {
        v.push(format!("{wired} wire{}", if wired == 1 { "" } else { "s" }));
    }
    if let Some(b) = w.bodies.get(w.body[i]) {
        let mut l = String::from(if b.upright { "piston" } else { "moving object" });
        l += &format!(" · {:.2} kg", b.mass);
        let rpm = b.rpm();
        if rpm.abs() >= 1.0 {
            l += &format!(" · {:.0} rpm", rpm.abs());
        }
        let speed = b.vel.len() * mat::DX * 100.0;
        if speed >= 1.0 {
            l += &format!(" · {speed:.0} cm/s");
        }
        v.push(l);
    }
    if x.gas_open {
        v.push(gas_line());
    }
    v
}
