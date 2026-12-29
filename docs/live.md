# Live play

Live play puts a signal through the circuit as it sounds, round and round, so that a knob turned is heard at once. Nothing is rendered: there is no run, no report and no file. It is the fast answer to "what does this knob do", and it is not the simulation: what plays is a **live model** compiled from the circuit's netlist, and ngspice stays the measure it is held to.

```sh
daudio live start                              # the first generator preset, in the analysis pane
daudio live start sound:guitar-riff            # a sound of the library
daudio live start clip:riff.wav --time 2s      # two seconds of a clip of the project
daudio live start '{"wave": "sine", "frequency": "440Hz"}' --native
daudio live start --over 8                     # the model steps 8 times a sample, whatever is advised
daudio live set RV1 0.7                        # turn a knob: a trial position
daudio live status                             # how it is doing, and what the model is made of
daudio live check                              # hold the model to ngspice
daudio live check --over 2                     # the same, stepping twice a sample
daudio live check --levels 0.5mV,5mV,50mV      # the sine at the levels this circuit's input gives
daudio live check --within 2h                  # give it, and each run of ngspice, longer than 30 min
daudio live check --split                      # look for cuts, and hold the split model
daudio live check --whole                      # forget a split
daudio live stop
```

In the analysis pane the source bar has **Live** beside **Play through the circuit**; the controls strip and the `/controls` page turn the knobs as ever. The agent has `live_start`, `live_stop`, `live_status`, `live_set` and `live_check`, which call the same functions.

## What plays

| | |
| --- | --- |
| The signal | The generator's, a sound of the library or a clip of the project, as an analysis's `signal` writes them; at most 30 s, gone round. A sound brings the source behind it (a pickup, a line output), which is put before the circuit's input as it is for a run. |
| The engine | `crates/live` (`daudio-live`): no dependencies, no I/O, 64-bit floating point. The same runtime in two shells. |
| In the pane (`wasm`) | `crates/live-wasm` built for `wasm32-unknown-unknown` with plain exports (`live_init`, `live_model`, `live_load`, `live_set_param`, `live_settle`, `live_input`, `live_output`, `live_process`, `live_over`, `live_delay`, `live_solved`) and no glue, run by a hand-written audio worklet (`web/lib/live-worklet.js`). No threads and no shared memory. The pane must be open, and clicked in once: a page may not make sound before that. |
| Natively (`native`) | `daudio live engine`, a process the backend starts and watches (`crates/server/src/live_native.rs`): the runtime in this computer's audio callback, through `cpal`. It is told what to play on its standard input and goes when that ends. `DAUDIO_LIVE_DEVICE` is `default`, `silent` (the output runs, silence is written) or `none` (nothing is opened; blocks are asked for in time). |
| The rate | The source's own, which may be any rate from 44.1 kHz to 768 kHz (`daudio_core::live::rate_problem`), and not only one of a list: 50 kHz, 64 kHz and 352.8 kHz are played as 48 kHz is. Both ends are limits of ours. Half the rate must be above the 20 kHz a model is held to ngspice up to, and by enough for the filters a model steps through (below), which grow without end as it nears; so 44.1 kHz, the least a sound card usually gives, is the least, and a signal at 32 kHz is refused with that reason and the nearest rate that is taken. The generator is made at 48 kHz in the pane, and natively at the sound output's own rate, to which a sound at another rate is brought. Where the output runs at a rate live play does not take, the native engine asks it for the nearest it gives that is taken, the usual ones (44.1, 48, 88.2, 96, 176.4, 192 kHz) first, and an output that gives none is refused with what it gives. There was a list, of four rates in the engine and six in the backend, and an output at any other was asked for 48 kHz or refused. |
| The stepping | The model steps once, twice, 4 or 8 times a sample (`over`); what is advised for the circuit unless `--over`, the tool's `over` or the pane's **Steps a sample** says another. See below. |

One thing sounds at a time: starting live play stops what was playing of the renders, and the other way round.

## The live model

The compiler (`crates/live/src/compile.rs`) reads the netlist that ngspice is given (`deck.rs`) and writes the circuit's equations by modified nodal analysis: a voltage for each node, a current for each source and for each ideal op-amp's output. A capacitor and an inductor are each a conductance with one remembered number, by the trapezoidal rule. Solved once for a sample's step, that is a single matrix from the state and the input to the next state and the output; playing a sample is one product.

A potentiometer and a switch are kept out of that matrix: each is a conductance between two nodes, and what a change of it does to the whole is a correction of low rank (Woodbury's identity). Turning a knob solves a system as large as the number of controls, not as large as the circuit, at most once every 64 samples, and a knob is followed over 20 ms so that a turn makes no step. A compiled circuit is bytes (`Compiled::to_bytes`); another is put in the place of the one that plays between two blocks.

While it plays nothing is allocated and nothing waited for. A state that has decayed to nothing is set to nothing, so that no arithmetic is done on subnormal numbers.

### Parts that bend a signal

A diode, a bipolar transistor and a JFET are not in that matrix either. Each is a port of it: the voltages across its junctions come out of the matrix, and its currents go in. What the currents are at those voltages is the device's own equations (`crates/live/src/device.rs`), written as SPICE writes them for the part's `.model` card, at 27 degrees:

| Device | Equations | From the card |
| --- | --- | --- |
| diode, LED, zener | Shockley's, with breakdown at `BV` adjusted to `IBV` as SPICE adjusts it; the charge of the junction (`CJO`, `VJ`, `M`, a straight line past half of `VJ`) and of the carriers in transit (`TT`) | `IS`, `N`, `RS`, `CJO`, `VJ`, `M`, `TT`, `BV`, `IBV` |
| NPN, PNP | Gummel and Poon's: both junctions, their leakages, the Early effect and high injection through the base charge; the charge of each junction and of the carriers in transit each way | `IS`, `BF`, `BR`, `NF`, `NR`, `VAF`, `VAR`, `IKF`, `IKR`, `ISE`, `NE`, `ISC`, `NC`, `RB`, `RE`, `RC`, `CJE`, `VJE`, `MJE`, `CJC`, `VJC`, `MJC`, `TF`, `TR` |
| N and P JFET | Shichman and Hodges': the square law with `LAMBDA`, either end as the drain, the two gate junctions and their charges | `VTO`, `BETA`, `LAMBDA`, `RD`, `RS`, `CGS`, `CGD`, `PB`, `IS` |

A series resistance is a resistor of the circuit with a node of its own. A junction's charge is solved with its current: its change over a step is one more current, by the same trapezoidal rule the capacitors are stepped with, so a capacitance that changes with the signal (a transistor that saturates holds hundreds of times what it holds at rest) is what it is at each step. What a card says that is not in the table is named beside the part (`Not taken of it: XTB`), and the model is the one the offline run uses: the netlist's, which is the chosen part's.

At each step the devices' equations are solved by Newton's method (`Runtime::solve`), begun where the last two steps were heading, each step of the solver held to what a junction allows as SPICE's `pnjlim` holds it. The voltages are solved to a microvolt (`WITHIN`), ngspice's own least; a step of the solver shorter than 0.22 mV is its last. It stops at 16 steps (`CAP`): a step of the model it has no answer for keeps the devices' last answer, and is counted and shown (`held`). The compiler finds which devices' currents move which devices' voltages and puts the devices in groups that are solved one after another (`Compiled::blocks`): two clippers with a buffer between them are two small systems and not one. Where a weak path joins them (an op-amp's input resistance does, in the overdrive) they are one group. A device whose currents hardly follow its voltages at the moment (an op-amp's clamps, until it reaches a supply) is left out of the equations for that step.

There is no closed form for a lone diode or a pair back to back: with a series resistance and a charge that changes with the voltage there is none to write, and the solver takes one or two steps for such a circuit.

An op-amp is its model, part by part, where the model is made of what the engine plays: the one that comes with the app (`OPAMP_AUDIO` and its like) is an input resistance and capacitance, a transconductance into a resistor and a capacitor for its gain and its one pole, two diodes that stop it short of its supplies, and an output resistance, so it clips where ngspice's does. One whose model has other parts is taken as ideal, and said to be.

### Valves, and op-amps that slew: a source set by an expression

A valve's model is a subcircuit whose currents are written out: `Bg1 p k I=2*uramp(V(e1))**ex/kg1`. So is the input stage of an op-amp that runs out of current, `I=689u*tanh(1.45*V(inp,inn))`. The engine plays such a source **as it is written** (`crates/live/src/written.rs`): the expression is read once into a short list of steps, and at each step of the solver it is worked out with its change with each voltage it reads, exactly and not by differences. There is no second set of equations for a triode or a pentode in the engine, and no figure of one: Koren's equations are in the model, with the numbers its `.param` line gives them, and ngspice and the live engine run the same text. A model written with other equations (Dempwolf and Zölzer's, with the grid's current as an expression of its own) is played the same way when it is imported; none comes with the app, because no fit of theirs with terms that allow passing it on was found to take.

| | |
| --- | --- |
| What is read | numbers with SPICE's suffixes, the names of the subcircuit's `.param` line, `V(a)`, `V(a,b)`, `+ - * /`, `**` and `^`, brackets and braces, and `abs sqrt exp ln log log10 tanh atan sin cos sinh cosh sgn u uramp pow pwr min max` |
| As ngspice 47 takes them | Each was asked of ngspice and is held to its answer in a test: `log` is the natural logarithm; a power of a negative number is taken where the exponent is whole and is nothing where it is not; `pwr` keeps the base's sign; `u(0)` is a half; powers are taken from the left (`2**3**2` is 64); a minus sign in front binds looser than a power; `exp` stops at 1e99 |
| Where ngspice would stop | The logarithm or the root of a negative number ends a run of ngspice. The engine cannot stop: the logarithm goes on as a straight line below 1e-12, and the root is nothing |
| A voltage set by an expression | `Be1 e1 0 V=...`, read only by other expressions, is put into them: Koren's two lines are one expression of two voltages for a triode and of three for a pentode. A resistor or a capacitor from such a node to ground is left out, there being nothing for it to do |
| A fixed current | `I1 a b 1m` and `B1 a b I=1m`: a current that is always there |
| What is refused, by the part's name and with the reason | an expression of more than 3 voltages, of more than 64 steps, 16 different numbers or 16 deep; one that reads a current, uses a function that is not in the list, or chooses with `? :`; a voltage set by an expression between two nodes neither of which is ground, or with anything on it but what reads it; expressions that read one another in a ring |

The solver treats such a source as any device, with one thing of its own. A stage that levels off either side of one voltage (`tanh`, `atan`), inside a feedback loop, sends Newton's method from one side to the other for ever: so a step of the solver is not let across the voltage at which it turns, and is put at it, from where the solver finds its way on either side (`Device::limit`, `Written::turn`). A valve's expressions have no such place and are stepped as they come. With that the reference circuits are solved with no step held; the preamp driven with 2 V at its input and its gain full up has 8 steps in 192 000 the solver had no answer for, and they are counted and shown like any.

**Tables were not built.** The issue asked for tables for small blocks that no control touches. An expression of a triode takes 175 ns to work out with its three slopes on the computer these figures are from (55 ns for its value alone, written by hand): the three valves of the preamp, in one group because the follower is joined straight to the plate before it, play at 55 % of real time natively at four steps a sample, so a table was not needed to play it. A table of a current over two or three voltages would be a second description of the part beside the one ngspice runs, with an error of its own to state and to hold; that is left until a circuit needs it.

### Stepping more often than the sound

A part that clips makes harmonics above half the rate, and at the sound's own rate they fold back among the notes. So the model may step 2, 4 or 8 times a sample (`crates/live/src/over.rs`): the sound is brought up to that rate by half-band filters (a sinc under Kaiser's window asked for 90 dB; every other tap nothing), goes through the circuit there, and is brought down by the same filters. The first of them works in the gap between 20 kHz and half the sound's rate, and is as long as that gap asks (`over::taps_at`): the fewest taps, from 63 on, with which everything up to 20 kHz goes through within 0.01 dB one way (`over::FLAT`, ours), which keeps what would fold back onto that band some 60 dB down. That is 63 taps from 48 kHz up and 111 at 44.1 kHz. It was 63 whatever the rate, a figure of 48 kHz: at 44.1 kHz a model that stepped more than once lost 1.1 dB at 20 kHz there and back and let a harmonic at 24.1 kHz fold onto 20.1 kHz only 24 dB down, and the check of a small signal did not see it, since it takes the model's gain from the input's own net on and the filters are on both sides of that. The later doublings have 23 and 15 taps at any rate, the sound being under a quarter of theirs. The sound comes out later for it by a whole number of samples: at 48 kHz 31 at twice, 37 at 4 times and 39 at 8 times, under a millisecond; at 44.1 kHz 55, 61 and 63.

What is advised for a circuit is kept with what it is compiled to (`Live::advised`, with its reason in words): once a sample for a circuit with nothing that bends; otherwise the least of 2 and 4 at which the model is within 0.3 dB of itself stepping 8 times (`STEPPED_WITHIN`, ours), and 8 if neither is. Two things are held to that. One is its gain for a small signal from 20 Hz to 20 kHz, from the input's own net on as the check below measures it, with the controls as they stand and with each at each end. The other, for a circuit with parts that bend, is the fundamental and the harmonics of a 1 kHz sine at the three levels the circuit is held at and, at the middle one, with each control at each end: how hard a circuit clips is what decides how much folds back, and no small signal says it. A circuit with nothing that bends steps once only where its gain is within that too: the trapezoidal rule squeezes the top of the band towards half the rate, and a low-pass at 44.1 kHz stepping once was 7 dB out at 20 kHz. Where 8 is advised the advice says how far each lesser number was, for whoever would rather step less often and know what it costs. At 48 kHz the fuzz, the equaliser and the distortion are advised 4, the diode clipper 2, the tone stack once, and the booster, the overdrive, the preamp and the tube amplifier 8. The booster was advised 4 while a sine's harmonics were compared only to the fifth; all of them up to 20 kHz are now (below), and its high ones at 4 are more than 0.3 dB from what 8 gives. Another number may be asked for, and the advice is still said.

Until 29 December 2026 the advice was from the gain up to 10 kHz with the controls as they stood, and nothing else. Circuits that are not ours found it out (below): one clipped 1.6 dB from ngspice at the two steps it was advised and 0.04 dB at eight.

### What each kind is in it

Values come from the netlist, and so from the part chosen for a component where one is chosen: `daudio live status` and the pane list every component with where what it is came from, and say of each that has no part chosen that its value is the circuit's as written.

| Kind | In the live model | Left out, and said |
| --- | --- | --- |
| resistor | its resistance | temperature, noise, the tolerance of the part that is fitted |
| capacitor | its capacitance | series resistance, dielectric nonlinearity and absorption, leakage, temperature, microphonics |
| inductor | its inductance | winding resistance, saturation of its core, the capacitance between its turns |
| potentiometer | its track's resistance and its taper, by the same law the netlist uses, its ends at 1 Ω | the tolerance of its track and of its taper, its noise when turned |
| switch | 10 mΩ closed, 1 GΩ open, as in the netlist | the bounce of its contacts, the part's own contact resistance |
| diode, LED, zener | its model's junction, series resistance, charge and breakdown | its warming and anything else of temperature (it is at 27 degrees), noise, and what its card says besides, named with the part |
| NPN, PNP | its model's two junctions, base charge, series resistances and charges | the change of its base resistance with current, quasi-saturation, the change of its transit time with bias, its substrate, temperature, noise, and what its card says besides |
| N and P JFET | its model's channel, gate junctions, series resistances and charges | what its model says of the channel beyond the square law, temperature, noise, and what its card says besides |
| op-amp | its model part by part where the engine plays every part of it, its input stage's expression as written; one written from a part's own figures has that part's gain-bandwidth, slew rate, swing and input current. `OPAMP_IDEAL`, or a model with parts the engine does not play, is ideal, and said to be | what the model itself leaves out of the part (the ones that come with the app have one pole, no noise, and take nothing from their supplies; each says in the library whether it has a slew limit) |
| triode, pentode | the expressions of its model's sources as they are written, its capacitances, and the diode its grid conducts through | what the model leaves out of the tube: its heater and its warming up, microphonics, noise, ageing and the spread from one tube to the next, and any grid current but what the model's one diode gives |
| rectifier tube | its model's diodes, as diodes | its warming up; the sag of a supply is only what its diodes' resistance gives |
| transformer | its windings as inductors that share a core: the inductances, the resistances and the couplings the netlist gives ngspice, the currents of all the windings from the voltages across all of them | nothing of what ngspice is given; neither has the saturation of its core, the core's losses or the capacitance of its windings |
| MOSFET | refused, by the part's name: the circuit is not played | |

Series resistance of a capacitor and an inductor is on the list because no part's record states one yet and the netlist has no place for it; when it has (M9-03), ngspice and the live model get it from the same line.

## Real parts

Where what a component plays came from is said for each one (`daudio live status`, the pane's list): the model, the part chosen, and, for a diode, a transistor, a JFET, a tube or an op-amp whose part has **live figures** in the catalogue (`docs/parts.md`), how those were got, from what and under what terms. A part that has none says that none is kept.

- A device that names no model plays its part's model. Where the part has none, or no part is chosen, it plays the usual one of its kind (`D_SIGNAL`, `QN_GP`, `JN_MID` and their like), in ngspice too, and is said to, and marked. A zener has no usual one: the voltage it breaks down at is what it is, so one with no model and no part's model is refused by its name, as a simulation refuses it.
- A diode whose model is a subcircuit is played as the subcircuit is written, where the engine plays every part of it. Where a card was fitted to it (`daudio parts live ID`), the card plays in its place and says so with the fit's error; ngspice runs the subcircuit itself, so the check below is of the fit as well.
- **A tube** plays its model, and `daudio parts live 12AX7` keeps beside the part the figures its equations are written with there (`MU`, `EX`, `KG1`, `KP`, `KVB`, the capacitances, the grid's resistor) with whose they are: the ones that come with the app are Koren's, and say so. Somebody with a fit of their own gives its figures with their source (`--given`, device `triode` or `pentode`): they are written as a model with Koren's equations, run in a tube's test circuit, and made the part's model, for ngspice and live alike.
- **An op-amp** is a real part by the figures its own record states: `daudio parts live TL072 --stated` writes a model from its gain-bandwidth (`gbw`) and its slew rate (`slew`), and from its gain at rest, its swing, its input current and its input and output resistance where the record has them (`aol`, `swing`, `ib`, `rin`, `cin`, `rout`). The model is the shape of the ones that come with the app: one pole on a 53 pF capacitor, and an input stage whose current is what charges that capacitor at the slew rate. What the record does not state is ours (100 dB, 1.5 V short of each supply, no input current, 1 MΩ and 3 pF between the inputs, 100 Ω at the output), and each figure that was ours is named in the record. That model is run in an op-amp's test circuit and made the part's, so ngspice runs it too. A swing that is ours is a usual audio op-amp's on 9 V or more, and is not every circuit's: on one supply of 3.3 V it leaves the output 0.3 V, and on 2.7 V its two limits cross and nothing comes out, in ngspice as well, since both run the one model. So wherever such a part is used, what plays says it with the circuit's own supplies (`live::told`): that the 1.5 V is ours and not the part's, what it leaves the output between the supplies the op-amp's pins are on, that where it stops is our figure's doing where that is less than half of them or nothing, and how the part's own is stated (`daudio parts edit ID --set swing=50m`, then `daudio parts live ID --stated`). A gain of two on 3.3 V gives nothing with our swing and 1.98 with 50 mV stated (a test holds both).
- **The ideal op-amp is a model that is chosen**, `OPAMP_IDEAL`: a gain of a million and nothing else, in ngspice as well, for hearing what a circuit owes its op-amp. A component with it is listed as ideal.
- A resistor's, a capacitor's and a potentiometer's part says its tolerance and its taper where it is used. The value that plays is the one written.

### A spread

```sh
daudio live spread                       # 8 draws, a 1 kHz sine of 100 mV
daudio live spread --draws 32 --seed 7 --matched R3,R4 --level 50mV
daudio live spread --ngspice             # every draw run offline too
```

`daudio live spread` and `live_spread` play the circuit with its values drawn within their parts' tolerances (`crates/core/src/spread.rs`, `crates/server/src/spread.rs`) and say how far it moves: its gain at 1 kHz, the shape of its response from 20 Hz to 20 kHz once the gain is taken off, and what a 1 kHz sine comes out as, its level and its distortion. A component is drawn if the part chosen for it states a tolerance; one with no part, or whose part states none, is left as written and listed, and no tolerance is assumed for it. Components said to be matched get the same share of theirs. With `--ngspice` each draw is run offline as well, and its range is said beside the live model's. Nothing is stored: a draw is a circuit in memory, the same every time for the same seed.

The rule of a draw is ours, and is said with every answer: each value evenly within its tolerance. A maker's parts are not spread evenly, and no record says how they are, so the range is a wide one. A transistor's gain and a JFET's pinch-off are not drawn: their parts state a range, and a model has one figure.

The reference overdrive with 5 % resistors, 10 % capacitors and 20 % potentiometer tracks chosen for it (found on 29 December 2026, seed 1, 8 draws, 100 mV): gain at 1 kHz 27.26 dB as written, from 25.77 to 28.74 dB; the response's shape moves by up to 1.32 dB; the sine comes out at 262 mV, from 248 to 279 mV, with 10.08 % distortion, from 9.83 to 10.48 % (its harmonics up to 20 kHz, as a check counts them; to the fifth alone it was 9.92 %). Over three of those draws ngspice gives 26.44 to 28.74 dB and 257 to 279 mV, as the live model does. A test holds both.

## Held to ngspice

`daudio live check`, the pane (once for each circuit that is played) and `live_check` hold the model to ngspice with every part's full model, in two ways (`crates/server/src/live.rs`).

**A small signal** (`live::check`): at five positions of each knob (0, ¼, ½, ¾, 1; every position of a switch), the others as they stand, the frequency response of both from 20 Hz to 20 kHz, the model's about where its devices rest. What is said is the largest difference in decibels up to 10 kHz and from there to 20 kHz, for each position, and whether the circuit **meets the limit: 0.5 dB over the whole of it** (`live::LIMIT`, ours; until 29 December 2026 only up to 10 kHz, with nothing above judged). A position that does not is named.

**A sine**, for a circuit with parts that bend (`live::bent`): 1 kHz at three levels with the circuit as it stands, and at the middle one with each control at each end. ngspice runs the transient at eight times the rate and is brought down to it; the live model plays the same sine. What is said for each is the difference of the fundamental and the largest difference of a harmonic, in decibels, with every harmonic's level and the distortion of both beside it, and how far apart the two waveforms are. The circuit **meets the limit when both are within 0.5 dB** (`live::BENT_LIMIT`). Every figure of this is either the circuit's or a default of ours that is said with the answer and can be asked otherwise:

| | What it is | Asked otherwise |
| --- | --- | --- |
| The limits | 0.5 dB for a small signal and for a sine (`LIMIT`, `BENT_LIMIT`). Ours: no circuit says how near is near enough, and every answer says the limit is ours | not asked: the differences are given, and whoever reads them may hold them to another |
| The levels | 10 mV, 100 mV and 1 V peak, a guitar's, moved to where the circuit starts to bend (`live::levels`). Where it does not bend the largest (1 % of what comes out is harmonics, `BENDS`), all three are raised tenfold at a time until it does, a hundredfold at most: a line stage on 15 V either side is held at 100 mV, 1 V and 10 V. Where it bends the smallest already, they are lowered tenfold at a time until it does not, to a hundredth at most, unless its input is said to be a guitar's pickup, which gives what a guitar gives however much the circuit bends it: a head amplifier with a gain of 4700 is held at 1 mV, 10 mV and 100 mV. The answer says the levels and which of these it was | `--levels 0.5mV,5mV,50mV`, the tool's `levels`. A circuit does not say how large its input is, only what kind of source it is: a phono stage with a gain of a thousand is clean at 10 mV and bends 1 V, so it is held at a guitar's levels, which no cartridge gives, until whoever knows says the levels |
| The sine | 1 kHz (`TONE`) | `--tone 3000`, from 20 Hz to 10 kHz, so that its second harmonic is in the band |
| The harmonics | every one up to 20 kHz, the band a model is judged in (`live::harmonics`): nineteen of a 1 kHz sine, six of 3 kHz. They were the second to the fifth whatever the sine, a number that was nobody's, and nothing a circuit made above 5 kHz was held to anything | follows from the sine |
| The floor | a harmonic more than 40 dB below the fundamental is given and not judged (`FLOOR`). Ours, and the same statement as `BENDS`: 40 dB is 1 %, under which a circuit is not taken to bend the sine | `--floor 60` |
| ngspice's tolerance | `reltol` at 1e-5 (`HELD_AT`), and the run again at 1e-4 (`ASKED_AGAIN_AT`); a harmonic is judged only where the two answers are within 0.1 dB of each other (`AGREES`, ours: a fifth of the limit), and one above the floor on which they are not is given with how far apart they are and counted in the answer. If they differ on the fundamental the sine is said not to meet the limit, since it holds the model to nothing | not asked |
| The time | half an hour for a check and for each run of ngspice in it (`HELD_WITHIN`). Ours: how long a run takes is the circuit's and the computer's. The tube amplifier's fifteen sines take some six minutes on the laptop these figures are from | `--within 2h` |

The tolerance is there because the reference has to be one that ngspice agrees with itself on. At its usual `reltol` of 1e-3 it does for most circuits (the booster and the fuzz at 1 V: 0.02 dB between 1e-3 and 1e-7 at every harmonic above the floor) and does not for the tube amplifier: its fundamental for a 100 mV sine is 39.145 V at 1e-3, 39.409 V at 1e-4, 39.475 V at 1e-5, 39.488 V at 1e-6 and 39.486 V at 1e-7, and its fifth harmonic -22.82, -22.03, -21.85, -21.80 and -21.81 dB (the runs take 3, 8, 17, 31 and 57 s). A model was being held within 0.5 dB of an answer that was 1 dB from itself.

The reference circuits, each stepping as advised and at the levels found for it, in `crates/server/tests/live.rs` and CI's simulations job (found on 29 December 2026):

| Circuit | Rate, steps | To 10 kHz | To 20 kHz | Fundamental | Harmonics | |
| --- | --- | --- | --- | --- | --- | --- |
| `fixtures/live/tone-stack.json` (passive, three knobs) | 48 kHz, 1 | 0.108 dB | 0.110 dB | | | meets |
| | 96 kHz, 1 | 0.028 dB | 0.029 dB | | | meets |
| `fixtures/live/equaliser.json` (an op-amp, two knobs) | 48 kHz, 4 | 0.050 dB | 0.160 dB | | | meets |
| | 96 kHz, 2 | 0.050 dB | 0.160 dB | | | meets |
| `fixtures/live/clipper.json` (two diodes, a knob) | 48 kHz, 2 | 0.000 dB | 0.000 dB | 0.000 dB | 0.000 dB | meets |
| `fixtures/circuits/booster.json` (a transistor, a knob, a switch) | 48 kHz, 8 | 0.003 dB | 0.005 dB | 0.001 dB | 0.057 dB | meets |
| `fixtures/circuits/overdrive.json` (two transistors, two op-amps, two diodes, three knobs) | 48 kHz, 8 | 0.028 dB | 0.153 dB | 0.001 dB | 0.027 dB | meets |
| `fixtures/live/fuzz.json` (two transistors, two knobs) | 48 kHz, 4 | 0.000 dB | 0.006 dB | 0.013 dB | 0.446 dB | meets, by 0.054 dB |
| `fixtures/live/preamp.json` (three triodes, the third a follower joined to the second's plate, a tone stack, five knobs) | 48 kHz, 8 | 0.016 dB | 0.113 dB | 0.001 dB | 0.138 dB | meets |
| `fixtures/live/distortion.json` (an op-amp that slews, at a gain of up to two thousand, clipping at its supplies; two knobs), at 1 mV, 10 mV and 100 mV | 48 kHz, 4 | 0.063 dB | 0.319 dB | 0.000 dB | 0.074 dB | meets |

The harmonics' column is not the one of 27 December, and the rule is why, not the models: every harmonic up to 20 kHz is judged where four were, and the high ones are where stepping shows (the preamp's 0.138 dB is its fifteenth, 39 dB under the fundamental; to the fifth it is within 0.011 dB). The fuzz's 0.446 dB is its eleventh harmonic with the fuzz full up, at the four steps it is advised; as it stands it is within 0.225 dB. That is nearer the limit than a harmonic moves from one build of ngspice to another, so the test holds it within 0.6 dB and leaves whether it meets to the check. The distortion states nothing of what feeds it and bends 10 mV already, so its levels are a tenth of a guitar's.

The small signal's difference is the trapezoidal rule's, which squeezes the top of the band towards half the rate at which the model steps; it is a quarter at twice the rate. Stepping as they were advised until that day, from the gain up to 10 kHz alone, five of these were further out between 10 and 20 kHz, where nothing was judged: the equaliser 0.654 dB (twice a sample, with its treble at either end), the overdrive 0.622 dB and the preamp 0.464 dB (four times), the distortion 1.386 dB (twice, its response already falling at the top), and the tube amplifier 1.734 dB (four times). Each steps twice as often now.

That costs time, and is said here because it is a choice: **the preamp as advised no longer keeps time on the computer it was measured on.** Played by the native engine into nothing, a block of 128 samples takes 2804 µs of the 2667 µs it lasts at eight steps a sample (105 %, 76 overruns) where at four it takes 1442 µs (54 %); in the test browser 3136 µs at eight (118 %) and 1762 µs at four (66 %). At four its gain is 0.35 dB from what eight gives above 10 kHz and 0.464 dB from ngspice, which is within the limit; the advice says the first figure, and `--over 4` plays it so.

**Two real op-amps differ as they do in ngspice.** The distortion with the TL071 and with the OP07, each written from the figures its record states (3 MHz and 13 V/µs; 600 kHz and 0.3 V/µs, the latter from its maker's page), a 3 kHz sine at 10 mV, 100 mV and 1 V (asked for: left to itself this circuit is held a tenth as loud), both stepping four times a sample. At 10 mV the fast one clips at its supplies (18.46 % in ngspice, 18.43 % live) and the slow one has not the gain left at 3 kHz to: it comes out clean (0.04 % and 0.02 %) and 3.42 dB lower in both. At 100 mV both clip, and the slow one's edges are its slew rate's: its fifth harmonic is 3.63 dB below the fast one's in ngspice and 3.28 dB live, its distortion 30.10 % against 36.35 % in ngspice and 29.97 % against 35.45 % live. The fast op-amp's edges are steep enough that what they make above half the rate folds back: at 3 kHz its harmonics are 0.6 to 1.0 dB from ngspice's at two steps a sample (which is what a small signal alone advised for it), 0.42 dB at four and 0.03 dB at eight. A test holds the change from one part to the other.

**Two real parts differ as they do in ngspice.** The clipper with the 1N914's model and with the 1N5817's, a Schottky diode: at 10 mV, 100 mV and 1 V the Schottky's fundamental is 0.590, 1.326 and 7.692 dB below the silicon diode's in ngspice, and the same to a thousandth of a decibel in the live model; the distortion at 100 mV is 0.022 % with the one and 2.981 % with the other in both. A test holds that.

## Splitting a circuit, and power stages: what was tried, and what it showed

Issue 162 asked two things that nobody has published an answer to: whether a circuit can be split into stages that are solved apart, and whether a power stage with its output transformer, or a circuit of the power amplifier's size, can be played in real time. Both were tried and measured on 27 December 2026, on an Apple M-series laptop, at 48 kHz. The short of it: **no circuit became playable that was not, the tube amplifier compiles and is ngspice's for a small and a moderate signal but takes three to five times too long, the power amplifier stays offline, and splitting works as a mechanism but buys almost no time, because the time is not where splitting saves it.**

### Coupled windings

A `K` line of the netlist joins two inductors on one core, and the engine plays them (`cores` in `compile.rs`): the windings of a core are one inductance matrix, own inductances on its diagonal and `k` times the root of the product of two elsewhere, and the current of each winding follows from the voltages across all of them by that matrix's inverse, a trapezoidal companion as an inductor has. Leakage and winding resistance are whatever the netlist says, as for ngspice. A coupling of an inductor that is not there, a coupling over one or not over nothing, and couplings no core could have (two windings each wholly coupled to a third and hardly to each other) are refused, the last by the inductances having no Cholesky root. The known answer is two windings of 10 H and 0.1 H at 0.999 between 1 kΩ and 8 Ω, held to the two windings' equations solved by hand to nine places at 50 Hz, 1 kHz and 10 kHz.

So the tube amplifier (`fixtures/circuits/tube-amp.json`: six triodes, two pentodes, a tone stack, an output transformer of three windings, feedback from the speaker) compiles for the first time: 54 states, 18 devices with 30 voltages between them, all one group.

### A pentode's plate

Driven, it at first had no answer for most steps: the solver went from one side of the pentodes' knee to the other for ever. The rule that keeps a step from crossing the voltage either side of which a `tanh` or an `atan` levels off was only for an expression of one voltage; it is now for one voltage among those an expression reads (`Written::turn`), which is the pentode's plate. With it the solver has an answer for every step at four steps a sample at every level tried, and for all but 10 of 4800 samples at one step a sample and 100 mV in.

### What the two amplifiers measure whole

| | Steps a sample | Of real time, offline, a 1 kHz sine of 1 mV to 100 mV | Steps of the solver for a step of the model |
| --- | --- | --- | --- |
| The tube amplifier | 1 | 93 % to 204 % | 2.0 to 7.1 |
| | 2 | 162 % to 334 % | 2.0 to 5.7 |
| | 4 | 308 % to 497 % | 1.9 to 4.1 |
| The power amplifier, with 10 MΩ to ground from the pins of eleven transistors | 1 | 1192 % to 2139 %, 10 mV to 1 V | 2.0 to 3.6 |
| | 2 | 2172 % to 3208 % | 1.8 to 2.6 |

**The tube amplifier is not playable**: a second of sound takes three to five at four steps a sample, and it is advised eight. Played by the native engine into nothing with a 1 kHz sine of -10 dBV at eight, a block of 128 samples took 53631 µs of the 2667 µs it lasts (2011 %), with 8.5 steps of the solver for a step of the model and 45 steps without an answer, which kept the last (on 27 December, at four: 14172 µs, 531 %, 4.5 steps and an answer for every one): it says so by its overruns, and a test prints the figure and holds nothing to it. Against ngspice, whole and at eight steps (29 December 2026): a small signal within 0.026 dB up to 10 kHz and 0.448 dB from there to 20 kHz over five positions of each of its six knobs, which meets the limit; a 1 kHz sine of 10 mV within 0.001 dB at the fundamental and 0.036 dB at the harmonics, which meets it too. **From 100 mV on it does not**: with the knobs as they stand the fundamental is 0.096 dB off and a harmonic 0.727 dB, at 1 V 0.432 and 6.483 dB, and at 100 mV with a knob at an end as much as 0.350 and 4.863 dB (the last knob full up); two of the twelve knob ends meet it.

Earlier the same day it was said here to meet the limit at 100 mV, at 0.323 dB on one computer and 0.375 dB on another, with a bound of 0.45 in the test because ngspice's own fifth harmonic moved 0.9 dB with its tolerance. Both were the reference's doing. ngspice at its usual tolerance had not settled (the figures are above), and the model, at 39.04 V and -23.12 dB for the fifth harmonic, was near the unsettled answer: it is 0.1 dB and 1.3 dB from the settled one, 39.48 V and -21.81 dB. And only the harmonics to the fifth were judged. ngspice is now run until it agrees with itself, every harmonic up to 20 kHz is judged, and the bound made for this circuit is gone.

**What is left is mostly the stepping still, and is open.** Played at 96 kHz and at 192 kHz stepping eight times, which is sixteen and thirty-two steps of a 48 kHz sample, the model's fundamental for that sine is 39.33 and 39.43 V and its fifth harmonic -22.28 and -21.97 dB: it goes to ngspice's settled answer as it steps more often. Eight steps is the most the engine takes, and this circuit is far from playable at that. Before, at the four steps a small signal alone advised, a harmonic to the fifth was 4.924 dB off at 1 V, and at two 5.902 dB. A test holds the figures as they are, and that it does not meet the limit from 100 mV, so that a change which brings it inside is seen.

**Circuits that are not ours.** The figures above are of the circuits that come with the app. So that none of the engine is tuned to them, `crates/server/tests/any_circuit.rs` generates circuits by a seed (one to four stages between an input and an output: low-pass, high-pass, a potentiometer as a divider, one or two diodes in series each way to the ground, a transistor biased from its collector, an op-amp between supplies either side of the ground, a JFET, a coil, a switched capacitor; values of the E12 series, supplies of 5 to 24 V, the library's models, at one of nine rates, three of them rates no sound card's list has: 50, 64 and 352.8 kHz) and holds each to ngspice the same way, to the limits stated here and to no figure of its own. On 29 December 2026 all of the first forty meet both limits stepping as advised and at the levels found for each: within 0.07 dB of ngspice to 10 kHz and 0.38 dB from there to 20 kHz at every position of every knob, and within 0.01 dB at the fundamental and 0.34 dB at every harmonic up to 20 kHz of a clipped sine (the furthest one transistor at 50 kHz, stepping twice). Twenty-eight step twice and two four times; ten have nothing that bends. What they found on the way is what was changed that day, and each is held by them now:

- Two diodes in series were refused (below).
- The advice on stepping did not know how hard a circuit clips. Stepping twice as a small signal advised, two transistors and a JFET in a row at 96 kHz were 0.70 dB out at a harmonic and 0.02 dB at eight; an op-amp and two JFETs at 48 kHz 1.6 dB, then 0.04.
- Nothing was judged between 10 and 20 kHz: a low-pass and a divider at 44.1 kHz, stepping once, were 7.0 dB from ngspice there. They step twice now and are within 0.38 dB.
- The filters a model steps through were as long as 48 kHz needs whatever the rate. A transistor, an op-amp and a JFET in a row at 44.1 kHz, stepping twice, were 0.74 dB from ngspice at the 20 kHz harmonic of a clipped sine, at four and at eight steps too: the model lost 0.55 dB there each way through the first filter. With the filter as long as the rate asks it is 0.19 dB. It took judging every harmonic up to 20 kHz to see it.
- Full scale going out was four times what goes in whatever the circuit: two of the first twenty-four give 21 and 41 times that, past what the limiter takes a sample to be, and were cut flat by it (below).

Made by hand in the same file: a line stage on 15 V either side, which a volt does not bend and which is held at 10 V, where ngspice finds 15.0 % of distortion and the model is within 0.036 dB at the harmonics; a stage as a power amplifier's, a gain of 23 between 60 V either side, raised likewise; a head amplifier's, a gain of 4700, lowered to 1 mV, 10 mV and 100 mV, where it is clean, bent and clipped and within 0.082 dB, and left at a guitar's levels where its input is a pickup; a phono stage's, a gain of 1000, which stays at a guitar's levels and is held at 0.5, 5 and 50 mV when those are asked (0.011 dB); a stage behind a divider of a hundred, which a hundred volts does not bend and whose answer says its clipping is held to nothing; an op-amp written from a record with no swing, on 3.3 V and on 2.7 V (above); the same on 1.65 V either side, where the op-amp that comes with the app has next to no room (it stops 1.3 V short of each supply, a figure of its kind, and its clamps conduct at rest: a gain of two is 0.57) and is the same in ngspice; and circuits past a model's size, which are told so when they are compiled: more than 64 controls, matrices of more than 262144 numbers, some five hundred capacitors, or any count of the model's written form over the 4096 its reader takes, a control's name of 4097 letters for one (`Compiled::fits`, the limits ours): a model that compiles is one an engine takes, which `fits` holds by writing it and reading it back.

**Two diodes in series play.** The engine solves the linear part of a circuit by itself, and the node between two diodes in series has nothing linear on it. Where a circuit has such a node each diode's junction is split (`device::HELD`): a megohm is written across it in the linear part and taken out of the diode's own current, so that the two together are the diode and the circuit is the same circuit. A known answer holds two diodes of different kinds in series, and one the other way across both, to the one current that goes through the pair (`crates/live/tests/known.rs`), and the generated circuits hold such clippers to ngspice.

**The power amplifier is refused**, by the node between a transistor and the one stacked on it (a node inside `Q5`): a node that only transistors' junctions hold is not split as a diode's is, and is refused by the part's name with this reason. So is a cascode. To measure it all the same, each such transistor's pins were given 10 MΩ to ground, eleven transistors in all, which is not the circuit: so changed, its 61 devices are one group of 116 voltages, and a second of sound takes twelve to thirty-two. It stays offline, and by far.

### A cut

A cut (`Deck::cut`) moves some of what is joined to a node to a copy of the node. The copy has the voltage the node had a step of the model ago, and what the moved things take from the copy is taken from the node a step later: two more states. Nothing is lost at rest, so the circuit comes to the same rest; and the two sides no longer move each other within a step, so their devices may be solved apart. It is the unit delay between stages of the literature, placed by trying. A cut settles only where the far side takes less than the node's own side gives way to: the known answer is 9 kΩ moved from a node that 1 kΩ feeds, which gives the input less a ninth of what came out two steps before and settles to the divider's nine tenths, and 500 Ω moved from the same node, which grows by the root of two a step. `Runtime::grows` says which from the model's own arithmetic, with nothing played.

`daudio_live::propose` (`crates/live/src/split.rs`) looks for cuts by trying: at every node that no source holds, one or two of the things joined to it moved. A cut is kept if the model still settles, if what it does to a small signal at nine frequencies is within 0.1 dB of the whole model's (`SPLIT_WITHIN`, ours: a fifth of the limit), and, put together with the others, if a 1 kHz sine at the three levels the circuit is held at comes out of the split model within a tenth of how it comes out of the whole, sample by sample (`OFF`, ours and wide: it is there to find a cut that goes wrong when the circuit is driven). Cuts are put together nearest first, and each that the others do as well without is taken out again. What it costs is counted as the cube of each group's voltages.

That is a proposal. **A split is played only when ngspice says so**: `daudio live check --split` (and `live_check` with `split`) proposes, then holds the split model exactly as a whole one is held, at five positions of each knob and with a sine at three levels and each knob's ends, against ngspice running the circuit whole. If it meets the limits the backend keeps the cuts in memory, for that model and that number of steps, and the circuit is played split from then on; wherever what the model is made of is said, it is said to be split, cut by cut, and not the circuit as it is. A later check is of the split model, and `--whole` forgets it. Nothing of a split is stored.

### What splitting showed

| Circuit, steps a sample | Groups whole | Groups split | Small signal, split against whole | Against ngspice, whole | Against ngspice, split | |
| --- | --- | --- | --- | --- | --- | --- |
| The preamp, 4 | 9 | 6, 3 (two cuts at its second valve) | 0.003 dB | 0.064 dB; a sine 0.001 and 0.138 dB | 0.245 dB; a sine 0.138 and 2.367 dB | does not meet: not played split (it was, while a harmonic was judged to the fifth: 0.401 dB) |
| Two JFET stages and two clippers (`fixtures/live/stages.json`), 4 | 10 | 1, 1, 3, 1, 2, 2 (seven cuts) | 0.020 dB | 0.000 dB; a sine 0.001 and 0.046 dB | 0.021 dB; a sine 0.001 and 0.027 dB | meets, and is played split when asked |
| The overdrive, 4 | 10 | 2, 4, 2, 2 (four cuts) | 0.001 dB | 0.113 dB | 0.599 dB with the knobs turned | does not meet: not played split |
| The distortion, 2 | 3 | none found | | | | |
| The tube amplifier, 4, cuts judged at rest only | 30 | 9, 3, 14, 2, 2 (eight cuts) | 0.015 dB | a sine at 100 mV 0.015 and 0.098 dB | a sine at 100 mV 9.654 and 14.901 dB, no answer at all with the bass down | fails when driven |
| The tube amplifier, 4, as `propose` is now | 30 | 26, 2, 2 (each output valve's screen) | 0.003 dB | | a sine at 100 mV 0.004 and 0.368 dB | no stage is parted |

Four things came of it.

**A cut that is right at rest is not right when the circuit is driven.** Of 362 cuts of the tube amplifier tried one at a time, 105 keep a small signal within 0.1 dB, and eight of them part it at the places a designer would name: the follower's cathode before the tone stack, the supply of each stage, the output valves' screens and cathodes. Driven with 100 mV that split is 9.7 dB from ngspice: when a valve is cut off its node gives way to almost nothing, and when it conducts hard it takes more than its neighbours give way to, and a cut that waits a step no longer settles. Asked that a loud sine come out as it does out of the whole, the proposer keeps no cut between stages. The literature calls approximate stage splitting an open problem; this is one measured way of being that.

**A proposal made where the knobs stand does not hold with them turned.** The overdrive's four cuts are a thousandth of a decibel from the whole model as its knobs stand and 0.6 dB from ngspice at an end of one. Without ngspice and the knobs to judge by, that split would have been accepted.

**What a cut does wrong is in the high harmonics.** The preamp's split was accepted and played until 29 December 2026: with the harmonics of a sine judged to the fifth it was within 0.401 dB. Its eleventh harmonic at 1 V, 36 dB under the fundamental, is 2.367 dB from ngspice's, and the ninth with its first knob full up 1.757 dB, where the whole model is within 0.138 dB; at eight steps it parts into 3, 3 and 3 and is 1.024 dB off. A cut lets one side see the other a step late, and a step is a larger share of a high harmonic's period. Stages that hardly load each other part cleanly: the two JFET stages and two clippers of the table, a circuit the generator drew.

**And splitting buys almost no time.** The preamp split, as it was played, solves 33 % of what the whole does by the count of cubes, and takes 37.9 % of real time for 38.4 % at 10 mV, 42.7 % for 47.7 % at 100 mV and 56.0 % for 59.1 % at 1 V. The overdrive split, which is not accepted, takes 20.9 % for 25.0 % and 31.0 % for 41.4 %. The tube amplifier in five groups took 201 % for 308 %. The time of a step is mostly not the solving of a group: it is the valves' expressions, each worked out with its slopes at every step of the solver, and the step of the model itself, a dense matrix of some 85 by 86 for the tube amplifier, four times a sample. A split leaves both as they are. What would make the tube amplifier playable is a cheaper step (the model's matrices are mostly nothing, and are multiplied out in full) and cheaper valves (the tables that issue 161 did not build), not cuts.

### A core that saturates

The netlist gives a transformer no saturation, so ngspice has none and neither has the live model: by the rule that the two never differ, saturation has to come into the netlist first. It can be written with what the engine plays already. The known answer is a core whose flux is what a capacitor makes of the primary's volts and whose magnetizing current is a source set by an expression of the flux, a tenth of an ampere a volt-second and 4 kA for its cube, beside coupled windings: ngspice 47 was asked for 50 Hz at 10 V, where the core is hardly bent, and at 40 V, where the output's crest is 3.16 V and not the 3.9 V of the turns, and the engine stepping once a sample is within a hundredth of the crest of each, with an answer for every step. **No circuit file can say that a core saturates yet**: a transformer in `circuit.json` has a ratio and nothing of its core, and what a real output transformer's core does is in no record. That is the next step, with a part's record to say it, and is not done here.

### A stand-in for a circuit that cannot play

Not built. The issue asked for a "freeze": something rendered or trained offline that plays in the circuit's place and is marked as not the circuit. What there is already is the render: `Play through the circuit` runs ngspice on the source and plays the result, which is the circuit and is not live. A stand-in that answers a knob at once would be either the split models above, which is what the check refuses, or a model fitted to ngspice's output, which was not tried. Nothing in the measurements here says it would be cheap to get one that the check would pass.

## Playing an instrument

```sh
daudio live start --input --native --full-scale 1.5V     # the sound input, by the backend's process
daudio live start --input --driver '{"kind":"pickup","resistance":"8k","inductance":"4H","capacitance":"500p"}'
daudio live latency                                      # time the round trip
daudio live record                                       # keep what goes in and comes out
daudio live keep riff                                    # audio/riff-in.wav and audio/riff-out.wav
```

With `--input` (the pane's **Play the input**, `input` of `live_start`) what goes into the circuit is this computer's sound input as it comes, in a signal's place: a guitar in an audio interface.

- **What full scale stands for** is the interface's and its gain knob's, and nothing here can read it. `--full-scale` says it; without, 1 V is assumed and every answer says that it is. The level at which a circuit clips is only as right as this figure.
- **What is before and after the circuit** is modelled as a run models it: `--driver` is a pickup and its cable (`docs/analyses.md`), `--load` what the output drives; without them the circuit's own input and output say. The guitar that is really plugged in sees the interface's input and not the circuit's: the driver puts a pickup's impedance in front of the model, it does not undo what the interface's input did to the real one.
- **In a page** the input is asked for with the browser's echo cancelling, noise suppression and automatic gain off, since each changes what is played, and with the shortest delay it offers; what the browser left on all the same is said with the input's name.
- **By the native engine** the input has a callback of its own, which writes into a ring the output's callback reads, with half a block in hand. The two must run at the same rate: an input that does not give the output's rate is refused, and nothing changes a rate while it plays. A block for which the input had too little ready, or far too much, is counted and said.

### Meters, and the limiter

The engine meters both ends (`daudio_live::Ends`): the largest sample that came in and that went out, of full scale, in `daudio live status` and the pane, a few times a second. A sample that came in at full scale is the interface clipping, not the circuit: it is counted, the pane's lamp turns to `the input clipped`, and the status says to turn the interface's gain down. In the page a meter's reading is of a quarter of a second, and the pane tells the backend of them twice a second: what it tells is the largest since it last did (`livePeaks` in `web/lib/player.js`), so a short sound between two tellings is not missed.

Everything that goes to a sound output goes through a **limiter**, in the page and natively: a sample over 1 dB under full scale is brought to that at once, what follows is turned down with it, and it lets go over a tenth of a second. It is there for whoever listens: a circuit with gain, a knob turned up, a microphone that hears the loudspeaker. It has no setting, and no command, tool or message turns it off: there is no other way from the model to a sound output (`Ends::give`, `live_give`). Its figures are ours. Samples it made smaller are counted and said. A test drives it with noise a hundred times full scale, with infinity and with what is no number; the page's test closes a loop four hundred times as loud from the output back to the input and finds nothing over the ceiling in what was recorded.

### The round trip, measured

`daudio live latency` (`live_latency`, the pane's **Measure the round trip**) plays a probe out of the sound output and times it back in at the input: a 50 ms sweep from 500 Hz to 6 kHz, 12 dB under full scale, in the circuit's place for half a second. Where in what came in the probe lies is found by `daudio-dsp` (`delay::found`), to the sample. The output has to reach the input: a cable from one to the other, or a loudspeaker a microphone hears.

A figure is given only when the probe is found clearly: where it lies must stand 8 times above the other delays, and half of what was heard there must be the probe's. Otherwise the answer is that no round trip was measured, with both figures; a burst of something else, or a probe fainter than the hum it came back in, is not taken for it. The longest round trip that is found is half a second.

The probe goes round the model, so the figure is the sound path's: the output's and the input's buffers, the converters, the cable. What the model's own filters add when it steps more than once a sample (31 to 39 samples) is said beside it. What a browser says of its own delays (`baseLatency`, `outputLatency`, the track's `latency`) is shown as what it says, unmeasured, and is not added to anything.

### Recording

`daudio live record` keeps what goes in and what comes out, for two minutes at most; `daudio live keep [NAME]` stops and writes them as two clips of the project, `NAME-in.wav` and `NAME-out.wav` (`live-1`, `live-2`.. without a name), 32-bit floating point at the rate that played, and says what full scale is of each. What went in is the input's own samples, before the model; what came out is what went to the sound output, after the limiter. A clip is a clip like any other: `clip:riff-in.wav` is a signal for a run or for live play. Only `crates/server/src/audio.rs` writes them; the native engine hands its recording to the backend through a file in the cache, and the pane sends its own.

### What was found, and where

Found on 27 December 2026 on a Mac Studio (M1 Ultra, macOS 27.2):

| Where | What |
| --- | --- |
| The native engine, with a stand-in for the input and for a cable (`DAUDIO_LIVE_DEVICE=none`) | The input plays through the tone stack, its level is metered to the tenth of a decibel, the round trip is found to the sample (672 = the stand-in's 480, a block of 128, and the 64 in hand), and the recording is kept. A test holds all of it. |
| Chrome 156, headless, with Chrome's stand-in for a microphone | The input plays with the three kinds of processing off. With nothing from the output to the input no round trip is given. With a loop of 480 samples made in the page from the output back to the input the round trip is 608 samples: the 480 and the one block of 128 a browser's graph takes to go round a cycle. A test holds all of it. |
| A real interface with a guitar or a cable, natively and in Chrome | **Not run.** Nothing here can plug a cable in, and asking for the microphone from a terminal brings up macOS's own question, which only the user can answer. `daudio live start --input --native` then `daudio live latency` is the whole of it. |
| A Dreamer web pane on macOS (Dreamer 0.30.0, Dreamer Web 0.29.1, Chromium 156) | **Not run, on purpose.** Neither `Dreamer.app` nor the helpers of Dreamer Web state `NSMicrophoneUsageDescription` in their `Info.plist`, and macOS refuses the microphone to a program that does not, and may end it for asking. So a pane is not expected to hear an input there, and asking was not tried in the user's running Dreamer. Where a pane cannot, it says so with the reason the browser gave and points at the native engine, which is the path. |
| A Dreamer web pane on Linux | **Not run:** there was no Linux computer. The pane behaves the same way where the answer is no. |

## How long a block takes

Whoever plays says, twice a second: the mean and the longest time of a block in microseconds against how long the block lasts, how many blocks took longer than they last (overruns), how many samples were over full scale and held to it, and the time a block took before sound started (blocks of the signal through the circuit, one after another, for 30 ms). For a model with parts that bend it says besides how many times a sample the model steps, how many steps the solver took for a step of the model (the mean of the last half second or so, and the most), and how many steps of the model it had no answer for since it started. `daudio live status` and the pane show it in the backend's words (`Heard::told`).

An audio worklet has no fine clock in every browser. Where it has only the calendar's, whose steps are a millisecond, the time before sound starts is still right (it is one long stretch), and the mean while it plays is the share of blocks a step fell in, taken over all the blocks since it started: right on average, and said to be that.

**Three triodes and a tone stack, four steps a sample** (`fixtures/live/preamp.json`, a 1 kHz sine, on an Apple M-series laptop, 27 December 2026; a test of each writes its figure out and holds only what does not depend on the computer):

| Where | A block of 128 samples, of the 2667 µs it lasts | |
| --- | --- | --- |
| The native engine | 1462 µs (55 %), the longest 1704 µs | no overruns; 2.2 steps of the solver for a step of the model, 6 at most, none without an answer |
| WebAssembly, in headless Chrome 156 | about 1752 µs (66 %), by a clock of milliseconds | no overruns; none without an answer |
| The native engine on the runner of this repository's checks, the same day | 2350 µs (88 %) | 54 overruns; none without an answer |

So it plays in both, with a third of the time to spare in the browser on this computer and not much more: a slower computer, or a fourth valve in the same group, would not keep time there at four steps a sample, and the pane would say so by its overruns. The runner of the checks is such a computer: it did not keep time natively, which is why no test holds a figure of this table or a count of overruns. Driven hard with its gain full up the solver takes more steps and the offline measure rises from 41 % to 69 % of real time.

Full scale going out follows the circuit (`live::full_scale`): it is the largest the model gives for a 1 kHz sine as large as the largest that goes in, with its controls as they stand and with each at each end, set just under the limiter's ceiling; and four times what goes in where the circuit gives less (`live::ROOM`), so that a circuit that loses level is as much quieter as it is. More than full scale is held to it by the limiter and counted. The rule is ours. It was four times what goes in for every circuit, and the limiter takes no sample to be more than sixteen times full scale: an amplifier that makes forty volts of a third of one, as the tube amplifier does, was cut flat by that and not by itself. What is full scale going in (the largest of a signal that goes round, or what a sound input's stands for) goes to whoever plays as its own figure (`Source::into`), and is no longer a quarter of the other.
