# Bringing a circuit in

A circuit that exists as somebody else's file becomes a project's circuit: drawn, editable, simulated like any other. Today that is a SPICE netlist, an LTspice schematic or a KiCad schematic.

```sh
daudio projects new screamer
daudio import spice ~/Downloads/ts808.cir --project screamer --dry-run   # what would be made
daudio import spice ~/Downloads/ts808.cir --project screamer --source https://example.org/ts808.cir
daudio import spice amp.cir --input vin --output load --as TL072=opamp --as 2N5457=jfet_n
```

The tools are `import_spice`, `import_ltspice` and `import_kicad`. A file is brought into a project that has no circuit yet.

The reading is `crates/core/src/import/`, with no I/O: it gives a list of circuit operations, and they are applied by the one writer of a `circuit.json`. The models a file defines go in through the library's own import, which runs each first ([models](models.md)); the file itself is kept as a reference of the project ([references](references.md)).

## What is said

The answer has what was read, and then, each only if there is something:

| | |
| --- | --- |
| `taken` | how a thing was taken where that is not plain: a potentiometer, a transformer, which node is the input, which nets are rails, the stages |
| `left out` | what could not be taken, by name and line, with why and what to say to have it taken |
| `to find` | the models that are named and are neither in the file nor in the library |
| `models` | what the library said of each model the file defines, or why it was not brought in |
| `parts` | what the catalogue said of each part the file names by its maker's number |
| `called here` | what an element of the file is called in the circuit, where its name changed |

Then where the file is kept, and the circuit's problems if what was left out leaves it unfinished: that is exit status 1, and an error to an agent, with everything above still said.

## A SPICE netlist

Read: `R`, `C`, `L` and `K`, `D`, `Q`, `J`, `M`, `X`, `V` and `I` lines; `.param`, `.model`, `.subckt` with its parameters; continuation lines, comments, values in braces or quotes worked out from the parameters (`+ - * / **`, parentheses, `sqrt abs exp ln log log10 min max pow pwr floor ceil`). Numbers are SPICE's: `1Meg` is a megohm and `1M` a milliohm. The first line is the title, as SPICE reads it, and becomes the circuit's name up to its first colon.

| In the file | Here |
| --- | --- |
| node `0` or `gnd` | the net `gnd`, the ground. Other nodes keep their names in small letters; one that is only digits gets an `n` before it |
| a name that is a reference here (`R4`, `Q12`, `XU1A`) | kept: `R4`, `Q12`, `U1a`. Any other gets the next free number of its kind, and the answer says which |
| a resistor whose value is `{p*R}` and another `{(1-p)*R}` on a shared node, `p` a parameter from 0 to 1 | one potentiometer of `R`, the shared node its wiper, a control named for `p` set to `p`'s value. One such resistor alone is a potentiometer with its wiper tied to an end |
| any other value in braces | the number it comes to with the file's parameters, and a note |
| inductors coupled by `K` at 0.95 or more, each to every other: a primary and a secondary, each in one piece or in two equal halves end to end | one transformer, with a resistor in series with a winding taken as that winding's resistance when the node between them holds nothing else. Its value is written as impedances and the primary's inductance ([the circuit file](circuit-file.md)), with the file's own winding resistances and couplings after them where they are not the usual ones, so that it is here what it is there; the impedance written is what a primary of that inductance is taken to be made for, since a file of coils states none. Where the file couples windings of one kind by different amounts, the loosest is taken and the note says so |
| other couplings | left out, and the inductors stay inductors |
| a `V` source from a node to the ground with a steady voltage | a supply port, negative if the source is the other way up |
| a `V` source to the ground with a signal (`AC`, `SIN`, `PULSE`, ...) | the input port; the signal is not taken, since a signal is said with an analysis ([analyses](analyses.md)) |
| any other `V` or `I` source | a `voltage_source` or `current_source` of its steady value |
| `.model NAME D/NPN/PNP/NJF/PJF/NMOS/PMOS/VDMOS` | a model of that kind, for the library, if a part uses it and the library has none of that name |
| `X` of a subcircuit the library has | a component of the library's kind, on the library's pins |
| `X` of a subcircuit the file defines out of parts that can be taken | opened where it is used: its parts are the circuit's, its inner nodes named after the instance (`x1.n3`) |
| `X` of a subcircuit the file defines out of anything else | left out, unless its kind is said (`--as NAME=opamp`): then it is a model for the library, and its pins must be in the order a model of that kind has ([models](models.md)) |
| a transistor whose model is nowhere | left out unless its kind is said, since nothing else says its polarity. A diode is taken as a diode |
| `B`, `E`, `F`, `G`, `H`, `S`, `W`, `T` and other elements | left out, each said |
| `.include`, `.lib` | not followed: one file is read |
| `.tran`, `.ac`, `.op`, `.options`, `.control` blocks and the like | not taken, and counted |

With no source that carries a signal, the input is the node called `in`, `input`, `vin`, `inp` or `sig_in`, and the output the one called `spk`, `speaker`, `out`, `output`, `vout` or `outp`; `--input` and `--output` say otherwise. The output port is given a load of 1 GΩ, which loads nothing: what the file hangs on the output is in the circuit already. A node a supply holds is never taken for the input or the output by its name. A supply's port has its node's name; where that is `in` or `out`, the input's or the output's port is called `in_2` or `out_2`, and the answer says so.

A capacitor is never taken as polarized, and no part is chosen: a netlist says neither.

## Rails and stages

A netlist has no stages and does not say which nets are rails; both are worked out, and said.

- A net is a rail of the supply if a supply is on it, or if it is fed from a rail through a resistor or an inductor and held by a capacitor to the ground (directly, or through the resistor that stands for the capacitor's own loss, of at most 100 Ω). A capacitor holds a net if it is of 1 µF or more, or if it is smaller and turns below 20 Hz with what feeds the net: with every resistor from the net to a rail or the ground beside each other, or with the choke. Two resistors of 470 kΩ and 100 nF turn at 6.8 Hz, and that reference is a rail. Both figures are ours, and the answer says the rule with every rail it takes. A net that is fed so and has a capacitor to the ground that does not hold it is said too, with the frequency it turns at: if it is a rail all the same, `daudio circuit net-class NET supply` makes it one.
- The devices that amplify are put in the order the signal reaches them from the input. Two that share a net of few pins, or a transformer, are one stage; devices of one kind in parallel count as one; a run of more than twelve directly joined is cut. Every other part goes with the nearest stage, and what is only on rails and the ground is the stage `Supply`.

Then the whole circuit is laid out by `tidy`, unless the file says where its parts are (below) ([the circuit file](circuit-file.md)). It is a start: stages are named after their devices (`About Q1`), and the drawing is for an agent or a person to tidy from.

## An LTspice schematic

```sh
daudio import ltspice fuzz.asc --project fuzz --dry-run
daudio import ltspice fuzz.asc --project fuzz --symbol TL072.asy --as TL072=opamp
```

The tool is `import_ltspice`, with `symbols` for the symbol files.

A schematic (`.asc`) is symbols at places, wires between points, flags that name a net and texts that are directives. What it means is the netlist LTspice would make of it, so that netlist is made (`crates/core/src/import/ltspice.rs`) and read by the reader above: everything in the tables above is taken, refused and recognised the same way, and a thing is said by where it is in the schematic (`Q1 (at 128,80)`, `the text at 0,240`) instead of by its line.

| In the file | Read as |
| --- | --- |
| `WIRE` | its two ends are one net, and so is any pin, flag or wire's end that lies on it. Wires that only cross are not joined. |
| `FLAG x y NAME` | the net's name; `0` is the ground. Two names on one net are one net, and that is said. A net with no flag is numbered (`n001`). |
| `SYMBOL name x y R0` | an element, turned `R0 R90 R180 R270` or mirrored first `M0 M90 M180 M270`, with its `InstName`, `Value`, `Value2`, `SpiceModel`, `SpiceLine`, `SpiceLine2` and `Prefix`. As LTspice does, a name that does not begin with the letter of its kind is given it (`U1` drawn as a subcircuit is `XU1`), and a transistor drawn with three pins has its body on its source. |
| `TEXT ... !directive` | lines of the netlist: `.model`, `.param`, `.subckt`, a coupling `K`. A text that begins with `;` is a comment. |
| `4k7`, `10µ` | `4.7k`, `10u`. |
| everything else (`LINE`, `WINDOW`, `IOPIN`, ...) | how it is drawn, not what it is. |

The file may be in sixteen-bit characters, as older versions wrote it, or one byte a character.

### Symbols

Where a wire has to end depends on the symbol, so the pins of LTspice's own symbols are written in the reader (`KNOWN`): read from the symbol files of LTspice 26.2.1 on 2026-12-26, as pins in the netlist's order, with nothing of a symbol's drawing. They are the ones an audio circuit is drawn with:

`res` `res2` `cap` `polcap` `ind` `ind2` `FerriteBead` `diode` `zener` `schottky` `varactor` `LED` `TVSdiode` `npn` `npn2` `npn3` `npn4` `pnp` `pnp2` `pnp4` `lpnp` `njf` `pjf` `nmos` `pmos` `nmos4` `pmos4` `voltage` `current` `bv` `bi` `bi2` `e` `e2` `g` `g2` `f` `h` `sw` `csw` `tline`, and of its folders `Misc\battery` `cell` `signal` `EuropeanResistor` `EuropeanCap` `EuropeanPolcap` `triode` `tetrode` `pentode`, `Opamps\opamp` `opamp2` `UniversalOpamp2`.

Any other symbol is somebody's own, or one of the many LTspice has for a maker's parts, and its pins are in its `.asy` file. Given with `--symbol` (the file's name is the symbol's), it is read as data: its `Prefix`, its values and each `PIN` with its `SpiceOrder`. Without it, what is drawn with the symbol is left out and said, with the file's name to give. A symbol that stands for another sheet is refused: one sheet is read.

A symbol says more than a netlist's letter: `pmos` is a p-channel transistor, `zener` a zener diode, `Misc\triode` a triode, `opamp2` an operational amplifier. That is taken as the kind of the model it names, where nobody said otherwise with `--as`. The pentode's symbol has its pins in another order than a pentode's model has here, and says nothing.

### What only LTspice has

| In the file | What happens |
| --- | --- |
| a behavioural source (`bv`, `bi`), a controlled source, a switch, a transmission line | left out, said by name and place |
| `Rser=`, `Rpar=`, `Cpar=` and the like on a resistor, capacitor, inductor or source | not taken, and the parts are listed |
| a device with no model chosen (`NPN`, `D`), where LTspice takes one of its own | taken as the kind its symbol says, with the model listed to be found |
| LTspice's own models (`level2` of `UniversalOpamp2`, `opamp`), `.lib` and `.include` | not here: listed to be found |
| `.tran`, `.ac`, `.step`, `.meas`, `.options` | counted and not taken: analyses are said beside the circuit |
| a bus tap, a second sheet, a symbol of a hierarchy | refused or said |

### Where the parts go

A schematic says where its parts are, and that is kept. Eight of LTspice's units are one of this grid: its resistor is 80 long and ours 6, so what did not touch there does not touch here. Each part goes where the middle of its pins is in the file, turned and mirrored the way that puts its pins most nearly where the file has them; a potentiometer or a transformer goes where the middle of what it was made of is. A supply's port is where its source was; the input and the output are beside the drawing, to its left and its right, as high as their nets.

The wires are drawn again by `route`, an operation of the circuit (`daudio circuit route`): our symbols are not the size of LTspice's, so its wires would end beside our pins. `route` draws the signal nets that have no wire and join few pins where that can be done well, moves nothing, and leaves a net that is drawn as it is; the rest are named at their pins.

No stages are cut: a stage is a frame about its parts, and the frames of stages cut along the signal's way would lie across a drawing made another way. Whoever comes to know the circuit makes them.

## A KiCad schematic

```sh
daudio import kicad preamp.kicad_sch --project preamp --dry-run
daudio import kicad preamp.kicad_sch --project preamp --as J201=jfet_n --source https://example.org/preamp.kicad_sch
```

The tool is `import_kicad`.

A schematic (`.kicad_sch`) holds the symbols it is drawn with, pins and all, so nothing of KiCad's libraries is needed, and none of them is in this repository: a pin is where the file itself says. The reader is `crates/core/src/import/kicad.rs`; it shares the reading of the brackets (`crates/core/src/sexpr.rs`) with the reader of footprints, and nothing in the file is followed. The form was learned from files written by KiCad 9 (format `20250114`), on 2026-12-26.

| In the file | Read as |
| --- | --- |
| `wire` | its ends are one net, and so is any pin, label, junction or wire's end that lies on it. Wires that only cross are not joined. |
| `label` | the net's name on its sheet: two of one name on a sheet are one net. |
| `global_label`, and a power symbol (a symbol its library marks `power`) by its value | one net on every sheet. `GND` (or `0`, `GNDREF`, `GNDA`, `GNDD`, `Earth`, the first there is) is the ground. A power net whose name says a voltage (`+9V`, `-15V`, `+3V3`) is a supply port of that voltage; one whose name does not (`VCC`, `B+`, `HT`, whatever it is called) is a rail with no port: it is said, and needs its port. A `PWR_FLAG` says nothing. Where no net goes by one of the ground's names the circuit comes in with no ground, which is said and which its own checks say again: `--ground NET` (`ground` in the tool) says which net it is. |
| `sheet`, with its `Sheetfile` | another file, read from beside the first and from nowhere else; its pins are joined to the `hierarchical_label`s of their names inside. Each sheet is a stage, put beside the one before. A sheet used twice is read once, and that is said. |
| a symbol with `(at x y angle)`, `(mirror x)` or `(mirror y)`, and `(unit n)` | a part, or a section of one: its pins are the pins of its unit and of the units shared by all. |
| `Reference`, `Value` | the reference, and the value however it was typed: `10K`, `100nF`, `4k7`, `2.2µF/25V`, `1Meg`. A symbol with no number (`R?`) gets the next free one. A reference that is none here (`Q1A`, `TR2_1`, `r3`) is given its letters and its number where that is free (`Q1`, `TR2`, `R3`), else the next free number of its letters, and the answer says which. |
| `Manufacturer` and `MPN` (or `Mfr`, `Manufacturer_Part_Number`, `Part Number` and the like), `Datasheet` | a record of the catalogue ([parts](parts.md)) with the maker, the number, the datasheet's address and the file as its source, and the component's `part`. A record of that number that is there already is used as it is. Needs the backend. |
| a source of a simulation (reference `V…`, two pins, one on the ground) | a supply port if its value is a steady voltage, else the input. |
| buses, texts, drawings, no-connects, the title block | not taken; buses are said. |

### What a symbol is

A symbol is a drawing and not a kind of component, so the kind is worked out from what the symbol has, in this order:

| The symbol has | Kind |
| --- | --- |
| three pins `1` `2` `3` and is called `R_Potentiometer…`, `POT…`, or its reference is `RV…` | `potentiometer` (`trimmer` if its name says), `2` the wiper; a control at its middle, called by its reference. Its taper is read from its marking (`A250k` logarithmic, `B10k` linear, `C1M` the reverse), and words beside the figure are the control's name: `Fuzz B1k` |
| two pins `1` `2` and a reference `SW…` or `S…` | `switch_spst`, a control that starts off |
| two pins named `A` and `K` | `diode`; `zener` or `led` if its name says |
| two pins `1` `2` and is called `C_Polarized…` or `CP…` | `capacitor_polarized`, `1` the positive |
| two pins `1` `2` and a reference `R…`, `C…`, `L…` | `resistor`, `capacitor`, `inductor` |
| pins named `B`, `C`, `E` | `npn` or `pnp`, by what its name, keywords or description say; if they say neither, it is left out until the kind is said (`--as BC550=npn`, by the part's value) |
| pins named `G`, `D`, `S` | `jfet_n`, `jfet_p`, `mosfet_n`, `mosfet_p`, the same way |
| a unit with pins named `+` and `-` and one more | `opamp`, one for each such unit (`U1a`, `U1b`), each with the supply pins of the symbol (`V+`, `V-` and their other names) |
| a unit with pins named `A` (or `P`), `G`, `K` | `triode`, one for each such unit; with `G1` and `G2`, a `pentode` |
| anything else: a connector, a switch, a regulator, a logic gate | left out, listed by what its library calls it, with the nets it was on |

A part that has a model takes its value as the model's name: one the library has is used, any other is listed to be found, and a value that is only the symbol's own name is no choice and is said.

### Where the parts go

As for an LTspice schematic: each part where the middle of its pins is in the file, turned and mirrored as its pins lie, and the wires drawn again by `route`. One unit of this grid is 0.8 mm of KiCad's sheet: its small resistor is 5.08 from pin to pin and ours 6 units, so what did not touch there does not touch here. With several sheets each is a stage, and a net that runs from one to another is named at its pins and not drawn across the frames.

## Held to

`crates/server/tests/import.rs` brings in the three netlists of `fixtures/spice/` and runs each beside its original with ngspice: every net rests within a thousandth, or a millivolt, of where it rests in the original, the circuit has no problems and its drawing no findings. `fixtures/import/mixed.cir` is ours, written to hold one of each thing that is taken and a few that are not.

`fixtures/import/ltspice/` holds three schematics of ours, each with the netlist it stands for written by hand beside it (`booster`, `clipper`, `leftovers`), and a symbol file (`fuzz.asy`). The same test brings each schematic in and runs it beside its netlist: every net rests where the netlist's does, and one net of each that does not rest at nothing is held to where it should be. `crates/core/tests/import.rs` holds what is joined, where each part is put and how it is turned, and what is left out, word for word. No file of LTspice's is in the repository.

`fixtures/import/kicad/` holds two schematics of ours, drawn with symbols of our own (a box or a line and their pins; nothing of KiCad's libraries), each with its netlist written by hand beside it: `booster`, and `preamp` on two sheets with a dual operational amplifier and a potentiometer. The same test runs each beside its netlist, and `crates/core/tests/import.rs` holds what is taken, what is said and what is refused. A part's fields going into the catalogue is held by `crates/cli/tests/import.rs`, with a backend.
