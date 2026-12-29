---
name: circuit-import
description: Bring an existing circuit into a dreamer-audio project with the daudio tools. It may come from a SPICE netlist, an LTspice schematic (.asc), a KiCad schematic (.kicad_sch), or a published schematic found on the web and transcribed from its picture, with its source on record and checked by simulation before it is trusted. Use when the user has a file of a circuit, names a published circuit to study, or asks to import or convert one.
---

<!-- daudio:skill -->

# Bringing a circuit in

An import goes into a project that has no circuit yet. Whatever the form, the order is the same: try it dry, read what was left out and what is to find, bring it in with its source, make it run, and check it against where it came from.

## A netlist

When the circuit the user wants is already a SPICE netlist, do not type it in: fetch the file, make a project, and `import_spice` it, with `source` the address it came from. Try it with `"dry_run": true` first and read the answer.

- `left out` is what it could not take, by name and line. A subcircuit or a transistor whose model nothing identifies needs its kind said: `"kinds": {"TL072": "opamp", "2N5457": "jfet_n"}`. A behavioural or controlled source has no part here: say so to the user, and build what it stood for with `circuit_edit` if the circuit needs it.
- `to find` is the models that are named and are nowhere. Find each, bring it in with `models_import`, or set the component's `model` to one the library has that is like it, and say which you did.
- If it does not find the input or the output, say the nodes with `input` and `output`.
- What it took its own way is under `taken`: a potentiometer made of two resistors, a transformer made of coupled inductors, the nets it took as rails, and any net fed from a supply with a capacitor to the ground that it did not take as one, with the frequency the two turn at (give such a net the class `supply` if it is a rail all the same). Read it; a transformer's value holds the file's own inductance, winding resistances and coupling (`4H rp=50 rs=60 k=0.99`), and where the file couples windings of one kind differently it says so.
- The stages are named after their devices (`About Q1`). Rename them for what they do (`rename_stage`), then look at each with `circuit_picture` and tidy as you would a circuit you built. The output's load is a placeholder of 1 GΩ: set what the circuit really drives.
- It is somebody else's design: say so in the circuit's description, and that it came from a netlist.

## An LTspice schematic

An `.asc` file is brought in with `import_ltspice`, and everything said of a netlist above holds: it is read as the netlist LTspice would make of it. What differs:

- The parts are where the file has them, on this grid, with their wires drawn again, and no stages are cut. Look at it with `circuit_picture` before changing anything: the user knows this drawing. Add stages as you come to understand it (`add_stage`, then `set` each part's `stage`); `tidy` would lay it out anew and lose the drawing, so do not run it on the whole circuit unless the user asks.
- A symbol that is not one of LTspice's own (`left out` says `whose pins are not known here`) needs its `.asy` file: it usually comes with the schematic. Fetch it and give it in `symbols`. Without it, what is drawn with that symbol is not in the circuit: say so.
- What only LTspice has is under `taken` or `left out`: a part's series resistance (`Rser=`), a behavioural source, a switch, a device with no model chosen (`NPN`, `D`). For the last, set the component's `model` to one the library has.
- LTspice's own models (`UniversalOpamp2`'s `level2`, `opamp`) are not here: `to find` lists them. Set the component's `model` to a library opamp that is like what the designer meant, and say which.
- The directives for analyses (`.tran`, `.ac`, `.step`) are not taken. If the user wants what the file ran, say it with `sim_set`.

## A KiCad schematic

A `.kicad_sch` file is brought in with `import_kicad`. Give the first sheet; the sheets inside it are read from the files beside it, so fetch them all into one directory first. Try it with `dry_run` and read the answer:

- `left out` lists every symbol that is no kind of part here, with the nets it was on: connectors, switches, regulators. Decide for each whether the circuit needs something in its place (a jack is the input or the output port; a regulator may be a supply port at its output) and say what you did.
- A transistor whose symbol does not say which way it conducts is left out until you say: `kinds: {"BC550": "npn"}`, by the part's value. Look the part up; do not guess.
- `no ground was found` means that no net is called `GND` (or `0`, `GNDREF`, `GNDA`, `GNDD`, `Earth`): the circuit would come in with no ground. Read the schematic for the net everything returns to and bring the file in again with `ground: "NAME"`.
- A power net whose name has no voltage (`VCC`, `B+`, `HT`) is a rail with no supply port: ask the user or read the schematic's notes, then `add_port`.
- A reference that is none here (`Q1A`, `Q2_1`) is given one that is, and the answer lists which became which.
- `to find` lists the models: a KiCad schematic names parts, and holds no models. Find each as for a netlist.
- `parts` says what went into the catalogue from the symbols' fields. That needs the backend.
- The parts are where the file has them and each sheet is a stage; as with an LTspice schematic, do not `tidy` the whole circuit unless the user asks.
- A potentiometer is a control at its middle, called by its reference: give it its name (`control` sets it again) once you know what it does.

## Pulling a published circuit

"Get me the schematic of X and let's study it." The circuit is somebody else's: it comes into a project of its own, with its source on record, and it is not trusted until it has been checked.

1. **Find the source, and read it.** Search (`daudio search`, or your own tools), then fetch the page or the repository. Some sites refuse a program: a `403` or `404` for a page that a search just found is that, and trying again does not help. Take another source, or ask the user to save the page or the picture and give you the file. Never fill in a circuit from memory in place of a source you could not read.
2. **Prefer a form a program wrote.** Look beside the picture for a netlist (`.cir`, `.net`), an LTspice schematic (`.asc`) or a KiCad one (`.kicad_sch`, with every sheet): a repository of the project often has one. Bring it in with `import_spice`, `import_ltspice` or `import_kicad`, with `source` its address; the sections above say what each answer means. The import records the origin itself.
3. **Else transcribe the picture.** Look at it (read the image file), then build the circuit with `circuit_edit`, stage by stage, as "Build in stages" says: one list of operations for each stage, each part with its value as printed. Say first where it came from: `{"op": "origin", "source": ADDRESS, "how": "transcribed"}`. From then on the circuit says `unverified` at its head. What a picture does not show, do not make up: which end of a potentiometer is pin 1, a transistor's pinout, a value that cannot be read. Choose, and say in `notes.md` that you chose.
4. **Make it run.** A published circuit names real parts, and the library has stand-ins: `models_list` says which generic model is like which part (`QN_GP` for a BC108, `OPAMP_AUDIO` for an audio op-amp). Set each `model`, and say in `notes.md` which stand-in is for what. A connector that was left out is where a port goes; a regulator or a rail splitter that was left out is a supply port at what it gives. An input port needs its `source` and an output its `load`. A supply's `voltage` is written as text: `"9"`.
5. **Check it against the source, by simulating.** Run `op`, then `ac`:
   - Voltages the source prints (on the schematic, or in its text) against the run's, net by net.
   - Where it prints none, what the circuit must do by its own values: a stage's gain from its resistors, a corner from a resistor and a capacitor, a rail at half the supply, a transistor neither cut off nor saturated. A trimmer is there to be set: sweep it and see that the point the source names is within its range.
   - If the source has a file as well as a picture, bring the file into a second project and compare part by part.
   A voltage far off is nearly always a wrong connection or a part the other way round: read the picture again there before changing a value.
6. **Say what was checked.** Only when the figures agree: `{"op": "checked", "what": "Q2's collector at 4.7 V against mid-supply; first stage 20.0 dB against 20.0 dB from 47k and 4.7k"}`, with the figures. That takes `unverified` away. If they do not agree and you cannot find why, leave it unverified and tell the user what differs.
7. **Write it down** in `notes.md` under `Sources`: whose design it is, the address, the day, the licence if the source states one (and that none is stated, if so), what was left out, which stand-in models were used, and what was checked. Record the page with `ref_add`.

A pulled circuit is for study. It is not yours to publish: say so if the user asks to share it.

## When it is the reference for a new circuit

When the user wants a circuit like the one brought in, the import is the reference and stays as it is, in its own project: do not change it into the new circuit. Start a second project for theirs and follow "A circuit like another" in the skill `circuit-design`: the same stages and kinds, values near the reference's, each departure listed with its reason, and the two held against each other by the same analyses before it is called done. A reference that is still `unverified` is checked against its source first, or the comparison is with your reading of a picture and not with the circuit. What its source's licence allows is what may be taken from it: say in the new project's `notes.md` where the reference came from and under what terms.

To start from something that is free to change instead, `daudio projects templates` lists the circuits that come with the app, and `daudio projects new NAME --template TEMPLATE` starts a project from one: those are nobody else's.

## The other skills

Each is beside this one, in `.claude/skills/NAME/SKILL.md`. Read the one for the work before starting it.

- `circuit-design`: designing or reworking a circuit and its drawing.
- `parts-and-buying`: the parts catalogue, searching the web for parts, datasheets and models, references, the bill of materials and where to buy.
- `simulation`: running analyses, measuring, targets, the signal generator, sounds and listening to a render.
- `live-play`: playing the circuit live, holding the live model to ngspice, an instrument through it.
- `heat`: what each part dissipates, heatsinks, how warm the box gets.
- `board`: a printed board or a stripboard: footprints, placing, routing, the rules, the files for a maker.
- `chassis`: the enclosure: the box, what goes through its panels, knobs, artwork, its files.
- `production`: the production plan, its gates, the design package, logging built units.
