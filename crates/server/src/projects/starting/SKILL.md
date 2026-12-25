---
name: circuit-design
description: Design, build or rework an analog audio circuit (guitar pedal, guitar amp, hi-fi amplifier) in this dreamer-audio projects repository with the daudio tools. Use whenever the user asks for a circuit, a stage, a change of parts or values, or to tidy a schematic.
---

<!-- Written by `daudio projects update-instructions`, which replaces this file. -->

# Designing a circuit

A circuit here is one file, `circuit.json`, that you never edit. You read it with `circuit_read` and change it with `circuit_edit`. The user watches it on the canvas while you work.

## Before you change anything

1. `projects_list` to see the project you are in. If the user means another, `project_select` it or pass `project`.
2. `circuit_read` for the whole circuit; `circuit_read` with `item` for a part or a net you are about to touch.
3. `circuit_kinds` when you are not sure of a kind's name or its pins.

## Build in stages

A circuit is a chain of stages in the order the signal passes them: input buffer, gain, tone, output, supply. Work on one stage at a time.

1. Add the stages first, in signal order (`add_stage`), so the plan is visible before any part is.
2. Build one stage as one `circuit_edit`: its components with their pins already on nets (`add` with `pins`), then its controls. One list is one step for the user to undo.
3. Read the answer. Each `problem:` line names a component and a field. Fix them before the next stage; do not carry problems forward.
4. When a stage is right, say in one or two sentences what it does and what sets its gain or corner frequency. Then go on.

Name nets for what they are (`in`, `out`, `vcc`, `vref`, `q1c`), not `n1`. Exactly one net has the class `ground`; supplies have the class `supply` (`net_class`).

Write values as on a schematic: `10k`, `2.2M`, `100n`, `47u`; a potentiometer with its taper, `100k log`. `model` is the device a transistor, diode, op-amp or tube is simulated as; `part` is the real part's number. Give both when you know them.

Every circuit needs its ports before it means anything: an `input` with a `source` (a guitar is `pickup`), an `output` with a `load`, and a `supply` with a `voltage`. A potentiometer or switch has a control (`control`) with the name on the panel and its setting.

Changing a part's kind is `replace`, which keeps its place and its nets; say where pins go when their names differ (`{"c": "d", "b": "g", "e": "s"}`). Do not remove and add.

## Placing

Positions are grid steps, x to the right and y downward. A part with no position is still drawn, in a plain grid by stage with each pin naming its net, so place only when the circuit is electrically right.

- Signal runs left to right, one stage beside the next. Supply rails above, ground below.
- A two-pin part lies along x; `rot` 270 stands it up with pin 1 on top. Use `mirror` rather than a wire that crosses.
- Leave at least four steps between neighbouring parts so their labels fit.
- Wires are horizontal or vertical and run from pin to pin (`wire`). For ground and supply, put the net's symbol at the pin (`flag`) instead of drawing a long wire.
- Place and wire one stage as one `circuit_edit`.

## Checking the result

- `circuit_check` after the last change of a stage, and again when you think you are done. Done means it says no problems.
- `circuit_read` once more at the end and compare it with what was asked for: every stage present, every control named, the ports in place.
- You cannot see the canvas. To have the user look at something, `circuit_show` it and ask what they see.

## Where things came from

Write this down as you go, in the project's `notes.md`, under a heading `Sources`:

- For a circuit taken or adapted from somewhere: what it is, where it is (title and author, or the address), the date you read it, and what you changed from it and why.
- For a part: its number goes in the component's `part`; a link to its datasheet goes in `notes.md`.
- If you worked a value out, say how in one line (the formula and the numbers).

Never write a source you did not read. If you do not know where something came from, say that.

## What not to do

- Do not edit `circuit.json`, and do not write scripts into this repository.
- Do not commit or push unless the user asks.
- Do not leave a list half applied in your head: a refused list changed nothing, so read the reason, fix the list and send it all again.
