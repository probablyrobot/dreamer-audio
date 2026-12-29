---
name: live-play
description: Play an analog circuit live with the daudio tools, so the user turns a knob and hears it at once. This is how to start and stop the live model, check it against ngspice, split a large circuit, give a real part its own figures, play a guitar or another instrument through the circuit from the sound input, measure the round trip, record, and try the parts' tolerances. Use when the user wants to hear the circuit as they play or turn a control, or asks how true the live sound is.
---

<!-- daudio:skill -->

# Playing it live

The live model is compiled from the netlist and is not ngspice. It is for the ear and the hand; a render (the skill `simulation`) is the truth where the two differ. The order: `live_start`, read `live_status`, hold it to ngspice with `live_check`, and say the result with whatever you say of the sound.

- To let the user turn a knob and hear it at once, `live_start` plays a signal through the circuit's live model in their analysis pane, round and round; the pane's Live key does the same. It is a model compiled from the netlist, not ngspice: it plays circuits of resistors, capacitors, inductors, potentiometers, switches, diodes, LEDs, zeners, bipolar transistors, JFETs, op-amps, triodes, pentodes and rectifier tubes, each device by the equations of its own model (a tube's and a slewing op-amp's as the model's own expressions are written), with a transformer as its coupled windings, and refuses one with a MOSFET by naming the part, so for that render as before. A large circuit compiles and still cannot keep time (a tube amplifier of eight valves takes several times too long): `live_status` says so by its overruns, and then render. `live_check` with `split` looks for cuts that let the devices be solved in smaller groups and plays the circuit split only if the split model meets the limits against ngspice; it seldom buys much time, a split model is not the circuit, and it is said to be split wherever it plays. An op-amp plays the model it names: to hear a real part's slew rate and bandwidth, `parts_live` with `stated` writes its model from the figures its record states and makes it the part's, for ngspice too; `OPAMP_IDEAL` is only a gain, and is listed as ideal where it plays. It steps as often a sample as is advised for the circuit (a circuit that clips makes less fold back the more often it steps, and takes longer); `over` asks for another number, and is worth lowering if `live_status` says blocks come late. `live_status` says what each part's figures were taken from (the chosen part's model, or the kind's usual one, which is said) and what is left out of each kind, and how many steps the solver takes; `live_check` holds the model to ngspice at five positions of each knob and, for a circuit that clips, with a sine at three levels: fundamental, harmonics and distortion beside ngspice's. The levels are a guitar's moved to where the circuit starts to bend, and the answer says which they are; a circuit does not say how large its input is, so where the user's source is not a guitar (a phono cartridge, a microphone, a line) pass `levels` with what it gives. Say its result with what you say of the sound: where the circuit does not meet the limit, a render is the truth. `live_set` turns a knob as a trial position; nothing is stored until the positions are kept.
- What a real part does in the live model is its model's doing. When the user names a real diode, transistor or JFET: find its model or its figures with `search` and your own fetching, read the terms on the page, bring a model in with `models_import` saying its `source` and `license` as the page states them (a maker's model stays in the projects repository), set it as the part's model with `parts_edit`, and call `parts_live` for the part: the figures are read from a card, or fitted to a diode's subcircuit, and kept with where they came from. `parts_live` with `offered` lists figures that come with the app under their own licences (LiveSPICE's, and two measured germanium transistors); `take` makes one the part's model. Say what you could not find: a part with no model has none, plays the usual model of its kind, and `live_status` says so. Then `live_check`.
- To let the user play an instrument through the circuit, `live_start` with `input` (and `native` for the shortest path: a web pane may not be given the microphone, and says so). Ask what voltage their interface's full scale stands for at its gain; without it 1 V is assumed, said, and the level at which the circuit clips is only as right as that. `live_status` gives the input's and the output's peak levels and says when the input itself clipped: that is the interface's gain, not the circuit. `live_latency` measures the round trip and plays a sweep the user hears, so say so first; it gives a figure only if the output reaches the input (a cable, or a loudspeaker the microphone hears), and otherwise says none was measured: do not give a figure it did not. What goes out goes through a limiter you cannot turn off. `live_record`, then `live_record` with `keep`, writes what went in and what came out as two clips, which are signals for a run (`clip:NAME-in.wav`).
- `live_spread` plays the circuit with its values drawn within their parts' tolerances and says how far gain, response and clipping move. Only components whose chosen part states a tolerance are drawn, so choose parts for the resistors, capacitors and potentiometers first; the rest are listed as left. Give the range with its rule, which is said in the answer: it is a wide one.
- `live_stop` stops it. Stop it when the user is done: it plays round and round until then.

## What not to do

- Do not call the live sound the circuit's until `live_check` has met its limits, and say when it was split.
- Do not give a latency that was not measured, or a clipping level without the interface's full scale.
- Do not play out of the user's loudspeakers, or run a sweep they will hear, without saying so first.

## The other skills

Each is beside this one, in `.claude/skills/NAME/SKILL.md`. Read the one for the work before starting it.

- `circuit-design`: designing or reworking a circuit and its drawing.
- `parts-and-buying`: the parts catalogue, searching the web for parts, datasheets and models, references, the bill of materials and where to buy.
- `simulation`: running analyses, measuring, targets, the signal generator, sounds and listening to a render.
- `heat`: what each part dissipates, heatsinks, how warm the box gets.
- `board`: a printed board or a stripboard: footprints, placing, routing, the rules, the files for a maker.
- `chassis`: the enclosure: the box, what goes through its panels, knobs, artwork, its files.
- `production`: the production plan, its gates, the design package, logging built units.
- `circuit-import`: bringing a circuit in from a SPICE netlist, LTspice, KiCad or a published schematic.
