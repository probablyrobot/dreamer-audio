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
daudio board off V1 --where "the chassis"   # a part that is not on the board, wired to its pads
daudio board off                  # what is off the board, and the pad each pin's wire goes to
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
  "off": [{"ref": "T1", "where": "the chassis", "to": {"T1.s1": "out"}}, {"net": "heater"}],
  "rules": {"set": "jlcpcb", "also": ["separation"], "widths": [{"class": "supply", "width": 800}],
            "volts": [{"net": "heater", "volts": "6.3", "ac": true}]},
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
  "holes": [{"at": [3000, 3000], "drill": 3200, "clear": 2000}],
  "texts": [{"text": "IN", "at": [3000, 23000], "size": 1000}]
}
```

| Key | What it is |
| --- | --- |
| `format` | `1`. A file of a later format is said to be from a newer version, and not read. |
| `layers` | How many copper layers: 2, 4 or 6. They are called `front`, `inner1`, `inner2` …, `back`. |
| `outline` | The board's edge, as the corners of one closed shape, in order; the last joins the first. Empty while it has none. |
| `off` | What of the circuit is not on the board ([below](#what-is-off-the-board)). Written only where there is any. |
| `footprints` | Footprints of the board's own, beside the ones that come with the app ([footprints.md](footprints.md)). |
| `parts` | What is on the board. |
| `tracks` | Runs of copper on one layer, each of one net and one width, from point to point. |
| `vias` | Plated holes that join every layer, each of one net. |
| `zones` | Areas of one layer filled with copper of one net. |
| `holes` | Holes that are no pad's and no via's, for screws and standoffs: `drill` is the diameter, `plated` says its wall is plated (not unless said), and `clear` how far about its edge no copper is to come, where that is more than the rule set asks of any hole. A hole is on no net. |
| `texts` | Words printed on a side, by the middle of where they go: `size` is the height of a capital. |

A thing in `parts` is exactly one of:

- `ref`: a part of the circuit, by its device's reference. `U1a` and `U1b` are one case, `U1`, and placed whole.
- `port`: one of the circuit's ports, where a wire or a connector meets the board.
- `pad` with `net`: a pad for a wire on one of the circuit's nets, such as the ground's.

It has a `footprint`, and once it is placed an `at` (where its footprint's middle is), a `side` (`front` unless said) and a `rot`. `locked` keeps a step that places everything from moving it. A part or a port says no net: those are the circuit's.

### What is off the board

A board for a chassis carries the small parts, and the transformers, the choke, the filter cans, the sockets and the controls stay on the metal, each wired to the board. A thing in `off` is exactly one of:

- `ref`: a part of the circuit that is not on the board, by its device's reference.
- `port`: one of the circuit's ports whose wire does not come to the board.
- `net`: a net that is joined by wire, point to point, and gets no copper: a heater's.

A part or a port that is off the board has no footprint and no place, and is not asked for one. `where` says where it is, in a few words. Each of its pins has a wire, and where that wire goes is worked out from the circuit each time:

| | |
| --- | --- |
| to a pad | The board has one pad for a wire on the pin's net: a wire's pad (`pad`), or the pad of a port that is on the board. |
| to any of several | The net has more than one such pad. They are one net, so any will do; `to` says which where it matters (`"to": {"V1a.p": "plate"}`, or `"port:out"` for a port's pad). |
| off the board | Nothing on the board is on the pin's net (a transformer's primary between a tube and the supply), or its net is itself in `off`. The schematic says what it is wired to. |
| to none | Something on the board is on the pin's net and no pad is. That is left to do, as `wire`. |

`daudio board off` with nothing named lists them, and `daudio board` has them after the parts. A net in `off` is not counted as unrouted, the router lays nothing for it, and copper that is on it stays. The production plan has a wire for each pin that goes to a pad ([build.md](build.md)).

A part on pads for wires (`WIRE-2` to `WIRE-6`) is the other way to say nearly the same: it keeps a footprint and a place on the board, a pad beside a pad for its pins, and suits a control whose wires land together. `off` is for what has no such place.

The file is written one way: keys in this order, what says nothing left out, one thing a line, what is off the board by reference then ports then nets, parts by reference then ports then pads, copper by net, layer and place. The same board is the same bytes whatever order it was made in. `schema/board.schema.json` describes its shape.

## What is wrong, and what is left

Two different things, kept apart.

**`daudio board check`** says what a file cannot mean, whatever its circuit: a part on no side, a track of no width or on a layer the board has not, a footprint nobody has, a shape of two corners. Each kind has a file in `fixtures/boards/broken/` with its message beside it.

**`daudio board left`** says where the board and its circuit disagree, in the order the work is done:

| | |
| --- | --- |
| `outline` | The board has no edge yet. |
| `footprint` | A part or a port of the circuit is neither on the board nor said to be off it. |
| `gone` | Something on the board is no longer in the circuit, or a wire's pad is on a net that is gone; or something said to be off the board is no longer in the circuit. |
| `wire` | A pin of something that is off the board has no pad for its wire, though its net is on the board; or the pad said for it is not there, or is on another net. |
| `pins` | Nothing settles which pad a pin is on, or two pins of different nets are on one pad ([footprints.md](footprints.md)). |
| `place` | It has a footprint and no place, a place off the board, or it reaches over the edge. |
| `keepout` | It is in an area that is kept free. |
| `overlap` | A thing is over one of the board's holes, with what the hole keeps clear. Or two things take the same room: their courtyards overlap on one side, or a drilled pad of one comes through into the other on the opposite side. Under a part that stands 1.5 mm or more off the board on its pins (`clear`, [footprints.md](footprints.md)) only its pads are in the way. |
| `unrouted` | A net's pads are in more than one piece: the connections still to make, each named by its two nearest pads. |
| `stray` | Tracks, vias or zones on a net the circuit no longer has. |

Copper joins what it touches: a track joins a pad it ends on or passes over on its layer, another track of its net it touches, and a via; a via joins every layer; a zone joins the pads, tracks and vias of its net that lie in it on its layer. A pad with a hole is on every layer. Copper of another net joins nothing here; that two nets touch is a matter for the rule check, which comes with routing.

Only things with a place have connections to make: until a part is placed it is listed as not placed, and its nets are not counted.

## Changing it

A change is a `BoardOp` (`crates/core/src/board/op.rs`, `schema/board-op.schema.json`), applied all or none by `Board::changed_by` and written by `boards::edit` (`crates/server/src/boards.rs`), which replaces the file in one step and writes nothing when nothing changed. Each says what it did, and every answer ends with what is left.

| Operation | Command | |
| --- | --- | --- |
| `fill` | `daudio board fill` | Whatever of the circuit is neither on the board nor said to be off it gets its usual footprint: each part, and a pad for each port. |
| `footprint` | `daudio board footprint R1 AXIAL-12.7` | Which footprint something has. Its place stays. |
| `outline` | `daudio board outline 60x40`, `outline 0,0 60,0 60,30 40,40 0,40` | The edge. |
| `layers` | `daudio board layers 4` | Refused while there is copper on a layer that would go. |
| `pad` | `daudio board pad shield gnd` | A pad for a wire on a net. |
| `forget` | `daudio board forget pad:shield` | Takes off a wire's pad, or something the circuit no longer has. A part that is in the circuit is not let go of. |
| `off` | `daudio board off V1 --where "the chassis"`, `off port:HT`, `off net:heater`, `off T1 --to T1.s1=out` | Says that a part, a port or a net is not on the board. A part or a port gives up its footprint and its place; the answer says where each pin's wire goes. Refused for what the circuit has not, and for a pad in `--to` that is not on the board or not on the pin's net. |
| `on` | `daudio board on V1` | Says it is on the board after all; `fill` then gives it a footprint. |
| `prune` | `daudio board prune` | Takes off everything the circuit no longer has, the copper on nets that are gone, and what is said to be off the board and is gone from the circuit. |
| `import` | `daudio board import FILE --source … --licence …` | A footprint of the board's own, from a KiCad file. |
| `unimport` | `daudio board unimport NAME` | Takes one away, if nothing uses it. |
| `place` | `daudio board place R1 12.7,9 [--side back] [--rot 90]`, `place R1 --hole 3,1` | Where its footprint's middle is; or, on a stripboard, the hole its first lead goes in. |
| `turn` | `daudio board turn R1 90` | Degrees, counter-clockwise seen from its side. |
| `flip` | `daudio board flip R1` | To the other side, where it is. |
| `move` | `daudio board move 2.54,0 R1 R2 port:in` | Several things together. |
| `align` | `daudio board align row R1 R2 R3 [--at 12]` | One row or one column: the first's, or the one said. |
| `lock` | `daudio board lock R1`, `unlock R1` | What is locked stays when everything is placed. |
| `unplace` | `daudio board unplace R1` | Takes a place away. |
| `place_all` | `daudio board place-all` | Places everything that is not locked. |
| `enclosure` | `daudio board enclosure 125B`, `enclosure none`, `enclosure project` | The box the board is for, which gives it its outline. `project` is the project's own box, of any shape: the board takes the room it leaves. |
| `keepout` | `daudio board keepout heatsink 20,2 38,9 --why "the heatsink" [--no-pour]` | An area kept free; with no corners, takes it away. With `--no-pour` no pour comes into it either. |
| `metal` | `daudio board metal RV1 gnd`, `metal RV1` | The net a part's own metal is on: its body, the screws in its mounting holes, its lugs. With no net, the chassis's. |
| `hole` | `daudio board hole 3.5,3.5 3.2 [--plated] [--clear 2]`, `hole 3.5,3.5` | A hole for a screw or a standoff, by its place and its diameter; said again, another size, plating or clearing for the one there. With no diameter, takes the hole there away. Refused on a stripboard. |
| `text` | `daudio board text 30,4 "REV A" [--side back] [--size 1.5] [--rot 90]`, `text 30,4` | Words printed on a side; said again, other words for the ones there. With no words, takes the ones there away. |
| `route` | `daudio board route R1.1 Q1.b`, `route --net in --layer front 2,3 10,3 10,8` | Copper between two pads by a way that is looked for, or a track along the points said. |
| `unroute` | `daudio board unroute in`, `unroute --all` | Takes a net's tracks and vias away. Pours stay. |
| `via` | `daudio board via gnd 12,9` | A plated hole that joins every layer. |
| `zone` | `daudio board zone gnd back`, `zone gnd back 0,0 30,0 30,20` | Pours a layer with a net's copper, over the board or inside corners. |
| `unzone` | `daudio board unzone gnd [back]` | Takes a pour away. |
| `width` | `daudio board width 9V 0.8`, `width class:supply 0.8` | The width a net's tracks, or a class's, are to have from now on. |
| `volts` | `daudio board volts heater 6.3 --ac`, `volts ht 450`, `volts ht` | What a net is at, where the circuit does not say it, so that copper is spaced for it. With `--ac` (`ac`) it is the root mean square of an alternating voltage about the ground's, and the net is taken by its peak either way. With no voltage, nothing is said of the net again. |
| `spacing` | `daudio board spacing "the name you know it by" 50=0.6 150=1.6 300=3.2`, `spacing none` | A table of the spacing a voltage asks, held beside the tool's own: up to so many volts, so many millimetres (micrometres in the operation's `rows`). `none` (neither `name` nor `rows`) takes it away. |
| `rules` | `daudio board rules jlcpcb --also separation` | The rule set, and the optional rules asked for. |
| `route_all` | `daudio board route-all` | Routes everything that is not connected. |
| `strips` | `daudio board strips 24x12 [--run down]`, `strips none` | Makes the board a stripboard of so many holes, or a printed board again. |
| `cut` | `daudio board cut 5,3`, `uncut 5,3` | Cuts the strip at a hole, or mends it. |
| `link` | `daudio board link 2,3 2,7`, `unlink 2,3 2,7` | A wire on the parts' side between two holes, or takes it away. |
| `strip_all` | `daudio board strip-all` | Lays the whole circuit out on stripboard. |

An operation refuses only what cannot be carried out (a footprint there is none of, a net the circuit has not). What is merely unfinished, such as a footprint whose pads do not fit the part's pins, is taken and said in what is left.

`daudio board new` starts a board: `fill`, a pad for each ground net, and a rectangle for the edge if `--size` is given. Placing, routing and the rule check are their own steps and come after.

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
| `1590B` | 60.5 by 112.4 by 31 mm | 53 by 50 mm |
| `125B` | 65.5 by 121.2 by 39.8 mm | 58 by 62 mm |
| `1590BB` | 94 by 119.5 by 34 mm | 86 by 62 mm |
| `1590XX` | 121.2 by 145.2 by 39.3 mm | 112 by 80 mm |
| `1590DD` | 120 by 188 by 37 mm | 112 by 110 mm |

**The project's own box.** A chassis folded from sheet, an extrusion or a cabinet has no template, and a standard box may have more in it than a pedal has. `daudio board enclosure project` (`{"op": "enclosure", "name": "project"}` through `board_edit`) gives the board the room the project's enclosure leaves it ([enclosures.md](enclosures.md)): the largest rectangle under the top that is inside the walls with 1 mm to spare and 1 mm clear of everything on a panel that reaches in where the board and its parts would be, taken down to the half millimetre. The board is taken to hang as far under the top and its parts to stand as tall as the enclosure says its board does, and 10.7 mm and 12 mm where it says neither, which are ours. It sets the outline and no more: the board is not said to be laid out for a box, no holes for controls come with it, and a smaller board is `outline` with its own size. The enclosure is told where the board then sits, so `daudio enclosure` says at once whether it fits. It is refused where the project has no box yet, or the box leaves no room of a centimetre. A board file alone knows nothing of the project's box: the operation is answered where the project is kept, and `Board::changed_by` refuses it.

`enclosure` with a standard box's name gives the board that outline and remembers the box. The board hangs from its controls: rows of holes 19 mm apart, the first row 11 mm from the board's top and the next 27 mm under it (a 16 mm potentiometer's pins are 16 mm under its shaft and the next one's body 8.5 mm over its own), as many across as the width holds, and a lamp 21 mm under the last row. A part whose bush comes through the board first is put on the front, behind the board, and the others on the back. A free rectangle is `outline` with no enclosure, and controls are set out across it the same way. The jacks, the supply socket and the footswitch are on the box and wired to the board's pads. A box's size is read from its maker's drawing (Hammond's, each named with the day it was read: `daudio enclosure box NAME` says what is known of one and where from, and [enclosures.md](enclosures.md) has the table). The `125B` is the size Hammond makes as the 1590N1, whose figures these are: another maker's casting of that name differs by fractions of a millimetre, so hold your box against them before drilling. The board's size and the places of the controls are ours, not a maker's.

### Keep-outs

A keep-out is a named rectangle nothing is to be placed in, with what it is for: under a heatsink, about a tube, where a transformer stands. Place all leaves it free, and a thing put there by hand is said in what is left. A control is the exception: it goes where the face is drilled, and if that is in a keep-out, what is left says so.

No track and no via goes into one either. The router lays none with any of its copper in a keep-out, and the check faults one laid there by hand (`keepout`). A pad of a part that stands in a keep-out stays its net's, so a connection to it has no way and is left unrouted, and said. A keep-out that is kept for voltage, or for hardware that touches the board, says that no pour comes into it either: `daudio board keepout wire 2,2 12,8 --why "the supply's wire" --no-pour` (`"no_pour": true`), and `--pour` lets one in again. Any other is for placing and for tracks only: a pour may lie under a keep-out: what it is kept free for is often a thing that stands over copper.

### Holes and words

A hole for a screw or a standoff (`daudio board hole 3.5,3.5 3.2`) is one of the board's own: no part's and on no net. It is drilled with the maker's other holes, in the file of plated holes if it is `plated` and in the other if not. Place all puts nothing over it and a thing put over it by hand is left to move (`overlap`). No copper comes nearer its edge than the rule set's clearance, or than what it says it keeps `clear` where that is more: the room of a screw's head, a washer or a standoff. The router keeps that, a pour is cut back by it, and the check faults a track laid nearer by hand. A hole has no ring of copper of its own; one that is to be bonded to a net is a pad for a wire instead.

Words (`daudio board text 30,4 "REV A"`) are printed on the side said, their middle at the place. A part's name is moved off them, as it is off a pad.

## Routing

A track gets its net's width: what `width` says for the net, else for its class, else the rule set's usual (0.3 mm for a signal, 0.6 mm for a supply or the ground). A via gets the rule set's usual hole and copper (0.4 and 0.8 mm).

Where the circuit's run at rest is known, the router is held to what the check holds a board to, so that it lays nothing its own check then faults. A track that `route` or `route_all` lays is as wide as its net's current at rest asks where that is more than the net's width, by the check's own formula, and the answer says so (`out is 2.933 mm wide for the 5.22 A it carries at rest`). Two nets more than 30 V apart at rest are kept as far apart as the check's `creepage` asks, where that is more than the rule set's clearance, and the answer says the most it kept (`nets far apart in voltage at rest are kept apart by what that asks: up to 2.5 mm for 450 V`). `daudio board route`, `route-all` and the tool `board_edit` run the circuit at rest first, as `faults` does; `--no-run` (`run: false`) leaves it unrun. Where the project keeps a signal for its heat they run the circuit under that too, and a net is kept by as far as it swings; a net is kept by what the board says of it (`volts`) with or without a run, and from the edge and from a screw in one of the board's holes by its voltage from the ground (see "Spacing for voltage"). The backend's `/api/board/edit` runs nothing and takes the last run at rest if the circuit is still the one that was run. With no run, the widths and the clearance are the rule set's alone, the answer says that the circuit was not run and why, and `faults` holds the copper to the run when there is one.

`route` between two pads (`R1.1`, `port in`, `pad gnd`, as what is left names them) looks for a way and lays it; `route` along points lays exactly what is said, on the layer said, and is not checked for what it touches: the check says that afterwards.

**Route all** (`daudio board route-all`, `crates/core/src/board/route.rs`) routes every connection that is not made, on the front and the back, whatever the board's layers. A way goes along a grid of 0.635 mm and its diagonals, changes sides through a pad's own hole for nothing or through a via at a cost, and keeps the rule set's clearance from every other net's copper and from holes (more from a hole that keeps more clear), the edge distance from the outline, and out of every keep-out. Each net's pieces are joined one after another, the smallest piece first, to the nearest copper of the net, so a track may end on another track. Three orders of nets are tried (signals first, the ground and supplies first, the shortest first) and the one that leaves least is kept. What has no way stays unrouted and is said: nothing is forced, and nothing that was on the board is moved or taken away. The same board gives the same copper.

It keeps the optional rules the board asks for, so ask for them before routing (`rules --also ...`): what was routed before stays as it is, and the check says what of it breaks them.

- Under `separation`, a supply's track is laid no nearer than 1 mm to a signal's track on its layer, and a signal's no nearer to a supply's, and the answer says so. It is track to track, as the check holds it: a pad is where its part is.
- Under `star_ground`, where the parts on the ground are of more than one stage, the ground of each stage is joined in itself and to nothing of another stage's, and the way from each stage back to the pad of the ground's wire is left for the hand. The answer says that, with how many connections are not made and which of the ground's pads are of no stage and were left alone. Lay each stage's way back with `route` along points, each ending on the pad apart from the others: two tracks that touch on the pad are one way to the check. Where the ground's parts are of one stage or of none, any way of joining them is a star to the check, and route all joins the ground as it does any net. `route` between two named pads lays what it is asked and keeps no star.

It is good enough for a pedal or a small amplifier, and no rival to a tool made for routing: it does not push a track aside to let another by, so on a crowded board move a part or lay the hard connection by hand first. The router takes a pour as whole: a zone joins whatever of its net lies in it, and it lays no track for what the pour is to join. The check then holds the pour as it is made against that (the rule `pour`, below), and says which pads the pour does not in fact reach.

## The rule check

`daudio board faults` holds the board to its rules and says each thing against them with its place, in millimetres. It ends with a failure when there is any.

| | |
| --- | --- |
| `unrouted` | A net with connections not made, and where the first is. |
| `short` | Copper of two nets touching. |
| `clearance` | Copper of two nets nearer than the rule set's clearance. Pads of one part are not held against each other: a footprint is what it is. |
| `creepage` | Copper nearer than its voltage asks. Two nets more than 30 V apart, nearer each other than that voltage asks: 0.6 mm to 150 V, 1.25 mm to 300 V, 2.5 mm to 500 V and 0.005 mm more for each volt above, after IPC-2221's table for bare conductors on the outside of a board. And a net that far from the ground, nearer the board's edge or a screw in one of the board's holes than its voltage from the ground asks by the same figures; and copper nearer a part's own metal (a mounting hole's screw, a metal body, a lug) than the voltage between them asks. See "Spacing for voltage" below. |
| `width` | A track thinner than the rule set allows, than its net is to have, or than its current at rest asks (IPC-2221's formula for an outer layer of 35 µm copper and a rise of 10 °C: 0.3 mm for 1 A). |
| `hole`, `ring` | A hole smaller than the rule set's, or less copper about one than it asks: a footprint's pads once for the footprint, each via, each hole. |
| `edge` | Copper nearer the outline than the rule set's edge distance, over it, or too near a hole: nearer than the rule set's clearance, or than what the hole keeps clear where that is more. |
| `keepout` | A track or a via in an area that is kept free. |
| `courtyard` | Two things in the same room. |
| `rating` | A part whose footprint is still the usual of its kind, given with no run at rest, and smaller than the one the run asks for: a resistor or a transistor by twice what it dissipates, a capacitor by 1.25 times the voltage across it ([footprints.md](footprints.md)). A footprint that was said, or that a part's record gives, is not held. Only with a run. |
| `body` | A part whose footprint is smaller than the body its part's record states in its package (`axial 26 x 10 mm`, `radial 16x31.5`): one said by hand, or the largest of its kind where the body is larger than any that comes with the app. It says which footprint takes the body, or that none here does. Needs no run ([footprints.md](footprints.md)). |
| `pour` | Pads that a pour joins when it is taken as whole, and that the pour as it is made does not join to the rest of their net: no copper of it reaches them, or the copper they are on is an island. See "A pour as it is made" below. |
| `panel` | A `POT-16` that is where it was put while that footprint had its shaft 7.5 mm from its pins, which no terminal of the part has: its shaft is 16 mm from them ([footprints.md](footprints.md)), so it is 8.5 mm from the hole it was put under. Nothing is moved for you: move the part and route it again, or let the enclosure's `refit` drill where the shaft is; the enclosure's check says where each hole is off its part. |
| `star_ground` | Asked for with `rules --also star_ground`. With the pad of the ground's wire taken away, no piece of the ground's copper may hold parts of two stages: each stage has its own way back to the star. A poured ground is not a star, and there must be exactly one placed pad for the ground's wire. Route all joins each stage's ground in itself and leaves the ways back to the star for the hand. |
| `separation` | Asked for with `rules --also separation`. A supply's track and a signal's on one layer nearer than 1 mm. Route all keeps it. |

Copper is measured as it is drawn, shape against shape: a round pad, a square one, an oval, a track with its round ends, a via.

The current and the voltages are the run's at rest (`op`), as the bill of materials uses it. A net's current is the most any one part on it carries, and for a supply or the ground half of what all its parts carry together. That is the circuit at rest: what an output stage carries at full power is far more, so give those nets their width yourself (`width`). With `--no-run`, or where the circuit cannot be run, widths are held only to the rules and spacing only to what the board itself says of a net's voltage, and the answer says that. The spacing for a voltage is a rule of thumb for making a board, not a statement that a mains or high-voltage design is safe. The formula for current and the table of spacings are IPC-2221's as they are commonly published, written here without the standard to hand: the formula is held to the figure every table gives for 1 A, and the spacings should be held against the standard before they are relied on.

`daudio board rules` lists the rule sets:

| | Clearance | Track | Hole | Ring | Edge | From |
| --- | --- | --- | --- | --- | --- | --- |
| `default` | 0.25 | 0.25 | 0.4 | 0.2 | 0.5 | Ours: no finer than any maker's below, and easy to solder by hand. |
| `jlcpcb` | 0.10 | 0.10 | 0.15 | 0.18 | 0.2 | jlcpcb.com/capabilities/pcb-capabilities, two layers, 1 oz, read 2026-12-26. |
| `oshpark` | 0.153 | 0.153 | 0.254 | 0.127 | 0.381 | docs.oshpark.com/services/two-layer, read 2026-12-26. |
| `pcbway` | 0.10 | 0.10 | 0.15 | 0.15 | 0.25 | pcbway.com/capabilities.html, standard boards (the edge distance from its advanced table), read 2026-12-26. |

All in millimetres. A maker changes its figures: hold a board against the maker's page before it is ordered. A new set changes `rule_sets` in `crates/core/src/board/rules.rs`, the `enum` in `schema/board.schema.json` and this table, with the page and the day it was read.

### Spacing for voltage

What a net is taken to be at is the widest of what is known of it, so that no figure makes another's less:

| The figure | From |
| --- | --- |
| at rest | The run at rest (`op`). The ground, and every net of its class, is at nothing. |
| under signal | The least and the most the net was at over the runs of the `dissipation` analysis that [heat](heat.md) keeps a signal for: a plate swings far above where it rests. `daudio board faults`, `route`, `route-all`, `new` and the tool `board_edit` run it where the project keeps that signal; with none kept, nets are taken where they rest and the check's note says that nothing gave a swing. |
| as the board says | `daudio board volts NET VOLTS [--ac]`, for what the circuit does not model: a winding's alternating voltage, a supply drawn as a steady one. An alternating voltage is said by its root mean square and taken by its peak, √2 times that, either way from the ground's. It is held with no run at all. |

Two nets are as far apart as the farthest each goes, as if both were reached at once: the most of one less the least of the other. For two nets that move together that is more than they are ever apart; nothing here knows that they do. A net is as far from the ground as the farther of its least and its most.

What is held:

- **Net from net**, as before: copper of two nets nearer than the voltage between them asks.
- **The edge**: copper of a net nearer the board's outline than its voltage from the ground asks, where that is more than the rule set's edge distance. The edge is taken to be at the ground's: a board stands on, slides into or lies against a chassis.
- **A screw**: copper nearer one of the board's own holes, with what the hole keeps clear, than its voltage from the ground asks. A screw there, its head and the standoff under it are taken to fill the hole and what it keeps clear, at the ground's. A part's own mounting holes are not taken so.

A track or a via is held to the edge and to a screw where it is bare: where it lies on a pad of its own net it is copper that is there already, and the pad is held itself. The router keeps all three, by the same figures, so that it lays nothing the check then faults; a pad that is itself too near the edge or a screw is the placing's, and is said.

Each fault says which figure it went by: `with 140 V between them at rest`, `with up to 272 V between them (plate from 12.0 V to 270 V under signal; in up to 2.00 V either way under signal)`, `(heater up to 460 V either way as the board says of it)`.

**Whose figures they are.** The distances are the tool's own, after IPC-2221's table for bare conductors on the outside of a board as it is commonly published. They are no safety standard's: not a creepage or a clearance of IEC 60065, IEC 62368-1 or UL, which depend on the material, the pollution degree, the kind of insulation and the mains, none of which is known here. Where any voltage on the board asks anything, `faults` says so in a note, with which voltages it took.

A table you give is held beside them: `daudio board spacing "the name you know it by" 50=0.6 150=1.6 300=3.2` says that up to 50 V it asks 0.6 mm, up to 150 V 1.6 mm, up to 300 V 3.2 mm. The rows are held as you give them, for every voltage they cover, and the name is yours: nothing here knows the standard or checks the rows against it. The file keeps both under `rules`: `"volts": [{"net": "heater", "volts": "6.3", "ac": true}]` and `"spacing": {"name": "...", "rows": [[150, 1600], [300, 3200]]}`, a row being up to so many volts, so many micrometres. A distance is never less for it: where the table asks more than the tool's own figure the fault names the table and gives ours beside it (`which asks 1.6 mm by the works standard, table 3 (ours asks 0.6 mm)`); where it asks less, or the voltage is above its last row, the tool's figure stays and the fault says so (`1.25 mm by our own figure (the works standard, table 3 stops at 200 V)`).

**A pour** is held to the same distances where it is made, in the files a maker gets, since a pour has no copper of its own until then. `daudio board export` runs the circuit at rest first where the board has a pour (`--no-run`, or `run: false` through `board_export`, leaves it unrun), and each pour is held back:

- from every other net's copper on its layer by what the voltage between the two nets asks, where that is more than the rule set's clearance;
- from the board's edge, and from what a screw in one of the board's holes takes, by what its own voltage from the ground asks, where that is more than the rules keep;
- from a part's own metal, below, by what the voltage between the two asks;
- out of every keep-out that says no pour comes into it.

The answer says how far each pour was held back and for which voltage (`the pour of gnd on the back is held back for its voltage, by what the check asks of a track: up to 1.25 mm from other nets' copper (280 V from ht)`), and of a pour whose net nothing is known of, that it is held back by the rules' clearance alone. In the KiCad file a zone has one clearance for all: the most its voltage asks of any other net on its layer. **A pour as it is made.** What is left to connect takes a pour as whole: it joins whatever of its net lies inside its corners. Held back from everything else, a pour may not reach a pad, or may be in pieces, and a board on which the pour alone joins a pad would then pass and be open. So `daudio board faults` works the pours out as the files have them, with the run at rest where there is one, and says what they leave open (the rule `pour`): `the pour of gnd does not join R2.2 to the rest of gnd as it is made, held back from other copper, the edge, holes and keep-outs (by the rules, and by voltage where that is known and asks more): the copper of it that it is on is an island, with no neck to the rest as wide as the least track, 0.25 mm. Lay a track to it, or make room for the pour`; or `none of its copper reaches it`. It is worked out on a grid of 0.1 mm (coarser on a board of more than 300 square centimetres, so that the grid has three million cells at most), from the same list of what is painted that the files are written from. A neck or a sliver narrower than the rule set's least track is taken as no copper, as the KiCad file's `min_thickness` has it. What a track or a via of the net joins is counted: a pad on an island with a track to the rest is joined.

**Two pours of different nets on one layer.** The one poured later takes the place wherever the two would meet, and the earlier is held back from it by what the voltage between the two nets asks, or by the rules' clearance where that is more or nothing is known. The export says so, with the distance and the voltage. What is cut away for the later pour (about other nets' copper near it, along the edge beside it) is cut from the earlier pour too where it reaches it, so the earlier can lose more than it need; the check says if that leaves anything open. In the KiCad file the two zones have no order, and the export says to give the later the higher priority there. Pour the net that is to give way first.

**A part's own metal.** A part can have metal that is no pad of a net: the screw or the bush in one of its footprint's mounting holes, its body where the footprint says that is metal (`metal`, the potentiometers'), and a pad of such a part that no pin is on, which is a lug of its body. It is taken to be on the chassis, at the ground's, as a screw in one of the board's holes is. Copper of a net far from that is held from it by what the voltage asks, by the check (`creepage`: `a track of ht is 0.4 mm from the metal body of RV1 (ht at 280 V at rest; the metal of RV1 is taken to be on the chassis, at the ground's), which asks 1.25 mm to it`), by the router, and by a pour. `daudio board metal RV1 gnd` (`{"op": "metal", "ref": "RV1", "net": "gnd"}`) says the net the part's metal is on where that is known, and it is then held to that net's voltage; `daudio board metal RV1` takes it back to the chassis's. A body bears on the copper of its own side only, and one that stands off the board on its pins by as much as the voltage asks is not in the way (`POT-16` stands 1.6 mm). The part's own pads are not held from its own metal: that distance is the part's. A round body is taken as the square about it, which asks more room at its corners and never less. Which bodies are metal is ours: the footprints of the potentiometers say so, and no other does yet (a toggle switch's frame, a can capacitor's sleeve and a tube socket's saddle are not held).

Not held: a slot: nothing here mills one to lengthen a way across the board's face.

## Stripboard

A board with `strips` is a stripboard: copper strips on the back with a hole every tenth of an inch (2.54 mm), parts on the front, their leads soldered to the strips.

```json
"strips": {"across": 12, "down": 8, "run": "down", "cuts": [[4, 3]], "links": [[[6, 3], [6, 7]]]}
```

| Field | |
| --- | --- |
| `across`, `down` | How many holes, 2 to 200 each. |
| `run` | Which way the strips run: `across` (the usual, and then not written) or `down`. |
| `cuts` | Holes where the strip is cut through. |
| `links` | Wires on the parts' side, each from one hole to another, joining their strips. |

A hole is written across then down, counted from 1 at the top left, seen from the parts' side. Hole 1,1 is half a pitch in from the corner, so the outline is the holes' and nothing else's: a file whose outline is another is refused, as is one with tracks, vias or pours, which a stripboard has none of. The enclosure is not kept: a stripboard is cut to its circuit, not to a box.

What is connected is read from the strips: the holes of a strip between two cuts are one conductor, and a link makes two of them one. `Board::left` and the rule check (`daudio board faults`) hold that to the circuit the same way they hold tracks: a net in more than one conductor is `unrouted`, a conductor with two nets on it is a `short`, each said with its place. The check also says a lead that is in no hole, in a hole that is cut, or in a hole with another lead or a link's end (`strip`), and two parts in each other's room (`courtyard`). On a stripboard parts may stand a little closer than on a printed board, as they are bent to fit by hand. Clearances, widths and a maker's rules are not asked: nobody makes it but the builder.

`strip_all` lays out a circuit by itself. A control, and anything whose leads fit no holes, goes off the board on wires (a `WIRE-n` footprint in its place, which is said). The parts are then put down one at a time, the one sharing most nets with what is down next, each where it costs least in cuts, links and board; a link is upright, crosses no part and ends under none, and a place that would shut in a net other parts are still to join is taken only where there is no other. Nothing in it is sized for a circuit: it is worked out on the largest board there is, 200 holes by 200, and cut down to the holes used, and a board more than three times as long as it is wide costs as if it were wider, which is what keeps a long circuit from being one long row. It starts from each thing in turn and keeps the best, up to twelve things; of a circuit with more it starts from the ones joined to most others, fewer the more there are (144 divided by how many, and at least one), and says how many it started from, since another start might give a smaller board. It is the same every time for the same circuit; it refuses a board with locked parts or copper, and says so when it finds no layout. It is a start: by hand, `strips`, `place` with a `hole`, `cut` and `link` do the same things one at a time, and take any place, right or wrong.

`daudio board strips` with nothing (the tool `board_strips`) prints the list to build from: the size, the cuts, the links, and the hole of every lead. The drawing shows the strips, the holes and the cuts with the back's copper and the links with the parts; seen from the back it is the side that is cut and soldered. `fixtures/boards/placed/booster-stripboard.json` is what `strip_all` gives for the booster, with its picture from each side.

## Giving it to a maker

`daudio board export DIRECTORY` writes Gerber and drill files, where each part goes, the bill of materials with footprints, a KiCad board file and the enclosure's drilling template: [fabrication.md](fabrication.md).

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
| A dark circle, with a dashed one about it | A hole for a screw, and what it keeps clear of copper. |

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
