# Heat

What each part dissipates, how warm that makes it, and the heatsink it needs. `daudio heat` says it, the `heat_show` tool says the same, and the schematic pane lays it over the drawing (**Heat**, or `H`).

The code is `crates/core/src/heat.rs` (the arithmetic, with no I/O) and `crates/server/src/heat.rs` (the one writer of `heat.json`). It runs nothing itself.

## Where the watts come from

From runs, and never from a figure typed in.

- **At rest**: the dissipation of every part in the `op` analysis.
- **Under signal**, once a signal is said: the `dissipation` analysis ([analyses](analyses.md)), which puts a sine at the input at several shares of its amplitude and takes, for each part, the mean of its power over the whole cycles of the second half of each run. The most of them is kept, with the share it was found at.

The signal is a sine whose amplitude is the input's peak voltage at full power. The shares tried are 1, 0.8, 0.64, 0.5 and 0.35 of it unless others are given: a class AB output stage is warmest where its output is 2/π (0.64) of the rails, not at full power, and warmer there than at rest. What a device has to get rid of is the more of the two.

A steady sine at the worst level is more than music asks. That is the margin, and it is said with the answer.

## Where the temperatures come from

From the record of the part chosen for the component (`daudio circuit set REF part ID`), by these parameters ([parts](parts.md)):

| Parameter | What it is |
| --- | --- |
| `tj_max` | the hottest the junction may be, in °C |
| `rth_jc` | from the junction to the case, in K/W |
| `rth_ja` | from the junction to the air with no heatsink, in K/W |
| `power` | the most it may dissipate, for a part with nothing finer on record |
| `temp_max`, `derate_above` | the air's temperature at which that power has fallen to nothing, and the one it starts falling from, in a line |
| `rth_sa` | a heatsink's resistance to still air, in K/W |

It is a chain of resistances, as a datasheet reckons it:

```text
junction --rth_jc-- case --interface-- sink --rth_sa-- air
junction --rth_ja-- air                 (with no heatsink)
```

- **In free air**: the junction is at the air's temperature plus the power times `rth_ja`.
- **On a heatsink**: the sink is at the air's temperature plus its K/W times all the power put into it by every device on it; a device's case is above that by its own power times the interface, and its junction above its case by its power times `rth_jc`.
- **With only a `power` rating** (a resistor): the power is held against the rating, and against less in air warmer than `derate_above`.

The air is at 25 °C unless said. From a case to its sink is 0.5 K/W unless said: an insulating washer with compound.

## What is said of each device

| State | When |
| --- | --- |
| `fine` | its junction is more than 25 K under its limit; or it dissipates no more than half of what it may |
| `warm` | its junction is within 25 K of its limit; or it holds what it dissipates with less than twice in hand |
| `over` | its junction is above its limit; or it dissipates more than it may |
| `unknown` | no part is chosen for it, or the part's record does not state what is needed |

What no record states is not guessed. A device that is `unknown` is listed with its watts and the reason from a tenth of a watt up, or whenever it is on a heatsink.

A device in free air that is `warm` or `over` is told the most K/W a heatsink for it alone may have, and the catalogue's heatsinks that would do, the smallest first.

## Heatsinks

A heatsink is named, with the devices on it. It is one of the catalogue's (a part of kind `heatsink`, with its `rth_sa`), or has its K/W said, or neither yet. Either way it is told the most K/W it may have for every junction on it to stay 25 K under its limit:

```text
for each device:  (tj_max - 25 - air - its power x (interface + rth_jc)) / all the power
the least of these
```

and it is `over` when it has more. With none said, the catalogue's heatsinks that would do are named.

The heatsinks that come with the app are classes (`HS-0.6`: any heatsink of 0.6 K/W or less), not one maker's. A maker's figure is for still air with the fins upright.

## How good it is

Good to some ten kelvin, and it says so: every answer comes with what it rests on. The parts alone are each in the room's air; where the project has a board or an enclosure, the next section says where the heat goes from there.

## On the board and in the box

With a `board.json` or an `enclosure.json` in the project, `daudio heat` goes on after the parts: `thermal::derive` (`crates/core/src/thermal.rs`) makes a network of the parts, the copper about them, the heatsinks, the air inside, the walls and the room, with a thermal resistance between each two that touch, and solves it for the steady state and for warming up. It is a handful of resistances that can be worked by hand, not a field: each surface is at one temperature and so is the air inside.

Where each part's heat goes:

| It is | Its heat goes |
| --- | --- |
| on a heatsink | through the washer and its `rth_jc` into the sink, and from the sink into the air inside, or the room's when the sink is `outside` |
| fixed to a wall (`fix`) | through the washer and its `rth_jc` into the wall, spreading from a patch of 10 mm radius through the wall's thickness: `ln(ro / ri) / (2 pi k t)`. A wall that carries heat badly is no heatsink, and the answer shows it |
| a tube through a panel | to the room, a fifth of it to the chassis it stands on; it gets no temperature |
| anything else | into the air about it through its `rth_ja` or its derated `power`, and beside that into the copper of its nets |
| dissipating under 10 mW, or with no figure on record | into the air with the rest; with no figure it has no temperature, and says so |

The figures the network takes, each a round one and said with the answer:

| Figure | What it is |
| --- | --- |
| 5 W/m²K | what still air takes from an outside surface; radiation is added, `4 e sigma T³`, with the material's emissivity for the box's finish |
| 5 W/m²K | what the air inside gives the walls |
| 10 W/m²K | what a board's copper loses from a face |
| 100 W/m²K | what a vent carries, over half its open area: half the vents are inlets |
| 10 mm | how far from a part its copper is counted: tracks and pours of its nets on the faces it is soldered to, a face a via of the net joins as well. Two parts that reach the same copper share it |
| a fifth | of a tube's heat reaches the chassis |
| 55 °C, 70 °C | the hottest a surface is to be where it is touched: metal, and what does not conduct. Near the thresholds for a touch of ten seconds, written from memory; a product is held to its own standard |

The walls' conduction, their weight and how they radiate come from the material's record (`thermal_conductivity`, `density`, `specific_heat`, `emissivity_bare`, `emissivity_painted`, `emissivity_anodised`: [enclosures](enclosures.md)). What a record does not state is left out and said: no emissivity, no radiation counted; no `specific_heat`, no warming time. A box of no material gets no answer, and the parts are taken to stand in the room's air.

What is said:

| Line | What it is |
| --- | --- |
| `in the box (AL-DIECAST, powder): 2.00 W of 2.00 W ...` | how much of what the circuit dissipates ends up inside the box or in its walls |
| `the air inside is at 44 °C` | which every part in it stands in: each is held to its limit from there |
| `fine` / `warm` / `over` `the outside is at 31 °C` | against the touch limit: `warm` within 10 K of it, `over` above it |
| `it has nine tenths of that rise after about 17 minutes` | warming up from cold, the walls' and the air's heat capacity against the same resistances |
| a line for each part | where its heat goes and its temperature there, with its state as above |

Only what the circuit's parts dissipate is counted: a mains transformer or a regulator that is not in the schematic warms the box too, and that is said. `daudio heat` ends with 1 when a part or the outside is `over`.

`daudio board render --overlay heat` lays where the board is warm over its picture: a spot on each part with a temperature, larger the more it rises over the room, in its state's colour, drawn by `board::scene::heat`. `daudio enclosure render --overlay heat` does the same for the box: each panel in the state's colour of the outside, with that temperature, and the air inside in words, drawn by `enclosure::scene::heat`. The pane shows both with **Heat**, in whichever view it is ([views](views.md)).

## What a project keeps

`heat.json`, written only by the backend's `heat.rs`, all of a list of changes or none, and nothing when nothing changed:

```json
{
  "format": 1,
  "ambient": 40.0,
  "signal": { "kind": "sine", "frequency": "1kHz", "amplitude": "3.5" },
  "levels": [1.0, 0.64, 0.4],
  "sinks": [
    { "name": "main", "devices": ["Q28", "Q29"], "part": "HS-0.6", "outside": true },
    { "name": "drivers", "devices": ["Q24", "Q25"], "rth": 12.0, "interface": 1.0 }
  ],
  "fixed": ["U3"]
}
```

Nothing in it can be had from a run. A change is one of:

| Change | What it does |
| --- | --- |
| `{"op": "ambient", "celsius": 40}` | the air's temperature; without `celsius`, the usual 25 |
| `{"op": "signal", "signal": {...}, "levels": [...]}` | the sine to find dissipation under; without `signal`, at rest only |
| `{"op": "sink", "name": "main", "devices": [...], "part": "HS-0.6"}` | a heatsink with these devices on it, new or in place of the one of its name; `rth` in place of `part`; `interface` if not 0.5; `"outside": true` when it stands outside the enclosure, in the room's air. A device comes off any other heatsink and off the wall |
| `{"op": "unsink", "name": "main"}` | takes a heatsink away |
| `{"op": "fix", "devices": [...]}` | fixes devices to a wall of the enclosure, which is then their heatsink. A device comes off any heatsink |
| `{"op": "unfix", "devices": [...]}` | takes them off the wall |

A change is refused only where it cannot be: a device the circuit has not, a part that is no heatsink, a temperature no air has.

## Commands

```sh
daudio heat                                   # run, and say each device's heat
daudio heat show --at-rest                    # the circuit at rest only
daudio heat show --try '{"op": "sink", "name": "main", "devices": ["Q28"], "rth": 1.2}'
daudio heat ambient 40
daudio heat signal 3.5 --frequency 1kHz --levels 1,0.64,0.4
daudio heat signal --none
daudio heat sink main Q28 Q29 --part HS-0.6 --outside
daudio heat sink drivers Q24 Q25 --rth 12 --interface 1
daudio heat unsink drivers
daudio heat fix U3                            # the wall is its heatsink
daudio heat unfix U3
daudio board render --overlay heat --png warm.png      # where the board is warm
daudio enclosure render --overlay heat --png box.png   # and how warm the box is
```

`--try` makes a change for that answer only and keeps nothing: it is how to see what a heatsink, a warmer room or another signal would do before deciding. `daudio heat` ends with 1 when something is `over`.

## On the schematic

With a run at rest in the backend, each device that dissipates has a frame about its symbol in its state's colour, and beside it its watts, its junction's temperature where that is known, and its state in a word where that is not `fine`; its whole sentence is under the pointer. They are drawn by `scene::heat` and shown with **Heat**. A `dissipation` run on the same circuit adds what was found under signal.

## In the bill of materials

Each line shows what its parts dissipate at rest against the chosen part's rating, with how many times over it is rated, and is marked `under_rated`, `little_margin`, or `no_rating` where the record states no power to hold it to ([bom](bom.md)). The bill looks at rest only; under signal is here.
