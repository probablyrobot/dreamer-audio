---
name: heat
description: Work out with the daudio tools what each part of a circuit dissipates, how warm it gets, which heatsink it needs, and how warm the air inside the box and its outside get. Use for any output device, driver, regulator, power resistor or tube, when the user asks whether something runs too hot or which heatsink to fit, and before a design with power in it is called done.
---

<!-- daudio:skill -->

# Heat

Anything that dissipates more than a little gets looked at with `heat_show` before the design is called done: output devices, drivers, regulators, power resistors, a tube's plate. It runs the circuit and says, device by device, the watts, the share of what it may take, the junction's temperature and a state (`fine`, `warm`, `over`, `unknown`), and for each heatsink the most K/W it may have.

- The watts are the run's. Never type one in, and never work one out yourself in place of asking.
- At rest is not enough for an amplifier. Say what full power is with `heat_edit` (`{"op": "signal", ...}`: a sine whose amplitude is the input's peak voltage just under clipping, which `measure` gives as `clipping`), and the run then tries several levels under it and keeps the worst: a class AB stage is warmest near two thirds of full swing.
- The temperatures need the parts' records: `tj_max`, `rth_jc`, `rth_ja`, or a `power` rating. Choose a part for each device that matters (`circuit_edit`, setting its `part`); where the record lacks a figure, read it from the datasheet and add it with `parts_edit`, recording the datasheet with `ref_add`. A thermal resistance is never estimated: `unknown` is the honest answer until a source gives one. A catalogue older than this version may lack the heatsinks, the materials and the thermal figures that come with it: when heat or an enclosure says `unknown` for something as common as a TO-220's `rth_jc` or `ALUMINIUM-DIECAST`, `parts_seed` says what there is to take, and with `add` and the user's word takes it.
- Put devices on a heatsink with `{"op": "sink", ...}`; several on one share its rise. To choose, use `try` in `heat_show`: it makes the change for that answer only, so you can compare heatsinks, a warmer room (`ambient`) or another signal and keep only what you decide on.
- With a board or an enclosure in the project, `heat_show` goes on to where the heat ends up: the copper about each part, the air inside the box, its walls, and the outside against what a hand can touch (55 °C for metal), with how long it takes to warm up. Say what is true of the build with `heat_edit`: a heatsink that stands outside the box (`"outside": true` in its `sink`), a device bolted to a wall (`{"op": "fix", "devices": [...]}`), which only cools it if the wall is metal. Then try what would help, on the side it belongs to: vents, a finish or a material with `enclosure_edit`, a pour or a via under a hot part with `board_edit`, and read `heat_show` again. `circuit_picture`, `board_picture` and `enclosure_picture` with `"overlays": ["heat"]` mark each part the same way: its watts and the share of what it may dissipate, and for a part that is near or over its rating (`△ near`, `▲ over`) or has none (`? ... no rating`) also the rating, its temperature and which judgement that is (`judged in room air` or `judged as mounted in this box`, which `heat_show` says too for each part judged twice); the enclosure's also shows the heatsinks, the box and the vents with what they take away. The legend under the picture says the scale and the signal, supply and air the figures are for: read it before saying what a colour means.
- `heat_show` ends with `in short:`, what it all comes to: that all is cool, or what is over and near, then the watts in the box, the air inside, the outside against what may be touched and the hottest part. Start from that line when you tell the user.
- Tell the user the answer with what it rests on, which `heat_show` prints under it: it is a chain of thermal resistances, good to some ten kelvin, in still air at the stated temperature, with a steady sine. Do not give a temperature as exact, and say when a device is `unknown` instead of leaving it out.

## The other skills

Each is beside this one, in `.claude/skills/NAME/SKILL.md`. Read the one for the work before starting it.

- `circuit-design`: designing or reworking a circuit and its drawing.
- `parts-and-buying`: the parts catalogue, searching the web for parts, datasheets and models, references, the bill of materials and where to buy.
- `simulation`: running analyses, measuring, targets, the signal generator, sounds and listening to a render.
- `live-play`: playing the circuit live, holding the live model to ngspice, an instrument through it.
- `board`: a printed board or a stripboard: footprints, placing, routing, the rules, the files for a maker.
- `chassis`: the enclosure: the box, what goes through its panels, knobs, artwork, its files.
- `production`: the production plan, its gates, the design package, logging built units.
- `circuit-import`: bringing a circuit in from a SPICE netlist, LTspice, KiCad or a published schematic.
