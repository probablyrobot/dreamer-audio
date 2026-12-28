# Device models

A diode, transistor, op-amp or tube is simulated from a model: SPICE text, a `.model` line or a `.subckt` block. A component names its model in its `model` field. The library a circuit is simulated with is the models that come with the app and the ones imported into the projects repository.

```sh
daudio models list                    # all of them; --for opamp, --imported
daudio models show QN_SMALL           # what is known of one, and its text
daudio models show 2N5088             # a part is not a model: says which model is of its class
daudio models import tl072.lib --for opamp --trust vendor --source https://...
daudio models jfet J201_A --vp -0.62 --idss 0.31m
daudio models remove J201_A
```

The agent's tools are the same: `models_list`, `models_show`, `models_import`, `models_jfet`, `models_remove`. A `file` a tool is given (here, in `import_spice` and its kind, and in `ref_add`) is named from the projects repository or whole, from the root: a relative path that climbs out with `..`, or leads out through a link, is refused and not read.

## The models that come with the app

`crates/core/models/generic.lib`. They are generic: each is a parameter set written for this repository, typical of a class of parts and no one part's. None is a vendor's model and none claims to match a datasheet. They are Apache-2.0 like the rest of the repository; the tubes use the equations and parameter sets Norman Koren published (Glass Audio 8(5), 1996), which the file says at each.

| Class | Models | Like |
| --- | --- | --- |
| Diodes | `D_SIGNAL`, `D_RECT`, `D_GE`, `D_SCHOTTKY`, `D_IDEAL` | 1N4148; 1N4007; 1N34A; BAT41; none (next to no drop) |
| LEDs | `D_LED`, `D_LED_GREEN`, `D_LED_BLUE` | red, 1.8 V; green or yellow, 2.1 V; blue or white, 3 V |
| Zeners | `D_Z3`, `D_Z5`, `D_Z9`, `D_Z12` | 3.3 V, 5.1 V, 9.1 V, 12 V |
| Small-signal transistors | `QN_SMALL`, `QP_SMALL`, `QN_GP`, `QP_GP`, `QN_HV`, `QP_HV`, `QP_GE` | 2N5088, BC550C; 2N5087, BC560C; 2N3904, BC547B; 2N3906, BC557B; 2N5551; 2N5401; AC128 |
| Power transistors | `QN_DRIVER`, `QP_DRIVER`, `QN_POWER`, `QP_POWER` | MJE15032; MJE15033; MJL3281A; MJL1302A |
| JFETs | `JN_LOW`, `JN_MID`, `JN_HIGH`, `JP_MID` | J201; 2N5457; 2N5458, MPF102; 2N5460 |
| MOSFETs | `MN_SMALL`, `MP_SMALL`, `MN_POWER`, `MP_POWER` | 2N7000, BS170; BS250; IRF510; IRF9510 |
| Op-amps | `OPAMP_AUDIO`, `OPAMP_JFET`, `OPAMP_LOWNOISE`, `OPAMP_IDEAL` | JRC4558; TL072; NE5532; no part: only a gain of a million, for hearing what a circuit owes its op-amp |
| Triodes | `TRIODE_12AX7`, `TRIODE_12AU7`, `TRIODE_12AT7` | ECC83; ECC82; ECC81 |
| Power tubes | `PENTODE_EL34`, `PENTODE_6L6`, `RECT_GZ34` | 6CA7; 5881, KT66; 5AR4 |

A line that starts `*>` before a model in that file says what is known of it: the kinds of component it is `for`, `what` it is, the parts it is `like`. A circuit that names a part as its model (`"model": "2N5088"`) is refused with the model of its class: "QN_SMALL is a generic model of its class, or import the part's own".

What the generic models leave out is said in their notes. The pentodes are Koren's, whose screen takes no more current as the plate swings low and whose knee is sharper than a tube's: an output stage of them clips later than a real one. The reference tube amplifier gives about 90 W at 5 % distortion where its kind is rated 50 W, and a test holds that bound (`crates/server/tests/known_answers.rs`). Trust their bias point and small-signal gain, not their power. The op-amps have one pole and a slew limit (`OPAMP_AUDIO` has none), no noise of their own, and take no current from their supplies. A JFET's is the middle of its type; see below.

A transformer is not a model: its value gives its impedances and, where it is known, its primary inductance (`3.4k:8 40H`). Without one, the inductance puts the low corner at 17 Hz.

## Trust

Every model says how far it is to be trusted:

- `vendor`: the maker's own model of the part.
- `measured`: fitted to measurements of a part, or of the one part on the bench.
- `generic`: typical of a family of parts.

All the models that come with the app are `generic`. An import says which it is; nothing is assumed.

## Importing

`daudio models import FILE` (or `--text`, or `-` for standard input) reads `.model` lines and `.subckt` blocks. Everything in the text is brought in, or with `--name` only that model and the ones it uses. Each is kept with its source (`--source`, the address it was fetched from; the file's name if none is given), its license (`--license`), the day, and what was said of it (`--what`, `--like`, `--note`).

A `.model` needs nothing more: its type says what it is for (`NPN`, `D`, `NJF`). A diode's can be narrowed with `--for zener` or `--for led`.

A `.subckt` needs the kind of component it is a model of (`--for opamp`). Its pins are taken in our order:

| Kind | Our pins, in order |
| --- | --- |
| `opamp` | `+` `-` `v+` `v-` `out` |
| `triode` | `p` `g` `k` |
| `pentode` | `p` `g2` `g1` `k` |
| `rectifier_tube` | `p1` `p2` `k` |
| `npn`, `pnp` | `c` `b` `e` |
| `jfet_n`, `jfet_p`, `mosfet_n`, `mosfet_p` | `d` `g` `s` |
| `diode`, `led`, `zener` | `a` `k` |

Where the subcircuit's order is another, or it has more pins, `--pins` gives our pin on each of its pins, in its order, with `0` for one to hold at the ground. For `.subckt X out inn inp vn vp` that is `--pins "out - + v- v+"`. The netlist then gives the subcircuit its nodes in its own order; the circuit file and the symbol do not change.

Subcircuits inside subcircuits are not read. A model that uses another model of the text brings it along; one that uses a model the text does not have is refused when it is run.

### The check

Before anything is kept, each model is run in a small circuit of its kind, through the same netlist and the same runner as any analysis, and what it did there is the answer:

| Kind | Test circuit | Refused when |
| --- | --- | --- |
| diode, LED, zener | forwards from 9 V through 1k; backwards from 100 V through 100k | it does not conduct forwards, or conducts backwards as it does forwards |
| NPN, PNP | 1M to the base, 100 Ω to the collector, on 9 V | the base is not a junction's drop from the emitter, or there is no gain |
| JFET | on 9 V: gate at the source; and with 10M under the source | it does not conduct, or the gate does not pinch it off |
| MOSFET | on 15 V through 10k: gate on the drain; and gate at the source | it does not turn on |
| op-amp | a follower on ±15 V with 1 V in | the output is not within 50 mV of the input |
| triode | 250 V through 100k, 1.5k under the cathode | the plate is not between 5 V and 245 V |
| pentode | 250 V on plate and screen, 250 Ω under the cathode | the plate carries nothing, or less than the screen |
| rectifier tube | 300 V on both plates, 2k from the cathode | it gives less than half of it |

The P kinds are run upside down. A wrong pin order shows here: an op-amp with its inputs exchanged does not follow. The answer for a good model is a sentence to read against the datasheet: "a current gain of 382 at 3.18 mA, with 669 mV from base to emitter", "breaks down at 5.05 V the other way". The check says the model loads and is the kind of device it was said to be. It does not say the model is accurate.

### What a model may hold

A model's text is given to ngspice as it is, and ngspice does what a deck says: a `.control` block runs commands, and `.include` and `.lib` read files. Models come from the web. So only what describes a device is taken (`crates/core/src/models.rs`, `line_problem` and `name_problem`):

- A line of a model is a comment, more of the line before (`+`), an element, or one of `.model`, `.subckt`, `.ends`, `.param` and `.func`. Any other dot command in a `.subckt` (`.control`, `.endc`, `.include`, `.lib`, `.csparam`, `.options`, an analysis) refuses the import, with its line. Outside a model nothing is kept, so a vendor's file may have what it likes around its models.
- No line holds a quoted text: that is how a code model names a file to read.
- A name is letters, digits, `_`, `-`, `.` and `+`, begins with a letter, a digit or `_`, and is at most 64 characters. It goes into netlists and into the name of a file in the trash.

The same holds for what is read back from `bench.sqlite`, which may be someone else's writing in a repository that was synced: a row is a model only if its text reads as exactly the one device it is named for. A row that is not is left out of the library and said (`daudio models list` notes it), and `remove` takes it out, its text kept in the trash as comments.

A name that a model of the app has is refused. One that was imported before is refused unless `--replace` is given.

## A measured JFET

JFETs of one type differ by a factor of several in pinch-off voltage and saturation current, so a typical model cannot say where a stage will bias. `daudio models jfet NAME --vp V --idss I` makes a model of the part on the bench from those two readings: the gate voltage at which it stops conducting, and the current it carries with its gate at its source and 9 V across it. `--channel p` for a P-channel one. It is kept as `measured`, and the check reads the two numbers back from the test circuit.

Only those two are the part's; its capacitances and the rest are typical.

## Where they are kept

Imported models are rows of the table `model` in the projects repository's `bench.sqlite`, so they are versioned with the circuits that use them and `git diff` shows them as text. They are never kept in the app's repository: a vendor's model is the vendor's, and whether it may be passed on is for the owner of the projects repository to find out. Without a license given for a vendor's model, the answer says so.

The backend is the database's one writer, so `import`, `jfet` and `remove` need it running; `list`, `show` and every simulation read the database without it.

`remove` takes an imported model out and writes its text, with what was known of it, to `.trash/models/`. The file is named for the model with anything that is not a letter, a digit, `_`, `-`, `+` or `.` replaced, and is written only if it lies in that directory.

`fixtures/models/` has three models in the forms they come in from outside, written for this repository, which the tests import.
