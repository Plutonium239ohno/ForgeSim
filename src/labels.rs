//! Words and marks drawn over the world: devices' readouts and settings,
//! fans' and pumps' arrows.

use super::*;

/// A readout on the world: detector temperatures, turbine power.
pub(super) struct Label {
    pub(crate) at: Vec2,
    pub(crate) text: String,
}

/// An arrow over a fan or pump: which way it pushes (cell coordinates).
pub(super) struct Arrow {
    pub(crate) at: Vec2,
    pub(crate) dir: u8,
}

/// Arrows for fans and pumps: one per 12-cell patch of each.
pub(super) fn arrows(w: &World) -> Vec<Arrow> {
    use std::collections::HashMap;
    let mut tiles: HashMap<(usize, usize, mat::Mat, u8), (f32, f32, f32)> = HashMap::new();
    for i in 0..w.mat.len() {
        let m = w.mat[i];
        if m != mat::FAN && m != mat::PUMP {
            continue;
        }
        let (x, y) = (i % w.w, i / w.w);
        let e = tiles.entry((x / 12, y / 12, m, (w.aux[i] & 3) as u8)).or_insert((0.0, 0.0, 0.0));
        e.0 += x as f32 + 0.5;
        e.1 += y as f32 + 0.5;
        e.2 += 1.0;
    }
    tiles.into_iter().map(|((_, _, _, d), (sx, sy, n))| Arrow { at: vec2(sx / n, sy / n), dir: d }).collect()
}

/// Draw an arrow (screen px) pointing along device direction `d`.
pub(super) fn draw_arrow(at: Vec2, d: u8, len: f32) {
    let (dx, dy) = forge_sim::devices::DIRS[d as usize];
    let dv = vec2(dx as f32, dy as f32);
    let n = vec2(-dv.y, dv.x);
    let tip = at + dv * len * 0.5;
    let tail = at - dv * len * 0.5;
    let head = [tip, tip - dv * len * 0.45 + n * len * 0.35, tip - dv * len * 0.45 - n * len * 0.35];
    let dark = Color::new(0.0, 0.0, 0.0, 0.7);
    let lite = Color::new(1.0, 1.0, 1.0, 0.95);
    draw_line(tail.x, tail.y, tip.x - dv.x * 2.0, tip.y - dv.y * 2.0, 4.0, dark);
    draw_triangle(head[0] + dv * 1.5, head[1] - dv * 0.5 + n * 1.2, head[2] - dv * 0.5 - n * 1.2, dark);
    draw_line(tail.x, tail.y, tip.x - dv.x * 2.0, tip.y - dv.y * 2.0, 2.0, lite);
    draw_triangle(head[0], head[1], head[2], lite);
}

/// Group touching detector (and turbine) cells and read them.
pub(super) fn readouts(w: &World, app: &App) -> Vec<Label> {
    let mut out = Vec::new();
    let mut seen = vec![false; w.mat.len()];
    for s in 0..w.mat.len() {
        let m = w.mat[s];
        let gauge = matches!(m, mat::DETECTOR | mat::AIR_THERMOMETER | mat::PRESSURE_SENSOR | mat::FLOW_SENSOR);
        if seen[s] || !(gauge || m == mat::TURBINE) {
            continue;
        }
        let mut stack = vec![s];
        seen[s] = true;
        let (mut n, mut sum, mut sx, mut miny) = (0.0f32, 0.0f32, 0.0f32, f32::MAX);
        while let Some(i) = stack.pop() {
            n += 1.0;
            sum += if gauge { signals::reading(w, m, i).unwrap_or(0.0) } else { w.power[i] };
            let (x, y) = (i % w.w, i / w.w);
            sx += x as f32;
            miny = miny.min(y as f32);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && !seen[j]
                    && w.mat[j] == m
                {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        let text = match m {
            mat::DETECTOR | mat::AIR_THERMOMETER => app.fmt_t(sum / n),
            mat::PRESSURE_SENSOR => format!("{:.2} atm", sum / n / 100.0),
            mat::FLOW_SENSOR => format!("{:.0} cm/s", sum / n),
            _ => fmt_power(sum),
        };
        out.push(Label { at: vec2(sx / n + 0.5, miny) * CELL_PX, text });
    }
    out
}

/// A device's setting, for showing.
pub(super) fn fmt_setting(app: &App, s: forge_sim::devices::Setting) -> String {
    use forge_sim::devices::Setting;
    match s {
        Setting::Temp(t) => app.fmt_t(t),
        Setting::Atm(p) => format!("{p:.2} atm"),
        Setting::Speed(v) => format!("{v:.0} cm/s"),
        Setting::Period(s) => format!("every {s:.2} s"),
        Setting::Layer(l) => format!("out on {}", crate::ui::LAYER_NAMES[l.min(3) as usize].to_lowercase()),
    }
}

/// Picking up a device: what it's set to becomes what painting sets.
pub(super) fn take_setting(app: &mut App, w: &World, i: usize) -> Option<String> {
    use forge_sim::devices::{setting, Setting};
    let m = w.mat[i];
    // A solution: its strength (of saturated, at room temperature).
    if forge_sim::solution::is_solution(m) {
        app.strength = (w.fuel[i] / forge_sim::solution::saturated_aux(m, w.aux[i], 293.0).max(1e-6)).clamp(0.05, 1.0);
    }
    // An acid, base or salt (solution or crystals) or an oxide: its two
    // ions, in the ion picker (aqua regia too).
    let mut said = None;
    if let Some(p) = forge_sim::salts::picked_pair(m, w.aux[i]) {
        let crystal = !forge_sim::solution::is_solution(m);
        if crate::ui::salt_anions(p.c, crystal).contains(&p.a) {
            app.salt_cat = p.c;
            app.salt_acid = p.a;
            app.pick(if crystal { mat::METAL_SALT } else { mat::METAL_SALT_SOL });
            app.molten = false;
            app.powdered = false;
            app.vapour = false;
            said = Some(format!("Picked: {}", w.name(i)));
        }
    }
    // An ore: its mineral and grade.
    if m == mat::ORE {
        use forge_sim::minerals::{elements, grade_of, mineral_of, MINERALS};
        let k = mineral_of(w.aux[i]);
        if let Some(e) = elements().iter().position(|&e| e == MINERALS[k].el) {
            app.ore_els = 1 << e;
        }
        app.ore_mineral = Some(k);
        app.ore_random = false;
        app.ore_grade = grade_of(w.aux[i]);
    }
    // A crushed solid: that solid, powdered.
    if m == mat::CRUSHED {
        let (src, _) = forge_sim::minerals::crushed_from(w.aux[i]);
        app.pick(src);
        app.powdered = true;
        app.molten = false;
        app.vapour = false;
        said = Some(format!("Picked: {}", w.name(i)));
    }
    // An alloy: exactly its make-up (a mix of your own too).
    if matches!(m, mat::ALLOY | mat::MOLTEN_ALLOY) {
        app.alloy = forge_sim::alloy::make(w.alloys.get(w.aux[i]).comp);
    }
    if forge_sim::devices::turnable(m) {
        app.dir = (w.aux[i] & 3) as u8;
    }
    match (m, setting(w, i)) {
        (mat::HEATER, Some(Setting::Temp(t))) => app.heater_t = t,
        (mat::COOLER, Some(Setting::Temp(t))) => app.cooler_t = t,
        (mat::DETECTOR | mat::AIR_THERMOMETER, Some(Setting::Temp(t))) => app.sensor_t = t,
        (mat::HOT_FILTER | mat::COLD_FILTER, Some(Setting::Temp(t))) => app.filter_t = t,
        (_, Some(Setting::Atm(p))) => app.press_set = p,
        (_, Some(Setting::Speed(v))) => app.flow_set = v,
        (_, Some(Setting::Period(s))) => app.clock_s = s,
        (_, Some(Setting::Layer(l))) => app.port_to = l as f32,
        _ => {}
    }
    said
}

pub(super) fn fmt_power(p: f32) -> String {
    if p >= 1.0 {
        format!("{p:.2} W")
    } else if p >= 1e-3 {
        format!("{:.1} mW", p * 1e3)
    } else {
        format!("{:.0} µW", p * 1e6)
    }
}
