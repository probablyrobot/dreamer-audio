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
| The rate | The source's own: 44.1, 48, 88.2 or 96 kHz. The generator is made at 48 kHz in the pane, and natively at the sound output's rate, to which a sound at another rate is brought. |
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

### Stepping more often than the sound

A part that clips makes harmonics above half the rate, and at the sound's own rate they fold back among the notes. So the model may step 2, 4 or 8 times a sample (`crates/live/src/over.rs`): the sound is brought up to that rate by half-band filters (a sinc under Kaiser's window asked for 90 dB; 63, 23 and 15 taps, every other one nothing), goes through the circuit there, and is brought down by the same filters. The sound comes out later for it by a whole number of samples: 31 at twice, 37 at 4 times and 39 at 8 times, under a millisecond at 48 kHz.

What is advised for a circuit is kept with what it is compiled to (`Live::advised`, with its reason in words): once a sample for a circuit with nothing that bends; otherwise the least of 2 and 4 at which what the model does to a small signal up to 10 kHz is within 0.3 dB of stepping 8 times (`STEPPED_WITHIN`, ours), and 8 if neither is. The reference overdrive, the booster and the fuzz are advised 4; the diode clipper and the equaliser 2. Another number may be asked for, and the advice is still said.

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
| op-amp | its model part by part where the engine plays every part of it; ideal otherwise, and said to be | what the model itself leaves out of the part (the one that comes with the app has one pole, no slew limit, no bias current, no noise, and takes nothing from its supplies) |
| MOSFET, valve, transformer | refused, by the part's name: the circuit is not played | |

Series resistance of a capacitor and an inductor is on the list because no part's record states one yet and the netlist has no place for it; when it has (M9-03), ngspice and the live model get it from the same line.

## Real parts

Where what a component plays came from is said for each one (`daudio live status`, the pane's list): the model, the part chosen, and, for a diode, a transistor or a JFET whose part has **live figures** in the catalogue (`docs/parts.md`), how those were got, from what and under what terms. A part that has none says that none is kept.

- A device that names no model plays its part's model. Where the part has none, or no part is chosen, it plays the usual one of its kind (`D_SIGNAL`, `QN_GP`, `JN_MID` and their like), in ngspice too, and is said to, and marked.
- A diode whose model is a subcircuit the engine cannot play part by part plays the card fitted to it (`daudio parts live ID`), and says so with the fit's error. ngspice runs the subcircuit itself, so the check below is of the fit as well.
- A resistor's, a capacitor's and a potentiometer's part says its tolerance and its taper where it is used. The value that plays is the one written.

### A spread

```sh
daudio live spread                       # 8 draws, a 1 kHz sine of 100 mV
daudio live spread --draws 32 --seed 7 --matched R3,R4 --level 50mV
daudio live spread --ngspice             # every draw run offline too
```

`daudio live spread` and `live_spread` play the circuit with its values drawn within their parts' tolerances (`crates/core/src/spread.rs`, `crates/server/src/spread.rs`) and say how far it moves: its gain at 1 kHz, the shape of its response from 20 Hz to 20 kHz once the gain is taken off, and what a 1 kHz sine comes out as, its level and its distortion. A component is drawn if the part chosen for it states a tolerance; one with no part, or whose part states none, is left as written and listed, and no tolerance is assumed for it. Components said to be matched get the same share of theirs. With `--ngspice` each draw is run offline as well, and its range is said beside the live model's. Nothing is stored: a draw is a circuit in memory, the same every time for the same seed.

The rule of a draw is ours, and is said with every answer: each value evenly within its tolerance. A maker's parts are not spread evenly, and no record says how they are, so the range is a wide one. A transistor's gain and a JFET's pinch-off are not drawn: their parts state a range, and a model has one figure.

The reference overdrive with 5 % resistors, 10 % capacitors and 20 % potentiometer tracks chosen for it (found on 27 December 2026, seed 1, 8 draws, 100 mV): gain at 1 kHz 27.26 dB as written, from 25.76 to 28.74 dB; the response's shape moves by up to 1.33 dB; the sine comes out at 262 mV, from 248 to 279 mV, with 9.92 % distortion, from 9.69 to 10.32 %. Over three of those draws ngspice gives 26.44 to 28.74 dB and 257 to 279 mV, as the live model does. A test holds both.

## Held to ngspice

`daudio live check`, the pane (once for each circuit that is played) and `live_check` hold the model to ngspice with every part's full model, in two ways (`crates/server/src/live.rs`).

**A small signal** (`live::check`): at five positions of each knob (0, ¼, ½, ¾, 1; every position of a switch), the others as they stand, the frequency response of both from 20 Hz to 20 kHz, the model's about where its devices rest. What is said is the largest difference in decibels up to 10 kHz and from there to 20 kHz, for each position, and whether the circuit **meets the limit: 0.5 dB up to 10 kHz** (`live::LIMIT`, ours). A position that does not is named.

**A sine**, for a circuit with parts that bend (`live::bent`): 1 kHz at 10 mV, 100 mV and 1 V peak with the circuit as it stands, and at 100 mV with each control at each end. ngspice runs the transient at eight times the rate and is brought down to it; the live model plays the same sine. What is said for each is the difference of the fundamental and the largest difference of a harmonic from the second to the fifth, in decibels, with every harmonic's level and the distortion of both beside it, and how far apart the two waveforms are. The circuit **meets the limit when both are within 0.5 dB** (`live::BENT_LIMIT`, ours). A harmonic more than 40 dB below the fundamental is given and not judged (`live::FLOOR`): the two waveforms of the reference circuits are 35 to 75 dB apart, which is where ngspice's own answer stops with its usual tolerances, and so close to that a harmonic is as much the two programs' arithmetic as the circuit.

The reference circuits, each stepping as advised, in `crates/server/tests/live.rs` and CI's simulations job (found on 27 December 2026):

| Circuit | Rate, steps | To 10 kHz | To 20 kHz | Fundamental | Harmonics | |
| --- | --- | --- | --- | --- | --- | --- |
| `fixtures/live/tone-stack.json` (passive, three knobs) | 48 kHz, 1 | 0.108 dB | 0.110 dB | | | meets |
| | 96 kHz, 1 | 0.028 dB | 0.029 dB | | | meets |
| `fixtures/live/equaliser.json` (an op-amp, two knobs) | 48 kHz, 2 | 0.204 dB | 0.654 dB | | | meets |
| | 96 kHz, 2 | 0.050 dB | 0.160 dB | | | meets |
| `fixtures/live/clipper.json` (two diodes, a knob) | 48 kHz, 2 | 0.000 dB | 0.000 dB | 0.000 dB | 0.000 dB | meets |
| `fixtures/circuits/booster.json` (a transistor, a knob, a switch) | 48 kHz, 4 | 0.034 dB | 0.049 dB | 0.007 dB | 0.150 dB | meets |
| `fixtures/circuits/overdrive.json` (two transistors, two op-amps, two diodes, three knobs) | 48 kHz, 4 | 0.113 dB | 0.622 dB | 0.002 dB | 0.021 dB | meets |
| `fixtures/live/fuzz.json` (two transistors, two knobs) | 48 kHz, 4 | 0.000 dB | 0.006 dB | 0.014 dB | 0.139 dB | meets |

The small signal's difference is the trapezoidal rule's, which squeezes the top of the band towards half the rate at which the model steps; it is a quarter at twice the rate. The equaliser, which did not meet the limit while its op-amp was ideal and it stepped once a sample (0.834 dB), does now that it steps twice.

**Two real parts differ as they do in ngspice.** The clipper with the 1N914's model and with the 1N5817's, a Schottky diode: at 10 mV, 100 mV and 1 V the Schottky's fundamental is 0.590, 1.326 and 7.692 dB below the silicon diode's in ngspice, and the same to a thousandth of a decibel in the live model; the distortion at 100 mV is 0.022 % with the one and 2.981 % with the other in both. A test holds that.

## How long a block takes

Whoever plays says, twice a second: the mean and the longest time of a block in microseconds against how long the block lasts, how many blocks took longer than they last (overruns), how many samples were over full scale and held to it, and the time a block took before sound started (blocks of the signal through the circuit, one after another, for 30 ms). For a model with parts that bend it says besides how many times a sample the model steps, how many steps the solver took for a step of the model (the mean of the last half second or so, and the most), and how many steps of the model it had no answer for since it started. `daudio live status` and the pane show it in the backend's words (`Heard::told`).

An audio worklet has no fine clock in every browser. Where it has only the calendar's, whose steps are a millisecond, the time before sound starts is still right (it is one long stretch), and the mean while it plays is the share of blocks a step fell in, taken over all the blocks since it started: right on average, and said to be that.

Full scale going out is four times the largest voltage that goes in, so that a circuit with gain has room; more than that is held to full scale and counted.
