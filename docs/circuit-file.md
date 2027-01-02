# The circuit file

A project's `circuit.json` is the whole truth about its circuit: enough to draw it, simulate it and price it. Nothing about a circuit is kept anywhere else.

- The types, reading, writing and checking are in `crates/core/src/circuit/`.
- `schema/circuit.schema.json` is a JSON Schema for the shape of the file.
- `daudio circuit check FILE…` says what is wrong with a file. `daudio circuit format FILE…` rewrites it the one way it is written.
- `fixtures/circuits/` has examples, valid and broken.

## Shape

```json
{
  "format": 1,
  "name": "Booster",
  "description": "One transistor, a volume control and a bright switch.",
  "stages": [
    {"id": "gain", "name": "Gain stage"},
    {"id": "out", "name": "Volume"}
  ],
  "components": [
    {"ref": "C1", "kind": "capacitor", "value": "100n", "pins": {"1": "in", "2": "b"}, "stage": "gain"},
    {"ref": "Q1", "kind": "npn", "model": "QN_SMALL", "part": "2N5088", "pins": {"c": "c", "b": "b", "e": "gnd"}, "stage": "gain"},
    {"ref": "RV1", "kind": "potentiometer", "value": "100k log", "pins": {"1": "gnd", "2": "out", "3": "o"}, "stage": "out"}
  ],
  "nets": [
    {"name": "gnd", "class": "ground"},
    {"name": "vcc", "class": "supply"}
  ],
  "controls": [
    {"ref": "RV1", "name": "Volume", "setting": 0.7}
  ],
  "ports": [
    {"name": "in", "kind": "input", "net": "in", "source": {"kind": "pickup", "resistance": "6k", "inductance": "2.5", "capacitance": "500p"}},
    {"name": "out", "kind": "output", "net": "out", "load": {"kind": "resistive", "resistance": "1M"}},
    {"name": "9V", "kind": "supply", "net": "vcc", "voltage": "9"}
  ],
  "probes": [
    {"name": "out", "net": "out"},
    {"name": "ic", "through": "R2"}
  ]
}
```

### Origin

A circuit that is somebody else's says so in the file itself:

```json
"origin": {"source": "https://example.org/fuzz.html", "how": "transcribed", "checked": "Q2's collector at -4.6 V against the -4.5 V the page gives"}
```

| Field | |
| --- | --- |
| `source` | The address it was read at, or its title and author. |
| `how` | `file`: read from a file the source gives, by an import ([import](import.md)). `transcribed`: read off a drawing, part by part. |
| `checked` | What was held against the source and agreed. A transcription without it is **unverified**: it may not be the circuit its source shows, and `daudio circuit read` and `check` say so at their head. |

The operations are `origin` (`daudio circuit origin SOURCE [--transcribed]`) and `checked` (`daudio circuit checked WHAT`). Saying the origin again takes the check away. An import sets the origin itself. A circuit of one's own has none.

### Components

| Field | |
| --- | --- |
| `ref` | Capital letters and a number: `R1`, `Q2`. A device with several sections has one component per section, with a small letter: `V1a` and `V1b` are the two triodes of one 12AX7, `U1a` and `U1b` the halves of a dual op-amp, `SW1a` to `SW1c` the poles of a 3PDT footswitch. The sections of one device are of one kind; only a valve may be a `triode` and a `pentode` in one envelope. |
| `kind` | One of the kinds below. |
| `value` | As written on a schematic. Kinds that are simulated from a model have none. |
| `model` | The device model it is simulated with, by its name in the model library: letters, digits and `_ - . +`, beginning with a letter, a digit or `_`, at most 64 characters. Diodes, transistors, op-amps and tubes need one. |
| `part` | The part to buy, once that is decided: `2N5088`. |
| `pins` | The net on each pin. Every pin of the kind is listed. `null` is a pin left unconnected on purpose. |
| `stage` | The id of the stage it belongs to. |
| `at`, `rot`, `mirror` | Where it is drawn: a grid point, a rotation of 0, 90, 180 or 270 degrees counter-clockwise, and whether it is mirrored. A component without `at` is not placed yet. A place, here and wherever a file has one (a port's, a probe's, a flag's, a wire's ends, the single sheet's), is within 1 000 000 of the origin either way: the figure is ours, far beyond any sheet. |

| Kind | Pins | Value |
| --- | --- | --- |
| `resistor` | `1` `2` | resistance, 1 mΩ to 100 GΩ |
| `potentiometer`, `trimmer` | `1` `2` `3`; `2` is the wiper | resistance and taper: `500k log`, `10k` (linear), `1M revlog`; and, where it is known, how the part is made: `100k log mid=15% end=20` (below) |
| `capacitor` | `1` `2` | capacitance, 0.1 pF to 10 F |
| `capacitor_polarized` | `+` `-` | capacitance |
| `inductor` | `1` `2` | inductance, 1 nH to 10 kH |
| `transformer` | `p1` `p2` `s1` `s2`, and optionally the centre taps `pct` `sct` | primary and secondary impedance, then what is known of the part itself, in any order and each once: the primary's inductance, the resistance of the whole primary's winding and of the secondary's, how much of the flux the two sides share and the halves of one side: `3.4k:8`, `3.4k:8 40H`, `3.4k:8 32H rp=90 rs=0.4 k=0.9995 kh=0.9997`; and where its core saturates, `sat=0.8`: the flux the whole primary links, in volt-seconds, at which the core takes twice the current the primary's inductance says. What is not written is taken to be the usual (below), but for `sat=`: a core nobody says anything of never saturates |
| `diode`, `led`, `zener` | `a` `k` | |
| `npn`, `pnp` | `c` `b` `e` | |
| `jfet_n`, `jfet_p`, `mosfet_n`, `mosfet_p` | `d` `g` `s` | |
| `opamp` | `+` `-` `out` `v+` `v-` | |
| `triode` | `p` `g` `k`, optionally the heater `h1` `h2` | |
| `pentode` | `p` `g2` `g1` `k`, optionally `g3` `h1` `h2` | |
| `rectifier_tube` | `p1` `p2` `k`, optionally `h1` `h2` | |
| `switch_spst` | `1` `2` | |
| `switch_spdt` | `c` `1` `2` | |
| `voltage_source` | `+` `-` | voltage, -10 kV to 10 kV |
| `current_source` | `+` `-` | current, -100 A to 100 A |

A potentiometer's taper is a word, and the word is a curve of ours: `log` has a tenth of the track between pin 1 and the wiper at half its rotation, `revlog` nine tenths, `lin` half, and 1 Ω is left between the wiper and an end when it is turned all the way there (`LOG_BASE`, `POT_END` in `crates/core/src/netlist.rs`). A real part is not that. An audio taper has some 15 % at half a turn, anywhere from 10 % to 25 % by its sheet, and some tens of ohms left at its ends, which is why a volume control turned down is not silent. Two figures say how a part is made:

- `mid=15%`: the share of the track between pin 1 and the wiper at half its rotation, from 1 % to 99 %. The curve is then the one that has the ends at the ends and that share in the middle. For a `revlog` it is the large share (`mid=85%`).
- `end=20`: what is left between the wiper and an end of the track at that end, in ohms, up to 10 kΩ.

Each is taken from the value where the value says it, then from the record of the part chosen for the component (`taper_mid`, or the middle of `taper_mid_min` and `taper_mid_max`; `end_resistance`: `docs/parts.md`), and is ours where neither says. ngspice, live play and the knobs in the panes all follow the same track, and a run names the potentiometers it ran as made. Between its ends and its middle the track is taken to follow an exponential curve. A real one is two or three straight pieces and is only near it: the ends and the middle are right.

A transformer's value that states only its impedances is given the rest: a primary inductance that puts its low corner at 16.9 Hz into the primary's impedance, windings whose resistance is 2.65 % of the primary's impedance and 5 % of the secondary's, a coupling of 0.9995 between the sides and of 0.9997 between the halves of one. Those are ours and they are one transformer's, an output transformer for a pair of valves into a loudspeaker: for any other (a line or interstage transformer, a small one, a toroid) write what its sheet or a measurement says, since a winding's resistance and the leakage are what such a transformer sounds like. `rp=0` or `rs=0` is a winding with no resistance, and `k` and `kh` are over 0 and at most 1. Where the value does not say one of them and the record of the transformer's part does (`primary_inductance`, `primary_dcr`, `secondary_dcr`, `leakage_inductance`: `docs/parts.md`), the record's is run, and the run says so.

A switch with several poles is one `switch_spdt` (or `switch_spst`) per pole, as sections of one device.

### Values

`4.7k`, `4k7`, `470`, `100R`, `4R7`, `1M`, `22n`, `22nF`, `4µ7`, `10uF`, `2.5H`, `-46V`. The prefixes are the SI ones and case matters: `m` is milli, `M` is mega. `Meg` is also read as mega, written so (`meg` and `MEG` are not), and `u` as `µ`. The unit may be left out. A space may stand before the prefix and before the unit (`10 kΩ`) and nowhere else: `4 7k` is not a value. A number too large to count with is none. The file keeps a value as it was written; SPICE's different reading of `M` is the netlist writer's business.

### Texts

A text somebody reads (the circuit's `name`, a stage's and a control's `name`, a `value`, a `part`, the origin's `source` and `checked`) holds no control character: none can be shown, and a drawing with one in it is read by nothing. The `description` may run over lines and holds no other. Whatever a file holds, a drawing and a message are made without them.

### Nets

A net is its name; which pins are on it is said by the components. The `nets` list adds what a name cannot say: the `class` (`signal`, `supply` or `ground`), the drawn `wires` (each `[x1, y1, x2, y2]`), and `flags`, the places where the net is shown by its symbol instead of a wire: a ground symbol, a supply rail, or its name. A net that a pin uses but the list leaves out is a signal net, and is listed the next time the file is written.

Exactly one net has the class `ground`. Every voltage is measured from it, and it is node 0 of the netlist.

### Controls

Each potentiometer, trimmer and switch has an entry in `controls`, by its device reference, with the `name` printed beside it and its `setting`. So "drive at 7" is a value in the file.

- A potentiometer or trimmer: a number from 0 to 1, the wiper's way from pin 1 to pin 3.
- `switch_spst`: `"off"` or `"on"`. `switch_spdt`: `"1"` or `"2"`, the pin the common is connected to.

The setting belongs to the device: `RV1` sets `RV1a` and `RV1b` together.

### Ports

Where the circuit meets the world. Each is on a net, and measured from the ground.

- `input`, with a `source`: `pickup` (resistance and inductance in series, both needed, its cable's capacitance across), `line` (a resistance), or `ideal`. It may state its `level`: the largest its source gives, as a peak voltage (`"level": "100m"`, `"level": "2"`).
- `output`, with a `load`: `resistive` (a resistance, and any capacitance beside it) or `speaker` (its nominal impedance as `resistance`, and where they are known its voice coil's `inductance`, the `resonance` of its cone and that resonance's `q`, or the `part` of the catalogue it is).

A speaker is simulated as its voice coil's resistance and inductance, then the cone's resonance as a resistor, an inductor and a capacitor side by side. What a load does not say is the usual, scaled from 8 Ω to its impedance: a coil of 6.4 Ω and 0.6 mH, and a resonance of 40 Ω more at 63.4 Hz with a Q of 5.6. Those are ours and they are one loudspeaker's, a twelve-inch one for a guitar: a woofer, a small full-range driver or a horn resonates elsewhere, and says so with `"resonance": "32Hz", "q": "3.1", "inductance": "1.2m"`. The Q is the one the amplifier sees: the resonance's resistance times the square root of its capacitance over its inductance. A load may name a loudspeaker of the catalogue instead, `"part": "ID"`: a record of the kind `speaker` whose `re`, `le`, `fs`, `qms` and `qes` are then simulated where the load says none of its own (`docs/parts.md`).
- `supply`, with a `voltage` and, when it matters, its internal `resistance`.

The `net` is a net's name, as a pin's is. A source's or a load's `resistance` is 1 mΩ to 100 GΩ, as a resistor's: a source of no resistance is `ideal`, and a load of none is a short. Its `inductance` is at most 10 kH and its `capacitance` at most 10 F, and neither is negative. A supply's `voltage` is within 10 kV either way; its `resistance` is 0, which is none, to 100 GΩ.

An input's `level` is more than nothing and at most 10 kV, and only an input has one. Nothing in a circuit says otherwise how large what goes into it is: a guitar gives some 100 mV, a line 1 to 2 V, a moving-coil cartridge a few hundred microvolts. Two things read it. The check of a live model against ngspice ([live](live.md)) holds the model with a sine at the level, a tenth and a hundredth of it. And an analysis that needs a sine and is given none is run at it: a `tran` and a `dissipation` with no `signal` ([analyses](analyses.md)), and a measurement whose conditions give no `level` ([measurements](measurements.md)). With none stated each assumes a guitar's, 100 mV for an analysis, and says that the figure is ours. A `signal` or a `level` that is given is used as it is.

### Probes

Named points to measure: the voltage of a `net`, against the net `minus` if given and the ground if not, or the current `through` a component with two pins.

### Stages

Named groups of components, in order from the input on the left to the output on the right.

### The single sheet

A circuit has two drawings: by stage, the stages framed and joined by the nets' names, and on a single sheet, the whole circuit as one drawing with the stages joined by wires. They are two arrangements of one circuit, not two circuits. The places in the lines above (`at`, `rot`, `mirror`, a net's `wires` and `flags`) are the staged one's; the single sheet's are kept beside them under `single`, after the probes:

```json
  "single": {
    "components": [
      {"ref": "C1", "at": [3, 0]},
      {"ref": "R1", "at": [3, -7], "rot": 270}
    ],
    "nets": [
      {"name": "b", "wires": [[5, 0, 9, 0], [3, -5, 3, -2]]},
      {"name": "gnd", "wires": [[9, 24, 37, 24]], "flags": [{"at": [9, 24]}]}
    ],
    "ports": [
      {"name": "in", "at": [-10, 0]}
    ],
    "probes": []
  }
```

Only what has a place is listed, in the same orders as above. `single` is absent until that sheet is laid out or changed: until then the sheet is what laying it out gives, made each time it is looked at and kept nowhere, so every circuit has that drawing. A change to the drawing (`move`, `rotate`, `mirror`, `wire`, `unwire`, `flag`, `unflag`, `place`, `tidy`, `route`) says which arrangement it is to with `sheet`: `staged`, which none given is, or `single`. The first change to a single sheet that is not kept keeps what laying it out gave, and changes that. Nothing else of the circuit differs between the two: a component removed is gone from both, and a net renamed is drawn under its new name in both.

`tidy` with `sheet` `single` lays the whole sheet out (it takes no stage): the stages side by side in their order, each laid out as `tidy` lays it out by stage, on one line the signal runs along; inputs at the left and outputs at the right, each beside the pin of its net nearest that side; the ground along the bottom and one supply along the top as rails, with a straight piece to the rail from each pin that faces it with nothing in between (a pin with something in between keeps its symbol; the supply is the one the most pins can hang from, and its port stands on the rail's end). A signal net is drawn as wires, across another net's wire where the way round is much longer, unless one of these holds, the same every time:

| A net keeps its name when | Why |
| --- | --- |
| it joins more than 8 pins | it is a rail in all but name, and says nothing of which part follows which |
| its pins are more than half the sheet's width apart (and the sheet is wider than 80 steps) | a wire that long is harder to follow than a name at each end: a feedback path, a reference to many places |
| there is no way for it that goes through no symbol and no text | it is not forced |
| the box about its pins holds more than 250 000 places | a way is looked for among every place of that box, and the limit, which is ours, keeps that from taking longer than anybody waits; `route` says so too |
| the wires cross more than the linter allows, and it is in the most crossings | the nets in the most crossings give up their wires, one after another, and the rest are drawn again around their names, until the crossings are few enough |

The answer of `tidy` names each net that kept its name, with which of these it was.

A supply under the ground is drawn under it: a part between such a rail and anything higher is turned with the rail's end down, the rail's symbol points down, and the linter finds one that points up. A supply net is under the ground when a supply port holds it at a negative voltage; one with no port takes after the port's net it is joined to through the least resistance, by resistors, inductors and other supply nets, and one joined to none is taken to be over the ground. The rail along the top of the single sheet is never one of these.

A drawing's bounds hold its text as well as its symbols and wires, however long a name is.

The linter judges the arrangement it is asked about (`daudio circuit lint --sheet single`). The single sheet has no frames, so no stage is too wide; it may have twice the crossings the staged drawing may (4 and one more for every 5 components), since the nets between its stages are wires too.

## How it is written

`Circuit::to_json` always gives the same bytes for the same circuit:

- keys in a fixed order;
- one component, net, control, port, probe and stage per line, so a change to one is a change to one line of a diff;
- components by reference and nets by name, ordered as a person would (`R2` before `R10`); controls by reference; stages, ports and probes in the order given;
- what says nothing is left out: no `part`, no `at`, a rotation of 0, `mirror` false, no `single` while that sheet is not kept;
- pins in the order of the kind's table above.

Reading is strict. A field the format does not have is an error, with the line and column, so a misspelt key is not silently dropped. A `format` higher than this build's is refused as from a newer version.

## What is checked

`Circuit::problems` returns every problem, each with where it is (`R1.value`, `nets.vref`, `controls.RV1.setting`) and a sentence:

```text
R2.kind: "resistr" is not a kind of component; did you mean "resistor"?
Q1.pins.e: left open; connect it to a net, or write null to leave it unconnected on purpose
R1.ref: there are two components called R1
nets.oo: only C2.2 is on it; a net joins at least two pins
R2.value: 0 is out of range for a resistor (1 mΩ to 100 GΩ)
```

A net joins at least two pins, a port counting as one. The ground of a circuit that has a port is the exception: the other side of every source, load and supply is the ground, so one pin there is joined to them, and a circuit of one part (a resistor from the input to the ground) is whole.

`fixtures/circuits/broken/` has one file for each, with the message beside it: unknown kinds and pins, open pins, duplicate and malformed references, nets with one pin or none, a missing or second ground, values that are missing, unreadable or out of range, missing models, unknown stages, bad rotations, places off the sheet, controls that are missing, out of range or for nothing, ports of the wrong shape, on a net whose name is none or with a quantity out of range, a pickup without its inductance, a text with a control character, a model whose name is not a name, sections of one device that are of different kinds, and probes of nets and components that are not there.
