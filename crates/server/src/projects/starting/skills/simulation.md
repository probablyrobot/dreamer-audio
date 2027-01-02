---
name: simulation
description: Simulate an analog circuit with the daudio tools and read what the analyses say. Covers the operating point, gain and response, distortion, clipping, noise, sweeps of a control, measurements held to targets, comparing before and after a change, the signal generator, the sound library, rendering a clip through the circuit and playing it to the user. Use when the user asks whether a circuit works, what it measures, what a change did, or to hear it.
---

<!-- daudio:skill -->

# Simulating and reading the analyses

The simulator is ngspice, run on the netlist the workbench makes of the circuit. You do not write netlists: `sim_netlist` shows the one it is given, or why there is none, and `sim_list` the analyses kept and the controls they can hold or sweep.

## The order

- Then simulate it. `sim_run` with `op` first: it gives every voltage and what each part dissipates, and a circuit whose operating point is wrong has nothing else worth measuring. It warns of a transistor that is saturated or cut off and of an op-amp output at a rail, by rules of its own that each warning states: a stage meant to run on less than a microamp is called cut off and is not at fault. JFETs, MOSFETs, tubes and diodes are not judged, and a note names the ones it left: look at their voltages yourself. A part dissipating more than it is rated for you must still look for yourself. Fix those before going on. What `op` found also lies over the circuit in the user's window, and is marked stale there once you change the circuit: run `op` again after a change, so that what they see is what is true.
- `ac` for the gain, the band and the impedances; `tran` for distortion with a sine at the level the circuit will see (a guitar is some 100 mV peak, a line source a volt or two: with no `signal` it is 1 kHz at the `level` the input port states, and at 100 mV, a guitar's, where it states none, and says which); a `tran` with no `signal` on a circuit that has no input, an oscillator or a supply, is what it does once its supplies are switched on, with how often it repeats; `transfer` for where a clipping stage bends; `noise` when it matters. Say what you measured, with the numbers, not that it "works".
- To see what a control does, give `sweep` with it. For distortion against level, sweep the sine itself in a `tran`: `{"control": "amplitude", "values": ["10m", "30m", "100m", "300m"]}`; `"frequency"` likewise. What you run is drawn in the user's analysis pane (scope, response, spectrum, distortion, spectrogram), and they can lay a run from before a change under the one after it: to show what a change did, run the same analysis before and after. To measure with a control somewhere else than the circuit has it, give `controls`; do not change the circuit for a measurement.
- To see what warmth does, give `temperature` to `sim_run` (degrees Celsius, 27 if not said) and run the analysis once cold and once hot: the bias of a transistor stage and the threshold of a clipper move by some 2 mV a degree for each junction. Only the semiconductors are moved, each by its own model's figures; resistors, capacitors and tubes are not, the answer says so, and the live model is always at 27 degrees. Say which temperatures you ran, and do not call a circuit stable over temperature from this where its drift would come from a part that is not moved.
- If a run fails, the answer names the net or the part. A net with "no defined voltage" has no path for direct current to the rest of the circuit: give it one.
- An analysis worth repeating after each change is worth keeping: `sim_set` it under a name, and run it by that name. `sim_remove` takes one out.

## The controls

- The user may be turning the knobs themselves, in the analysis pane or on the controls page: `circuit_controls` says where each stands and which are only tried. Every run is made at those positions. To try one yourself, `circuit_controls` with `ref` and `setting`: it is not stored until `keep`, and `back` drops it. To store a position at once, `circuit_edit` with `control`. A measurement (`measure`) is of the stored circuit, not of what is tried.

## Numbers, targets and what a change did

- When you need a number, `measure` gives it without your reading a report: `gain`, `low_corner`, `high_corner`, `input_impedance`, `output_impedance`, `thd`, `harmonic.2`, `output_power`, `clipping`, `headroom`, `max_power`, `noise`, `signal_to_noise`, `supply_current`, `dissipation.Q1`, under 1 kHz at the input port's stated `level`, or 100 mV where it states none, unless you say other. Where you know what feeds the circuit, state it on the input (`level`: a guitar is some 100 mV, a line source a volt or more) rather than in each run; give `power` for a power amplifier. What it cannot give it says, with the reason; do not put a number in its place.
- Write down what the user asked of the circuit as targets (`measure_target_set`: "gain 20 dB within 1", "thd under 0.1 % at 1 W", "dissipation.Q5 under 500 mW") before you change anything, and run `measure_check` after each change. A target that fails is something to tell the user, not to loosen.
- Every measurement is kept with the circuit's hash and the commit. To answer what a change did, `measure_compare` with `a` the commit before (`HEAD`) and `b` left out: the circuit as committed against as it is now. To show what a control does, give `against` with the control somewhere else. Say the numbers from the table; do not recall them.
- `measure_history` reads back what was measured before, `measure_targets` lists the targets and `measure_target_remove` takes one out, when the user no longer asks it.

## Signals: the generator, sounds and clips

- The signal generator gives more than a sine: a `signal` of kind `generator` with a `wave` (`sim_generator` lists them, with the presets). `smpte` or `ccif` in a `tran` gives the intermodulation; `sweep` gives the response and the distortion against frequency from one run, where a sweep of `frequency` would take a run for each; `pluck` and `strum` in a `render` let the user hear the circuit without a clip. Its `level` is written as it is meant: `100mV` a peak, `-10dBV` or `1Vrms` a root mean square. With a `driver` of kind `pickup` it stands in for a guitar.
- The sound library (`sounds_list`) has guitar, bass, piano, drums and a mix for every project; a `signal` of `{"kind": "sound", "name": NAME}` plays one in a `tran` or a `render`. Each brings its level and its source: a guitar taken straight in arrives behind its pickup, a piano behind a line output, so choose the sound the circuit is for (a guitar for a pedal, `mix` or `piano` for a hi-fi amplifier) and do not give a `driver` unless the user's instrument is another. The ones that come with the app are synthesized, not recordings: say so when the user judges a tone by them. When the user wants a real recording, add theirs with `sounds_add`, or find one and `sounds_fetch` it with the licence its source states and who made it; if the source states none, do not fetch it, and say why. A sound whose file is not here says so: `sounds_get` puts it back. `sounds_show` gives one sound in full; `sounds_make` keeps what the generator makes as a sound, `sounds_copy` copies a sound into the project as a clip, `sounds_rename` and `sounds_remove` do what they say, and the last asks the user first.
- To let the user hear it, `audio_add` a clip (`guitar`, `bass` or `music` come with the app, synthesized; or a WAV of their own) and `sim_run` a `render` with it as the `signal`. Say what plays it: `driver` a `pickup` with its resistance, inductance and cable capacitance for a guitar, with `volume` if the guitar's own control matters, or a `line` source; and `load` a `speaker` for a power amplifier. The answer names the WAV files it wrote, what went in and what came out, and their levels; you cannot hear them, so say what you measured and let the user listen. A render of a few seconds takes a while: an amplifier with tubes many times longer than a pedal. `time` shortens it, and `sim_cancel` stops it. A `cabinet` is an impulse response laid over the sound afterwards: the circuit is not loaded by it, and say so when you use one. If the answer says the output passes full scale, give `output_full_scale`. `audio_list` gives the clips the project has, and `audio_make` keeps what the generator makes as one.

## Letting the user hear it

- To play it to them, `play_list` names the sounds the renders gave and `play_start` plays one in their analysis pane, or two in time with each other: what came out against what went in, two settings of a control (a render with a `sweep`), or the same render before and after your change. Give `match` when the two differ in level, or the louder will seem the better; say that you did. `loop` keeps it to the stretch that matters. `sound: "sound:NAME"` plays a sound of the library as it is, and `"clip:FILE"` a clip, before anything is run. The user has the same in the pane: a source bar with Play through the circuit, which makes a render named `play`; a run you make shows there, and theirs is in `play_list`. The answer says what the pane says: if it is waiting for a click, ask the user to press Play there. You still cannot hear it: what you say about the sound comes from what you measured, and what they hear is theirs to say.
- `play_status` says what is played and whether the pane is playing it; `play_stop` stops it.

## What not to do

- Do not say a circuit works: say what you ran and the numbers.
- Do not change the circuit to make a measurement; give `controls`, or try a position.
- Do not put a number where `measure` gave none, and do not loosen a target that fails.
- Do not describe a sound: you cannot hear it.

## The other skills

Each is beside this one, in `.claude/skills/NAME/SKILL.md`. Read the one for the work before starting it.

- `circuit-design`: designing or reworking a circuit and its drawing.
- `parts-and-buying`: the parts catalogue, searching the web for parts, datasheets and models, references, the bill of materials and where to buy.
- `live-play`: playing the circuit live, holding the live model to ngspice, an instrument through it.
- `heat`: what each part dissipates, heatsinks, how warm the box gets.
- `board`: a printed board or a stripboard: footprints, placing, routing, the rules, the files for a maker.
- `chassis`: the enclosure: the box, what goes through its panels, knobs, artwork, its files.
- `production`: the production plan, its gates, the design package, logging built units.
- `circuit-import`: bringing a circuit in from a SPICE netlist, LTspice, KiCad or a published schematic.
