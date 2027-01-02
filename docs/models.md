# Device models

A diode, transistor, op-amp or tube is simulated from a model: SPICE text, a `.model` line or a `.subckt` block. A component names its model in its `model` field. The library a circuit is simulated with is the models that come with the app and the ones imported into the projects repository.

```sh
daudio models list                    # all of them; --for opamp, --imported
daudio models show QN_SMALL           # what is known of one, and its text
daudio models show 2N5088             # a part is not a model: says which model is of its class
daudio models import tl072.lib --for opamp --trust vendor --source https://...
daudio models find TL072              # where its maker's own model may be had, and under what terms
daudio models find TL072 --take https://www.ti.com/lit/zip/SLOJ067   # fetch it from the maker and bring it in
daudio models jfet J201_A --vp -0.62 --idss 0.31m
daudio models remove J201_A
```

The agent's tools are the same: `models_list`, `models_show`, `models_import`, `models_find`, `models_verify`, `models_jfet`, `models_remove`. A `file` a tool is given (here, in `import_spice` and its kind, and in `ref_add`) is named from the projects repository or whole, from the root: a relative path that climbs out with `..`, or leads out through a link, is refused and not read.

## The models that come with the app

`crates/core/models/generic.lib`. They are generic: each is a parameter set written for this repository, typical of a class of parts and no one part's. None is a vendor's model and none claims to match a datasheet. They are Apache-2.0 like the rest of the repository; the triodes use the equations and parameter sets Norman Koren published (Glass Audio 8(5), 1996), and the two pentodes the equations Derk Reefman published ("Spice models for vacuum tubes using the uTracer", 2019), fitted here to JJ Electronic's sheets; the file says which at each.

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

What the generic models leave out is said in their notes. The pentodes are said below. The reference tube amplifier gives 66 W to 69 W at 5 % distortion where its kind is rated 50 W, and a test holds that bound (`crates/server/tests/known_answers.rs`): its supply is an ideal one that does not sag, and the valve is JJ's typical one. The op-amps have one pole and a slew limit (`OPAMP_AUDIO` has none), no noise of their own, and take no current from their supplies. A JFET's is the middle of its type; see below.

A transformer is not a model: its value gives its impedances and, where they are known, its primary inductance, the resistance of each winding and how closely the windings are coupled: `3.4k:8 40H rp=150 rs=0.6 k=0.998 kh=0.9995`. `rp=` and `rs=` are the primary's and the secondary's resistance in ohms, `k=` the coupling between the primary and the secondary, `kh=` the coupling between the two halves of a winding with a centre tap; each is said at most once, in any order after the impedances. What is not said is ours (`crates/core/src/netlist.rs`): an inductance that puts the low corner at 17 Hz, 2.65 % of the primary's impedance and 5 % of the secondary's as resistance, and couplings of 0.9995 and 0.9997. Nothing of the core is said or simulated: no saturation, no losses, no capacitance of the windings.

### The pentodes

`PENTODE_EL34` and `PENTODE_6L6` are written in the form of Derk Reefman, "Spice models for vacuum tubes using the uTracer" (14 March 2019, sections 4.1 to 4.5; https://www.dos4ever.com/uTracer3/EM4_Theory.pdf), which builds on Koren's. The cathode's current is Koren's, of the screen and grid voltages (the paper's eqs. 14 and 15), and it is **shared between plate and screen by the plate's voltage**: what the plate lets go of as it is pulled low, the screen takes. The EL34 has the paper's form for a true pentode (eqs. 23 to 27, the share falling as `1/(1 + beta*Va)`), the 6L6 its form for a beam tetrode (eqs. 28 to 32, `exp(-(beta*Va)^1.5)`, a sharper knee).

| | EL34 | 6L6GC |
| --- | --- | --- |
| Fitted to | JJ's sheet: the point's four figures, and the plate chart (screen at 250 V) | JJ's sheet: the point's two figures, and the plate chart (screen at 400 V) |
| At the sheet's point, `daudio models verify` | 100 mA, 14.9 mA, 11.0 mA/V, 15.0 kΩ: each the sheet's | 72.0 mA, 5.00 mA: each the sheet's. 5.94 mA/V and 44.9 kΩ, which the sheet does not state |
| Against the chart's readings | within a tenth (the chart's tube is a fifth stronger than the typical one, which the fit allows for) | within a twentieth |
| Screen with the plate at a tenth of the point's | 49.9 mA (14.9 mA at the point) | 37.8 mA (5.00 mA at the point) |

What is not the sheet's:

- **How the screen's current rises is the form's.** Neither sheet gives a screen current against plate voltage. The one figure that sets it (`beta`) is fitted to the knee of the plate curves, and the cathode's current is kept whole down to a plate at rest (the paper's small loss there is left out, nothing on a sheet fixing it).
- **The chart's readings are ours**, taken off JJ's printed curves to about a twentieth of a division.
- `mu` of the EL34 is the sheet's own (11); `kvb` is 1 in both, which only keeps the expression finite with the screen at rest.
- **Under some 3 V on the plate the form is eased to nothing** with a continuous slope (the plate's voltage times `tanh` of it in volts). That is ours and not the paper's, whose form is for a plate above the cathode: the plate carries nothing at or under the cathode, and a solver has a slope to follow where an output stage's plates ring through it. Above 5 V it differs from the paper's by less than one part in ten thousand.
- No secondary emission (the paper's section 6), no heater, no ageing.

**Live play** plays both as they are written. A stage of either is within 0.005 dB of ngspice from a clean signal to hard clipping, and the reference tube amplifier, stepping sixteen times a sample, is within the limit at all fifteen settings it is held at; at the eight it is advised, at nine of them (`crates/server/tests/live.rs`). `daudio parts live EL34` has no figures to read from them, and says so: a tube's live figures are Koren's, and these are not his equations.

**What moved in the reference tube amplifier** (two EL34 on 463 V, 1 kΩ to each screen):

| | Koren's pentodes, before | now |
| --- | --- | --- |
| Each valve at rest: plate, screen | 39.1 mA, 0.00 mA | 40.3 mA, 4.29 mA |
| Screen dissipation at rest | 0 W | 1.96 W |
| Power into 8 Ω where distortion passes 5 % | 87.9 W at 3.3 %, 94.5 W at 6.2 % | 65.6 W at 4.4 %, 69.3 W at 7.0 % |
| At 5.6 mV in | 44.3 W at 1.7 % | 35.8 W at 1.7 % |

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

**A model written for PSpice.** A subcircuit that ngspice will not run as it reads a model itself is tried once more with ngspice's PSpice behaviour set (`ngbehavior=psa`). If it then does what its kind does, it is kept as such: the answer says `read as PSpice`, `daudio models show` says it, and every run of a circuit that uses it is read that way, the whole deck (`docs/ngspice.md`); the netlist says so in a line and has another hash. If it fails that way too, the first refusal is the answer. Nobody says which it is: it is found by running it. What a model may hold is the same either way, less a `U` device, which is digital logic to PSpice: a text with one is not tried as PSpice (`docs/ngspice.md`). And a `VSWITCH` or an `ISWITCH` card, which PSpice models use for a switch, is still refused as a kind that is not ngspice's own. ngspice 47 did not take `LAPLACE` and `FREQ` sources either way where that was tried.

The P kinds are run upside down. A wrong pin order shows here: an op-amp with its inputs exchanged does not follow. The answer for a good model is a sentence to read against the datasheet: "a current gain of 382 at 3.18 mA, with 669 mV from base to emitter", "breaks down at 5.05 V the other way". The check says the model loads and is the kind of device it was said to be. It does not say the model is accurate.

### What a model may hold

A model's text is given to ngspice as it is, and ngspice does what a deck says: a `.control` block runs commands, and `.include` and `.lib` read files. Models come from the web. So only what describes a device is taken (`crates/core/src/models.rs`, `line_problem` and `name_problem`):

- A line of a model is a comment, more of the line before (`+`), an element, or one of `.model`, `.subckt`, `.ends`, `.param` and `.func`. Any other dot command in a `.subckt` (`.control`, `.endc`, `.include`, `.lib`, `.csparam`, `.options`, an analysis) refuses the import, with its line. Outside a model nothing is kept, so a vendor's file may have what it likes around its models.
- No line holds a quoted text: that is how a code model names a file to read.
- A name is letters, digits, `_`, `-`, `.` and `+`, begins with a letter, a digit or `_`, and is at most 64 characters. It goes into netlists and into the name of a file in the trash.

The same holds for what is read back from `bench.sqlite`, which may be someone else's writing in a repository that was synced: a row is a model only if its text reads as exactly the one device it is named for. A row that is not is left out of the library and said (`daudio models list` notes it), and `remove` takes it out, its text kept in the trash as comments.

A name that a model of the app has is refused. One that was imported before is refused unless `--replace` is given.

## Finding a maker's model

`daudio models find PART` looks for the maker's own SPICE model of a part number, and with `--take` fetches it from the maker's site and brings it in. The tool is `models_find`.

```sh
daudio models find TL072                       # candidates, each with its maker's terms; keeps nothing
daudio models find 2N5088 --maker onsemi
daudio models find TL072 --take https://www.ti.com/lit/zip/SLOJ067 --look    # what the file holds; keeps nothing
daudio models find TL072 --take https://www.ti.com/lit/zip/SLOJ067           # fetch, check, keep
daudio models find TL072 --take https://www.ti.com/lit/zip/SLOJ067 --use     # and make it the part's model
```

**Searching** goes through the search provider (`docs/search.md`, and so needs its key): one search for the part's model. Each result is a candidate: its address, whether it looks to be a model file, a ZIP or a page about the part (from the address alone), whether it is on a maker's site, and what is known of that maker's terms. A maker's files come first, then its pages, then everybody else's. Nothing is fetched and nothing is kept. A candidate's title and extract are text from the web.

**Taking** needs no key. The address is fetched by `daudio` itself, in the command's own process (`crates/server/src/modelfetch.rs`), under these rules, at the address and again at every redirect:

- `https`, the usual port, a site by its name, nobody named in the address.
- A site on the makers' list (`MAKERS` in `crates/core/src/websearch.rs`: the sites a search already puts first). `--any-host` lifts this, and only this, for an address somebody has read and wants all the same; it is a flag of the command line only. The tool has no such argument: it refuses an address off the list and says the command to run.
- The site's name is looked up once, by `daudio`. Every address the name has must be of the public internet: not this computer, not a private, shared or link-local network. The request is then made to the address that was checked and the name is not looked up again, so an answer that changes between the check and the connection has nothing to change. No proxy is used, since a proxy would look the name up somewhere else.
- Nothing goes with the request but the program's name: no key, no cookie, nothing of the user or their projects.
- A redirect is not followed by the HTTP client. Its address is read, held to every rule above, and asked as a new request; three at most.
- 40 seconds for each request, and 4 MB.

What comes back is bytes in memory, written nowhere, and nothing of it is run. A ZIP, which is how some makers pack a model, is unpacked in memory: at most 256 entries, each to at most 4 MB and all to 16 MB, an entry that unpacks to more than it says is left, and an entry's name is only ever shown. Each file is then read as SPICE text by the same reader as every import, so "What a model may hold" below is what is taken: a file with a `.control` block, an `.include`, a quoted text or anything else that is no device's description is refused with its line, before anything reaches ngspice. A page, a file encrypted for one simulator, and a file that is not text are said to be that. `--look` stops here and says what each file holds.

The model that is the part's is the one whose name is the part's number, or has it in it, or begins it (`TL072` for a `TL072CP`); where none or several are, they are listed and one is named with `--name`. A `.subckt` needs its kind (`--for`), which is the part's own kind where the part is in the catalogue, and `--pins` where its order is not ours. It is then imported like any other: run in its kind's test circuit and kept in the projects repository, never in the app's, with

| | |
| --- | --- |
| trust | `vendor`, from a maker's site. From any other (`--any-host`) it must be said with `--trust` |
| source | the address that was asked |
| license | `--license`, or what is known here of the maker's terms with the page and the day it was read, or `not established` |
| note | the day, the address it redirected to, the bytes and their SHA-256, the file of the ZIP, and what was and was not verified |

The answer says what the check found, how the model's figures stand to the part's record where the part is in the catalogue ("Holding a model against its part's record" below), what was not verified (no datasheet is read), the terms, and how live play takes a model of its sort (`docs/live.md`): a diode's, a transistor's or a JFET's card is read figure for figure; a maker's op-amp is a macromodel, which live play takes as ideal unless it is made of what the engine plays, so that ngspice and live play differ by the part's own bandwidth, slew rate and swing until those are stated (`daudio parts live ID --stated`). The part's record is changed only with `--use`.

A maker that asks for a login (Nisshinbo, for the 4558), refuses a program, or gives only an encrypted file gives nothing that can be taken: download it yourself and use `daudio models import`.

### What is known of makers' terms

Ours: a summary of what a page said on a day (`TERMS` in `crates/core/src/modelfind.rs`), shown with every candidate and every model taken, always with the page. It is not the terms and it is not legal advice; a model file may state terms of its own. A maker that is not in the table has terms nobody here has read. Whatever they say, a fetched model goes into your projects repository only, and whether that repository may be shared with it in is for you to find out.

| Maker | What the page said | Read |
| --- | --- | --- |
| Texas Instruments | The site's terms allow downloading, reproducing and distributing what it offers unmodified, with its notices kept, solely for non-commercial or personal use; anything else needs TI's written consent. Software is under the licence terms that come with it | [the page](https://www.ti.com/legal/terms-conditions/terms-of-use.html), 2027-01-01 |
| Nisshinbo Micro Devices (JRC, NJR) | Macromodels are for simulation and are downloaded after logging in, which is taken as agreeing to the terms. Passing one on is not spoken of | [the page](https://www.nisshinbo-microdevices.co.jp/en/design-support/macromodel/), 2027-01-01 |
| Vishay | Design data is free of charge for your use and remains Vishay's property. Passing it on is not spoken of | [the page](https://www.vishay.com/en/product/81857/tab/designtools-ppg/), 2027-01-01 |
| ROHM | A model may be used and copied for your own simulation; selling, lending, renting, leasing or redistributing it is not authorized | [the page](https://micro.rohm.com/en/spice-models), 2026-12-26 |
| Nexperia | Not established: [the terms page](https://www.nexperia.com/about/terms-and-policies/terms-of-use) refused to be read. A search's summary of it says distributing or reproducing the site's content needs Nexperia's written consent | not read, 2027-01-01 |
| Analog Devices | Not established: [the licence page](https://www.analog.com/en/license/spice-models.html) did not open. A search's summary of an older copy says unmodified copies of its own models may be included with software, and models others developed may not | not read, 2027-01-01 |
| Diodes Incorporated | Not established: [the models' page](https://www.diodes.com/design/tools/spice-models) refused to be read | not read, 2027-01-01 |
| onsemi | Not established: no terms for its models were found on [the pages that opened](https://www.onsemi.com/design/resources/design-resources/models) | not found, 2027-01-01 |
| STMicroelectronics | Not established: the product page did not open | not read, 2027-01-01 |

**Tried once against a real site.** On 2027-01-01 Texas Instruments' TL072 model was fetched by hand: a plain request for `https://www.ti.com/lit/zip/SLOJ067` redirects once, on the same site, to a ZIP of 668 bytes with one file of SPICE text, which states no terms of its own. Given to `models find --take` through a stand-in, it was read, run as a follower by ngspice 47 and kept. Every test asks stand-ins on this computer, with models written for the tests; no other maker's site has been tried, and several refuse a program (above), so the first take from each is its first real test.

## A part's own figure

A model that comes with the app is a class's: `QN_SMALL` stands for the 2N5088, the 2N5089, the BC549C and the BC550C, whose gains do not overlap, and it cannot be each of them. So a transistor is not run with its class's model as it is where its part says more:

- **A bipolar transistor whose part states its range of gain** (`gain_min`, `gain_max`) is run with a card of its own: the class's, moved so that its gain is the middle of that range at the collector current the record states the range for (`gain_at`). The middle is by ratio (the root of least times most: 520 for 300 to 900), since a sheet that gives a least and a most says no more, and gains lie nearer so than evenly. Where the record states no current, 1 mA is taken, which is ours, and the run says so.
- **How it is moved.** A transistor's gain falls at small currents because its base takes a second current that grows more slowly than the collector's (`ISE`, `NE`). The card's `BF` is multiplied and its `ISE` divided by the same number, so its gain at every current moves by as much and the shape of the class's curve stays. That number is worked out from the card's `IS`, `BF`, `ISE`, `NE` and `NF` alone; what the card says of large currents and of the collector's voltage is left out, which is a few parts in a hundred where a sheet states a gain.
- **A JFET whose part states both ranges** (`idss_min`, `idss_max`, `vgs_off_min`, `vgs_off_max`) is run with `VTO` at the middle of its cut-off voltage and `BETA` what that and the middle of its saturation current make.
- **Everything else on the card is the class's**: capacitances, the Early voltage, resistances, noise.
- **A model that is not a class's is run as it is**: a maker's own that was brought in, one fitted to the part, a spread's card of one draw.
- **A part that states no range, or no part at all**, runs on the class's model as it is.

Every run says which of these each transistor is, in its notes: "run with their parts' own figures: Q1 with a gain of 520 at 100 µA, the middle by ratio of the 300 to 900 its part 2N5088 states for that current, and the rest of it QN_SMALL's, a model of its class", "run with their class's figures, which are not the part's: Q2, Q3 as QN_GP: no part is chosen", "run with a model of their own, as it is". The netlist has the cards under `* Models of parts`, named `MODEL_OF_REFERENCE`, and the live engine plays the same ones.

A part is anywhere in its range; the middle is only the one point a single run takes. A spread draws the rest (`docs/live.md`), by the same card at another gain.

A test gives each transistor that comes with the app and states a range its card, measures it in ngspice, and holds the gain to the middle of the range within one part in ten at the current the range is stated for (`every_seed_transistor_that_states_a_range_is_run_within_it`). The two power transistors are stated at an ampere, where the measuring circuit does not go: their cards are made the same way and not measured.

**An op-amp whose part states any of an op-amp's figures** (`gbw`, `slew`, `aol`, `swing`, `ib`, `rin`, `cin`, `rout`) and whose model is a class's is run with a model of its own too, `MODEL_OF_REFERENCE`: the same form as the class's (one pole, an input stage that runs out of current at the slew rate, an output that stops short of its supplies), written from the record's figures. A figure the record does not state is the class's, read from the class's own model, and the run's note lists which are which: "U1 with a gain-bandwidth of 12.0 MHz, a slew rate of 5.00 V/µs, a gain of 100 dB, an input current of 200 nA, an input resistance of 300 kΩ, as its part NE5532 states, and with an output that stops short of each supply by 2.00 V, an input capacitance of 5.00 pF, an output resistance of 30.0 Ω of OPAMP_LOWNOISE, a model of its class".

- An input current the record states is in the model, as a current into each input: the class's models have none. An input fed through a large resistance moves by that current times the resistance, as the part's does.
- `OPAMP_AUDIO` has no slew limit. A part on it that states no slew rate either is run with the class's model as it is, and the note says so.
- `OPAMP_IDEAL` is of no part and is always run as it is.
- A record's figures are its sheet's typical ones; one part may differ, and nothing draws an op-amp's in a spread.

A test gives each op-amp that comes with the app its model, measures it in ngspice and holds its gain-bandwidth, slew rate and swing to its record (`every_seed_opamp_is_run_with_the_figures_its_record_states`); the class's models as they are differ from every one of the five.

## Holding a model against its part's record

A model that loads and does what its kind does may still be another part's, or a typical one where the part's sheet gives a range. `daudio models verify NAME` (the tool `models_verify`) measures what the model does and holds it against the record of the part it stands for (`docs/parts.md`). It runs ngspice in the command's own process, needs no backend, and changes nothing.

```sh
daudio models verify QN_SMALL                 # against every part that names it
daudio models verify OPAMP_JFET --part TL072  # against one part's record
daudio models import bc550c.lib --trust vendor --part BC550C   # the same, as it is brought in
```

```
QN_SMALL beside the record of BC550C:
  current gain 279 at 101 µA with 5.61 V from collector to emitter: DIFFERS from the record's 420 to 800
  current gain 351 at 1.00 mA with 5.67 V from collector to emitter: DIFFERS from the record's 420 to 800
  current gain 370 at 9.94 mA with 5.73 V from collector to emitter: DIFFERS from the record's 420 to 800
```

which is a generic model being generic: it is of a class, and a BC550C is the high-gain end of it.

What is measured, each in a circuit of ours (`crates/server/src/modelfigures.rs`) and each saying where:

| Kind | Figure | How | Held against |
| --- | --- | --- | --- |
| `npn`, `pnp` | current gain | at 100 µA, 1 mA and 10 mA, with some 5.6 V from collector to emitter | `gain_min` to `gain_max` |
| `jfet_n`, `jfet_p` | saturation current | the gate at the source, 15 V across it | `idss_min` to `idss_max` |
| | cut-off voltage | the gate voltage at which it carries some ten nanoamperes, on 15 V | `vgs_off_min` to `vgs_off_max` |
| `zener` | zener voltage | at about 5 mA | `zener_voltage`, within the record's `tolerance` or a tenth |
| `opamp` | gain-bandwidth product | wired for a gain of 101 on ±15 V into 10 kΩ: where the response is 3 dB down, times the gain | `gbw` |
| | slew rate | as a follower given a step from −5 V to 5 V: a tenth to nine tenths of the way | `slew` |
| | how far short of each supply the output stops | wired for a gain of two and asked for 20 V, into 10 kΩ | `swing` |
| `triode`, `pentode` | plate current | at the operating point the part's record states, ideal supplies on every electrode | `plate_current` |
| | transconductance | there, from 0.1 V either way on the grid | `gm` (mA/V) |
| | plate resistance | there, from a fiftieth either way on the plate | `plate_resistance` |
| `triode` | amplification factor | the two above together | `mu` |
| `pentode` | screen current | at the point | `screen_current` |
| | screen current with the plate pulled low | the plate at a tenth of the point's | nothing: it says whether the model has it |
| `triode`, `pentode` | grid current | the grid at the cathode through 1 kΩ | nothing: it says whether the model has it |

A figure **agrees**, **DIFFERS**, or the record states none. A range is agreed with inside it. A single figure of a record is a typical one, and a model agrees with it from a third less to a half more; the zener's tenth and this band are ours.

**A tube is measured at its own sheet's point and at no other.** A tube's sheet states its figures at an operating point, and a record keeps it: `point_plate`, `point_grid`, and `point_screen` for a pentode, with what the sheet states there. A record without a point is held against nothing, and the answer says which of them to give; nothing is measured at a point of ours in its place. Where the sheet states the grid's voltage from and to and no one figure, the record keeps both (`point_grid_min`, `point_grid_max`), the model is measured at the middle of the two, and every figure's line says so: the range is the sheet's, the middle is the one point taken.

```
TRIODE_GRID_CLASS beside the record of TRI-TEST:
  plate current 6.41 mA at 250 V on its plate and -2.00 V on its grid: agrees with the record's 6.40 mA
  transconductance 3.82 mA/V at 250 V on its plate and -2.00 V on its grid, from 0.1 V either way on the grid: agrees with the record's 3.80 mA/V
  plate resistance 15.4 kΩ at 250 V on its plate and -2.00 V on its grid, from 5.00 V either way on the plate: DIFFERS from the record's 46.0 kΩ
  amplification factor 58.8 at 250 V on its plate and -2.00 V on its grid, as the two above together: agrees with the record's 60.0
  grid current 74.3 µA with its grid at its cathode through 1 kΩ and 250 V on its plate: the record states none
```

That model and its record are made up for the tests (`fixtures/models/triode-grid-current.lib`). The two figures no record has are there to be read: the triodes that come with the app take under a tenth of a microampere with the grid at the cathode, since their grid conducts through a diode, and Koren's pentodes take the same screen current with the plate at a tenth as at the point, where a made-up one written to give the screen what the plate gives up takes 2.7 times (`a_tubes_model_is_measured_at_its_parts_own_point_and_said_to_play_live_or_not`). The tubes of the seed state no point yet: their sheets' figures have to be typed from the sheets, with where each was read.

### A tube's model and live play

A tube's model that is brought in is also put in a stage of one tube and given to the live engine (`plays_live` in `crates/server/src/models.rs`), and the answer of the import says what came of it:

- **Played live as it is written** where the engine plays every source of it: expressions of voltages with the functions it has (`docs/live.md`). A grid current or a screen current written so is heard as ngspice runs it. A triode whose grid takes current by a three-halves law from 0.4 V under the cathode, driven through 220 kΩ until it does, is within 0.001 dB of ngspice's fundamental and 0.005 dB of its harmonics at 0.1 V, 2 V and 8 V (`a_grid_that_takes_current_is_played_as_ngspice_runs_it`).
- **Not played live**, with the engine's own reason, where it is not: a source that reads a current, a function the engine has not. The model is kept all the same. ngspice runs it, so every analysis and every render is the model's, and live play of a circuit with it is refused. Nothing stands in for it unasked.

What this does not do:

- **It reads no datasheet.** The record is what the catalogue says of the part, typed by somebody or taken from a source the record names. A record that is wrong makes a sound model look wrong, and a part with no record, or a record without the figure, is held against nothing.
- **A record does not say where its figures hold**, and a sheet does: a 2N5088's gain is stated at 100 µA, a BC550C's at 2 mA, a J201's cut-off at 10 nA and 20 V. That is why a gain is measured at three currents and each figure says where it was measured. One of three outside a range is said as it is.
- **A model with no slew limit in it has no slew rate.** What is measured is then its bandwidth's rise, and is far above any sheet's figure; the line says how long the step took.
- Noise, distortion, input current, capacitances, and anything of a MOSFET, a plain diode or an LED are not measured. Of a tube, only what is in the table: not its curves away from the point, its capacitances, or its heater.
- A model that differs is still imported: it did what its kind does. The model's note keeps the outcome and the day (`Held against the record of BC550C on 2027-01-02: gain NOT as the record says.`), and `models verify` says it again whenever it is asked.

`models find --take` does this by itself where the part is in the catalogue.

## A measured JFET

JFETs of one type differ by a factor of several in pinch-off voltage and saturation current, so a typical model cannot say where a stage will bias. `daudio models jfet NAME --vp V --idss I` makes a model of the part on the bench from those two readings: the gate voltage at which it stops conducting, and the current it carries with its gate at its source and 9 V across it. `--channel p` for a P-channel one. It is kept as `measured`, and the check reads the two numbers back from the test circuit.

Only those two are the part's; its capacitances and the rest are typical.

## Where they are kept

Imported models are rows of the table `model` in the projects repository's `bench.sqlite`, so they are versioned with the circuits that use them and `git diff` shows them as text. They are never kept in the app's repository: a vendor's model is the vendor's, and whether it may be passed on is for the owner of the projects repository to find out. Without a license given for a vendor's model, the answer says so.

The backend is the database's one writer, so `import`, `jfet` and `remove` need it running; `list`, `show` and every simulation read the database without it.

`remove` takes an imported model out and writes its text, with what was known of it, to `.trash/models/`. The file is named for the model with anything that is not a letter, a digit, `_`, `-`, `+` or `.` replaced, and is written only if it lies in that directory.

`fixtures/models/` has three models in the forms they come in from outside, written for this repository, which the tests import.
