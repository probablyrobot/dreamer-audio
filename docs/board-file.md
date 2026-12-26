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
| `place` | It has a footprint and no place, or a place off the board. |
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

An operation refuses only what cannot be carried out (a footprint there is none of, a net the circuit has not). What is merely unfinished, such as a footprint whose pads do not fit the part's pins, is taken and said in what is left.

`daudio board new` starts a board: `fill`, a pad for each ground net, and a rectangle for the edge if `--size` is given. Placing, routing and the rule check are their own steps and come after.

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
