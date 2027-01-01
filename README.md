# Forge Sim

**A falling-sand sandbox with real heat.** Light a coal fire and watch it
breathe through its bed. Blow it with a fan and melt copper. Boil crude oil
into gasoline, pour lava on ice, set off thermite, or build a two-stroke
engine and a turbojet out of cells, then watch the heat, gas and pressure
move through them. Dissolve copper ore in acid and plate the copper out,
make ammonia at 50 atm, or crush an ore and smelt what's in it.

![A solid rocket motor firing in the heat view: the white-hot chamber, and the exhaust curling into a mushroom as it starts up](docs/long-rocket-heat.png)

Every cell is 5 mm of one of dozens of materials at its own temperature, or the
gas of the world's atmosphere. Heat flows at each material's real
conductivity and heat capacity. Fire needs oxygen and burns to its flame
temperature. The air is a compressible gas with its own pressure. Solids
can be made into moving, rigid objects joined by axles, pushed by hot gas.

## Download

Get the latest build from
[**Releases**](https://github.com/Plutonium239ohno/ForgeSim/releases/latest):
unpack it and run `ForgeSim` (`ForgeSim.exe` on Windows).

- **Windows**: if SmartScreen warns about an unknown app, click "More
  info", then "Run anyway".
- **macOS**: no download yet; [build it from source](#building-from-source).

It needs a GPU with Vulkan, Metal or DX12. It starts fullscreen (F11 toggles
it), and **Esc** opens the menu with the scenes and settings (**Ctrl+O**: the saves).

What's new in each version: the [update log](CHANGELOG.md).

## What it does

### Rocket engines

A chamber, a throat and a bell, drawn in cells. Light the propellant and the
hot gas chokes at the throat and leaves the bell faster than sound.

| | |
|---|---|
| ![A solid motor before lighting: propellant packed round a central bore](docs/long-rocket-cold.png) | ![The same motor burning: a white-hot chamber and an orange plume](docs/long-rocket.png) |
| **A solid motor**, propellant packed round a central bore... | **...and lit.** The plume spreads into a mushroom as it pushes the still air aside. |
| ![The motor in the flow view: colours are the direction the gas moves](docs/long-rocket-flow.png) | ![The motor in the pressure view, blotchy and striped in the plume](docs/long-rocket-pressure.png) |
| **The flow view**: the colour is the direction the gas is going, so the jet and the two vortices it rolls up stand out. | **The pressure view.** It's wonky: the chamber pressure is about right, but the supersonic plume comes out blotchy and striped. |

> **Why the pressure looks wrong.** The gas here is solved on the same
> grid as everything else, with a simple, cheap scheme built for draughts,
> chimneys and fans, so it can run alongside the heat, the chemistry and
> the moving parts. Shock waves, expansion fans and a properly choked
> throat need a real compressible-flow solver, which would cost far too
> much to run on every cell of a sandbox. That solver became its own
> project: **[Nozzle Lab](https://github.com/Plutonium239ohno/NozzleLab)**,
> which does nothing but rocket nozzles, properly.

| | |
|---|---|
| ![A small rocket engine at 0.05 atm firing, its plume breaking up](docs/rocket.png) | ![The same engine in the heat view, with a hot ring of exhaust around the jet](docs/rocket-heat.png) |
| **A small engine in thin air** (0.05 atm, the world's ambient pressure turned down). | **The heat view**: the white-hot chamber, and the jet's front swelling into a ring. |
| ![The heat view a moment later: the exhaust's front rolled into a vortex ring](docs/rocket-ring-1.png) | ![Later still: the vortex ring drifts off, away from the engine](docs/rocket-ring-3.png) |
| **The start-up vortex**: the jet's front rolls up into a ring... | **...that drifts away** as the engine settles into a steady jet. |
| ![The vortex ring in the heat view, halfway through drifting off](docs/rocket-ring-2.png) | ![The small engine in the flow view: the colour wheel of the gas's direction around the jet and its shock-like bands](docs/rocket-flow.png) |
| **Halfway**: the ring has let go of the jet. | **The flow view** of the start-up: the gas pushed aside on every side of the jet. |

### A turbojet

Fan stages squeeze the air into a combustor; the fuel burns, and the hot
gas leaves through the nozzle.

| | |
|---|---|
| ![A turbojet: intakes with fans, a combustor and a nozzle](docs/jet.png) | ![The turbojet in the heat view: the flame inside and the hot jet leaving](docs/jet-heat.png) |
| **The engine**: intake fans, a combustor lined with fuel jets, and the nozzle. | **The heat view**: cold intake air, the flame, and the exhaust. |
| ![The turbojet in the pressure view: low pressure at the intakes, high in the combustor](docs/jet-pressure.png) | ![The turbojet in the oxygen view: the oxygen is used up in the flame](docs/jet-oxygen.png) |
| **The pressure view**: the fans pull the pressure down at the intakes and pack the air into the combustor. | **The oxygen view**: bright where there's oxygen, dark where the flame has used it up. |

![The turbojet zoomed out in the flow view: the air it draws in from all round and the jet it throws out](docs/jet-flow.png)

**The flow view**, zoomed out: the air drawn in from all round the intakes and the jet thrown out behind.

### An alloy smelter: molten magnalium

Aluminium and magnesium melted together in a coke-fired furnace mix into
magnalium. A pump draws the molten alloy off into a mould.

| | | |
|---|---|---|
| ![The whole smelter: a tall chimney over the furnace, in the plain and heat views](docs/smelter-tall.png) | ![Molten magnalium at 751 °C, 87.5 % aluminium and 12.5 % magnesium, being pumped into a mould](docs/smelter-pour.png) | ![The smelter in the heat view: the furnace glowing, the chimney carrying the heat up](docs/smelter-heat.png) |
| **The whole furnace**, plain and in the heat view: the tall chimney's draught pulls air in through the bed. | **Molten magnalium** pumped out into the mould. Hover over anything to see what it is, how hot, and what an alloy is made of. | **The heat view**: hottest where the air comes in at the bottom. |

| | |
|---|---|
| ![Layer 1 shown: the crucible inside the furnace, with molten magnalium, over the coke on the world layer](docs/smelter-layer.png) | ![The chimney's gas: 855 °C and no oxygen left](docs/smelter-chimney.png) |
| **Parts layers.** The crucible sits on its own layer (L shows it), inside the burning coke on the world layer, and the heat passes between them. | **The chimney's gas** is 855 °C, with all its oxygen burned. |

### Liquids that flow

| | |
|---|---|
| ![Water pouring into a bowl, filling it, then sloshing back level after holes are cut into it](docs/water-bowl.gif) | ![Water poured into one arm of a U-tube runs round the bend and ends level in both arms](docs/u-tube.gif) |
| **Water** pours into a bowl and fills it; cut holes in it and it slops back level. | **A U-tube**: water poured into one arm runs round and stands level in both. |

![The new liquids in flasks: acetone, glycerol, honey, bromine, vegetable oil and motor oil](docs/flasks.png)

**The new liquids**, left to right: acetone, glycerol, honey, bromine, vegetable
oil and motor oil. Each has its own viscosity, which falls as it warms.

| | | |
|---|---|---|
| ![A thick, dark liquid poured from a spawner, piling into a heap](docs/tar-pour.png) | ![A thin liquid poured from a spawner, splashing and running flat](docs/acetone-pour.png) | ![The heap of tar beside the thin sheet of acetone](docs/tar-acetone.png) |
| **Tar** piles up as it pours... | **...acetone** splashes and runs flat... | **...side by side.** |

### Metallurgy

![All 36 named alloys from the Alloys list, as discs in rows of nine](docs/alloys.png)

**Every named alloy**, in the order of the Alloys list: from galinstan and
solder through bronze, brass and the golds to stainless steel, Inconel and
tungsten heavy alloy.

| | | | |
|---|---|---|---|
| ![A block of solid brass, 70 % copper and 30 % zinc, in a heated crucible at 486 °C](docs/brass-1.png) | ![The brass molten at 823 °C](docs/brass-2.png) | ![Zinc vapour at 905 °C rising off the melt](docs/brass-3.png) | ![Molten copper left in the crucible as the zinc fumes away](docs/brass-4.png) |
| **Brass** in a heated crucible... | **...melts...** | **...and its zinc boils off...** | **...leaving copper.** |

| | |
|---|---|
| ![A solid block of galinstan at −29 °C resting on an 85 °C water bath](docs/galinstan-cold.png) | ![The galinstan melting into the hot water, its drops sinking](docs/galinstan-melting.png) |
| **Galinstan** frozen at −29 °C, on a hot bath... | **...melts at once** (it's liquid above −19 °C) and sinks through the water. |

### An engine

A single-cylinder engine: fuel is pumped into the cylinder and lit,
and the burning charge drives the piston and turns the flywheel.

| | | |
|---|---|---|
| ![The engine: cylinder, piston, connecting rod, flywheel and a cooled fuel tank](docs/engine.png) | ![The charge just lit: 913 °C at 12.4 atm in the sealed cylinder](docs/engine-firing.png) | ![Later in the stroke: the charge has expanded to 601 °C and 2.0 atm](docs/engine-expanded.png) |
| **The engine**, a cooled fuel tank feeding it. | **Firing**: the charge is 913 °C at 12.4 atm, sealed in by the piston... | **...and expanded**: the piston has gone down and the gas is down to 601 °C and 2 atm. |
| ![The heat view while firing](docs/engine-heat.png) | ![The heat view after the power stroke](docs/engine-power-heat.png) | ![The exhaust leaving the cylinder in the heat view](docs/engine-exhaust-heat.png) |
| **The heat view**, firing: the hot charge in a thin layer over the piston. | **The power stroke**: the hot gas fills the cylinder as the piston goes down. | **The exhaust**: as the piston goes down it opens the port, and the pressure left in the chamber blows the hot gas out. |

### A still, with thermometers

![A still: crude oil boiling in a heated flask, its vapour condensing in a water-cooled pipe into gasoline in a dish; air thermometers read 201 °C at the flask and 22 °C at the dish](docs/still.png)

Crude oil boils in a heated flask; the vapour rises, condenses in a
water-cooled pipe, and drips into the dish as gasoline. The labels are air
thermometers: 201 °C at the flask, 22 °C at the dish.

### Fire and chemistry

| | |
|---|---|
| ![A stack of wood burning from the left: charred ends and a pile of glowing ash](docs/fire-wood.png) | ![Wood heated in a sealed brick box: without air it turns to charcoal](docs/charring.png) |
| **Fire spreads** along a woodpile, leaving charred ends and a heap of glowing ash. | **Charring**: wood heated in a sealed box, with no air, turns to charcoal instead of burning. |
| ![A heap of thermite burning white and orange on a brick](docs/thermite.png) | ![Lithium fizzing in water](docs/lithium-water.png) |
| **Thermite**, lit by a fuse, burns at about 2500 °C with no air and leaves molten iron. | **Lithium in water** fizzes, gives off hydrogen and heat, and burns at the surface. |

![The heat view: liquid nitrogen boiling off a pool of lava into a cold blanket of gas, dry ice in the left, propane burning on the right](docs/gases-heat.png)

**Gases**, in the heat view: liquid nitrogen poured on lava boils off into a
cold, heavy blanket that spills over the floor, dry ice sublimes on the left,
and liquid propane boils and burns on the right.

### Everything else

**Heat and fire**
- Conduction between cells at real conductivities, radiation across open
  space and vacuum, and radiation across the gaps in powders, so a glowing
  coal bed passes its heat on.
- Burning that needs oxygen, up to the flame temperature (about 1770 °C in
  air, far hotter in pure oxygen), leaving its real share of ash.
- Melting, boiling, freezing and condensing, with latent heat.

**Gas and pressure**
- Air, oxygen, nitrogen, argon, CO₂ or vacuum. Hot gas rises, chimneys draw,
  and air seeps through powders, so a fire breathes through its bed.
- The common gases mix into the air as concentrations, the way oxygen
  does: chlorine tints it yellow-green, nitrogen dioxide and bromine
  brown. They drift, spread and seep through powders, heavy ones sink
  and light ones rise, and they burn or react wherever they meet.
  Steam is humidity that condenses on cold surfaces. Moving or pasting
  a vessel takes the gas inside along. On a slow computer, switch the
  world to gases as particles (World tab): each gas is then cells of its
  own, as before 1.3.2, and the sim runs faster.
- A compressible gas: heat a closed vessel and its pressure climbs. A blast
  pushes outward; gas warms as it's squeezed and cools as it expands.
- Fans, pumps, valves and turbines; a refrigerant that boils at −26 °C and
  makes a working fridge.

**Materials and chemistry**
- 49 metals, from caesium and gallium to tungsten and osmium, each of
  which melts and boils. Molten metals mix into alloys that melt lower and
  conduct worse than their metals, and about 35 of them have names:
  bronze, brass, stainless steel, nichrome, Ti-6Al-4V, magnalium, sterling
  silver... The low-melting ones melt where they really do: Wood's metal
  at 70 °C, and galinstan and NaK stay liquid below freezing. They're in
  the palette too (Alloys, solid or molten), and picking one up from the
  world takes its exact make-up, so a mix of your own paints as well.
  Heated past one of its metals' boiling points, an alloy boils that metal
  off (zinc out of brass) and is left richer in the rest. The heat brush
  and heaters go to 8000 K, so even tungsten boils.
- Liquids flow as a (much simplified) FLIP fluid: each liquid cell carries
  a velocity, and every step a pressure is solved that keeps the liquid
  from being squeezed. So a dam break surges across the floor, a tank
  squirts harder from a low hole when it's full, a bubble comes up through
  the water, and water finds its level: a U-tube of any size ends up
  level in both arms.
- Liquids have a viscosity that depends on what they are and how hot:
  acetone and gasoline are thin, motor oil and glycerol thick, honey and
  tar gooey until warmed (and they level, and spread, that much slower).
  A molten metal is a sludge just above its melting point and runs freely
  when well above it.
- Lithium, sodium, potassium and calcium react with water, fizzing out
  hydrogen and heat (potassium hardest).
- **Acids and bases**: hydrochloric, sulfuric and nitric acid, aqua regia
  and lye (all under Liquids → Solution: pick H⁺ or Na⁺ and the anion),
  painted at any strength. Acid eats metals above hydrogen (zinc, iron, magnesium...
  not copper, silver or gold), fizzing hydrogen and leaving the metal's salt
  in solution, and gets hot doing it; lye eats aluminium and zinc. Each
  acid gives its own salt: hydrochloric a chloride, sulfuric a sulfate,
  nitric a nitrate (lye: sodium aluminate or zincate). Acid and lye
  neutralise, hot, into the sodium salt (hydrochloric acid gives salt
  water, sulfuric sodium sulfate). Acid fizzes carbon dioxide off
  limestone; strong sulfuric acid chars sugar and wood black, and gets hot
  diluted. (See Acids, bases and salts below for how they all work.)
- **Nitric acid** oxidises: it eats copper and silver too, giving off brown
  nitrogen dioxide. Strong, it leaves iron and aluminium alone (they
  passivate); dilute, it eats them. Mixed with hydrochloric acid it turns
  orange: aqua regia, which takes even gold and platinum. Poured onto
  glycerol it makes nitroglycerin and heat, so keep it cold.
- **Electrolysis**: an anode and a cathode (Devices) are the two ends of a
  supply (link a switch to turn them on and off). Anything that conducts
  and touches one carries its charge: metals, alloys, coke and charcoal,
  cell to cell and across layers where cells sit at the same place. So a
  copper wire on another layer can carry the cathode into a tank far away;
  a conductor touching both ends is a short and does nothing. Where the two
  dip into the same body of liquid that conducts, it splits: water gives hydrogen
  and oxygen; salt water gives chlorine and hydrogen and turns to lye round
  the cathode; a metal's salt plates its metal onto the cathode (copper out
  of copper sulfate, leaving sulfuric acid); molten salt gives sodium and
  chlorine; molten
  alumina gives aluminium and oxygen.
- **Wetting**: a liquid that reacts with a powder soaks into it, up to
  what the gaps between the grains hold, and reacts all through it, not
  just at the top (acid through a heap of limestone or iron filings).
- **Gases**: hydrogen and chlorine, lit, flash through the mixture to
  hydrogen chloride; chlorine burns sodium to salt and hot metals to their
  salts. Hydrogen chloride dissolves in water into hydrochloric acid, and
  meeting ammonia makes a white smoke of ammonium chloride.
- **Industrial gases** (use the pressure tool, P):
  - Nitrogen and hydrogen over hot iron, pumped above ~50 atm, make ammonia
    (four volumes of gas become two, so the pressure falls). Hot and below
    ~10 atm, ammonia breaks back down.
  - Ammonia rising through a hot platinum gauze in air burns to nitrogen
    dioxide, which dissolves in water as nitric acid.
  - Sulfur burns blue to sulfur dioxide, which turns water weakly acidic.
    Over hot platinum or vanadium with air (about 430–630 °C) it becomes
    trioxide, which water takes up as strong sulfuric acid.
- **Carbon monoxide**: carbon dioxide over hot carbon turns into it (twice
  the gas), and steam over hot carbon gives water gas (carbon monoxide and
  hydrogen). It burns blue, and it takes the oxygen from hot iron ore or
  copper oxide as it flows through, the way a blast furnace works. Slaked
  lime soaks up carbon dioxide and sets back to limestone.
- **Ores and smelting**: malachite (green copper ore) roasts to copper
  oxide; on hot charcoal or coke these give copper, cassiterite gives
  molten tin, and calamine gives zinc as vapour (zinc boils cooler than it
  is freed: catch it on something cold). Sand fluxed with lime or iron
  oxide melts into slag far below sand's own melting point, and the slag
  floats off the molten metal.
- **Ores** (their own tab): one Ore material, rock with a mineral through
  it. Pick the element (or several, for a mixed vein, or Random for a
  mystery rock), which of its minerals if you like, and the grade (how
  much of the rock is mineral). 58 minerals: native copper, gold, silver,
  platinum and bismuth; galena, sphalerite, cinnabar, covellite, acanthite,
  millerite, molybdenite, stibnite and other sulfides; hematite, magnetite,
  cassiterite, pyrolusite, rutile, eskolaite, tungstite; malachite,
  siderite, cerussite, smithsonite, magnesite; bauxite; halite, sylvite,
  gypsum, niter; native sulfur; diamond. Hover a cell to see what it is.
  - **Crush it** (the crush tool, K) to free the mineral: each ore cell
    becomes a cell of the mineral's grains or of gravel, as often as the
    grade says, so nothing is made or lost. The grains are heavier than
    the gravel. The crush tool turns any solid into its powder (metals
    with no powder of their own too) and, right-click, presses powders
    back to solid.
  - **Then extract it** with what's already here:
    - Sulfides roast in hot air (keep them hot, with air coming to them)
      to the oxide, giving off sulfur dioxide; cinnabar gives mercury
      vapour (condense it), acanthite silver. The oxide on hot charcoal
      gives the metal (lead, zinc as vapour, nickel...). The sulfur dioxide
      can go on to sulfuric acid.
    - Carbonates and oxides dissolve in acid into the metal's salt; plate
      it out by electrolysis or drop in iron or zinc for it.
    - Bauxite dissolves in lye (aluminate), leaving the gravel; a little
      acid brings the hydroxide back out, heat makes it alumina, and molten
      alumina electrolysis gives aluminium.
    - Native gold dissolves in aqua regia (zinc brings it back out), or
      melts out of the gravel.
    - Halite, sylvite and niter dissolve in water: boil the brine down.
    - Rutile holds its oxygen too tightly for charcoal, and eskolaite and
      pyrolusite need it white hot (~1200 °C): aluminium powder takes it
      (a thermite).
- **Lime**: limestone above ~830 °C gives off carbon dioxide and turns to
  quicklime, which slakes with water, hot enough to boil it.
- **Solutions**: salt, sugar and metal salts dissolve in water, up to
  what it holds at its temperature (sugar and copper sulfate far more hot).
  Brine is heavy and sinks under fresh water, and freezes colder; strong
  sugar water is a thick syrup. Boil a solution dry and the crystals are
  left; cool a hot strong one and crystals come out of it. (Solar salt is
  the heat-storage nitrate; table salt is Na⁺ Cl⁻ in Salt or oxide.)
- **Acids, bases and salts**: two buttons, Solution (Liquids) and Salt or
  oxide (Solids), each with an ion picker: click a cation, then the anion
  it's paired with (only the real pairs are offered). Acids, aqua regia,
  lye, salt water, copper sulfate, silver nitrate, iron(III) chloride,
  sodium carbonate, ammonium chloride, table salt, slaked lime, quicklime,
  any metal's oxide and over a hundred more, from two material slots.
  Middle click (or Alt+click) anything in the world to pick up exactly
  what it is, aqua regia included.
  - Every solution is two parts, a cation (H⁺, NH₄⁺ or a metal, iron,
    chromium and tin in either of their two states) and an anion (sulfate,
    chloride, nitrate, hydroxide, carbonate, nitrite, sulfite, aluminate,
    zincate, bromide, iodide, fluoride, cyanide, chromate, dichromate,
    permanganate, the nickel test dimethylglyoxime, and ammines). Acids are the H⁺ ones; lye is sodium with hydroxide. A cell
    remembers its pair and how much of it there is (equivalents per litre).
  - Two solutions meet and swap partners when one of the new pairs can't
    stay in solution. Water forms (neutralising, hot); a gas comes off
    (carbonic acid gives carbon dioxide, sulfurous sulfur dioxide, ammonium
    and a base ammonia); or a salt is past what water holds and drops out
    (silver chloride, lead sulfate, chalky calcium carbonate). Whatever
    doesn't drop out stays in the water, so nothing is made or lost: lye
    and copper sulfate give blue copper hydroxide, leaving sodium sulfate.
  - Each salt dissolves as far as it really does, cold and hot (handbook
    values). Saltpetre takes nearly eight times as much boiling as cold;
    lithium sulfate and slaked lime take less hot; silver chloride and
    lead sulfate hardly dissolve at all.
  - Iron eaten by hydrochloric acid goes in as pale green iron(II), and
    air turns it to brown iron(III). Iron(III) chloride etches copper. An
    iron nail in copper sulfate comes out coppered, charge for charge.
  - Heated, blue copper sulfate loses its water and goes white, pink cobalt
    chloride goes blue. Hotter, salts break down as they really do, giving
    off real amounts of gas: copper nitrate at 170 °C to the black oxide
    and brown fumes, saltpetre to potassium nitrite and oxygen, ammonium
    nitrate (bang) to gas, carbonates to the oxide and carbon dioxide,
    copper hydroxide to the oxide at 80 °C, silver salts to silver.
  - Chalk and copper ores in acid, and oxides, become the metal's salt;
    aluminium and zinc hydroxides dissolve in lye (aluminate, zincate).
  - Potassium or sodium nitrate crystals work as saltpetre in gunpowder.
- **More chemistry**: hydrofluoric acid etches glass and takes titanium,
  tantalum and niobium; concentrated sulfuric acid frees hydrogen chloride
  from salt; cyanide with air dissolves gold; chlorine frees bromine and
  iodine; dimethylglyoxime drops nickel out red and leaves cobalt; ammonia
  turns copper hydroxide deep blue; ammonium dichromate burns as a volcano.
  Volatile chlorides (titanium, silicon, zirconium, tantalum...) come from
  the metal, or its oxide with carbon, in hot chlorine, and distil apart;
  molten magnesium takes titanium tetrachloride back to titanium (Kroll).
  Nickel takes up carbon monoxide just warm and gives it back hot (Mond);
  osmium in hot air smokes off its tetroxide; molten lead in air burns
  away from silver and gold (cupellation).
- Crude oil boils off as gasoline, kerosene and diesel and leaves tar.
  Heavy oil cracks into lighter oil, coke and gas (propane, methane,
  hydrogen). The vapour fills its vessel and is too rich to burn there.
- Iron rusts in water and scales in hot air; rust on hot charcoal gives the
  iron back (a bloomery). Mix rust and aluminium powder and light it: a
  thermite, white hot without air (see Thermites below).
- Gunpowder, TNT and nitroglycerin: detonations shatter brittle solids and
  throw loose things. Sulfur, charcoal and solar salt (saltpetre) mixed and
  lit go off as gunpowder.

**Machines and signals**
- Select solids and press M: they become one rigid object that falls,
  slides, tips, floats and rests on things. Shift+M makes a piston.
- Axles pin objects to the world or to each other; motors drive them.
  Parts layers let a connecting rod sweep over a flywheel without touching
  it.
- Hot gas pushes on objects: a sealed space holds its own pressure, so a
  burning charge drives a piston.
- Sensors (contacts, switches, clocks, heat sensors) switch devices through
  virtual wires. A heat sensor and a heater make a thermostat.

## Scenes

Eleven built-in scenes (Esc → Scenes), besides an empty world, show what it can do:

| Scene | |
|---|---|
| Coal hearth | burning coal under a chimney: the draught pulls air in low |
| Smelting pot | copper in a crucible sunk in charcoal, air drawn in by the fire alone |
| Blown forge | the same pot with a fan blowing through the tuyere |
| Bronze | copper and tin in a heated crucible, mixing as they melt |
| Still | crude oil boiled; its vapour condenses in a cooled pipe |
| Ice and lava | lava poured over ice, water and stone |
| Charring | wood heated in a sealed box: without air it chars, not burns |
| Engine | a two-stroke alcohol engine |
| Signals | switches, clocks, heat sensors and contacts, wired up |
| Jet engine | a turbojet: fan stages, a methane combustor, a turbine and a nozzle |
| Forge inside | a crucible on a parts layer inside a blown charcoal forge |

## Playing

Drawing works as in The Powder Toy. The left button draws the picked
material and the right button erases. Shift-drag draws a line, Ctrl-drag a
box, Ctrl+Shift+click fills. Tab changes the brush's shape, and Ctrl+scroll
or [ ] its size. The scroll wheel zooms, a middle-drag pans, and V cycles
the views: plain, heat, oxygen, flow and pressure.

<details>
<summary><b>Everything about using it</b></summary>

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

The column on the right holds erase, heat, cool, pressure and mechanics, the
material categories (click one or press 1–7), and the layer tabs.

**Layers**: L (or the tabs) switches the layer you draw on. The world
layer has everything: air, heat, liquids. Parts layers 1–3 hold solids
only, fixed or moving, and nothing on one layer touches anything on
another, so a connecting rod on a parts layer can sweep over a flywheel,
a crankcase and a piston and only meet them at its axles. Axles join
moving objects across layers. Heat does pass between cells at the same
place on different layers, and so does electric charge (a wire on a parts
layer can carry an electrode's charge across the world). Layers other than the one you're on are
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

The saves have a window of their own (**Ctrl+O**, or Saves in the menu): a name to save under, and every save with a picture of it, its atmosphere and size, and how long ago it was made; Load (or a double click) loads one, Delete twice deletes it. **Ctrl+S** saves at once under the name in that window (with none, the date and time). Saves go to `~/.local/share/forge-sim/saves` (Windows: `%APPDATA%\forge-sim\saves`).

</details>

<details>
<summary><b>Keys</b></summary>

| Key | | Key | |
|---|---|---|---|
| Esc | menu | Ctrl+Z / Ctrl+Y | undo / redo |
| 1–7 | material categories | Ctrl+C X V | copy, cut, paste |
| Shift+drag | line (snaps near 45°; Alt: always) | R | turn the selection / paste |
| Ctrl+drag | box (Alt: square) | Shift+R, Ctrl+Shift+R | mirror it |
| Ctrl+Shift+click | flood fill | S | select |
| Middle / Alt+click | pick up a material | Ctrl+S, Ctrl+O | save, the saves |
| Tab | circle, square, triangle brush | Delete | clear (or delete the selection) |
| Scroll, middle-drag | zoom, move the view | Home | whole world in view |
| Ctrl+scroll, [ ] | brush size (Alt+[ ]: by one) | G E A | gravity, edges, atmosphere |
| Shift / Alt+scroll | brush width / height | V | view: plain, heat, O₂, flow, pressure |
| D | measure (Ctrl: a box) | F11 | fullscreen |
| L, Shift+L | next / previous layer | U | °C or K |
| Space / F | pause / one step | O | paint over things |
| - = | slower / faster | F3 | frame rate |
| X H C | erase, heat, cool | Ctrl+Q | quit |
| P | pressure: left pumps gas in, right takes it out | K | crush: left crushes to powder, right presses solid |
| M, Shift+M | make it move (piston) / fix it | J | mechanics (Tab: mode) |
| W | wires: link sensors to devices | | |
| Z | zoom window | Ctrl+A | select everything |

</details>

<details>
<summary><b>Everything it simulates, in detail</b></summary>

- **Heat conduction** between 5 mm cells at each material's real
  conductivity and heat capacity. In powders, heat also crosses the gaps
  as radiation (∝ T³), so a glowing coal bed passes heat on well.
- **The atmosphere**: air, oxygen, nitrogen, argon, CO₂ or vacuum. The gas
  flows: hot gas rises, chimneys draw, and air seeps through the gaps of
  powders (Darcy flow), so a fire breathes through its bed.
- **Gases in the air**: oxygen and 18 others (steam, CO₂, CO, hydrogen,
  methane, propane, ammonia, hydrogen chloride, chlorine, SO₂/SO₃, NO₂,
  helium, argon, alcohol, acetone, bromine, refrigerant) are shares of
  each cell's gas, carried by the flow, spread by diffusion and by the
  flow's eddies, and weighed by their molar mass, so CO₂ pools and helium
  rises. Fuel gases burn where the mixture is between its lean limit and
  enough oxygen (limits that fall as it's heated), and an
  ignition source or autoignition lights it. Steam condenses by its
  partial pressure. Metal and rock vapours, and oil vapours, stay as
  cells. In a vacuum, gases stay as cells too.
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
  lighter above ~450 °C, giving coke, and gasoline cracks into propane,
  methane and hydrogen above ~550 °C. A fuel gas won't burn where the air
  about it has too little oxygen left (under ~11 %, ~5 % for hydrogen),
  so a cracker full of its own vapour keeps its gases; hot vapour leaking
  out into fresh air catches.
- **Lithium** fizzes in water (hydrogen, heat); magnesium burns.
- **Powders** of every solid (gravel, snow, sawdust, metal powders...):
  they pour, and melt into the same liquid. Fine metal powders burn
  (iron to rust, aluminium to alumina, magnesium to magnesia: each to its
  own oxide). Magnesium and the alkali metals burn as vapour, leaving a
  white smoke of oxide.
- **Iron oxides**: iron rusts in water (fastest at the waterline) and grows
  scale when hot in air; rust and magnetite on hot charcoal or coke give
  the iron back (a bloomery).
- **Thermites**: a metal powder (or molten metal) touching the oxide of a
  metal that holds its oxygen less tightly takes it, once lit: rust and
  aluminium powder give molten iron and alumina at ~3000 °C, with no air.
  Any pair the chemistry allows works, with the heat of the difference:
  copper oxide and aluminium (hot enough to boil the copper), rust and
  magnesium. Amounts go by the mole: a cell of aluminium does about one and
  a half of rust, and what's left over dissolves into the iron.
- **Melting and freezing back**: oxides and ceramics melt into a melt that
  remembers what it was and freezes back to it (molten rust to rust; brick
  dust fuses into firebrick). Only stone melts into lava; ash fuses into
  slag.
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
  thrown, other charges set off), and fuse.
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

</details>

## Building from source

With [Rust](https://rustup.rs) installed:

```
git clone https://github.com/Plutonium239ohno/ForgeSim
cd ForgeSim
cargo run --release
```

On Linux, macroquad needs the X11, GL and ALSA development packages, e.g.
`sudo apt install libx11-dev libxi-dev libgl1-mesa-dev libasound2-dev`
(Fedora: `libX11-devel libXi-devel mesa-libGL-devel alsa-lib-devel`).
The physics is checked by `cargo test --release`.

Forge Sim uses [SimCore](https://github.com/Plutonium239ohno/SimCore), the
shared GPU and GUI code of [NuclearSim](https://github.com/Plutonium239ohno/NuclearSim).
Its sister project [Nozzle Lab](https://github.com/Plutonium239ohno/NozzleLab)
grew out of Forge Sim's compressible-flow experiments.

## License

[MIT](LICENSE)
