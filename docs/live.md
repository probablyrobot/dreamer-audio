# Live play

Live play puts a signal through the circuit as it sounds, round and round, so that a knob turned is heard at once. Nothing is rendered: there is no run, no report and no file. It is the fast answer to "what does this knob do", and it is not the simulation: what plays is a **live model** compiled from the circuit's netlist, and ngspice stays the measure it is held to.

```sh
daudio live start                              # the first generator preset, in the analysis pane
daudio live start sound:guitar-riff            # a sound of the library
daudio live start clip:riff.wav --time 2s      # two seconds of a clip of the project
daudio live start '{"wave": "sine", "frequency": "440Hz"}' --native
daudio live set RV1 0.7                        # turn a knob: a trial position
daudio live status                             # how it is doing, and what the model is made of
daudio live check                              # hold the model to ngspice
daudio live stop
```

In the analysis pane the source bar has **Live** beside **Play through the circuit**; the controls strip and the `/controls` page turn the knobs as ever. The agent has `live_start`, `live_stop`, `live_status`, `live_set` and `live_check`, which call the same functions.

## What plays

| | |
| --- | --- |
| The signal | The generator's, a sound of the library or a clip of the project, as an analysis's `signal` writes them; at most 30 s, gone round. A sound brings the source behind it (a pickup, a line output), which is put before the circuit's input as it is for a run. |
| The engine | `crates/live` (`daudio-live`): no dependencies, no I/O, 64-bit floating point. The same runtime in two shells. |
| In the pane (`wasm`) | `crates/live-wasm` built for `wasm32-unknown-unknown` with plain exports (`live_init`, `live_model`, `live_load`, `live_set_param`, `live_settle`, `live_input`, `live_output`, `live_process`) and no glue, run by a hand-written audio worklet (`web/lib/live-worklet.js`). No threads and no shared memory. The pane must be open, and clicked in once: a page may not make sound before that. |
| Natively (`native`) | `daudio live engine`, a process the backend starts and watches (`crates/server/src/live_native.rs`): the runtime in this computer's audio callback, through `cpal`. It is told what to play on its standard input and goes when that ends. `DAUDIO_LIVE_DEVICE` is `default`, `silent` (the output runs, silence is written) or `none` (nothing is opened; blocks are asked for in time). |
| The rate | The source's own: 44.1, 48, 88.2 or 96 kHz. The generator is made at 48 kHz in the pane, and natively at the sound output's rate, to which a sound at another rate is brought. No oversampling yet: a circuit of linear parts makes nothing above the band to fold back. |

One thing sounds at a time: starting live play stops what was playing of the renders, and the other way round.

## The live model

The compiler (`crates/live/src/compile.rs`) reads the netlist that ngspice is given (`deck.rs`) and writes the circuit's equations by modified nodal analysis: a voltage for each node, a current for each source and for each ideal op-amp's output. A capacitor and an inductor are each a conductance with one remembered number, by the trapezoidal rule. Solved once for a sample's step, that is a single matrix from the state and the input to the next state and the output; playing a sample is one product.

A potentiometer and a switch are kept out of that matrix: each is a conductance between two nodes, and what a change of it does to the whole is a correction of low rank (Woodbury's identity). Turning a knob solves a system as large as the number of controls, not as large as the circuit, at most once every 64 samples, and a knob is followed over 20 ms so that a turn makes no step. A compiled circuit is bytes (`Compiled::to_bytes`); another is put in the place of the one that plays between two blocks.

While it plays nothing is allocated and nothing waited for. A state that has decayed to nothing is set to nothing, so that no arithmetic is done on subnormal numbers.

### What each kind is in it

Values come from the netlist, and so from the part chosen for a component where one is chosen: `daudio live status` and the pane list every component with where what it is came from, and say of each that has no part chosen that its value is the circuit's as written.

| Kind | In the live model | Left out, and said |
| --- | --- | --- |
| resistor | its resistance | temperature, noise, the tolerance of the part that is fitted |
| capacitor | its capacitance | series resistance, dielectric nonlinearity and absorption, leakage, temperature, microphonics |
| inductor | its inductance | winding resistance, saturation of its core, the capacitance between its turns |
| potentiometer | its track's resistance and its taper, by the same law the netlist uses, its ends at 1 Ω | the tolerance of its track and of its taper, its noise when turned |
| switch | 10 mΩ closed, 1 GΩ open, as in the netlist | the bounce of its contacts, the part's own contact resistance |
| op-amp | ideal: no input current, and whatever output keeps its inputs equal | everything but its feedback: no limit of gain or bandwidth, no rails to clip at, no slew rate, no bias current, no noise |
| diode, transistor, JFET, MOSFET, valve, transformer | refused, by the part's name: the circuit is not played | (M9-02) |

Series resistance is on the list because no part's record states one yet and the netlist has no place for it; when it has (M9-03), ngspice and the live model get it from the same line.

## Held to ngspice

`daudio live check`, the pane (once for each circuit that is played) and `live_check` run `live::check` (`crates/server/src/live.rs`): at five positions of each knob (0, ¼, ½, ¾, 1; every position of a switch), the others as they stand, the frequency response of the live model and of ngspice with every part's full model, from 20 Hz to 20 kHz. What is said is the largest difference in decibels up to 10 kHz and from there to 20 kHz, for each position, and whether the circuit **meets the limit: 0.5 dB up to 10 kHz** (`live::LIMIT`, ours, and a first figure). A position that does not is named.

The reference circuits, in `crates/server/tests/live.rs` and CI's simulations job (found on 27 December 2026):

| Circuit | Rate | To 10 kHz | To 20 kHz | |
| --- | --- | --- | --- | --- |
| `fixtures/live/tone-stack.json` (passive, three knobs) | 48 kHz | 0.108 dB | 0.110 dB | meets |
| | 96 kHz | 0.028 dB | 0.029 dB | meets |
| `fixtures/live/equaliser.json` (active, two knobs) | 48 kHz | 0.834 dB | 2.401 dB | does not, with the treble at either end |
| | 96 kHz | 0.195 dB | 0.608 dB | meets |

The difference is the trapezoidal rule's, which squeezes the top of the band towards half the rate; it is a quarter at twice the rate. The equaliser shows it only with its treble knob at an end, where the response is steepest at the top (0.02 dB at a quarter and three quarters). The op-amp taken as ideal costs two thousandths of a decibel there. Oversampling (M9-02) is what brings the first down.

## How long a block takes

Whoever plays says, twice a second: the mean and the longest time of a block in microseconds against how long the block lasts, how many blocks took longer than they last (overruns), how many samples were over full scale and held to it, and the time a block took before sound started (blocks of the signal through the circuit, one after another, for 30 ms). `daudio live status` and the pane show it in the backend's words (`Heard::told`).

An audio worklet has no fine clock in every browser. Where it has only the calendar's, whose steps are a millisecond, the time before sound starts is still right (it is one long stretch), and the mean while it plays is the share of blocks a step fell in, taken over all the blocks since it started: right on average, and said to be that.

Full scale going out is four times the largest voltage that goes in, so that a circuit with gain has room; more than that is held to full scale and counted.
