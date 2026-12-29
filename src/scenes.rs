//! Ready-made starting scenes (laid out in centimetres from the middle of
//! the ground).

use crate::devices::is_device;
use crate::mat::*;
use crate::world::World;

pub const SCENES: [(&str, &str); 12] = [
    ("Empty", "a clean world with a stone floor"),
    ("Coal hearth", "burning coal under a chimney, an iron bar over it: the draught pulls air in low"),
    ("Smelting pot", "copper in a crucible sunk in charcoal, air drawn in by the fire alone"),
    ("Blown forge", "the same pot with a fan blowing through the tuyere: the fire burns hottest where the air comes in"),
    ("Bronze", "copper and tin in a heated crucible: molten, they mix into bronze"),
    ("Still", "crude oil boiled on heaters; its vapour condenses in the cooled pipe"),
    ("Ice and lava", "lava poured over ice, water and stone"),
    ("Charring", "wood heated in a sealed firebrick box: without air it chars, not burns"),
    ("Engine", "a two-stroke alcohol engine: a fan blows fuel and air in through the ports, a contact the flywheel's cam passes fires the spark plug (wired: W shows it), the piston turns the flywheel"),
    ("Signals", "sensors and virtual wires (W shows them): a switch opens a valve under a tank (click it with W), a clock runs a heater, a heat sensor keeps another heater near its set point, a contact feels a piston sliding down a slope"),
    ("Jet engine", "a turbojet on a stand: three fan stages squeeze the air into a combustor, methane fed in on its axis burns on a glow plug, the hot gas runs a turbine and leaves through the nozzle; gauges read the combustor's pressure, the jet's speed and its heat"),
    ("Forge inside", "a blown forge full of charcoal; inside the coal (layer 1: press L) a crucible of copper and tin melts into bronze"),
];

/// Cells per centimetre.
const CM: f32 = 0.01 / DX;

struct Lay {
    cx: f32,
    g: f32,
}

impl Lay {
    /// Fill the box from (x0, y0) to (x1, y1) cm (x from the middle, y up
    /// from the ground).
    fn cell(&self, w: &World, x: f32, y: f32) -> crate::signals::End {
        let cx = (self.cx + x * CM).round().clamp(0.0, w.w as f32 - 1.0) as usize;
        let cy = (self.g - y * CM).round().clamp(0.0, w.h as f32 - 1.0) as usize;
        crate::signals::End { layer: 0, cell: w.idx(cx, cy) as u32 }
    }

    fn rect(&self, w: &mut World, x0: f32, y0: f32, x1: f32, y1: f32, m: Mat, t: f32) {
        self.rect_aux(w, x0, y0, x1, y1, m, t, 0);
    }

    #[allow(clippy::too_many_arguments)]
    fn rect_aux(&self, w: &mut World, x0: f32, y0: f32, x1: f32, y1: f32, m: Mat, t: f32, aux: u16) {
        let cx = |x: f32| (self.cx + x * CM).round().clamp(0.0, w.w as f32) as usize;
        let cy = |y: f32| (self.g - y * CM).round().clamp(0.0, w.h as f32) as usize;
        let (xa, xb) = (cx(x0.min(x1)), cx(x0.max(x1)));
        let (ya, yb) = (cy(y0.max(y1)), cy(y0.min(y1)));
        for y in ya..yb {
            for x in xa..xb {
                let i = w.idx(x, y);
                w.set_aux(i, m, t, aux);
            }
        }
    }
}

pub fn load(w: &mut World, k: usize) {
    w.clear();
    let amb = w.settings.ambient;
    let floor = (3.0 * CM) as usize;
    let h = w.h;
    for y in h.saturating_sub(floor)..h {
        for x in 0..w.w {
            let i = w.idx(x, y);
            w.set(i, STONE, amb);
        }
    }
    let l = Lay { cx: w.w as f32 * 0.5, g: (h - floor) as f32 };
    match k {
        1 => {
            // Hearth: a firebrick box with an air inlet low on the right and
            // a chimney on top; coal on the floor, lit in the middle.
            l.rect(w, -34.0, 0.0, -30.0, 40.0, BRICK, amb);
            l.rect(w, 30.0, 10.0, 34.0, 40.0, BRICK, amb);
            l.rect(w, -34.0, 40.0, 16.0, 44.0, BRICK, amb);
            l.rect(w, 16.0, 40.0, 20.0, 100.0, BRICK, amb);
            l.rect(w, 30.0, 40.0, 34.0, 100.0, BRICK, amb);
            l.rect(w, -30.0, 0.0, 22.0, 9.0, COAL, amb);
            l.rect(w, -12.0, 3.0, 4.0, 9.0, COAL, 1100.0);
            l.rect(w, -30.0, 9.0, -26.0, 20.0, BRICK, amb);
            l.rect(w, -26.0, 15.0, 14.0, 18.0, IRON, amb);
        }
        2 | 3 => {
            // A narrow firepot of charcoal with a tuyere (air pipe) through
            // the right wall, aimed at the base of a crucible of copper.
            l.rect(w, -14.0, 0.0, -10.0, 26.0, BRICK, amb);
            l.rect(w, 10.0, 0.0, 14.0, 26.0, BRICK, amb);
            l.rect(w, 10.0, 6.0, 14.0, 8.5, EMPTY, amb);
            l.rect(w, 14.0, 4.0, 36.0, 6.0, BRICK, amb);
            l.rect(w, 14.0, 8.5, 36.0, 10.5, BRICK, amb);
            l.rect(w, -10.0, 0.0, 10.0, 22.0, CHARCOAL, amb);
            l.rect(w, -10.0, 0.0, 10.0, 8.0, CHARCOAL, 1200.0);
            // Crucible: 1 cm fireclay, 5 × 3 cm of copper in it.
            l.rect(w, -3.5, 9.0, 3.5, 24.0, EMPTY, amb);
            l.rect(w, -3.5, 9.0, 3.5, 10.0, BRICK, amb);
            l.rect(w, -3.5, 9.0, -2.5, 24.0, BRICK, amb);
            l.rect(w, 2.5, 9.0, 3.5, 24.0, BRICK, amb);
            l.rect(w, -2.5, 10.0, 2.5, 13.0, COPPER, amb);
            if k == 3 {
                l.rect_aux(w, 28.0, 6.0, 29.0, 8.5, FAN, amb, 2);
            }
        }
        4 => {
            // A crucible whose walls are heaters, copper and tin inside,
            // in insulation with a lid.
            l.rect(w, -14.0, 0.0, 14.0, 22.0, INSULATION, amb);
            l.rect_aux(w, -10.0, 2.0, 10.0, 18.0, HEATER, 1700.0, 1700);
            l.rect(w, -9.0, 3.0, 9.0, 18.0, EMPTY, amb);
            l.rect(w, -9.0, 3.0, 9.0, 6.0, COPPER, amb);
            l.rect(w, -9.0, 6.0, 9.0, 7.5, TIN, amb);
            l.rect(w, -9.0, 7.5, 9.0, 10.0, COPPER, amb);
            l.rect(w, -14.0, 18.0, 14.0, 22.0, INSULATION, amb);
        }
        5 => {
            // Pot of crude on heaters; a column up from it, then a pipe
            // off to the right cooled on top, running down into a jar.
            l.rect_aux(w, -16.0, 0.0, 6.0, 2.0, HEATER, 700.0, 700);
            l.rect(w, -16.0, 2.0, 6.0, 3.0, IRON, amb);
            l.rect(w, -16.0, 3.0, -15.0, 14.0, IRON, amb);
            l.rect(w, 5.0, 3.0, 6.0, 14.0, IRON, amb);
            l.rect(w, -15.0, 13.0, -2.0, 14.0, IRON, amb);
            l.rect(w, 2.0, 13.0, 5.0, 14.0, IRON, amb);
            l.rect(w, -15.0, 3.0, 5.0, 9.0, CRUDE, amb);
            // Column.
            l.rect(w, -3.0, 14.0, -2.0, 50.0, GLASS, amb);
            l.rect(w, 2.0, 14.0, 3.0, 45.0, GLASS, amb);
            // Pipe across, cooled on top, with a lip to stop it running back.
            l.rect(w, -3.0, 50.0, 40.0, 51.0, GLASS, amb);
            l.rect_aux(w, 6.0, 51.0, 36.0, 52.0, COOLER, 280.0, 280);
            l.rect(w, 2.0, 44.0, 36.0, 45.0, GLASS, amb);
            l.rect(w, 3.0, 45.0, 4.0, 46.0, GLASS, amb);
            l.rect(w, 39.0, 20.0, 40.0, 50.0, GLASS, amb);
            l.rect(w, 35.0, 20.0, 36.0, 44.0, GLASS, amb);
            // Jar.
            l.rect(w, 30.0, 0.0, 31.0, 20.0, GLASS, amb);
            l.rect(w, 44.0, 0.0, 45.0, 20.0, GLASS, amb);
            l.rect(w, 31.0, 0.0, 44.0, 1.0, GLASS, amb);
        }
        6 => {
            l.rect(w, -40.0, 0.0, 40.0, 10.0, ICE, 260.0);
            l.rect(w, -60.0, 0.0, -40.0, 4.0, WATER, amb);
            let top = (l.g / CM) - 20.0;
            l.rect(w, -12.0, top - 20.0, 12.0, top, LAVA, 1500.0);
        }
        7 => {
            l.rect(w, -20.0, 0.0, 20.0, 30.0, BRICK, 900.0);
            l.rect(w, -16.0, 4.0, 16.0, 26.0, EMPTY, 900.0);
            l.rect(w, -12.0, 8.0, 12.0, 14.0, WOOD, amb);
        }
        8 => {
            engine(w, l.cx.round() as i32, l.g.round() as i32);
        }
        9 => {
            // A tank of water with a valve for its floor, and the switch
            // that opens it.
            l.rect(w, -150.0, 30.0, -148.0, 70.0, BRICK, amb);
            l.rect(w, -112.0, 30.0, -110.0, 70.0, BRICK, amb);
            l.rect(w, -150.0, 28.0, -110.0, 30.0, VALVE, amb);
            l.rect(w, -148.0, 30.0, -112.0, 55.0, WATER, amb);
            l.rect(w, -150.0, 10.0, -148.0, 28.0, BRICK, amb);
            l.rect(w, -112.0, 10.0, -110.0, 28.0, BRICK, amb);
            l.rect(w, -100.0, 40.0, -96.0, 44.0, SWITCH, amb);
            // A clock (every 2 s) and the heater it runs.
            l.rect_aux(w, -70.0, 40.0, -66.0, 44.0, CLOCK, amb, 120);
            l.rect_aux(w, -60.0, 10.0, -40.0, 14.0, HEATER, 1300.0, 1300);
            // A thermostat: the heater runs while the sensor above it is
            // below 500 °C (a flipped wire).
            l.rect_aux(w, -20.0, 10.0, 0.0, 14.0, HEATER, 1300.0, 1300);
            l.rect(w, -20.0, 14.0, 0.0, 16.0, STONE, amb);
            l.rect_aux(w, -12.0, 16.0, -8.0, 18.0, DETECTOR, amb, 773);
            // A block sliding down a slope (a piston on a 45° line) onto
            // a contact, which runs a fan.
            for k in 0..60 {
                let x = 40.0 + k as f32 * 0.5;
                l.rect(w, x, 0.0, x + 0.5, 60.0 - k as f32 * 0.5, BRICK, amb);
            }
            l.rect(w, 70.0, 0.0, 120.0, 30.0, BRICK, amb);
            l.rect(w, 70.0, 30.0, 120.0, 31.0, CONTACT, amb);
            l.rect_aux(w, 100.0, 60.0, 101.0, 70.0, FAN, amb, 2);
            let switch = l.cell(w, -98.0, 42.0);
            let valve = l.cell(w, -130.0, 29.0);
            let _ = w.link(switch, valve);
            let (clock, heater) = (l.cell(w, -68.0, 42.0), l.cell(w, -50.0, 12.0));
            let _ = w.link(clock, heater);
            let (sensor, heater2) = (l.cell(w, -10.0, 17.0), l.cell(w, -10.0, 12.0));
            if w.link(sensor, heater2).is_ok()
                && let Some(k) = w.links.last_mut()
            {
                k.flip = true;
            }
            let (contact, fan) = (l.cell(w, 95.0, 30.5), l.cell(w, 100.5, 65.0));
            let _ = w.link(contact, fan);
            // The block, on the slope.
            l.rect(w, 44.0, 64.0, 52.0, 72.0, metal_solid(0), amb);
            let i = l.cell(w, 48.0, 68.0).cell as usize;
            if let Ok(c) = crate::bodies::piece(w, i)
                && let Some(id) = crate::bodies::make(w, &c)
                && let Some(b) = w.bodies.list.iter_mut().find(|b| b.id == id)
            {
                b.upright = true;
                // Down the slope: right and down.
                b.slide = std::f32::consts::FRAC_PI_4;
            }
        }
        10 => jet(w, &l),
        11 => {
            // The blown forge, its pot all charcoal (lit at the bottom),
            // the tuyere's fan blowing in.
            l.rect(w, -14.0, 0.0, -10.0, 26.0, BRICK, amb);
            l.rect(w, 10.0, 0.0, 14.0, 26.0, BRICK, amb);
            l.rect(w, 10.0, 6.0, 14.0, 8.5, EMPTY, amb);
            l.rect(w, 14.0, 4.0, 36.0, 6.0, BRICK, amb);
            l.rect(w, 14.0, 8.5, 36.0, 10.5, BRICK, amb);
            l.rect(w, -10.0, 0.0, 10.0, 22.0, CHARCOAL, amb);
            l.rect(w, -10.0, 0.0, 10.0, 14.0, CHARCOAL, 1300.0);
            l.rect_aux(w, 28.0, 6.0, 29.0, 8.5, FAN, amb, 2);
            // Inside the coal, on layer 1: a fireclay crucible, tin
            // between two layers of copper.
            w.swap_slice(1);
            l.rect(w, -4.5, 7.0, 4.5, 8.0, BRICK, amb);
            l.rect(w, -4.5, 7.0, -3.5, 20.0, BRICK, amb);
            l.rect(w, 3.5, 7.0, 4.5, 20.0, BRICK, amb);
            l.rect(w, -3.5, 8.0, 3.5, 10.0, COPPER, amb);
            l.rect(w, -3.5, 10.0, 3.5, 11.0, TIN, amb);
            l.rect(w, -3.5, 11.0, 3.5, 13.0, COPPER, amb);
            w.swap_slice(1);
            w.layers[0].count();
            w.layers[0].wake_all();
        }
        _ => {}
    }
    // Gas in open space starts at the ambient temperature.
    for i in 0..w.mat.len() {
        if w.mat[i] == EMPTY || is_device(w.mat[i]) {
            w.gt[i] = amb;
        }
    }
}

/// A turbojet lying along y = 45 cm, intake at the left, on two pylons:
/// fan stages (the compressor), a combustor (a methane spawner on the axis,
/// a glow plug behind a flame holder), a turbine stage
/// and a converging nozzle. Gauges: a pressure sensor in the combustor, a
/// flow sensor and an air thermometer in the jet.
fn jet(w: &mut World, l: &Lay) {
    let amb = w.settings.ambient;
    let steel = metal_solid(0);
    let (ax, r) = (45.0f32, 12.0f32); // axis height, inner radius (cm)
    let shell = |w: &mut World, x0: f32, x1: f32, r: f32| {
        l.rect(w, x0, ax + r, x1, ax + r + 2.0, steel, amb);
        l.rect(w, x0, ax - r - 2.0, x1, ax - r, steel, amb);
    };
    // Intake lip (flared), then the casing to the turbine.
    for k in 0..4 {
        let x = -104.0 + k as f32;
        shell(w, x, x + 1.0, r + 4.0 - k as f32);
    }
    shell(w, -100.0, 24.0, r);
    // Nose cone on the axis, in front of the first stage.
    for k in 0..8 {
        let x = -100.0 + k as f32;
        let h = 0.5 + k as f32 * 0.5;
        l.rect(w, x, ax - h, x + 1.0, ax + h, steel, amb);
    }
    // Compressor: three fan stages blowing to the right (each 4 cm, 8
    // cells: a fan's push adds up cell by cell).
    for x0 in [-90.0, -80.0, -70.0] {
        l.rect_aux(w, x0, ax - r, x0 + 4.0, ax + r, FAN, amb, 0);
    }
    // Combustor: a fuel injector on the axis (a methane spawner) just
    // ahead of a V of steel that holds the flame, a glow plug in its lee.
    l.rect_aux(w, -53.0, ax - 2.0, -52.0, ax + 2.0, SPAWNER, amb, METHANE as u16);
    l.rect(w, -52.0, ax - 2.0, -50.0, ax + 2.0, steel, amb);
    for k in 0..5 {
        let x = -50.0 + k as f32;
        let h = 0.5 + k as f32;
        l.rect(w, x, ax + h - 1.0, x + 1.0, ax + h, steel, amb);
        l.rect(w, x, ax - h, x + 1.0, ax - h + 1.0, steel, amb);
    }
    l.rect_aux(w, -44.0, ax - 1.5, -41.0, ax + 1.5, HEATER, 1500.0, 1500);
    // A grid of glow wires across the combustor further on: what got by
    // the flame holder unlit lights here.
    for k in 0..12 {
        let y = ax - r + 1.0 + k as f32 * 2.0;
        l.rect_aux(w, -26.0, y, -25.5, y + 0.5, HEATER, 1500.0, 1500);
    }
    // Turbine stage.
    l.rect(w, 16.0, ax - r, 20.0, ax + r, TURBINE, amb);
    // Nozzle: narrowing from 12 cm to 7 cm.
    for k in 0..10 {
        let x = 24.0 + k as f32 * 2.0;
        shell(w, x, x + 2.0, r - k as f32 * 0.5);
    }
    // Gauges.
    l.rect_aux(w, -20.0, ax + r - 1.0, -19.0, ax + r, PRESSURE_SENSOR, amb, 150);
    l.rect_aux(w, 48.0, ax - 0.5, 49.0, ax + 0.5, FLOW_SENSOR, amb, 1000);
    l.rect_aux(w, 68.0, ax - 0.5, 69.0, ax + 0.5, AIR_THERMOMETER, amb, 773);
    // Pylons down to the ground.
    for x0 in [-70.0, 0.0] {
        l.rect(w, x0, 0.0, x0 + 4.0, ax - r - 2.0, BRICK, amb);
    }
}

/// Engine geometry (cells), from the flywheel's centre.
pub struct EngineParts {
    pub flywheel: u16,
    pub piston: u16,
    pub rod: u16,
    /// A cell inside the combustion chamber.
    pub chamber: usize,
}

/// A single-cylinder two-stroke engine standing on the ground at `g`,
/// centred on column `cx`. Iron cylinder (bore 20 cells = 10 cm) open at
/// the bottom; ports in both walls near the bottom of the stroke: the left
/// one fed by a fan through a duct with an alcohol-vapour spawner (the
/// carburettor), the right one the exhaust. A glow plug (heater) in the
/// head lights the charge; the flywheel is started turning.
pub fn engine(w: &mut World, cx: i32, g: i32) -> Option<EngineParts> {
    use crate::bodies::{self, v2};
    let amb = w.settings.ambient;
    let put = |w: &mut World, x0: i32, y0: i32, x1: i32, y1: i32, m: Mat, aux: u16| {
        for y in y0.max(0)..y1.min(w.h as i32) {
            for x in x0.max(0)..x1.min(w.w as i32) {
                let i = w.idx(x as usize, y as usize);
                w.set_aux(i, m, if m == HEATER { aux as f32 } else { amb }, aux);
            }
        }
    };
    let iron = metal_solid(0);
    let (bore, r, rod_len, fw_r) = (20i32, 12i32, 58i32, 34i32);
    let fy = g - fw_r - 7; // flywheel centre (its cam clear of the ground)
    let pin_tdc = fy - (rod_len + r);
    let pin_bdc = fy - (rod_len - r);
    // The piston is 12 tall (taller than the ports, so it's always held
    // by the walls), pinned in its middle.
    let ph = 12i32;
    let top_tdc = pin_tdc - ph / 2; // piston top at the top of its stroke
    let top_bdc = pin_bdc - ph / 2;
    let head = top_tdc - 10; // chamber roof
    let (xl, xr) = (cx - bore / 2, cx + bore / 2); // bore x0..x1
    let wall_end = pin_bdc + ph / 2 + 1;
    // Cylinder walls and head.
    put(w, xl - 4, head - 5, xl, wall_end, iron, 0);
    put(w, xr, head - 5, xr + 4, wall_end, iron, 0);
    put(w, xl, head - 5, xr, head, iron, 0);
    // Water jacket: coolers round the head and the top of the cylinder.
    put(w, xl - 7, head - 8, xr + 7, head - 5, COOLER, 320);
    put(w, xl - 7, head - 5, xl - 4, pt_cool(top_bdc), COOLER, 320);
    put(w, xr + 4, head - 5, xr + 7, pt_cool(top_bdc), COOLER, 320);
    // Ports: the bottom of the stroke, the exhaust's taller than the
    // intake's. Going down, the piston uncovers the exhaust first, and the
    // burnt gas blows down out of it before the intake opens; otherwise
    // the gas would blow back into the duct and light the charge there.
    let (pt, pb) = (top_bdc - 10, top_bdc);
    // (Gases as particles: the vapour's cells, ports of a height and a
    // spawner in the floor run it best.)
    let flows = w.gas_flows();
    let ex = if flows { 3 } else { 0 };
    put(w, xl - 4, pt, xl, pb, EMPTY, 0);
    put(w, xr, pt - ex, xr + 4, pb, EMPTY, 0);
    // Intake duct to the left: a fan blowing in, and a spawner of alcohol
    // vapour at the port (the carburettor).
    let dl = xl - 34;
    put(w, dl, pt - 3, xl - 4, pt, iron, 0);
    put(w, dl, pb, xl - 4, pb + 3, iron, 0);
    if flows {
        // (A fan's push adds up cell by cell: ten deep, a blower, enough
        // to sweep the burnt gas out.)
        put(w, xl - 22, pt, xl - 12, pb, FAN, 0);
        // (Set into the duct's roof, only their undersides open: the
        // vapour, heavier than air, falls through the draught and mixes
        // with it, rather than pooling on the floor.)
        put(w, xl - 10, pt - 1, xl - 7, pt, SPAWNER, ALCOHOL_VAPOUR as u16);
    } else {
        // (Six deep; the spawners set into the duct's floor, only their
        // tops open: the mix about right.)
        put(w, xl - 18, pt, xl - 12, pb, FAN, 0);
        put(w, xl - 9, pb, xl - 6, pb + 1, SPAWNER, ALCOHOL_VAPOUR as u16);
    }
    // Exhaust: a short pipe to the right, turning up.
    put(w, xr + 4, pt - 3 - ex, xr + 16, pt - ex, iron, 0);
    put(w, xr + 4, pb, xr + 20, pb + 3, iron, 0);
    put(w, xr + 16, pt - 30, xr + 17, pt - ex, iron, 0);
    put(w, xr + 20, pt - 30, xr + 21, pb, iron, 0);
    // A stand for the cylinder: brick legs down to the ground, clear of
    // the flywheel.
    put(w, xl - 4, wall_end, xl - 1, wall_end + 3, BRICK, 0);
    put(w, xl - 40, wall_end, xl - 4, wall_end + 3, BRICK, 0);
    put(w, xl - 40, wall_end + 3, xl - 36, g, BRICK, 0);
    put(w, xr + 1, wall_end, xr + 40, wall_end + 3, BRICK, 0);
    put(w, xr + 36, wall_end + 3, xr + 40, g, BRICK, 0);
    // Flywheel (iron disc), on an axle to the world at its centre. It's on
    // parts layer 2: it needs no air or heat, and its cam meets only the
    // contact that times the spark.
    let mut fw = Vec::new();
    let wheel = |w: &mut World, x: i32, y: i32| {
        if x >= 0 && y >= 0 && (x as usize) < w.w && (y as usize) < w.h {
            let i = w.idx(x as usize, y as usize);
            let l = &mut w.layers[1];
            l.mat[i] = iron;
            l.t[i] = amb;
            l.rev = l.rev.wrapping_add(1);
        }
    };
    for y in fy - fw_r..=fy + fw_r {
        for x in cx - fw_r..=cx + fw_r {
            let (dx, dy) = (x - cx, y - fy);
            if dx * dx + dy * dy <= fw_r * fw_r {
                wheel(w, x, y);
                fw.push(w.idx(x as usize, y as usize));
            }
        }
    }
    // The cam: a lip on the rim that reaches the contact as the piston
    // comes up to the top (firing 0.15 rad before it).
    let ang0: f32 = std::f32::consts::PI + 1.25;
    let lead = ang0 + 0.15 - 1.5 * std::f32::consts::PI;
    for y in fy - fw_r - 4..=fy + fw_r + 4 {
        for x in cx - fw_r - 4..=cx + fw_r + 4 {
            let (dx, dy) = ((x - cx) as f32 + 0.5, (y - fy) as f32 + 0.5);
            let r = (dx * dx + dy * dy).sqrt();
            // Clockwise from the top.
            let a = dx.atan2(-dy);
            let behind = (lead - a).rem_euclid(std::f32::consts::TAU);
            if r > fw_r as f32 && r <= fw_r as f32 + 2.6 && behind <= 0.45 {
                wheel(w, x, y);
                fw.push(w.idx(x as usize, y as usize));
            }
        }
    }
    // Piston (iron) on its way up, just past where it closes the ports, a
    // fresh charge above it.
    // Spark plug: through the head, its tip in the middle of it, wired to
    // a contact beside the flywheel's rim at its right, on the flywheel's
    // layer (the cam passes over it once a turn).
    put(w, cx, head - 9, cx + 1, head, SPARK, 0);
    let contact = w.idx((cx + fw_r + 2) as usize, fy as usize);
    w.layers[1].mat[contact] = CONTACT;
    let plug = crate::signals::End { layer: 0, cell: w.idx(cx as usize, (head - 1) as usize) as u32 };
    let _ = w.link(crate::signals::End { layer: 2, cell: contact as u32 }, plug);
    let ang: f32 = ang0; // crank angle from the top (rad), turning clockwise
    let (pin_x, pin_y) = (
        cx as f32 + r as f32 * ang.sin(),
        fy as f32 - r as f32 * ang.cos(),
    );
    let ppin = fy as f32
        - ((rod_len * rod_len) as f32 - (pin_x - cx as f32).powi(2)).sqrt()
        - r as f32 * ang.cos();
    let ptop = (ppin - (ph / 2) as f32).round() as i32;
    let mut piston = Vec::new();
    for y in ptop..ptop + ph {
        for x in xl..xr {
            put(w, x, y, x + 1, y + 1, iron, 0);
            piston.push(w.idx(x as usize, y as usize));
        }
    }
    // A deflector ridge on the crown by the intake port: the fresh charge
    // coming in is turned up into the cylinder, not straight across and
    // out of the exhaust.
    for y in ptop - 4..ptop {
        for x in xl + 4..xl + 7 {
            put(w, x, y, x + 1, y + 1, iron, 0);
            piston.push(w.idx(x as usize, y as usize));
        }
    }
    // Connecting rod (aluminium, light) from the piston pin to the crank
    // pin, 4 cells wide.
    let mut rod = Vec::new();
    let (ax, ay, bx, by) = (cx as f32, ppin, pin_x, pin_y);
    let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    let (ux, uy) = ((bx - ax) / len, (by - ay) / len);
    for y in (ay.min(by) - 3.0) as i32..=(ay.max(by) + 3.0) as i32 {
        for x in (ax.min(bx) - 3.0) as i32..=(ax.max(bx) + 3.0) as i32 {
            let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
            let along = px * ux + py * uy;
            let across = (px * -uy + py * ux).abs();
            if along >= -2.0 && along <= len + 2.0 && across <= 2.0 {
                // On parts layer 1: it passes over the piston, flywheel and
                // crankcase without touching them (only its pins join it).
                let i = w.idx(x as usize, y as usize);
                let amb = w.settings.ambient;
                let l = &mut w.layers[0];
                l.mat[i] = ALUMINIUM;
                l.t[i] = amb;
                l.rev = l.rev.wrapping_add(1);
                rod.push(i);
            }
        }
    }
    // Fuel and air in the chamber.
    for y in head..ptop {
        for x in xl..xr {
            if (x + 2 * y) % 11 == 0 {
                put(w, x, y, x + 1, y + 1, ALCOHOL_VAPOUR, 0);
            }
        }
    }
    let edit = w.edit;
    w.edit = 2;
    let flywheel = bodies::make(w, &fw);
    w.edit = edit;
    let flywheel = flywheel?;
    let piston_id = bodies::make(w, &piston)?;
    let edit = w.edit;
    w.edit = 1;
    let rod_id = bodies::make(w, &rod);
    w.edit = edit;
    let rod_id = rod_id?;
    // Axles: flywheel to the world, rod to the flywheel (crank pin), rod to
    // the piston (gudgeon pin).
    let f = w.bodies.get(flywheel)?.clone();
    let rb = w.bodies.get(rod_id)?.clone();
    let pb = w.bodies.get(piston_id)?.clone();
    let c = v2(cx as f32 + 0.5, fy as f32 + 0.5);
    w.bodies.joints.push(bodies::Joint {
        a: flywheel,
        b: 0,
        la: f.to_local(c),
        lb: c,
        motor: None,
    });
    let crank = v2(pin_x + 0.5, pin_y + 0.5);
    w.bodies.joints.push(bodies::Joint {
        a: rod_id,
        b: flywheel,
        la: rb.to_local(crank),
        lb: f.to_local(crank),
        motor: None,
    });
    let gp = v2(ax + 0.5, ay + 0.5);
    w.bodies.joints.push(bodies::Joint {
        a: rod_id,
        b: piston_id,
        la: rb.to_local(gp),
        lb: pb.to_local(gp),
        motor: None,
    });
    // Started turning (clockwise on screen: the crank pin moves right at
    // the top).
    if let Some(b) = w.bodies.list.iter_mut().find(|b| b.id == flywheel) {
        b.omega = 25.0;
    }
    // The cylinder keeps the piston square.
    if let Some(b) = w.bodies.list.iter_mut().find(|b| b.id == piston_id) {
        b.upright = true;
    }
    Some(EngineParts {
        flywheel,
        piston: piston_id,
        rod: rod_id,
        chamber: w.idx(cx as usize, (head + 2) as usize),
    })
}

/// Where the engine's water jacket stops: above the ports and ducts.
fn pt_cool(top_bdc: i32) -> i32 {
    top_bdc - 14
}
