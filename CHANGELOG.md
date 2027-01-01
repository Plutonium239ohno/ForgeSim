# Update log

## Unreleased

**Fifteen new elements**
- Silicon, germanium, arsenic, selenium, tellurium, rhodium, ruthenium,
  osmium, hafnium, barium, strontium, caesium, lanthanum, cerium and
  neodymium, each with its properties, place in the reactivity series,
  oxide, salts and an ore (23 new minerals, also for palladium, iridium,
  zirconium, niobium, tantalum, vanadium, lithium and beryllium).
- Materials are stored as two bytes (room for 512); old saves load.
- Titanium, zirconium and hafnium are 4+ (titania is TiO₂), vanadium,
  niobium and tantalum 5+, molybdenum and tungsten 6+. The ion picker
  shows each salt's formula.
- Aqua regia no longer takes iridium (nor rhodium, ruthenium, osmium).
- Silicon from molten silica on carbon, arc-hot. Arsenic sublimes.
- Caesium explodes in water; barium and strontium bubble.

**New anions** (in the ion picker)
- Bromide, iodide, fluoride: silver bromide and iodide, lead iodide's
  golden rain, scarlet mercury iodide, fluorite. Chlorine sets bromine
  and iodine free from their salts; iodine sublimes to a violet vapour.
- Hydrofluoric acid etches glass and sand, and takes titanium,
  zirconium, hafnium, niobium and tantalum; tantalum's fluoride is far
  less soluble than niobium's (crystallise them apart).
- Concentrated sulfuric acid sets hydrogen chloride free from salt,
  hydrofluoric acid from fluorite, nitric acid from saltpetre.
- Cyanide with air dissolves gold, silver and copper; zinc brings the
  gold back. Acid on a cyanide gives hydrogen cyanide.
- Chromate (yellow) and dichromate (orange), turned into each other by
  acid and lye; lead, silver and barium chromates precipitate. Ammonium
  dichromate, lit, burns through to green chromium oxide (the volcano).
- Permanganate with hydrochloric acid gives chlorine; heated, oxygen.
- Dimethylglyoxime: nickel comes down red, palladium yellow; cobalt and
  the rest stay dissolved.
- Ammonia water dissolves copper (deep blue), nickel, cobalt, zinc,
  cadmium and silver hydroxides, and silver chloride; acid or boiling
  brings them back.

**Processes**
- Volatile chlorides (titanium, silicon, germanium, tin, vanadium,
  zirconium, hafnium, niobium, tantalum, molybdenum, tungsten...): from
  the hot metal, or its oxide with carbon, in chlorine. Distil them
  apart; water takes them back to the oxide and hydrochloric acid.
- Kroll and Hunter: molten magnesium or sodium takes the chlorine from
  the chloride, leaving the metal. Hydrogen, white hot, for silicon.
- Mond: nickel takes up carbon monoxide just warm as nickel carbonyl,
  which gives the nickel back, pure, when heated.
- Osmium heated in air gives off its tetroxide; selenium and arsenic burn
  to their oxides' vapours.
- Cupellation: molten lead in air burns to litharge, leaving silver and
  gold.
- Cerium(III) hydroxide yellows in air; rhodium dissolves only in hot
  concentrated sulfuric acid.

**Fixes**
- Alkali metals in water gave off a thousand times too much hydrogen.
- A salt giving off two gases could give off the first twice.
- The pressure tool pumps gas in at room temperature (the gas it pumped
  into a sealed box froze); air cells that went NaN heal.

## 1.3.2: The Chemistry Rework (2026-12-29)

**Gases as flows**
- The common gases (carbon dioxide, hydrogen, chlorine, ammonia, steam,
  nitrogen dioxide, sulfur dioxide and the rest, 18 of them) are now part
  of the air, as oxygen is: each cell holds a share of each. They tint
  the air, drift and spread, sink or rise by their weight, seep through
  powders, and burn or react wherever they meet.
- Fuel gases burn where the mixture is within its flammable limits,
  lit by a flame, a spark or their own heat; burning things give carbon
  dioxide, sulfur dioxide and steam into the air.
- Gases react with each other and with what they touch: dissolving in
  water and acids, the Haber, Ostwald and contact processes, water gas,
  ammonia and hydrogen chloride making smoke.
- Steam is humidity: it condenses on cold surfaces.
- Copying, cutting, moving and pasting take the gas in the selection
  along: a sealed flask keeps what's in it.
- **Gases as particles** (World tab): each gas as cells of its own, as
  before, for slower computers. Switching to particles clears the gases
  in the air (it asks first); switching to flows turns gas cells into
  gas in the air. Saved with each world.

**Chemistry**
- Solutions dissolve metals out of alloys: brass in hydrochloric acid
  loses its zinc and leaves copper, nitric acid takes both, copper
  sulfate trades zinc for copper.

**Speed**
- Gases as flows cost 10 to 20 % more than particles; the work is done
  only where there are gases.

## 1.3.1 (2026-12-29)

Fixes to the saves window:
- Typing a name for a save works (the box ignored the keyboard).
- Delete deletes on the second click (it often just asked "Sure?" again).
- A double click on a save loads it more reliably.

## 1.3.0: The Chemistry Update (2026-12-28)

**Acids, bases and salts**
- Hydrochloric, sulfuric and nitric acid, aqua regia and lye, painted at any
  strength. Acids eat the metals above hydrogen, fizzing hydrogen and
  leaving the metal's salt in solution; lye eats aluminium and zinc; acid
  and lye neutralise, hot.
- Every solution is a cation and an anion, with an amount (equivalents per
  litre). Two buttons with an ion picker, Solution and Salt or oxide, make
  over a hundred acids, bases, salts and oxides from two material slots.
  Middle-click anything to pick up exactly what it is.
- 53 real salts with handbook solubilities, cold and hot. Solutions swap
  partners when a new pair can't stay dissolved: a precipitate drops out,
  a gas comes off, or water forms.
- Salts remember their acid: copper and nitric acid give copper nitrate,
  never copper sulfate.
- Iron(II) and iron(III), chromium and tin in both states; air turns
  iron(II) brown, iron(III) chloride etches copper, an iron nail in copper
  sulfate comes out coppered.
- Heated salts lose their water (blue copper sulfate goes white) and break
  down as they really do, giving off real amounts of gas.
- Nitric acid eats copper and silver with brown fumes, passivates iron and
  aluminium when strong, and makes nitroglycerin with glycerol.

**Liquids that wet powders**
- A liquid that reacts with a powder soaks into it, up to what the gaps
  between the grains hold, and reacts all through it, not just at the top.

**Electrolysis**
- An anode and a cathode split water, brine (chlorine, hydrogen and lye),
  metal salts (plating the metal), molten salt and molten alumina.
- Metals, alloys, coke and charcoal carry the charge, across layers too.

**Gases and industrial chemistry**
- Chlorine, hydrogen chloride, ammonia, carbon monoxide, sulfur dioxide and
  trioxide, nitrogen dioxide.
- The Haber process (nitrogen and hydrogen over hot iron above ~50 atm),
  the Ostwald process (ammonia over hot platinum), the contact process
  (sulfur dioxide over hot platinum or vanadium), water gas, carbon
  monoxide reducing hot ores, lime soaking up carbon dioxide.
- A pressure tool (P): left pumps gas in, right takes it out.
- Reactions draw on the air in the gaps of powders, not only open air.

**Ores**
- An Ores tab: one Ore material with 35 minerals (native metals, sulfides,
  oxides, carbonates, bauxite, halite, niter, sulfur, diamond), mixed veins
  or a random rock, at any grade.
- A crush tool (K): crushes solids to powder, freeing an ore's mineral
  grains from the gravel; right-click presses powders back to solid.
- Sulfides roast in hot air to the oxide and sulfur dioxide; ores smelt on
  hot charcoal; slag floats off the molten metal.

**Conservation**
- Melts freeze back into what they were; thermite is a reaction between
  oxide and metal powder by the mole; reactions conserve what goes into
  them.

**Oil**
- Cracking reworked: cracked gas is too rich to burn where it's made, and
  vapour pressure no longer compounds.

Saves from earlier versions still open.

## 1.2.0: The Metallurgy update (2026-12-26)

**Metals and alloys**
- 34 metals (20 new: sodium, potassium, calcium, chromium, cobalt,
  platinum, iridium, gallium, indium...), each melting and boiling.
- An Alloys list in the picker: 36 named alloys (bronze, brass, solder,
  stainless steel, Inconel, galinstan...), solid or molten. Middle-click an
  alloy to paint with its exact make-up.
- Low-melting alloys melt where they really do: galinstan and NaK are
  liquid below freezing, Wood's metal melts at 70 °C.
- A molten alloy boils its metals off one by one: hot brass loses its zinc
  and leaves copper.
- Heat goes to 8000 K, so even tungsten boils.
- Sodium, potassium and calcium react with water.

**Liquids**
- Rewritten as a (simplified) FLIP fluid: liquids carry momentum and
  pressure. Dam breaks surge, bubbles rise, and U-tubes level at any size.
- Viscosity by liquid and temperature: acetone runs, honey and tar creep
  until warmed, molten metals are sludgy just above melting.
- New liquids: acetone, glycerol, honey, vegetable oil, motor oil, bromine.

**Fixes**
- U-tubes painted while paused, or wide ones, never levelled.
- Hot brass could run away, its copper shooting past 2000 K.

## 1.1.0 (2026-12-26)

- More metals and liquids; viscosity by liquid and temperature; water that
  finds its level.
- Liquids as a simplified FLIP fluid.
- Alloys in the palette, and alloys boiling off their metals one by one.

## 1.0.1 (2026-12-25)

- Saves in a window of their own (Ctrl+O).
- The menu's scenes scroll instead of running off its bottom.
- The port's layer slider sits inside the devices list.
- New README screenshots.

## 1.0.0 (2026-12-25)

- First release.
