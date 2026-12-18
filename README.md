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
- **Pressure**: the gas is compressible. Each cell holds an amount of gas,
  and its pressure follows from that and its temperature (P ∝ ρT). Heat a
  closed vessel and its pressure climbs; a burning chamber with a nozzle
  throws a jet that pushes what it hits; a blast pushes outward, and gas
  warms as it is squeezed and cools as it expands. Gas mass is conserved
  exactly. The speed of sound is slowed to 1 m/s (200 cells/s) so that
  each step's pressure solve converges. A pressure view (V) shows it: warm
  above one atmosphere, blue below.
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
  drains, fans and pumps (with a
  direction; a line of pumps is a pipe), turbines (power from gas flow),
  spark plugs (a moving object brushing a plug's wire sparks all of it),
  valves (a wall that opens to gas, liquids and powders).
- **Signals**: sensors switch devices through virtual wires, which take up
  no cells and block nothing. Sensors: contacts (on while a moving object
  touches or passes over one; moving objects pass over them), switches
  (click them with the wire tool), clocks (on half of every period) and
  heat sensors (on above a set temperature; they also show it). A device
  with wires runs while any of them is on, and a device without wires runs
  all the time. A spark plug fires as its signal comes on. A flipped wire
  is on while its sensor is off, so a heat sensor and a heater make a
  thermostat. Contacts, switches and clocks also go on parts layers.
  Touching cells of a sensor are one sensor: touched anywhere, a strip of
  contact is all on, and all off the moment nothing touches it. Valves
  and spark plugs answer at once, many times a step if need be (they're
  set again each time the moving objects move, so a cam at a thousand rpm
  still opens a valve just while it's on its contact); other devices run
  for a step if their signal was on at any moment of it.
- **Alcohol** (ethanol) and its vapour: boils at 78 °C, burns with a clean
  flame; mixed with air the vapour burns as a flame front.
- **Moving solid objects**: select solids and press M and they become one
  rigid object that falls, slides, tips, floats and rests on things (Shift+M
  makes a piston, which slides along a line without turning: up and down
  unless you set another with the mechanics tool's Slide mode). A piston
  drawn to fit its cylinder slides in it, even on a slant, and its seal's
  friction lets it settle instead of bouncing. Water, sand and the like in
  an object's way are pushed round it, never through it; water shut in
  under a piston holds it up.
  Axles (J) pin an object to the world or two objects together, with a
  little bearing friction; a motor
  axle drives it round. Objects are drawn whole at their exact place and
  angle. Parts layers keep linkages from touching what they pass over.
  Objects are still made of their cells: they heat,
  melt and burn, and a cell that melts or burns away leaves the object.
- **Gas pressure on objects**: a gas space an object closes off is sealed,
  and holds its own pressure from the gas in it and its temperature. Hot
  gas pushes, squeezed gas heats up and expanding gas cools (adiabatically,
  so the work done on an object is the heat the gas loses), gas let out
  through an opening port expands and cools, and air drawn back in through
  one is warmed by the atmosphere pushing it. The Engine scene is a
  two-stroke alcohol engine built from these: a fan blows fuel and air in
  through the ports, the flywheel's cam passes a contact near the top of
  the stroke, wired to the spark plug in the head, and the piston drives
  the crank through a rod on parts layer 1 (the flywheel is on layer 2).
  It starts and keeps running on its fuel, and coasts to a stop without it.
  (In the open air, gas an object shoves aside flows round it into the
  space it leaves, as real air does. An opened port evens a sealed space
  out with the air it opens onto at once, since real sound would do it in
  about a millisecond. No energy comes from nowhere: gas is evened out
  keeping its amount and its heat, and the open air's push on an object
  is paid for out of that air's heat.)

## Using it

Drawing works as in The Powder Toy. Left mouse draws the picked material,
right mouse erases (or draws the material you right-clicked in a list).
Shift+drag draws a line, Ctrl+drag a box, Ctrl+Shift+click flood fills,
and a line close to a multiple of 45° snaps to it (a nearly square box to a square); hold Alt to snap always.
Everything you place snaps to the middle of the cell under the mouse:
the brush, axles and motors, pistons' lines and wires (only dragging an
object takes hold of it at the exact point).
Middle click or Alt+click picks up the material under the mouse. Tab
switches the brush between circle, square and triangle (it sits on the cell under the mouse, and its outline follows the cells it covers); Ctrl+scroll or [ ]
resizes it (Shift+scroll: width only, Alt+scroll: height only). Ctrl+C or
Ctrl+X with nothing selected lets you drag a box to copy or cut; Ctrl+V
pastes (click to place, R turns, Shift+R and Ctrl+Shift+R mirror,
right-click cancels). S picks a region to move, turn, delete or make move.

The column on the right holds erase, heat, cool and mechanics, the
material categories (click one or press 1–7), and the layer tabs.

**Layers**: L (or the tabs) switches the layer you draw on. The world
layer has everything: air, heat, liquids. Parts layers 1–3 hold solids
only, fixed or moving, and nothing on one layer touches anything on
another, so a connecting rod on a parts layer can sweep over a flywheel,
a crankcase and a piston and only meet them at its axles. Axles join
moving objects across layers. Layers other than the one you're on are
dimmed while you edit a parts layer.

**Mechanics** (J) has four modes (Tab switches). **Move**: drag a solid to
pick it up and carry it (a fixed piece of one material starts moving),
scroll or R to turn it while held, right-click to fix it in place again;
works paused too. **Axle**: click to put an axle through what's there
(pinned to the world, or joining two objects, on any layers), click one
to take it out. **Motor**: the same, or click an axle to make it a motor;
scroll over a motor to set its speed. **Slide**: drag across an object the
way it should slide, and it becomes a piston on that line (the drag snaps
to 5°, and to 45° when close, or always with Alt). Click a piston to let
it turn freely again. M makes the piece under the mouse, or a selection,
move (Shift+M: a piston).

**Wires** (W, or the wire button) shows the virtual wires: lit while their
signal is on, with a ring when flipped. Drag from a sensor to a device (or
the other way) to link them. Click a wire to flip it, right-click a wire
to cut it (or right-click a sensor or device to cut all of its wires),
and click a switch to turn it on or off. A wire joins whole stretches: all
the connected cells of the sensor, and of the device. Copying or moving a
selection takes its wires along (a copy wired to something outside it is
wired to the same thing). The Signals scene
shows each kind.

The scroll wheel zooms the view in and out about the cursor, down to the
whole world and up to 40 px a cell; a middle-drag moves it, and Home shows
the whole world again. D measures: drag a line for its length (cells, and
mm or cm), angle and Δx/Δy, Ctrl+drag a box for its size and area (Shift:
15° steps; right-click clears). It starts fullscreen (F11 toggles it).
Moving objects are drawn between steps, so they move smoothly whatever
the frame rate.

Z opens a zoom window (click to lock it, then draw inside it). Everything
else is in the menu on **Esc**: world settings (gravity, edges,
atmosphere, ambient temperature; everything back to the ambient
temperature, or the gas everywhere back to normal pressure and still),
scenes, saves, drawing and display options, the key list, and Quit.

Saves go to `~/.local/share/forge-sim/saves`.

## Keys

| Key | | Key | |
|---|---|---|---|
| Esc | menu | Ctrl+Z / Ctrl+Y | undo / redo |
| 1–7 | material categories | Ctrl+C X V | copy, cut, paste |
| Shift+drag | line (snaps near 45°; Alt: always) | R | turn the selection / paste |
| Ctrl+drag | box (Alt: square) | Shift+R, Ctrl+Shift+R | mirror it |
| Ctrl+Shift+click | flood fill | S | select |
| Middle / Alt+click | pick up a material | Ctrl+S | save |
| Tab | circle, square, triangle brush | Delete | clear (or delete the selection) |
| Scroll, middle-drag | zoom, move the view | Home | whole world in view |
| Ctrl+scroll, [ ] | brush size (Alt+[ ]: by one) | G E A | gravity, edges, atmosphere |
| Shift / Alt+scroll | brush width / height | V | view: plain, heat, O₂, flow, pressure |
| D | measure (Ctrl: a box) | F11 | fullscreen |
| L, Shift+L | next / previous layer | U | °C or K |
| Space / F | pause / one step | O | paint over things |
| - = | slower / faster | F3 | frame rate |
| X H C | erase, heat, cool | Ctrl+Q | quit |
| M, Shift+M | make it move (piston) / fix it | J | mechanics (Tab: mode) |
| W | wires: link sensors to devices | | |
| Z | zoom window | Ctrl+A | select everything |

## Plan

1. Grid engine with heat, gas flow, burning, phases. *(done)*
2. Materials, alloys, oil, devices, drawing tools. *(done)*
3. Axles and solid bodies (engines). *(done)* Bellows and closed furnaces.
4. Chemistry and metallurgy: ore, smelting, bloomeries, carbon in iron,
   forging and quenching.
5. Glass and glassblowing; electricity.
