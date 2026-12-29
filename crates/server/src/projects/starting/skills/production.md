---
name: production
description: Take a finished design to a build with the daudio tools. Covers the production plan with the gates that must pass before anything is ordered, the orders by seller, assembly steps, off-board wiring and a test sheet; the design package to hand over or keep; how many units, and logging each built unit against the test sheet. Use when the user asks whether the design is ready, how to build it, for build instructions, a checklist, a test procedure, or everything in one folder.
---

<!-- daudio:skill -->

# Building it

When the user wants to build the thing, or asks whether it is ready, `build_plan` gives the production plan. It is worked out from the project each time; nothing in it is typed in apart from the project.

- Start with its gates. Each is `pass`, `fail` or `not known`, with the command that shows it: go through the ones that do not pass with the user, in order, and fix what they stand for (a line of the bill that is still only a need, a board with something left, a region not set). `not known` usually means nothing was run or no target was set: run it, do not argue it away. Nothing should be ordered while a gate does not pass, and that is the user's call, not yours.
- When the user wants the whole design to hand over or to keep, `build_package` writes it into an empty directory they name, outside the projects repository: every drawing, file for a maker, picture and the plan, with a cover and a manifest. It packages a design that is not ready too, and the cover then begins `NOT READY` with the gates: say that to the user, do not present such a package as finished. Its version is a hash of the project's files; tell the user to commit the projects repository first if the cover is to name a commit without changes.
- Without `no_run` it runs the circuit at rest, so the test sheet has the voltages and the supply's current to expect. Their tolerances are the workbench's own, and it says so.
- The wires between jacks, a footswitch and the board are the usual true bypass. No schematic of the project says them: tell the user that, and that each length is an estimate to be measured in the box.
- How many are built, how the board is ordered and the serial numbers' prefix are kept with `build_edit` (`{"op": "units", "units": 10}`). Spares are added by a rule the plan states.
- To hand it over, write it with `to`, a directory outside the projects repository: the plan as Markdown, a checklist, a PDF, a picture of the board for each step, and each seller's order. Nothing is ordered by any of it. After any change to the project a written plan is out of date: `build_check` says so.
- When the user has built one, log it with `build_unit`: the serial number, what they read at the test sheet's points, pass or fail. The answer says which readings are outside the sheet; go through those with them before the next unit.
- A plan certifies nothing. For mains or high voltage it reminds; say that plainly.
- `build_built` lists the units logged.

## The other skills

Each is beside this one, in `.claude/skills/NAME/SKILL.md`. Read the one for the work before starting it.

- `circuit-design`: designing or reworking a circuit and its drawing.
- `parts-and-buying`: the parts catalogue, searching the web for parts, datasheets and models, references, the bill of materials and where to buy.
- `simulation`: running analyses, measuring, targets, the signal generator, sounds and listening to a render.
- `live-play`: playing the circuit live, holding the live model to ngspice, an instrument through it.
- `heat`: what each part dissipates, heatsinks, how warm the box gets.
- `board`: a printed board or a stripboard: footprints, placing, routing, the rules, the files for a maker.
- `chassis`: the enclosure: the box, what goes through its panels, knobs, artwork, its files.
- `circuit-import`: bringing a circuit in from a SPICE netlist, LTspice, KiCad or a published schematic.
