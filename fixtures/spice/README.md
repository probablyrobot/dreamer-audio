# Reference circuits

Three circuits of the kinds the workbench is for, as SPICE netlists. They are test fixtures: they load the simulator the way real designs do, and later issues check netlist generation and analyses against them.

| File | What | Size |
| --- | --- | --- |
| `overdrive.cir` | Op-amp overdrive pedal: input buffer, clipping amplifier with diodes in its feedback loop, active tone control, output buffer | 2 transistors, 2 op-amps, 2 diodes; 41 elements |
| `tube-amp.cir` | 50 W tube guitar amplifier: two input triodes, gain stage and cathode follower, tone stack, long-tailed-pair phase inverter, push-pull EL34s, output transformer, loudspeaker, supply filter chain | 6 triodes, 2 pentodes; 96 equations |
| `power-amp.cir` | Hi-fi power amplifier: complementary cascoded differential inputs, buffered and cascoded voltage amplifier, triple emitter follower with 14 output pairs, current limiting | 55 transistors; 287 equations |

Each file is the circuit alone: no source, no analysis and no `.end`. A test bench includes `crates/core/models/generic.lib` (the models that come with the app) and the circuit, drives node `in`, and reads node `out` (the pedal) or `spk` (the amplifiers). `tools/ngspice-bench.py` is one such bench.

## Sources

**Overdrive.** The topology and values follow the Ibanez TS808 as published and analysed in R.G. Keen, "The Technology of the Tube Screamer" (geofex.com) and ElectroSmash, "Tube Screamer Analysis" (electrosmash.com). The transistors, diodes and op-amp are this repository's generic models, and the pots are parameters (`drive`, `tone`, `level`). The tone control's two 220n return to the ground, as published; a test holds the clipping amplifier to the published gain and corners (`crates/server/tests/known_answers.rs`).

**Tube amplifier.** The topology and values follow the Marshall JTM45 and 1987 as in their widely published factory schematics, with both channels driven together. Simplifications: the rectified supply is a DC source behind its resistance (so the rails sag under load without a mains-frequency source in every run), the output transformer is three coupled inductors with winding resistance, and the loudspeaker is a voice coil with one resonance. The tubes use the equations and parameter sets of Norman Koren, "Improved vacuum tube models for SPICE simulations", Glass Audio 8(5), 1996 (normankoren.com).

**Power amplifier.** Written for this repository. It is in the style of the fully complementary designs described by W. Marshall Leach ("Low TIM" amplifier) and by Douglas Self in *Audio Power Amplifier Design*, and is a copy of neither. It idles at about 38 mA per output transistor and has a gain of 23.

## Models

`crates/core/models/generic.lib` holds parameter sets written for this repository, in the range of the part families named in its comments. They are not vendor models and do not claim to match a datasheet.

## Checked with ngspice 47

| | Overdrive | Tube amplifier | Power amplifier |
| --- | --- | --- | --- |
| Operating point | reference 4.49 V | 39 mA per EL34, B+ 463 V | output 4.5 mV, 0.58 A idle |
| Gain at 1 kHz | | 72 dB to the loudspeaker | 26.8 dB, flat 20 Hz to 20 kHz |
