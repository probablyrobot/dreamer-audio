# Views

One project, looked at several ways: its schematic, its board, its enclosure. The circuit pane shows one at a time; a command or a tool changes which, and draws any of them to a file. The names are in `crates/core/src/view.rs`, which the pane's backend, the command and the tools all read.

| View | Key | What it is | Drawn by |
| --- | --- | --- | --- |
| `schematic` | `S` | the circuit, in grid steps | `crates/core/src/scene.rs` |
| `board` | `B` | the board, in millimetres, from the front or the back (`X`) | `crates/core/src/board/scene.rs` |
| `enclosure` | `E` | the box, in millimetres: its panels side by side, each as it is seen from outside, or the box itself (`O`), turned left and right (`[` and `]`) | `crates/core/src/enclosure/scene.rs` |

Each is keyed pieces of SVG the backend makes, with what there is to say of a piece; the pane shows the pieces and the rows and works out neither. A project with no board, or no box of a known size, says so in that view and how to get one.

## The schematic's two arrangements

The schematic is drawn by stage, the stages framed and joined by the nets' names, or on a single sheet, all of it one drawing with the stages joined by wires ([the circuit file](circuit-file.md#the-single-sheet) says how that sheet is laid out and which nets keep their names). The One sheet button, or `1`, changes between them; `daudio show --sheet single` and `circuit_show` with `sheet` do it from outside, going to the schematic if the pane shows something else. It is the same pieces in other places, without the frames: what is picked stays picked, and the overlays lie over either. Which one a project was last looked at as is kept with the rest of how it was looked at.

`daudio circuit render --sheet single` draws that sheet to a file, `daudio circuit lint --sheet single` judges it, and a change to the drawing with `--sheet single` (or `"sheet": "single"` in an operation) changes it and leaves the staged drawing alone.

![The overdrive on a single sheet](look/single-overdrive.png)

The other reference circuits drawn so are `look/single-booster.png`, `look/single-tube-amp.png` and `look/single-power-amp.png`, each made with `daudio circuit render --sheet single --dark --no-title`.

The page `/sheet` (`daudio url sheet` prints its address) is the single sheet alone, with no other view, to open in another pane or a browser tab beside the staged drawing. It follows the same project, shows what the other panes pick and tells them its own picks, and changes nothing about how the circuit's pane was left.

## What is picked

What is picked is kept as the thing it is (a component, a net, a port) and not as a piece of a drawing, so it stays picked from one view to the next: `RV1` on the schematic is the potentiometer's footprint on the board and the hole it comes through in the enclosure. A view that has no piece of it (a resistor in the enclosure, a control on a panel that faces away) leaves it picked, and it shows again in the next view that has. The other panes hear of a pick as before.

## Overlays

An overlay is laid over a view when it is asked for, and stays on from view to view:

| Overlay | Key | On the schematic | On the board | On the enclosure |
| --- | --- | --- | --- | --- |
| `voltages` | `V` | every net's voltage at rest, beside it | each net's, beside the first pad that is on it | not offered: a box has no nets |
| `heat` | `H` | an outline about each part that dissipates and beside it its watts and the share of what it may dissipate; the whole tag (the rating, the temperature, which judgement) for what is near, over or without a rating, and for the part pointed at or picked | the same outline and tag on each part | each panel tinted by the outside's rise, with its temperature; the parts' tags beside the panels; the heatsinks, the box and the vents with what they take away |
| `classes` | `C` | signal nets fainter, so that supplies and the ground stand out in their colours | copper, vias and the connections still to make of a supply and of the ground in their colours, a signal's in the ink | not offered |

Voltages and heat come from a run of the circuit at rest. On the enclosure the heat leaves the shaded solid in place: its walls take the scale's colour of the box's outside, and the parts inside are in a list beside it. The heat is marked by one scale in every view, with a legend that says the scale and what the figures are for ([heat](heat.md#how-it-is-marked-on-a-drawing)); a picture has the legend under the drawing. Once the circuit is no longer the one that was measured the voltages are dimmed, and the heat's marks turn grey with each figure said to be what it was. With no run yet, **Heat** says that nothing has been worked out. The schematic shows a part's current and what it dissipates in its panel; no current is drawn on the board. The classes are the circuit's own (`signal`, `supply`, `ground`) and need no run.

The pieces of an overlay and its style are made by the backend for the view that asks; the pane only shows them or not.

## What is kept

The pane keeps, for each project, the view it was last looked at as, the schematic's arrangement, the overlays that were on and whether the heat's legend was open, the side and the layers of the board, and the enclosure's look and turn. It is the pane's own state (`/api/ui/circuit-pane`), in the backend's state directory and never in a project.

## The enclosure as a solid

Where the page can draw in three dimensions (WebGL), the enclosure opens as a shaded solid (`3`, or the 3D button, changes between it and the drawing below): the box with its walls as thick as they are and its holes through them, its lid with its screws, the board inside, what stands on its panels, and its artwork. Drag to turn it both ways, drag with shift or the second button to move it, the wheel to come nearer; the arrows turn it by 15 degrees. `L` lifts the lid off, `G` sees through the walls, `K` cuts it down the middle, `R` puts the eye back, and the list beside them has the standing looks: three-quarter, top, bottom, front, back, left, right. Nothing moves by itself. A thing clicked is picked as on any view, for every pane.

The triangles are the core's (`crates/core/src/enclosure/solid.rs`, from `enclosure.json`, the board and the box's record), the same that are written as STL and STEP and that `daudio enclosure render --shaded` shades into a picture (`enclosure/shade.rs`): the page draws them and makes none. `daudio enclosure view --orbit front --explode --ghost --section x=30` turns the box in the pane from a command (`enclosure_view`), which goes to the enclosure if it shows something else. The eye has no perspective: parallel edges stay parallel, as on a drawing. Overlays are not laid on the solid: while `heat` is on, the pane shows the drawing below with it, and the solid again when it is taken off.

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
daudio enclosure render --shaded --orbit -120,25 --apart 30 --png open.png
daudio enclosure view --orbit top        # the pane turns the solid
```

`daudio show` needs the running window. A render needs none: it is made by `daudio` itself, the pane's pieces text for text with the colours written out, and with `voltages` or `heat` it runs the circuit first. An overlay a view has not is refused. The tools are `circuit_show` (with `view`), and `circuit_picture`, `board_picture` and `enclosure_picture` (each with `overlays`).

A picture shows results only when they are asked for.
