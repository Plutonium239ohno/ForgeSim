# Forge Sim

A falling-sand sandbox with real heat. Every cell is 5 mm of material at
its own temperature, or the gas of the world's atmosphere.

## What it simulates

- **Heat conduction** between 5 mm cells at each material's real
  conductivity and heat capacity. In powders, heat also crosses the gaps
  as radiation (∝ T³), so a glowing coal bed passes heat on well.
- **The atmosphere**: air, oxygen, nitrogen, argon, CO₂ or vacuum. The gas
  flows: hot gas rises, chimneys draw, and air seeps through the gaps of
  powders (Darcy flow), so a fire breathes through its bed.
- **Burning that needs oxygen**, up to the flame temperature (~1770 °C in
  air, far hotter in oxygen). Fuel leaves its real share of ash.
- **Thermal radiation** across open space and vacuum.
- **Melting, boiling, freezing, condensing** with latent heat.
- **Alloys**: molten metals that touch stir together. Each cell keeps its
  make-up (in 0.5 % steps); bronze, brass, solder, electrum... are named,
  and melt lower and conduct worse than their metals.
- **Oil**: crude boils off as gasoline, kerosene and diesel vapour (each
  condensing at its own temperature) and leaves tar; heavy oil cracks into
  lighter above ~450 °C, giving coke and hydrogen.
- **Lithium** fizzes in water (hydrogen, heat); magnesium burns.
- **Devices**: heaters and coolers (held at a set temperature), spawners,
  drains, detectors (show the temperature), fans and pumps (with a
  direction; a line of pumps is a pipe), turbines (power from gas flow).

## Drawing

Brush, line (Shift: straight), box and fill; round or square brush; paint,
erase, heat, cool. Right mouse erases with the same tool. Undo/redo
(Ctrl+Z / Ctrl+Y). Metals can be painted molten.

## Settings (World)

- **Gravity**: down, radial (towards the middle) or off.
- **Edges**: void, solid, or wrap-around.
- **Atmosphere** and **ambient temperature**; whether the gas carries heat;
  thermal radiation; heat speed.

## Keys

Space pause · . step · [ ] speed · scroll brush size · B L R F tools ·
G gravity · E edges · V view · Ctrl+Z / Ctrl+Y

## Plan

1. Grid engine with heat, gas flow, burning, phases. *(done)*
2. Materials, alloys, oil, devices, drawing tools. *(done)*
3. Bellows and closed furnaces; axles and solid bodies (engines).
4. Chemistry and metallurgy: ore, smelting, bloomeries, carbon in iron,
   forging and quenching.
5. Glass and glassblowing; electricity.
