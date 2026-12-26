# What a maker needs

`daudio board export DIRECTORY` (the tool `board_export`) writes a board out in the forms makers and builders take. The directory is made if it is not there; nothing is written into the project. The files are the board as it is, right or wrong: run `daudio board faults` first.

For a project called `overdrive`:

| File | What it is |
| --- | --- |
| `overdrive-F_Cu.gbr`, `-B_Cu.gbr`, `-In1_Cu.gbr` … | The copper of each layer, front to back. |
| `overdrive-F_Mask.gbr`, `-B_Mask.gbr` | Where each side's solder mask is open: over every pad, 0.05 mm wider all round. Vias are covered. |
| `overdrive-F_Silk.gbr`, `-B_Silk.gbr` | What is printed on each side: the parts' outlines and names, and the board's own words. |
| `overdrive-Edge_Cuts.gbr` | The board's edge. |
| `overdrive-PTH.drl`, `-NPTH.drl` | The holes with copper walls (pads' and vias'), and those without (for screws). |
| `overdrive-place.csv` | Where each part goes: its name, value, footprint, middle, turn and side. |
| `overdrive-bom.csv` | The bill of materials with the footprint of each part. |
| `overdrive.kicad_pcb` | The board for KiCad, to finish it there. |
| `overdrive-drilling.pdf` | The enclosure's drilling template at full size, where the board is for an enclosure. |

A stripboard is built by hand from its list (`daudio board strips`) and has no such files; a board with no outline has none yet. Both are said.

The same board and circuit give the same bytes: no date, no path and no program's version is written into any of them.

## Gerber and drill

The Gerber files are RS-274X with the X2 attributes that say what each file is (`TF.FileFunction`): millimetres, six decimals, absolute. The drill files are Excellon, in millimetres with the decimal point written. Every length in them is from the lower left corner of the board's outline with Y upwards, as makers' tools expect; the board's own file counts Y downwards from the top.

The copper written is the copper the rule check measures, shape for shape (`Board::copper`): a round pad and a via are a flash of a round tool, a track and a long pad a stroke of one, a rectangular pad a region. So a board that passes `faults` is passed for what is made, not for something like it.

A pour is written as its outline, then cut back with clear polarity from the board's edge and from holes without copper by the rule set's edge distance, and from every other net's copper by its clearance; the copper is drawn after it. Pads of the pour's own net are joined to it solidly, with no thermal relief. A piece of pour that the cutting leaves joined to nothing stays where it is. The rule check takes a pour whole and does not measure it; the cutting back is done in the file.

Names are printed in a font of strokes that is the app's own, in capitals, 1 mm tall with a 0.15 mm line; a letter it has no strokes for is a box. Print is not cut back from pads: a maker's own tools do that.

`crates/core/tests/fab.rs` reads the routed overdrive's files back with a reader written for the test, which shares no code with what wrote them: it finds copper at tens of thousands of points of each layer exactly where the board has it, each pad, via and stretch of track as a shape of its own, each hole at its place and of its size, the mask open over each pad, and the edge closed. `fixtures/boards/made/overdrive-125B-routed/` holds what is written for it, stored with the boards (`DAUDIO_UPDATE_BOARDS=1 cargo test -p daudio-core --test fab`).

## Where each part goes, and the bill

`-place.csv` has a row for each part that is placed: `Designator, Value, Footprint, Mid X, Mid Y, Rotation, Layer`. The middle is the footprint's own, in the Gerber files' millimetres; the turn is in degrees counter-clockwise seen from the part's side; the layer is `top` or `bottom`. Wires' pads are no parts and are left out. The parts that come with the app are for soldering by hand, and a maker that places parts by machine has its own idea of each package's zero turn: hold the file to theirs before using it.

`-bom.csv` is the bill of materials ([bom.md](bom.md)) as it is derived, without prices, with a `Footprint` column: `Quantity, References, Kind, Value, Part, Description, Footprint, Fitted`. A line whose devices have different footprints is a row for each. The circuit is not run for it.

## KiCad

`.kicad_pcb` holds the outline, every footprint with its pads on their nets, the tracks, the vias, and each pour as its outline for KiCad to fill. It is written in the form KiCad 6 reads (`version 20211014`), which later versions open. Each footprint is written where it lies and as it is turned, with nothing left to how KiCad turns or mirrors one: opened there, a part reads as turned to nothing. The footprints are the board's, under the library name `daudio`; KiCad has no library of that name and needs none to open the board.

The schematic is not written.

## The drilling template

A sheet of A4 to print at 100 % and tape to the box: the face, the jacks' end, and the sides where the box has its jacks there, each seen from outside, with every hole a circle of its size and a cross at its middle. A ruler of 100 mm is printed at the top: hold a ruler to it before drilling, since a printer that fits the page makes everything small.

| Hole | Diameter | Where |
| --- | ---: | --- |
| a control or a lamp on the board | its footprint's `panel` | where it is placed. The board has its back to the face, so what is on the board's left, seen from its front, is on the face's right. |
| the footswitch | 12 mm | the face, in the middle across, 20 mm from the lower end |
| the supply socket | 12 mm | the jacks' end, in the middle |
| the two jacks | 9.5 mm | the jacks' end, 11 mm from each side; in a box narrower than 60 mm, one in each side instead. The end is drawn with the face's edge at the bottom, so the input, which is on the right of the face, is on its right too. |

This is the template of a board laid out for a standard box. A project with an [enclosure](enclosures.md) gets a template for each of its panels from `daudio enclosure export`, whatever the box.

These places and sizes are the usual ones, written down as the enclosures are ([board-file.md](board-file.md)) and from no maker's drawing: hold the parts in hand against the sheet before drilling.
