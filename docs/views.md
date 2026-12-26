# Views

One project, looked at several ways: its schematic, its board, its enclosure. The circuit pane shows one at a time; a command or a tool changes which, and draws any of them to a file. The names are in `crates/core/src/view.rs`, which the pane's backend, the command and the tools all read.

| View | Key | What it is | Drawn by |
| --- | --- | --- | --- |
| `schematic` | `S` | the circuit, in grid steps | `crates/core/src/scene.rs` |
| `board` | `B` | the board, in millimetres, from the front or the back (`X`) | `crates/core/src/board/scene.rs` |
| `enclosure` | `E` | the box, in millimetres: its panels side by side, each as it is seen from outside, or the box itself (`O`), turned left and right (`[` and `]`) | `crates/core/src/enclosure/scene.rs` |

Each is keyed pieces of SVG the backend makes, with what there is to say of a piece; the pane shows the pieces and the rows and works out neither. A project with no board, or no box of a known size, says so in that view and how to get one.

## What is picked

What is picked is kept as the thing it is (a component, a net, a port) and not as a piece of a drawing, so it stays picked from one view to the next: `RV1` on the schematic is the potentiometer's footprint on the board and the hole it comes through in the enclosure. A view that has no piece of it (a resistor in the enclosure, a control on a panel that faces away) leaves it picked, and it shows again in the next view that has. The other panes hear of a pick as before.

## Overlays

An overlay is laid over a view when it is asked for, and stays on from view to view:

| Overlay | Key | On the schematic | On the board | On the enclosure |
| --- | --- | --- | --- | --- |
| `voltages` | `V` | every net's voltage at rest, beside it | each net's, beside the first pad that is on it | not offered: a box has no nets |
| `heat` | `H` | a frame about each part that dissipates, with its watts and its temperature | a spot on each part, larger the more it rises over the room, with its temperature | each panel in the state's colour of the outside, with that temperature, and the air inside in words |
| `classes` | `C` | signal nets fainter, so that supplies and the ground stand out in their colours | copper, vias and the connections still to make of a supply and of the ground in their colours, a signal's in the ink | not offered |

Voltages and heat come from a run of the circuit at rest ([heat](heat.md)); they are stale, and dimmed, once the circuit is no longer the one that was measured. The schematic shows a part's current and what it dissipates in its panel; no current is drawn on the board. The classes are the circuit's own (`signal`, `supply`, `ground`) and need no run.

The pieces of an overlay and its style are made by the backend for the view that asks; the pane only shows them or not.

## What is kept

The pane keeps, for each project, the view it was last looked at as, the overlays that were on, the side and the layers of the board, and the enclosure's look and turn. It is the pane's own state (`/api/ui/circuit-pane`), in the backend's state directory and never in a project.

## The enclosure's two looks

Flat, the panels are side by side in two columns: the top beside the bottom, the front beside the back, the left side beside the right, each as [the enclosure file](enclosures.md) has it, seen from outside. A hole is where its panel has it, with what it is for under it and, dashed, what it takes behind the panel.

As a box it is seen from in front and above, tipped 30 degrees, and turned about its upright by whole degrees: at 0 its front faces you, at 90 its left side, at 180 its back. The panels that face away are not drawn, nor what is through them; the bottom is seen only flat. It is the same pieces as the flat look, each panel's put in its place by one transform. It is a look and not a model: nothing is hidden behind anything, there is no depth to what is behind a panel, and no file for a printer or a machinist comes of it.

## For the agent, and to a file

```sh
daudio show --view board                 # the pane changes to the board
daudio show RV1 --view enclosure         # and brings a piece into view there
daudio circuit render --overlay voltages --overlay heat --png rest.png
daudio board render --overlay heat --overlay classes --png warm.png
daudio enclosure render --png panels.png
daudio enclosure render --solid --turn 200 --overlay heat --png box.png
```

`daudio show` needs the running window. A render needs none: it is made by `daudio` itself, the pane's pieces text for text with the colours written out, and with `voltages` or `heat` it runs the circuit first. An overlay a view has not is refused. The tools are `circuit_show` (with `view`), and `circuit_picture`, `board_picture` and `enclosure_picture` (each with `overlays`).

A picture shows results only when they are asked for.
