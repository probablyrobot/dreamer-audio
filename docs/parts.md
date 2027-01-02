# The parts catalogue

A part is something that can be bought: a maker's number (`TL072`, `BC549C`), or a class that many makers have (`R-MF-0.25W-1`, a quarter-watt 1% metal film resistor). The catalogue says of each what a designer needs to choose one: what it withstands, how it is packaged, where its datasheet is, and which SPICE model simulates it.

A part is not a model (`docs/models.md`). A model says how a device behaves in a simulation, and most parts share a generic one of their class. A part's record says what it is rated for, which no model does.

## A record

| Field | What it is |
| --- | --- |
| `id` | What it is called here: the part number where that is enough. Letters, digits, `_`, `-`, `.` and `+`, at most 64. Ids that differ only by case are the same id. |
| `kind` | The kind of component, as a circuit writes it: `resistor`, `capacitor_polarized`, `npn`, `opamp` (`daudio circuit kinds`). Or one of three kinds no circuit has: `speaker`, which an output's speaker load names as its `part`; `heatsink`, chosen for devices in what a project keeps about [heat](heat.md), and `material`, what an [enclosure](enclosures.md) is made of. |
| `manufacturer` | Who makes it; `any` for a class. |
| `number` | The maker's number, as one orders it. |
| `params` | What matters for its kind, by name; see below. |
| `datasheet` | The address of its datasheet: `http://` or `https://`. |
| `model` | The SPICE model that simulates it. It must be in the model library. |
| `notes` | What else is worth knowing, in a line. |
| `alternates` | The ids of parts that can stand in for it. It is theirs too: a pair is kept once and read from both sides. |
| `source` | Where the record came from. `added by hand` if nothing is said. |
| `added` | The day the backend added it. |

## Parameters

A value is text, written as on a schematic: `400`, `625m`, `10M`, `1%`. These names have a meaning, and a value under one of them must read as its measure:

| Name | Measure | What it is |
| --- | --- | --- |
| `voltage` | volts | the most voltage it is rated for: a capacitor's working voltage, a resistor's limit, a transistor's collector to emitter or drain to source, a diode's in reverse |
| `power` | watts | the most power it may dissipate |
| `current` | amperes | the most current it carries |
| `tolerance` | percent | how far from its value it may be |
| `value_min`, `value_max` | the unit of its kind | the least and greatest value it is made in: ohms for a resistor or a potentiometer, farads for a capacitor, henries for an inductor |
| `series` | words | the series its values come from: E12, E24, E96 |
| `dielectric` | words | what a capacitor is made of |
| `package` | words | its case |
| `pinout` | words | its pins from left to right, flat side or label facing: EBC, CBE, DSG |
| `taper` | words | a potentiometer's: A logarithmic, B linear, C reverse logarithmic |
| `gain_min`, `gain_max` | number | the current gain (hFE) of its class |
| `gain_at` | current | the collector current its sheet states that gain at. Simulated: a run gives the transistor the middle of its range there (`docs/models.md`) |
| `idss_min`, `idss_max` | amperes | a JFET's drain current with the gate at the source |
| `vgs_off_min`, `vgs_off_max` | volts | the gate voltage that cuts a JFET off |
| `zener_voltage` | volts | what a zener holds |
| `channels` | number | how many amplifiers or sections are in one case |
| `supply_max` | volts | the most voltage between an op-amp's supply pins |
| `gbw` | hertz | the gain-bandwidth product |
| `slew` | number | the slew rate, in volts a microsecond |
| `aol` | number | an op-amp's gain with no feedback, at rest, in decibels |
| `swing` | volts | how far short of each supply an op-amp's output stops |
| `ib` | amperes | the current each input of an op-amp takes |
| `ib_direction` | `in` or `out` | which way that current flows: into the inputs (an NPN input stage) or out of them (a PNP one). Simulated; with none it is run flowing in, and the run says that is assumed |
| `rin` | ohms | the resistance between an op-amp's inputs |
| `cin` | farads | the capacitance between an op-amp's inputs |
| `rout` | ohms | the resistance of an op-amp's output, with no feedback |
| `tj_max` | number | the hottest its junction may be, in degrees Celsius |
| `rth_jc`, `rth_ja` | number | the thermal resistance from its junction to its case, and to the air with no heatsink, in kelvin a watt |
| `rth_sa` | number | a heatsink's thermal resistance to still air, in kelvin a watt |
| `temp_max`, `derate_above` | number | the air's temperature at which it may dissipate nothing, and the one above which it may dissipate less than its `power`, falling in a line between them, in degrees Celsius |
| `density` | number | a material's mass for its volume, in kilograms a cubic metre |
| `thermal_conductivity` | number | how well a material carries heat, in watts a metre and kelvin |
| `specific_heat` | number | the heat a kilogram of a material takes to warm by a kelvin, in joules |
| `emissivity_bare`, `emissivity_painted`, `emissivity_anodised` | number | how much of a black body's heat a material's surface radiates, from 0 to 1: bare, with paint, powder coat or varnish on it, and anodised |
| `conducts` | text | whether a material conducts electricity, and so screens what is inside it: `yes` or `no` |
| `cost_per_kg`, `cost_currency` | text | what a kilogram of a material costs, as money is written (`4.20`), and its currency (`EUR`) |
| `mu` | number | a triode's amplification factor |
| `taper_mid` | percent | the share of a potentiometer's track between pin 1 and the wiper at half its rotation, as its sheet states it. Simulated (`docs/circuit-file.md`) |
| `taper_mid_min`, `taper_mid_max` | percent | the least and the greatest that share may be, by its sheet. A spread draws it between them, and their middle is simulated where `taper_mid` is not stated |
| `end_resistance` | ohms | what is left between a potentiometer's wiper and an end of its track when it is turned all the way there. Simulated |
| `primary_inductance` | henries | a transformer's primary's inductance. Simulated |
| `primary_dcr`, `secondary_dcr` | ohms | the resistance of a transformer's whole primary and whole secondary winding to a direct current. Simulated |
| `leakage_inductance` | henries | what a transformer's primary measures with its secondary shorted. Simulated, as the coupling between the sides |
| `re`, `le` | ohms, henries | a loudspeaker's voice coil's resistance to a direct current and its inductance (Re, Le). Simulated |
| `fs` | hertz | where a loudspeaker's cone resonates in free air. Simulated |
| `qms`, `qes` | number | a loudspeaker's mechanical and electrical Q at that resonance. Simulated: `qms` is how sharp the resonance is, and `re` times `qms` over `qes` how far the impedance rises there |
| `esr` | ohms | a capacitor's equivalent series resistance, as its sheet states it. Simulated, in series with the capacitor (below) |
| `leakage` | amperes | the current a capacitor leaks at its rated `voltage`. Simulated, as the resistance the two make, across the capacitor |
| `insulation` | ohms | a capacitor's insulation resistance. Simulated, across the capacitor, and taken before `leakage` where a record has both |
| `dcr` | ohms | the resistance of an inductor's winding. Simulated, in series with the inductor |
| `confirmed`, `confirmed_on` | text | the page of its maker or of a seller its number was confirmed on, and the day that page was read; written by `daudio parts confirm` ([buying.md](buying.md)) |
| `lifecycle` | text | whether it is still made, as a page said: `active`, `nrnd` (not recommended for new designs), `last_buy` or `obsolete` |

### What a part's record puts in the circuit

A capacitor and an inductor are their value and nothing else, unless the part chosen for the component states more. Four parameters are simulated, by ngspice and by live play alike, since both are given the same netlist (`crates/core/src/netlist.rs`):

```sh
daudio parts add CE-47U-25V --kind capacitor_polarized --param esr=1.2 --param voltage=25 --param leakage=5u --source 'its datasheet, page 3'
daudio circuit set C5 part CE-47U-25V
daudio sim netlist        # C5 is now three lines
```

```
R_C5_esr c5_esr 0 1.2e0
C5 vcc c5_esr 4.7e-5
R_C5_leak vcc 0 5e6
```

- `esr` and `dcr` are a resistor in series, on a node of its own inside the part. `leakage` with `voltage`, or `insulation`, is a resistor across the whole.
- A potentiometer's `taper_mid`, `taper_mid_min`, `taper_mid_max` and `end_resistance` are simulated the same way: `docs/circuit-file.md` says how. Its `taper` (A, B, C) is a word for whoever buys it and changes nothing that is run; the taper that is run is the one in the component's value.
- A transformer's `primary_inductance`, `primary_dcr`, `secondary_dcr` and `leakage_inductance` are what its value would write as `40H`, `rp=`, `rs=` and `k=` (`docs/circuit-file.md`): each is taken from the value where the value says it, then from the record, and is ours where neither says. The leakage becomes the coupling that gives it with the primary inductance that is run, the square root of one less their ratio; a leakage that is not under that inductance is left out. The coupling between the halves of a centre-tapped winding (`kh=`) is the value's or ours.
- A tube's record keeps the operating point its sheet states its figures at (`point_plate`, `point_grid`, and `point_screen` for a pentode; `point_grid_min` and `point_grid_max` in place of `point_grid` where the sheet states the grid's voltage from and to, as one does for a power tube graded to its current) and the figures there (`plate_current`, `gm` in mA/V, `mu`, `plate_resistance`, `screen_current`). Nothing of a run uses them: they are what a model of the tube is held against (`daudio models verify`, `docs/models.md`), at that point and at no other.
- A transformer's core saturates where somebody says it does (`docs/live.md`, "A core that saturates"). Its value's `sat=` goes first, then its record's `saturation_flux`: the flux the whole primary links, in volt-seconds, at which the core takes twice the current its inductance says, as measured or read from its maker's curve. Sheets seldom state it. What they state is a rating, a power at a lowest frequency (`rated_power`, `rated_frequency`: 15 W at 30 Hz), and a record with only that has the knee put at 1.5 times the flux of that rating into the primary's impedance. The 1.5 is ours and not the part's, and the run's note says so with the rating it was worked from. A record with neither leaves the core as it was, one that never saturates, and `daudio parts missing` lists it.
- A loudspeaker is a record of the kind `speaker`, and an output's speaker load names it: `"load": {"kind": "speaker", "resistance": "8", "part": "ID"}`, `daudio circuit add-port out output NET --load speaker --resistance 8 --part ID`. Its `re` is the voice coil's resistance, its `le` the coil's inductance, its `fs` and `qms` where the cone resonates and how sharply, and `re` times `qms` over `qes` what the resonance adds at its peak. What the load says of itself (`inductance`, `resonance`, `q`) goes first, and what neither says is the usual speaker of that impedance. These are the figures of the driver in free air: a cabinet moves the resonance and changes its Q, and a load that is a driver in its cabinet says its own `resonance` and `q`. A load that names a part the catalogue has no such record of is run as the usual speaker, and the run says so.
- **Only what a record states.** Nothing is assumed from a capacitor's dielectric, its size or its kind: a part that states no `esr` is simulated with none, and no part that comes with the app states any of the four, since a figure here has to come from a sheet somebody read. A component with no part chosen is its value.
- A run says which components it did this for, with the figures and the parts they came from. What the resistance dissipates is counted as the part's, in `op` and in the heat (`docs/heat.md`): a filter capacitor's ripple current warms it through its ESR.
- **A resistance is one number here.** An electrolytic's ESR falls with frequency and with warmth, by a factor of several between 100 Hz and 100 kHz and between a cold room and a warm box; a sheet states it at one or two frequencies and at 20 degrees. Say the figure for the frequency that matters to the circuit (100 or 120 Hz for a supply's filter, the higher one for decoupling), and the record's `notes` are the place to say which it is. Leakage is stated as a limit after minutes at the rated voltage, and a real part leaks less and settles for hours: the resistor it makes is a worst case and is the same at every voltage, which a real leak is not.
- Not simulated, whatever a record says: a capacitor's series inductance, its dielectric absorption, the change of a ceramic's capacitance with the voltage across it, an inductor's saturation (a transformer's is, where it is stated) and the capacitance between its turns, and anything of a resistor but its resistance.

A part may have others (`colour`, `lead_spacing`); they are words, or numbers if they read as plain ones. A parameter's name is small letters, digits and `_`. Where there is a `_min` and its `_max`, the first is not above the second.

A parameter that the source does not give is left out. Nothing is guessed.

### Whose a figure is

A record's `datasheet` and `source` are the whole record's. Beside them, each parameter may say whose its own value is (`from`, by the parameter's name):

| | |
| --- | --- |
| `whose` | `sheet` (read on the maker's datasheet), `measured` (on the part in hand), `model` (read from a model) or `typed` (nothing to show for it) |
| `day` | the day it was read or measured, `2027-01-02`; today's where none is given |
| `address` | where it was read, when that is not the record's `datasheet` |
| `at` | the conditions it holds under, in words: `100 µA, 5 V` |
| `point` | `typical`, `least` or `most`, where that is known |

```
$ daudio parts edit 2N5088 --param gain_min=300 --param gain_max=900 --whose sheet --at "100 µA, 5 V"
$ daudio parts edit 2N5088 --whose measured --whose-of idss_min      # of a value that is there, unchanged
$ daudio parts edit 2N5088 --no-whose gain_min
$ daudio parts show 2N5088
  gain_min: 300 (its sheet's, least, at 100 µA, read 2027-01-02)
```

- `--whose` (with `--at`, `--day`, `--address`, `--point`) is said of every `--param` of the same command, and on `edit` of each `--whose-of NAME` besides. The tool `parts_edit` takes `from`, an entry for each name.
- **A value that is changed without saying whose the new one is no longer says.** The entry goes with the value, not with the name.
- A parameter with no entry does not say whose it is, and is shown as before. Nothing is filled in for it.
- `daudio parts show` says it with each figure, and a run's note says it of a transistor's range or an op-amp's figures where the record says the same of all of them ("... as its part TL072 states (its sheet's, read 2027-01-02)").
- The parts that come with the app say it for every figure read on a maker's sheet (`docs/parts.md`, "Where the seed's figures come from"). `daudio parts seed --add` gives a catalogue those entries for values it has as the seed has them, and for no value that is other.

## What is not stated

`daudio parts missing [--project P]` (`parts_missing`) says which of those figures a run of the project's circuit models and nobody has stated, part by part: a capacitor's ESR and leakage, an inductor's winding, a potentiometer's track, a transformer's windings, a loudspeaker's figures, and the range of a transistor's gain and of a JFET's saturation current and cut-off, which a spread draws. Each line names the parameters that would state it and what is run in its place, and whose that is:

- **nothing**: a capacitor with no `esr` has no series resistance, and so on;
- **ours**: 10 % of a `log` track at half a turn, 1 Ω at its ends, a transformer's windings as shares of its impedances, the usual speaker;
- **the class's**: a transistor or a JFET with no range runs on its model as it is, which stands for a class of parts and is no one part's.

```
booster: 4 components and loads are run with figures that are not their own; 1 have every modelled figure stated
C1, capacitor: names no part
  its series resistance (ESR) (`esr`): not stated; run with nothing in its place: no series resistance
  its leakage (`insulation`, or `leakage` with `voltage`): not stated; run with nothing in its place: nothing leaks across it
RV1, potentiometer: names no part
  how much of its track is under the wiper at half a turn (`taper_mid`, or `taper_mid_min` with `taper_mid_max`): not stated; run with ours: 10 %, by its taper's word `log`
  what is left at an end of its track (`end_resistance`): not stated; run with ours: 1 Ω
```

A figure a component's value states itself (`mid=`, `rp=`) is not missing. Components of one part are listed together; one that names no part stands by itself, and a part the catalogue has no record of is said to be that. State a figure read from the part's sheet with `daudio parts edit ID --param NAME=VALUE --source "ADDRESS, DAY"`: where it was read and the day go with the record. A figure nobody read is left out, not guessed. The command only reads, and needs no backend.

It covers what the netlist takes from a record. It does not say whether a model is the part's own or a class's beyond the ranges above, nor anything of diodes, op-amps and tubes, whose figures are held against their records by `daudio models verify`.

## Live figures

A diode, a transistor, a JFET, a tube or an op-amp may have **live figures** beside its model (`live` in the record; `crates/core/src/reduced.rs`): the figures of the device's equations the live engine plays (`docs/live.md`), by the names a `.model` card has for them (for a tube the names Koren's equations have, for an op-amp the names of the parameters above), with

| | |
| --- | --- |
| `how` | how they were got: `read` from a model's card figure for figure, `fitted` to runs of a model in ngspice, `measured` on parts by whoever the source names, `typed`, or, for an op-amp, `stated` by the part's own record |
| `of` | the model they are of |
| `source`, `license` | where they came from and under what terms, or `none stated`: both are said by whoever brings them and never guessed |
| `day` | the day they were got |
| `error` | for a fit, how far it is from the model: "within 254 µV of the model's forward voltage from 88 nA to 676 mA" |

A record never decides a sound by itself. The live engine plays what the netlist says, and so does ngspice, so figures come in one of these ways and none makes the two differ:

```sh
daudio parts live 1N914                  # from its model: read from a card, or fitted to a diode's subcircuit
daudio parts live --all                  # the same for every part with a model and no record
daudio parts live 1N914 --take livespice # somebody else's figures, made the part's model
daudio parts live 1N5817 --given '{"device": "d", "how": "measured", "params": {"is": "3e-6", "n": "1.05"}, "source": "ten parts on my bench", "license": "none stated"}'
daudio parts live 12AX7                  # a tube's: the figures its model's equations are written with
daudio parts live OP07 --stated          # an op-amp's: a model written from what its record states
daudio parts live 1N914 --forget         # the record goes, the model stays
daudio parts live --offered              # what comes with the app, with its terms
```

- **Read.** The part's model is a `.model` card: the record is the card's figures that the engine takes, and says what the card states besides. Its source and licence are the model's.
- **Fitted.** The model is a subcircuit the engine cannot play part by part. A diode's is run in ngspice from 9 V through nine resistors (90 nA to most of an ampere) and backwards, through what lets a milliampere go, from twice the voltage its record says it holds (`zener_voltage`) or is rated for in reverse (`voltage`), and from 100 V at least, which is ours and is what a record that says neither gets: `IS` and `N` are the line its small currents make, `RS` what the large ones are above it, `BV` where it broke down, if it holds less than 95 % of what it was run from. It looked 100 V back whatever the part, so a zener of 150 V was fitted as a diode that never breaks down; with `zener_voltage` 150 in its record it is run from 300 V and its 150 V are found. A diode that does not break down as far as the fit looks gets a card that never does, and its record says how far that was, whose figure it was and what to state; a zener that does not is not fitted at all, a zener with no breakdown being no zener. The card is then run in the same circuit, and the largest difference is the error that is kept. The live engine plays the card in the subcircuit's place; ngspice goes on running the subcircuit, and `daudio live check` holds the one to the other. Its charge is not fitted, and the record says so. A transistor's subcircuit is not fitted yet: it is played part by part where the engine plays every part of it, and refused by name where it does not.
- **Taken or given.** Figures that are of no model of the library are made one: a card named after the part (`1N914_LIVESPICE`, `1N5817_LIVE`), imported like any model, so run in its kind's test circuit first, with the source and the licence in its record, and made the part's model. From then on ngspice and the live engine both run it. A component of a circuit names its own model: `daudio bom` marks one that differs from its part's.

- **A tube's are read** from its model, a subcircuit the engine plays as it is written: the numbers its `.param` line gives Koren's equations (`mu`, `ex`, `kg1`, `kp`, `kvb`, and `kg2` for a pentode), the capacitors between its electrodes (`cgk`, `cgp`, `cpk`) and the resistor its grid conducts through (`rgi`). Its source is the model's: the ones that come with the app name Koren's paper. A fit of your own is given (`--given` with `"device": "triode"` or `"pentode"`, its five or six figures and where they are from) and is written as a model with the same equations. A model that is not written with them has no figures of his to keep, and is played as it is written all the same.
- **An op-amp's are fitted to its maker's model** where the part's model is one that was brought in: `daudio parts live ID` runs the model in ngspice (the circuits of `daudio models verify`), takes its gain-bandwidth product, its slew rate and how near its supplies its output goes (the middle of the two ways), and keeps them as the figures of the one pole the live engine plays. Its open-loop gain and the resistance and capacitance of its inputs and output are the record's, or ours where it states none; the note says whose each figure is. The part's model stays the maker's: ngspice runs that, live play the one pole, and `daudio live check` holds one against the other in the circuit. A model that shows no bandwidth, slew rate or swing in those circuits is not fitted, and the answer says which.
- **An op-amp's are stated** by its own record: `--stated` takes `gbw` and `slew`, which it must have, and `aol`, `swing`, `ib`, `rin`, `cin` and `rout` where it has them, and writes a model of one pole whose input stage runs out of current at the slew rate (`Reduced::card`; the capacitor the pole is on, 53 pF, and the 0.6 V a clamp's diode drops are ours). What the record does not state is ours (`reduce::OURS`: 100 dB, 1.5 V, no input current, 1 MΩ, 3 pF, 100 Ω) and is named in the record's note, so that nothing reads as the part's that is not. The swing matters most on a low supply, where 1.5 V short of each rail leaves little or nothing: where such a part is used, what plays says what our swing leaves its output between that circuit's supplies, and to state the part's own (`docs/live.md`). The source is the part's record with its datasheet. The model is named after the part (`OP07_LIVE`), run in an op-amp's test circuit and made the part's.

A part with no model says so, and a component that names none plays its part's, or where that has none the usual one of its kind (`reduce::USUAL`: `D_SIGNAL`, `QN_GP`, `JN_MID` and their like), which is said wherever the part is used and marked in the pane. A zener has no usual one, since no voltage is usual: it is not played until a model says its voltage.

### The figures that come with the app

`crates/core/parts/live-seed.json` holds other people's figures for 46 parts, none in use until somebody takes one. Each source is named with its address, the commit it was read at, the day, its licence and its copyright line, and `crates/core/parts/live-seed.LICENSES.md` has both notices.

| Source | Terms | What is taken |
| --- | --- | --- |
| [LiveSPICE](https://github.com/dsharlet/LiveSPICE) | MIT, Copyright (c) 2013 Dillon Sharlet | `IS` and `N` of its diodes and LEDs, `IS`, `BF` and `BR` of its bipolar transistors, `IS`, `BETA`, `VTO` and `LAMBDA` of its JFETs, for each entry that names a part. No code. |
| [germaniumbjts](https://github.com/grwhitehead/germaniumbjts) | MIT, Copyright (c) 2020 Greg Whitehead | The OC44 and the AC128 that Holmes, Holters and van Walstijn measured (DAFx-17): the figures a SPICE transistor's card has. Its `VT`, `CEB` and `CCB` are names no such card has, and are not taken as anything else. |

What was left is listed in the file with its reason (`daudio parts live --offered`): LiveSPICE's generic entries, which are of no part; its zeners, which state no breakdown; three transistors whose entries do not say NPN or PNP; and one whose saturation current is not a transistor's. LiveSPICE's file names ltwiki.org's `Standard.bjt` and `Standard.jft` pages before runs of its entries without saying how far each reaches: where its own figures are from is no more certain than that, and the record says it.

### Adding a part's behaviour, and what the usual sources allow

1. Find the part's model or figures. `daudio search` and the agent's own tools fetch; the backend fetches nothing.
2. Read the terms before keeping anything. A **maker's SPICE model** is usually offered for use in simulating the maker's part and not for passing on: it goes into your projects repository (`daudio models import`, with its `--source` and `--license` as the page states them), never into this one, and whether your projects repository may be shared with it in is for you to find out. A **distributor's page** gives no model and no right to its data. A **datasheet's figures** typed into a card are facts about a part; say the datasheet as the source and `none stated` as the licence unless it states one. **Figures from a paper or an open project** carry that work's licence and want its notice: say both.
3. `daudio models import FILE --for KIND --source ... --license ...`, then `daudio parts edit ID --model NAME`, then `daudio parts live ID`: the record is read from the card, or fitted to a diode's subcircuit.
4. `daudio live check` in a project that uses the part: the record is only as good as that says.

What could not be found is said, not filled in: a part with no model has none.

## The seed

A new database is given the parts in `crates/core/parts/seed.json`: resistor and capacitor classes by rating and dielectric, potentiometers by taper, and the small-signal transistors, JFETs, op-amps, diodes, zeners, LEDs and tubes an audio builder reaches for, each with the generic model of its class. Their source is "the seed that comes with dreamer-audio".

The seed is copied once, when the database gets the parts tables. After that the rows are the user's: an edited part stays edited and a removed one stays removed, whatever a later version of the app ships, and nothing is written into a catalogue when it is opened.

A later version's seed has more: the heatsinks, the materials, thermal figures for the power devices. A catalogue made before them lacks them, and the heat and the enclosure then say `unknown` for what its records do not state. `daudio parts seed` says what the seed of this build has that the catalogue has not: the records of ids it lacks, and for a record it has, the parameters it lacks. It changes nothing. `daudio parts seed --add` gives them to the catalogue, through the backend: a record that is absent is added whole, a parameter that is absent is added to its record, and no value that is there is changed, so a rating somebody corrected stays corrected. A part that was removed on purpose is one the catalogue lacks, so it is listed, and comes back with `--add`: read the list first. `daudio doctor` says when there is something to take.

**Where the seed's figures come from.** A part that is one maker's number states that maker's datasheet's figures, read on the sheet on the day its note says, and names the sheet in `datasheet`. Where the sheet gives a least and a most the record keeps both (a transistor's gain, a JFET's current and cut-off); where the record holds one figure and the sheet gives a least and a typical one, the record holds the typical and its note says the least, and under what conditions. A figure the sheet does not state is not in the record, and the note says so where one might expect it. Read on 2 January 2027:

| Parts | Sheet |
| --- | --- |
| 2N3904, 2N3906, 2N5088, 2N5089, BC547B, BC549C, BC550C, BC557B, BC560C, MJE15032, MJE15033, MJL3281A, MJL1302A, 1N914 | onsemi's |
| TL071, TL072, NE5532, OPA2134, OP07 | Texas Instruments' |
| NJM4558 | Nisshinbo Micro Devices' |
| 1N4148, 1N4001, 1N4004, 1N4007, BAT41, 1N4728A, 1N4733A, 1N4739A, 1N4742A | Vishay's |
| 1N5817, 1N5819 | STMicroelectronics' |
| 2N5457, 2N5458 | Central Semiconductor's |
| J201 | InterFET's |
| 12AX7, 12AT7, 12AU7, EL34, 6L6GC, EL84 | JJ Electronic's |

The tubes state the operating point of their sheet's typical characteristics and the figures there. The EL34's sheet states its grid's voltage there from -10 V to -13.5 V and no one figure, and the record keeps the range (`point_grid_min`, `point_grid_max`); the 6L6GC's point is its sheet's class A1 single tube, where it states no transconductance and no plate resistance, and the record has none. What the models that come with the app make of those points is in `daudio models verify TRIODE_12AX7 --part 12AX7` and its like: the triodes' agree, the two pentodes' do not in their screen current, and the EL34's not in its plate resistance.

Not read, and as they were typed (from memory of the sheets): the MPF102 and the GZ34, whose makers' sheets were not got, and each says so in its note. A class of part (`manufacturer: any`: the resistors, capacitors, potentiometers, LEDs, the 1N34A, the heatsinks and the materials) has no one sheet: its figures are the usual ones for the class, and the one bought should be checked.

A sheet is its maker's to change, and some have: the NE5532's of December 2025 states 12 MHz and 5 V/µs where it stated 10 MHz and 9 V/µs, and the TL07x's gives two sets of figures by package. The record is what the sheet said on its day. A catalogue made before these figures keeps its own: `daudio parts seed --add` adds what a record lacks and changes no value that is there, so a record there may hold an older figure beside a newer one it was given.

**Where a catalogue says otherwise than the seed.** `daudio parts seed` also lists, part by part, each thing a record says otherwise than the seed of this build: a parameter both state with another value (compared as numbers, so `3M` and `3000k` are the same), and the maker, the model, the datasheet and the notes. It changes nothing.

```
$ daudio parts seed
1 record of the catalogue says otherwise than the seed of this build:
  TL072
    gbw: 3M here, 5.25M in the seed (what the seed said before: nobody set it here)
    slew: 16 here, 20 in the seed (not what the seed ever said: set here, or from elsewhere)
    datasheet: none here, https://www.ti.com/lit/ds/symlink/tl072.pdf in the seed
    notes: the seed's are other (not what the seed ever said: set here, or from elsewhere)
```

- **Whose the catalogue's value is.** The build knows every value an earlier seed stated where this one states otherwise (`crates/core/parts/seed-was.json`, from the repository's history). A catalogue's value that is one of them was the seed's, and nobody set it. One that is not was set by somebody, or came from a maker's sheet or a supplier; the seed's is not better for being the seed's.
- **Taking them.** `daudio parts seed --take TL072` gives that one part the seed's for everything listed under it, through the backend, and says what it had. `--figure gbw --figure datasheet` takes only those. There is no way to take them for every part at once. The seed's notes say where its figures were read and on what day: a figure taken without the notes is in a record that does not say so.
- `--add` never does any of this, and `daudio doctor` says when there is something listed.

**The models are not the sheets'.** A seed part is simulated with a model of its class (`OPAMP_JFET` for the TL072), and where that differs from what the part's record states `daudio models verify MODEL --part ID` says so: the TL072's record states 5.25 MHz and 20 V/µs, its class's model measures 2.93 MHz and 12.7 V/µs. `daudio parts live ID --stated` writes an op-amp a model from its own record (`docs/live.md`).

## Searching

```sh
daudio parts search tl07                                    # words: id, number, maker, model, notes, alternates
daudio parts search --kind capacitor --where 'voltage>=400'
daudio parts search --kind resistor --value 4k7 --where 'power>=1' --where 'tolerance<=5%'
daudio parts search --kind jfet_n --where 'idss_max<=5m'
daudio parts search --model QN_SMALL
daudio parts show TL072
```

Everything given must hold. A condition is a parameter, one of `>=`, `<=`, `>`, `<`, `=`, `!=`, and a value. Numbers are compared as numbers whatever their prefix (`625m` is `0.625`); words are compared whole, whatever their case, and only with `=` and `!=`. A part that does not have the parameter is not found by a condition on it. `--value` finds the parts whose `value_min` to `value_max` holds the value, read in the unit of each part's kind.

Searching and showing read the database and need no backend. Before the backend has made the database, they read the seed.

## Changing the catalogue

The backend is the database's one writer, so these need it running:

```sh
daudio parts add BC337-40 --kind npn --manufacturer onsemi --number BC337-40 \
    --param voltage=45 --param current=800m --param gain_min=250 --param package=TO-92 \
    --model QN_GP --alternate BC547B \
    --datasheet https://www.onsemi.com/pdf/datasheet/bc337-d.pdf --source "the maker's datasheet"
daudio parts edit BC337-40 --param gain_max=630 --unset current --notes "the high gain group"
daudio parts edit BC337-40 --no-alternate BC547B
daudio parts remove BC337-40
daudio parts add --from .trash/parts/BC337-40.json
```

A record that cannot be kept is refused with every reason: an id that is taken, a kind there is none of, a value that is not its measure, a model that is not in the library, an alternate that is not a part. `edit` changes only what is given; an empty text takes a field away. `remove` writes the record to `.trash/parts/` as JSON first, in the form `add --from` reads, and takes the part out of the other parts' alternates.

The pages are told with a `parts.changed` event.

## Where they are kept

Three tables of `bench.sqlite` (`crates/server/src/db/migrations/0003-parts.sql`): `part`, a row for each; `part_param`, a row for each parameter of each; `part_alternate`, a row for each pair. Whose a parameter's value is has a table of its own beside them, `part_param_from` (`0011-part-param-from.sql`), a row for each parameter that says. So the difference a new part makes to the database, as `git diff` shows it through the dump, is its row and one line for each parameter and alternate:

```
+INSERT INTO "part" VALUES('BC337-40', 'npn', 'onsemi', 'BC337-40', 'QN_GP', 'https://www.onsemi.com/pdf/datasheet/bc337-d.pdf', '', 'the maker''s datasheet', '2027-01-02');
+INSERT INTO "part_alternate" VALUES('BC337-40', 'BC547B');
+INSERT INTO "part_param" VALUES('BC337-40', 'current', '800m');
+INSERT INTO "part_param" VALUES('BC337-40', 'gain_min', '250');
+INSERT INTO "part_param" VALUES('BC337-40', 'package', 'TO-92');
+INSERT INTO "part_param" VALUES('BC337-40', 'voltage', '45');
```

Only rows that differ are written: an edit that changes nothing writes nothing.

## In the code

| | |
| --- | --- |
| `crates/core/src/parts.rs` | the record and its checks, the parameters, a search's question, the seed. No I/O. |
| `crates/core/parts/seed.json` | the seed. |
| `crates/server/src/db/parts.rs` | the rows. |
| `crates/server/src/parts.rs` | reading, searching, adding, changing, removing. |
| `crates/cli/src/parts.rs` | `daudio parts`; the tools `parts_search`, `parts_show`, `parts_add`, `parts_edit`, `parts_remove` call the same functions. |
