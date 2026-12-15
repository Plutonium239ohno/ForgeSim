# Forge Sim

A falling-sand sandbox with real heat. Every cell is 1 cm of material at
its own temperature, or the gas of the world's atmosphere.

## What it simulates

- **Heat conduction** between cells at each material's real conductivity
  and heat capacity (iron, copper, firebrick, insulating brick, stone...).
- **The atmosphere**: air, oxygen, nitrogen, argon, CO₂ or vacuum, each with
  its own density, heat capacity and conductivity. The gas flows: hot gas
  rises against gravity, so fires draw air in and chimneys draw.
- **Burning that needs oxygen.** Fuel takes oxygen from the gas around it
  and from the air in the gaps of a fuel bed. A fire can't get hotter than
  its flame temperature (~1930 °C in air, much hotter in oxygen). In argon,
  CO₂ or vacuum, coal only gets hot.
- **Thermal radiation** across empty space (and vacuum): hot things glow and
  heat what they face; a closed furnace keeps its heat.
- **Melting, freezing, boiling, condensing** with latent heat: ice sits at
  0 °C until it has taken 334 kJ/kg.
- **Charring**: wood heated without air turns to charcoal.

## Settings (World tab)

- **Gravity**: vertical, radial (towards the middle) or off (weightless: no
  falling, and no convection).
- **Edges**: void (what leaves is gone, fresh gas comes in), solid, or
  wrap-around.
- **Atmosphere** and **ambient temperature**; **ambient heat** (whether the
  gas holds and moves heat); thermal radiation; heat speed.

## Keys

Space pause · . step · Tab hide the panel · [ ] speed · scroll brush size ·
G gravity · E edges · V view (normal, heat, oxygen, gas flow)

## Plan

1. Grid engine with heat, gas flow, burning, phases *(this)*.
2. Bellows, fans, pipes; smoke and fire behaviour.
3. Chemistry and metallurgy: ore, smelting, bloomeries, carbon in iron,
   forging and quenching.
4. Glass and glassblowing; electricity.
