# The parts catalogue

A part is something that can be bought: a maker's number (`TL072`, `BC549C`), or a class that many makers have (`R-MF-0.25W-1`, a quarter-watt 1% metal film resistor). The catalogue says of each what a designer needs to choose one: what it withstands, how it is packaged, where its datasheet is, and which SPICE model simulates it.

A part is not a model (`docs/models.md`). A model says how a device behaves in a simulation, and most parts share a generic one of their class. A part's record says what it is rated for, which no model does.

## A record

| Field | What it is |
| --- | --- |
| `id` | What it is called here: the part number where that is enough. Letters, digits, `_`, `-`, `.` and `+`, at most 64. Ids that differ only by case are the same id. |
| `kind` | The kind of component, as a circuit writes it: `resistor`, `capacitor_polarized`, `npn`, `opamp` (`daudio circuit kinds`). Or one of two kinds no circuit has: `heatsink`, chosen for devices in what a project keeps about [heat](heat.md), and `material`, what an [enclosure](enclosures.md) is made of. |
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
| `idss_min`, `idss_max` | amperes | a JFET's drain current with the gate at the source |
| `vgs_off_min`, `vgs_off_max` | volts | the gate voltage that cuts a JFET off |
| `zener_voltage` | volts | what a zener holds |
| `channels` | number | how many amplifiers or sections are in one case |
| `supply_max` | volts | the most voltage between an op-amp's supply pins |
| `gbw` | hertz | the gain-bandwidth product |
| `slew` | number | the slew rate, in volts a microsecond |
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
| `confirmed`, `confirmed_on` | text | the page of its maker or of a seller its number was confirmed on, and the day that page was read; written by `daudio parts confirm` ([buying.md](buying.md)) |
| `lifecycle` | text | whether it is still made, as a page said: `active`, `nrnd` (not recommended for new designs), `last_buy` or `obsolete` |

A part may have others (`colour`, `lead_spacing`); they are words, or numbers if they read as plain ones. A parameter's name is small letters, digits and `_`. Where there is a `_min` and its `_max`, the first is not above the second.

A parameter that the source does not give is left out. Nothing is guessed.

## The seed

A new database is given the parts in `crates/core/parts/seed.json`: resistor and capacitor classes by rating and dielectric, potentiometers by taper, and the small-signal transistors, JFETs, op-amps, diodes, zeners, LEDs and tubes an audio builder reaches for, each with the generic model of its class. Their source is "the seed that comes with dreamer-audio".

The seed is copied once, when the database gets the parts tables. After that the rows are the user's: an edited part stays edited and a removed one stays removed, whatever a later version of the app ships, and nothing is written into a catalogue when it is opened.

A later version's seed has more: the heatsinks, the materials, thermal figures for the power devices. A catalogue made before them lacks them, and the heat and the enclosure then say `unknown` for what its records do not state. `daudio parts seed` says what the seed of this build has that the catalogue has not: the records of ids it lacks, and for a record it has, the parameters it lacks. It changes nothing. `daudio parts seed --add` gives them to the catalogue, through the backend: a record that is absent is added whole, a parameter that is absent is added to its record, and no value that is there is changed, so a rating somebody corrected stays corrected. A part that was removed on purpose is one the catalogue lacks, so it is listed, and comes back with `--add`: read the list first. `daudio doctor` says when there is something to take.

The seed's figures are as before: The ratings in the seed are the usual ones for the number, from memory of the datasheets and not fetched from them; a record that matters should be checked against the maker's sheet and its `source` and `datasheet` set (`daudio parts edit`).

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

Three tables of `bench.sqlite` (`crates/server/src/db/migrations/0003-parts.sql`): `part`, a row for each; `part_param`, a row for each parameter of each; `part_alternate`, a row for each pair. So the difference a new part makes to the database, as `git diff` shows it through the dump, is its row and one line for each parameter and alternate:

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
