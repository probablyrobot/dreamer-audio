# The board file

A project's board is `board.json`, beside the `circuit.json` it is for. It holds only what the circuit does not: the outline, each part's footprint, place, side and turn, the tracks, vias, zones, holes and text. Which parts there are and what is connected to what come from the circuit, every time. A change to the circuit therefore shows on the board as work left to do, never as a silent difference, and nothing about a board ever changes a circuit.

```sh
daudio board new --size 60x40     # start it from the circuit
daudio board                      # the board in words, and what is left to do
daudio board left                 # only what is left; exits 1 while anything is
daudio board check                # what is wrong with the file itself
daudio board footprint Q5 TO-220  # say which footprint something has
daudio board fill                 # footprints for what the circuit has gained
daudio board prune                # let go of what the circuit no longer has
```

## Lengths and directions

Lengths are whole micrometres: 2.54 mm is `2540`. X grows to the right and Y downwards, as on a screen, seen from the front of the board. A turn is in whole degrees, counter-clockwise seen from the side the part is on. Commands take millimetres (`60x40`, `25.4,12.7`); the file and the operations have micrometres.

## The file

```json
{
  "format": 1,
  "layers": 2,
  "outline": [[0, 0], [60000, 0], [60000, 40000], [0, 40000]],
  "enclosure": "125B",
  "keepouts": [{"name": "heatsink", "area": [20000, 2000, 38000, 9000], "why": "the heatsink"}],
  "footprints": [],
  "parts": [
    {"ref": "C1", "footprint": "BOX-5", "at": [12000, 9000]},
    {"ref": "Q1", "footprint": "TO-92", "at": [24000, 14000], "rot": 90},
    {"ref": "U1", "footprint": "DIP-8", "at": [36000, 20000], "side": "back", "locked": true},
    {"port": "in", "footprint": "WIRE-1", "at": [3000, 20000]},
    {"pad": "gnd", "net": "gnd", "footprint": "WIRE-1"}
  ],
  "tracks": [
    {"net": "in", "layer": "front", "width": 300, "points": [[3000, 20000], [9460, 20000], [9460, 9000]]}
  ],
  "vias": [{"net": "gnd", "at": [30000, 30000], "drill": 400, "size": 800}],
  "zones": [{"net": "gnd", "layer": "back", "outline": [[0, 0], [60000, 0], [60000, 40000], [0, 40000]]}],
  "holes": [{"at": [3000, 3000], "drill": 3200}],
  "texts": [{"text": "IN", "at": [3000, 23000], "size": 1000}]
}
```

| Key | What it is |
| --- | --- |
| `format` | `1`. A file of a later format is said to be from a newer version, and not read. |
| `layers` | How many copper layers: 2, 4 or 6. They are called `front`, `inner1`, `inner2` …, `back`. |
| `outline` | The board's edge, as the corners of one closed shape, in order; the last joins the first. Empty while it has none. |
| `footprints` | Footprints of the board's own, beside the ones that come with the app ([footprints.md](footprints.md)). |
| `parts` | What is on the board. |
| `tracks` | Runs of copper on one layer, each of one net and one width, from point to point. |
| `vias` | Plated holes that join every layer, each of one net. |
| `zones` | Areas of one layer filled with copper of one net. |
| `holes` | Holes with no copper, for screws and standoffs. |
| `texts` | Words printed on a side: `size` is the height of a capital. |

A thing in `parts` is exactly one of:

- `ref`: a part of the circuit, by its device's reference. `U1a` and `U1b` are one case, `U1`, and placed whole.
- `port`: one of the circuit's ports, where a wire or a connector meets the board.
- `pad` with `net`: a pad for a wire on one of the circuit's nets, such as the ground's.

It has a `footprint`, and once it is placed an `at` (where its footprint's middle is), a `side` (`front` unless said) and a `rot`. `locked` keeps a step that places everything from moving it. A part or a port says no net: those are the circuit's.

The file is written one way: keys in this order, what says nothing left out, one thing a line, parts by reference then ports then pads, copper by net, layer and place. The same board is the same bytes whatever order it was made in. `schema/board.schema.json` describes its shape.

## What is wrong, and what is left

Two different things, kept apart.

**`daudio board check`** says what a file cannot mean, whatever its circuit: a part on no side, a track of no width or on a layer the board has not, a footprint nobody has, a shape of two corners. Each kind has a file in `fixtures/boards/broken/` with its message beside it.

**`daudio board left`** says where the board and its circuit disagree, in the order the work is done:

| | |
| --- | --- |
| `outline` | The board has no edge yet. |
| `footprint` | A part or a port of the circuit is not on the board. |
| `gone` | Something on the board is no longer in the circuit, or a wire's pad is on a net that is gone. |
| `pins` | Nothing settles which pad a pin is on, or two pins of different nets are on one pad ([footprints.md](footprints.md)). |
| `place` | It has a footprint and no place, a place off the board, or it reaches over the edge. |
| `keepout` | It is in an area that is kept free. |
| `overlap` | Two things take the same room: their courtyards overlap on one side, or a drilled pad of one comes through into the other on the opposite side. |
| `unrouted` | A net's pads are in more than one piece: the connections still to make, each named by its two nearest pads. |
| `stray` | Tracks, vias or zones on a net the circuit no longer has. |

Copper joins what it touches: a track joins a pad it ends on or passes over on its layer, another track of its net it touches, and a via; a via joins every layer; a zone joins the pads, tracks and vias of its net that lie in it on its layer. A pad with a hole is on every layer. Copper of another net joins nothing here; that two nets touch is a matter for the rule check, which comes with routing.

Only things with a place have connections to make: until a part is placed it is listed as not placed, and its nets are not counted.

## Changing it

A change is a `BoardOp` (`crates/core/src/board/op.rs`, `schema/board-op.schema.json`), applied all or none by `Board::changed_by` and written by `boards::edit` (`crates/server/src/boards.rs`), which replaces the file in one step and writes nothing when nothing changed. Each says what it did, and every answer ends with what is left.

| Operation | Command | |
| --- | --- | --- |
| `fill` | `daudio board fill` | Whatever of the circuit is not on the board gets its usual footprint: each part, and a pad for each port. |
| `footprint` | `daudio board footprint R1 AXIAL-12.7` | Which footprint something has. Its place stays. |
| `outline` | `daudio board outline 60x40`, `outline 0,0 60,0 60,30 40,40 0,40` | The edge. |
| `layers` | `daudio board layers 4` | Refused while there is copper on a layer that would go. |
| `pad` | `daudio board pad shield gnd` | A pad for a wire on a net. |
| `forget` | `daudio board forget pad:shield` | Takes off a wire's pad, or something the circuit no longer has. A part that is in the circuit is not let go of. |
| `prune` | `daudio board prune` | Takes off everything the circuit no longer has, and the copper on nets that are gone. |
| `import` | `daudio board import FILE --source … --licence …` | A footprint of the board's own, from a KiCad file. |
| `unimport` | `daudio board unimport NAME` | Takes one away, if nothing uses it. |
| `place` | `daudio board place R1 12.7,9 [--side back] [--rot 90]` | Where its footprint's middle is. |
| `turn` | `daudio board turn R1 90` | Degrees, counter-clockwise seen from its side. |
| `flip` | `daudio board flip R1` | To the other side, where it is. |
| `move` | `daudio board move 2.54,0 R1 R2 port:in` | Several things together. |
| `align` | `daudio board align row R1 R2 R3 [--at 12]` | One row or one column: the first's, or the one said. |
| `lock` | `daudio board lock R1`, `unlock R1` | What is locked stays when everything is placed. |
| `unplace` | `daudio board unplace R1` | Takes a place away. |
| `place_all` | `daudio board place-all` | Places everything that is not locked. |
| `enclosure` | `daudio board enclosure 125B`, `enclosure none` | The box the board is for, which gives it its outline. |
| `keepout` | `daudio board keepout heatsink 20,2 38,9 --why "the heatsink"` | An area kept free; with no corners, takes it away. |

An operation refuses only what cannot be carried out (a footprint there is none of, a net the circuit has not). What is merely unfinished, such as a footprint whose pads do not fit the part's pins, is taken and said in what is left.

`daudio board new` starts a board: `fill`, a pad for each ground net, and a rectangle for the edge if `--size` is given. Routing and the rule check are their own steps and come after.

## Placing

A place is where a footprint's middle is. The operations take any place: two things in the same room, one over the edge or in a keep-out are not refused but said in what is left, since a board on the way to being placed is often like that.

**Place all** (`daudio board place-all`) sets out everything that is not locked:

- Controls and lamps, the footprints with a `panel` point ([footprints.md](footprints.md)), go on the **back**, which is the side that faces the box's lid, with their shafts where the enclosure's face is drilled.
- Pads for wires go to the edges: inputs at the left, outputs at the right, supplies and grounds along the bottom.
- Everything else goes on the front in columns from the left, in the order of the circuit's stages and, inside a stage, as the schematic has it from left to right, so the signal goes one way. A capacitor from a supply to ground comes straight after the device of its stage that is on that supply.

Nothing is put over a locked thing or in a keep-out, half a millimetre is left between courtyards and one to the edge, and places are on a grid of 0.635 mm. What does not fit keeps no place and is said. A board with no outline yet is set out in an area large enough, from the corner. The same board and circuit give the same places every time. It is a start to work from: it does not look for the shortest wiring, and moving, turning and locking by hand come after it.

### Enclosures

`daudio board enclosures` lists the boxes there are templates for, each with its outer size and the board that fits it:

| | Box | Board |
| --- | --- | --- |
| `1590A` | 38.5 by 92.6 by 31 mm | 32 by 46 mm |
| `1590B` | 60.5 by 112.4 by 31 mm | 54 by 50 mm |
| `125B` | 66 by 121 by 39.5 mm | 60 by 62 mm |
| `1590BB` | 94 by 119.5 by 34 mm | 86 by 62 mm |

`enclosure` gives the board that outline and remembers the box. The board hangs from its controls: rows of holes 19 mm apart, the first row 11 mm from the board's top and the next 21 mm under it, as many across as the width holds, and a lamp 13.5 mm under the rows. A free rectangle is `outline` with no enclosure, and controls are set out across it the same way. The jacks, the supply socket and the footswitch are on the box and wired to the board's pads. These sizes are the usual ones for these boxes, written down from their common dimensions and not from a maker's drawing: hold your box against them before drilling.

### Keep-outs

A keep-out is a named rectangle nothing is to be placed in, with what it is for: under a heatsink, about a tube, where a transformer stands. Place all leaves it free, and a thing put there by hand is said in what is left. A control is the exception: it goes where the face is drilled, and if that is in a keep-out, what is left says so.

## Looking at it

The circuit pane draws the board as it draws the schematic: **Board** at its top, or `B`, and **Schematic** or `S` to go back. What is picked in one view, a component or a net, is picked in the other, and in the bill of materials.

| | |
| --- | --- |
| The edge | The board's outline. |
| Copper | Tracks and zones, coloured by layer: the near side lies over the far one. |
| Pads | Gold; one nothing is connected to is paler. A pad with a hole is on every layer. |
| Outlines and names | What is printed. On the side that is not looked at they are dim, and words read backwards, as through the board. |
| Thin lines | The connections still to make. |
| A dashed box under the board | What has no place yet, set out in rows. Nothing there is connected yet. |
| A dashed, shaded area with a name | A keep-out. |

`X`, or **From the back**, turns the board over: everything is mirrored left to right. Each copper layer, the print and the unrouted lines can be hidden. Pointing at a thing says what it is and what it measures: a part's footprint, place and the room it takes, with each pad's pins and net; a net's tracks, their length and widths; a connection's length; the board's size. The status line gives where the pointer is in millimetres. The pane remembers, for each project, which view it was in and how the board was seen.

`daudio board render` writes the same drawing to a file, as `daudio circuit render` does the schematic's:

```sh
daudio board render --png board.png                    # 20 pixels to a millimetre unless --scale says
daudio board render --pdf board.pdf --no-title
daudio board render --back --layer back --svg back.svg  # from the back, only the back's copper
daudio board render --dark                              # the pane's colours; prints the SVG
```

The drawing is made in `crates/core/src/board/scene.rs`, in millimetres, as pieces with a key each: `edge`, `copper:front:vcc`, `part:U1`, `port:in`, `pad:gnd`, `via:30000,25000`, `hole:3000,3000`, `air:mid`, `text:0`, `tray`. `GET /api/board` gives them (`scene`, with `?side=back` for the other side) beside the board itself.

Each command is a tool for the agent: `board_picture` (the drawing as an image), `board_read`, `board_left`, `board_new`, `board_edit` (a list of operations), `board_footprints`, `board_import`.
