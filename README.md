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
- **Powders** of every solid (gravel, snow, sawdust, metal powders...):
  they pour, and melt into the same liquid. Fine metal powders burn
  (iron to rust, aluminium to alumina).
- **Iron oxides**: iron rusts in water (fastest at the waterline) and grows
  scale when hot in air; rust and magnetite on hot charcoal or coke give
  the iron back (a bloomery). Thermite: aluminium and rust, burning white
  hot without air and leaving molten iron.
- **Gases**: oxygen (fire burns hotter in it), nitrogen and liquid nitrogen,
  CO₂ (sinks, smothers fire) and dry ice, methane, propane (pools low),
  helium. Gases rise or sink by their density and temperature.
- **Refrigerant** (R-134a): boils at −26 °C in the open, soaking up heat.
  Its boiling point follows the pressure of the gas space its vapour is
  in: pumped into a sealed pipe it packs and condenses near 50 °C, giving
  its heat off. A pump, a condenser pipe and an open evaporator make a
  fridge.
- **Explosives**: gunpowder (flashes through), TNT and nitroglycerin
  (detonate: a fireball, brittle solids shattered to powder, loose things
  thrown, other charges set off), thermite, and fuse.
- **Devices** (fans and pumps show arrows): heaters and coolers (held at a set temperature), spawners,
  drains, detectors (show the temperature), fans and pumps (with a
  direction; a line of pumps is a pipe), turbines (power from gas flow).

## Using it

The column on the right holds erase, heat and cool and the material
categories: click one (or press 1–7) to open its list (with Molten and
Powdered switches for metals and solids). Tab changes the drawing tool:
brush, line, box, fill, select. Z opens a zoom window (click to lock it,
then draw inside it). Select a region to copy, cut, paste (Ctrl+C X V),
drag it, turn it (R) or mirror it (H). Everything else is in the menu on
**Esc**: world settings (gravity, edges, atmosphere, ambient temperature),
scenes, saves, drawing and display options, the key list, and Quit.

Saves go to `~/.local/share/forge-sim/saves`.

## Keys

| Key | | Key | |
|---|---|---|---|
| Esc | menu | Ctrl+Z / Ctrl+Y | undo / redo |
| 1–7 | material categories | Ctrl+C X V | copy, cut, paste |
| Tab | next drawing tool | R, Shift+R | turn the selection |
| S | select | H, Shift+H | mirror the selection |
| Z | zoom window | Ctrl+S | save |
| Space / . | pause / one step | Delete | clear (or delete the selection) |
| [ ] | slower / faster | G E A | gravity, edges, atmosphere |
| Scroll, - = | brush size | V | view: plain, heat, O₂, flow |
| Q | round / square brush | U | °C or K |
| X H C | erase, heat, cool | O | paint over things |
| Right mouse | erase | F3 | frame rate |
| Shift | straight lines | Ctrl+Q | quit |

## Plan

1. Grid engine with heat, gas flow, burning, phases. *(done)*
2. Materials, alloys, oil, devices, drawing tools. *(done)*
3. Bellows and closed furnaces; axles and solid bodies (engines).
4. Chemistry and metallurgy: ore, smelting, bloomeries, carbon in iron,
   forging and quenching.
5. Glass and glassblowing; electricity.
