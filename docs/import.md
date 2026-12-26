# Bringing a circuit in

A circuit that exists as somebody else's file becomes a project's circuit: drawn, editable, simulated like any other. Today that is a SPICE netlist.

```sh
daudio projects new screamer
daudio import spice ~/Downloads/ts808.cir --project screamer --dry-run   # what would be made
daudio import spice ~/Downloads/ts808.cir --project screamer --source https://example.org/ts808.cir
daudio import spice amp.cir --input vin --output load --as TL072=opamp --as 2N5457=jfet_n
```

The tool is `import_spice`. A file is brought into a project that has no circuit yet.

The reading is `crates/core/src/import/`, with no I/O: it gives a list of circuit operations, and they are applied by the one writer of a `circuit.json`. The models a file defines go in through the library's own import, which runs each first ([models](models.md)); the file itself is kept as a reference of the project ([references](references.md)).

## What is said

The answer has what was read, and then, each only if there is something:

| | |
| --- | --- |
| `taken` | how a thing was taken where that is not plain: a potentiometer, a transformer, which node is the input, which nets are rails, the stages |
| `left out` | what could not be taken, by name and line, with why and what to say to have it taken |
| `to find` | the models that are named and are neither in the file nor in the library |
| `models` | what the library said of each model the file defines, or why it was not brought in |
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
| inductors coupled by `K` at 0.95 or more, each to every other: a primary and a secondary, each in one piece or in two equal halves end to end | one transformer, with a resistor in series with a winding taken as that winding's resistance when the node between them holds nothing else. Its value is written as impedances and the primary's inductance ([the circuit file](circuit-file.md)); where a transformer here would have other winding resistance or coupling than the file, the note says both |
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

With no source that carries a signal, the input is the node called `in`, `input`, `vin`, `inp` or `sig_in`, and the output the one called `spk`, `speaker`, `out`, `output`, `vout` or `outp`; `--input` and `--output` say otherwise. The output port is given a load of 1 GΩ, which loads nothing: what the file hangs on the output is in the circuit already.

A capacitor is never taken as polarized, and no part is chosen: a netlist says neither.

## Rails and stages

A netlist has no stages and does not say which nets are rails; both are worked out, and said.

- A net is a rail of the supply if a supply is on it, or if it is fed from a rail through a resistor or an inductor and held by a capacitor of at least 1 µF to the ground (directly, or through the resistor that stands for the capacitor's own loss).
- The devices that amplify are put in the order the signal reaches them from the input. Two that share a net of few pins, or a transformer, are one stage; devices of one kind in parallel count as one; a run of more than twelve directly joined is cut. Every other part goes with the nearest stage, and what is only on rails and the ground is the stage `Supply`.

Then the whole circuit is laid out by `tidy` ([the circuit file](circuit-file.md)). It is a start: stages are named after their devices (`About Q1`), and the drawing is for an agent or a person to tidy from.

## Held to

`crates/server/tests/import.rs` brings in the three netlists of `fixtures/spice/` and runs each beside its original with ngspice: every net rests within a thousandth, or a millivolt, of where it rests in the original, the circuit has no problems and its drawing no findings. `fixtures/import/mixed.cir` is ours, written to hold one of each thing that is taken and a few that are not.
