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
- **Fire** you can paint to light things (it needs oxygen too). Fuels
  catch from a flame at their flash point (gasoline from room
  temperature), or by themselves when hot enough.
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

## Using it

The column on the right holds the drawing tools (brush, line, box, fill;
round or square; erase, heat, cool) and the material categories: click
one (or press 1–6) to open its list. Everything else is in the menu on
**Esc**: world settings (gravity, edges, atmosphere, ambient temperature),
scenes, saves, drawing and display options, the key list, and Quit.

Saves go to `~/.local/share/forge-sim/saves`.

## Keys

| Key | | Key | |
|---|---|---|---|
| Esc | menu | Ctrl+Z / Ctrl+Y | undo / redo |
| 1–6 | material categories | Ctrl+S | save |
| Space / . | pause / one step | Delete | clear (undoable) |
| [ ] | slower / faster | G E A | gravity, edges, atmosphere |
| Scroll, - = | brush size | V | view: plain, heat, O₂, flow |
| B L R F | brush, line, box, fill | U | °C or K |
| Q | round / square brush | O | paint over things |
| X H C | erase, heat, cool | Tab | frame rate |
| Right mouse | erase | Ctrl+Q | quit |

## Plan

1. Grid engine with heat, gas flow, burning, phases. *(done)*
2. Materials, alloys, oil, devices, drawing tools. *(done)*
3. Bellows and closed furnaces; axles and solid bodies (engines).
4. Chemistry and metallurgy: ore, smelting, bloomeries, carbon in iron,
   forging and quenching.
5. Glass and glassblowing; electricity.
