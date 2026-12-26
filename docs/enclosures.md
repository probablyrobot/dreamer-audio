# Enclosures

The box a circuit lives in: its shape, what it is made of, what comes through its panels, what is left to do and wrong with it, and the drawings it is made from. `daudio enclosure` says and changes it, and the tools `enclosure_show`, `enclosure_edit` and `enclosure_export` do the same.

The code is `crates/core/src/enclosure/` (the types, the one way the file is written, the operations, the checks and the drawings, with no I/O) and `crates/server/src/enclosure.rs` (the one writer of `enclosure.json`). The schemas are `schema/enclosure.schema.json` and `schema/enclosure-op.schema.json`.

```sh
daudio enclosure box 125B                       # a standard die-cast box
daudio enclosure material AL-DIECAST --finish powder
daudio enclosure place-all                      # controls, jacks, footswitch, lamp
daudio enclosure                                # the box, its panels, what is left and wrong
daudio enclosure export ~/made/overdrive        # templates at full size, legends, flat pattern

daudio enclosure shape folded 430x200x60 --thickness 1.5   # a chassis of one's own size
daudio enclosure material STEEL-SHEET
daudio enclosure show --try '{"op": "material", "id": "PLYWOOD-BIRCH"}'
```

## The box

| Shape | What it is | What is cut flat |
| --- | --- | --- |
| `box` | a standard die-cast box, by name: `1590A`, `1590B`, `125B`, `1590BB`, `1590XX`, `1590DD` (below) | nothing: it is only drilled |
| `folded` | a tray folded from one sheet: the top and four flanges, open underneath. An amplifier's chassis | one blank with four bend lines |
| `extrusion` | a length of extrusion, closed round its top, bottom and sides, with a panel at the front and one at the back | the two end panels |
| `cabinet` | six boards: a cabinet of wood, a box of acrylic | the six boards |

A box of one's own has a `size` (across, from back to front, and high) and a `thickness`. Lengths are whole micrometres in the file and in a change written as JSON, and millimetres in the command. A die-cast box's wall is its maker's, at the rim.

### The standard boxes, from their maker's drawings

Every figure of a standard box is read from its maker's own drawing (`crates/core/src/board/boxes.rs`), which the record names with the day it was read. They are Hammond Manufacturing's, one PDF a box, read on 2026-12-26. `daudio enclosure boxes` prints what is known of each and where from, and `daudio enclosure boxes 125B` of one; the tool is `enclosure_boxes`. Millimetres:

| Box | Outside, with its lid | Inside at the rim | Inside at the floor | Inside height | Floor | Between the corner bosses | Lid screws, on centres of | Drawing |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `1590A` | 92.60 by 38.50 by 31.00 | 89.10 by 35.00 | 87.80 by 33.70 | 27.40 | 1.60 | 76.65 by 22.50 | 4, 82.60 by 28.50 | [1590A.pdf](https://www.hammfg.com/files/parts/pdf/1590A.pdf) |
| `1590B` | 112.40 by 60.50 by 31.00 | 107.58 by 56.50 | 107.05 by 55.45 | 27.00 | 2.00 | 96.10 by 44.50 | 4, 102.10 by 50.50 | [1590B.pdf](https://www.hammfg.com/files/parts/pdf/1590B.pdf) |
| `125B` (the 1590N1) | 121.20 by 65.50 by 39.80 | 117.70 by 62.00 | 115.91 by 60.21 | 35.30 | 2.90 | 104.10 by 49.00 | 4, 110.00 by 55.50 | [1590N1.pdf](https://www.hammfg.com/files/parts/pdf/1590N1.pdf) |
| `1590BB` | 119.50 by 94.00 by 34.00 | 113.83 by 89.50 | 112.66 by 87.16 | 29.75 | 2.25 | 103.50 by 78.00 | 4, 109.50 by 84.00 | [1590BB.pdf](https://www.hammfg.com/files/parts/pdf/1590BB.pdf) |
| `1590XX` | 145.20 by 121.20 by 39.30 | 140.70 by 116.70 | 139.00 by 115.00 | 35.05 | 2.25 | 126.00 by 102.00 | 4, 135.00 by 111.00 | [1590XX.pdf](https://www.hammfg.com/files/parts/pdf/1590XX.pdf) |
| `1590DD` | 188.00 by 120.00 by 37.00 | 182.99 by 114.99 | 179.26 by 112.26 | 32.00 | 2.50 | not known | 6, 178.00 by 110.00 | [1590DD.pdf](https://www.hammfg.com/files/parts/pdf/1590DD.pdf) |

The screws are 6-32 by 1/2 inch, in a 6-32 UNC thread, through holes of 4 mm in the lid (4.1 mm in the 1590XX's), and come with the box. The lid is 4 mm thick with its rib (4.1 mm).

How a drawing is read, where it leaves a choice:

- It gives two sizes of the inside, one in the section and a larger one in the view into the open box. The box is cast with draft, so the larger is taken as the opening at the rim and the smaller as the floor's, and the inside between them as straight. **The draft angle itself is not printed.**
- The view into the open box gives a second pair between the corner bosses that the lid's screws go into: half the difference is how far a boss stands in from each wall. **How far down a boss reaches is not dimensioned**; it is drawn to the floor, and is taken so.
- **Not stated by any of the drawings:** the corner radii, any tolerance, the walls' thickness other than at the rim. They are listed as not known and filled in nowhere. The 1590DD's drawing does not say how far its corner bosses stand in, so nothing is checked against them and its jacks are kept to the sides.
- **The `125B`** is a size several makers cast. The figures here are Hammond's box of that size, the 1590N1. No drawing of another maker's 125B was read (the one seller's page that was tried refuses to be fetched by a program, and was left alone): such a box differs by fractions of a millimetre, so hold yours against these before drilling.

No maker's solid model is in this repository; the box is modelled from the figures.

A pedal is built in the box upside down: its face is the box's floor, and the lid is underneath. So the face is the narrowest part of the inside, the bosses are in the corners all the way up to it, and the screws are in the bottom.

The panels are `top`, `bottom`, `front`, `back`, `left` and `right`. Each is seen from outside: the top and the bottom with the back edge up, the four sides with the top's edge up. A place on a panel is from its top left corner as it is seen. A pedal's face is its top, and its jacks' end its back; a tray has no bottom.

## What comes through a panel

An item is `what` it is for, its `kind`, its `panel` and the place of its middle. `what` is a component's reference (`RV1`; `V1` for the two halves `V1a` and `V1b`), a port's name (`in`), or a name of its own (`footswitch`, `vent`). Which controls and ports there are is read from the circuit each time and never copied into the file: what the circuit has and no panel does is left to do, and so is a control on a panel that the circuit no longer has.

| Kind | The hole | Behind the panel | Reaches in |
| --- | --- | --- | --- |
| `control` | 7.5 mm, a 16 mm potentiometer's bush, and 7.8 mm to its left a hole of 3 mm for the tab that keeps it from turning | 17 mm | 9.1 mm |
| `switch` | 6.4 mm, a miniature toggle's bush | 13 mm | 20 mm |
| `jack` | 9.5 mm, a 6.35 mm jack's bush | 16 mm | 21 mm |
| `socket` | 12 mm, a supply socket for a panel | 14 mm | 15 mm |
| `footswitch` | 12 mm | 18 mm | 25 mm |
| `lamp` | 8 mm, a 5 mm LED in its bezel | 9 mm | 12 mm |
| `tube_noval` | 19 mm, a nine-pin socket | 28 mm | 20 mm |
| `tube_octal` | 28.6 mm, an octal socket | 38 mm | 20 mm |
| `mains` | a cut-out of 27.5 by 20 mm, an IEC C14 inlet | 31 mm | 25 mm |
| `fuse` | 12.7 mm, a panel fuse holder | 15 mm | 35 mm |
| `bond` | 4.2 mm, an M4 earth stud | 8 mm | 6 mm |
| `mount` | 3.2 mm, an M3 screw | 6 mm | |
| `vent` | holes of 4 mm, spread over its `size`, a `pitch` apart (twice the hole if not said) | | |
| `hole` | 3.2 mm | | |
| `cutout` | its `size` | | |
| `transformer` | four holes of 4.5 mm (ISO 273's for an M4 bolt) on the mounting centres its `size` gives, which are its maker's drawing's: without them it is refused | | |

The `control` is Taiwan Alpha's 16 mm metal shaft series (RV16AF) as its maker's sheet has it ([the sheet](https://www.taiwanalpha.com/downloads?id=94&target=products), read on 2026-12-26): a panel hole of 7.5 mm for the M7 bush, one of 3 mm for the tab 7.8 mm from the shaft, a body of 17 mm, 9.1 mm deep behind the mounting surface for a single unit (11.5 mm for a dual one: say `behind`). The tab is to the left of the shaft as the panel is seen from outside, which is where it is with the terminals towards the panel's lower edge; an item that says its own `drill` is another part and gets no tab's hole. The other kinds are still the usual sizes of such parts, written from memory, and no maker's: **measure the part in hand before drilling**, and give an item its own `drill`, `size`, `body` (how wide behind the panel) and `behind` (how far it reaches in) where it differs.

What a circuit brings: each potentiometer is a `control`, each switch a `switch`, each LED a `lamp`, each input and output a `jack`, each tube a socket (`tube_noval` for a triode, `tube_octal` for a pentode or a rectifier, unless the chosen part's record states a `package` of `noval` or `octal`), and, where the box is not fed from the mains, its first supply a `socket`. In what is fed from the mains each transformer of the circuit is a `transformer`, bolted to the chassis: place all does not place it, because where its bolts go is its maker's drawing's to say, and it is left to do until it is placed with them.

**Place all** (`place_all`) places everything of the circuit that is not placed yet, the same every time for the same box and circuit, and moves nothing.

**Refit** (`refit`, `daudio enclosure refit`) is for an enclosure whose places were made for other figures of its box, as one made before the standard boxes were their makers': it puts the board and everything place all places back where place all puts them now, says which it moved, and leaves what is the enclosure's own (a vent, a hole, a legend) where it is. A board that is small enough for the box and only in the wrong place is said to be so, with the wall it is too near, where it would fit, and this operation.

- In a standard box: the controls through the top where the project's board has them, if it is laid out for that box, and where its template would have them if not; a lamp under them and a footswitch near the front, as a pedal has them; the jacks and the supply through the back, the input on the right seen from above (in a box under 60 mm wide, through the sides). The board is taken to sit where the box's template has it.
- In a box of one's own size: across the front the input, the controls and the lamp; across the back, seen from behind, the mains inlet, its fuse and the earth stud where it is fed from the mains, the supply, and the outputs; the tubes in a row on the top, a third of the way from the back.

It is a start. Move a thing with `place`; a place over the edge or in another's way is taken, and said as wrong.

`legend` writes words on a panel, the middle of their baseline at a place, 3 mm tall unless said.

## The material

A material is a part of the catalogue of kind `material` ([parts](parts.md)), which no circuit has. The ones that come with the app are classes, not products: `AL-DIECAST`, `AL-SHEET`, `AL-EXTRUDED`, `STEEL-SHEET`, `STAINLESS-SHEET`, `PLYWOOD-BIRCH`, `PINE`, `ACRYLIC`, `PLASTIC-PRINTED`, with the usual figures for each.

| Parameter | What it gives |
| --- | --- |
| `density` | the weight: the panels' area less their holes, times the wall, at this density |
| `cost_per_kg`, `cost_currency` | what that much material costs, to the hundredth. The seed states none: add them from what you pay (`daudio parts edit STEEL-SHEET --param cost_per_kg=1.20 --param cost_currency=EUR`). It is the material's cost, not a made box's, and a die-cast box is bought, not made: price its line in the bill |
| `conducts` | `yes` or `no`: whether the box screens what is in it |
| `thermal_conductivity`, `emissivity_bare`, `emissivity_painted`, `emissivity_anodised` | how it carries and radiates heat: read for the heat of the box ([heat](heat.md)) |
| `specific_heat` | joules a kilogram and kelvin: how long the box takes to warm up |

The `finish` is `bare`, `painted`, `powder`, `anodised` or `varnished`. All but bare cover a metal with something that does not conduct, which is said where the box is joined to ground.

## What is checked

`daudio enclosure` prints three lists. *Left to do* is what is unfinished; *wrong* is what cannot stay as it is, and makes the command exit with 1; *to know* is what the answer rests on.

| What | Said as |
| --- | --- |
| a control, port, tube or LED of the circuit that is through no panel | left |
| a control, switch, jack or tube socket on a panel for something the circuit has not | left |
| no box, no material, or where the board sits not said while there is a board | left |
| the board laid out for one standard box and the enclosure another | left |
| a thing too near a panel's edge: what is behind the panel would be in the wall | wrong |
| two things in each other's way, on one panel or round a corner behind two | wrong |
| two things on one panel whose outlines are nearer than 1 mm | wrong |
| a thing's name that has no clear place beside it: under it, above it, right or left of it, on the panel and under no other thing or name | wrong |
| a word of a legend that lies over a hole | wrong |
| a thing in the board's way, unless it is soldered to the board | wrong |
| the board not inside the walls with 1 mm to spare, or its parts reaching below the floor; in a standard box the walls are where the maker's drawing has them at the board's depth, nearer than at the rim | wrong |
| in a standard box, the board or a thing behind a panel where a corner boss of the lid's screws is | wrong |
| a box that does not conduct round a circuit with an input: it screens nothing | wrong |
| a metal box that nothing joins to ground (no jack, no earth stud) | left |
| fed from the mains with no inlet, no fuse holder, or, in metal, no earth stud | left |

A thing's name is written in one place for every drawing (`Enclosure::labels`): the view, the drilling template and a picture all ask there, so a name is never under another thing in one and clear in another. `place_all` puts a pedal's lamp a row's pitch under its controls, clear of their outlines and of their names.

Each thing is taken as a block: as wide as its kind is behind the panel and as deep as it reaches in. The board is a block too: its outline's rectangle, `under` the top's inside (11 mm unless said, where board-mounted potentiometers hang it) and `tall` (12 mm unless said) with its parts. That is coarse, and errs towards saying that things meet.

A circuit with a supply over 60 V is taken to be fed from the mains; `daudio enclosure mains yes|no|auto` says otherwise. **Mains is only reminded of here.** Creepage and clearance of the wiring, the fuse's rating and the earth's continuity are not checked: they are checked on the build, by someone who knows how.

## What is written out

`daudio enclosure export DIRECTORY` writes into a directory somebody names, never into a project:

| File | What it is |
| --- | --- |
| `NAME-panel-PANEL.pdf` | a drilling template for each panel with anything on it, at full size: each hole with its middle marked, what it is for and its size, and a 100 mm line to hold a ruler to. A page of A4 where the panel fits one, and a page as large as the panel needs where it does not |
| `NAME-legend-PANEL.svg` | the words on a panel at full size, the panel's edge and holes drawn thin to lay it by |
| `NAME-flat.svg`, `NAME-flat.dxf` | what is cut flat, seen from outside, in millimetres. In the DXF the cuts are on the layer `CUT` and the bends on `BEND` |

Print a template at 100 %, with no fitting to the page, and measure its line before drilling through it.

A folded tray's blank is its top with a flange on each edge and the corners cut away, the four bends down. Each bend is taken to have an inside radius of the sheet's thickness and a K factor of 0.4, which takes `2 (r + t) - (π/2)(r + 0.4 t)` from the two outside lengths it joins: 2.701 mm in 1.5 mm sheet. **Ask the shop for its own figures**; a blank made to these will be within a few tenths of a millimetre of the size asked, not exact. The corners are open and nothing joins them. An extrusion's flat pattern is its two end panels at the box's outside size, not the profile's inside; a cabinet's is its six panels at their outside sizes, with nothing taken off for how they are joined.

There is no 3D model yet.

## How it is looked at

`daudio enclosure render` draws the box as the circuit pane shows it ([views](views.md)): its panels side by side, each seen from outside, or with `--solid` the box itself from in front and above, turned by `--turn` degrees. These are pictures to look at, with no ruler on them: what a drill follows is the template above.

## In the bill

While there is a box, the bill of materials ([bom](bom.md)) has a line for it and for what is on its panels: `enclosure` (a standard box with its maker's number for the natural finish), `lid-screw` (the screws a standard box comes with, noted as such), `knob`, `transformer-bolt` (four for each transformer bolted on), `jack-socket`, `supply-socket`, `footswitch`, `lamp-bezel`, `tube-socket-noval`, `tube-socket-octal`, `mains-inlet`, `fuse-holder`, `earth-stud`. They are derived each time and not kept. To price one, keep a line of the same name (`daudio bom extra enclosure --description ... --price ...`): it goes before the derived one.

## The file

`enclosure.json`, beside the circuit:

```json
{
  "format": 1,
  "shape": { "kind": "box", "name": "125B" },
  "material": "AL-DIECAST",
  "finish": "powder",
  "board": { "at": [3000, 22000], "under": 11000, "tall": 12000 },
  "items": [
    { "what": "RV1", "kind": "control", "panel": "top", "at": [53000, 33000] },
    { "what": "footswitch", "kind": "footswitch", "panel": "top", "at": [33000, 101000] },
    { "what": "in", "kind": "jack", "panel": "back", "at": [11000, 19750] }
  ],
  "legends": [
    { "panel": "top", "at": [33000, 24000], "text": "OVERDRIVE" }
  ]
}
```

It is written one way: the items by panel and then by name, so the same box is the same bytes. `mains` is there only where it was said. A file that does not read says why (`fixtures/enclosures/broken/`).

## The changes

A change is an operation, applied all or none (`schema/enclosure-op.schema.json`):

| Operation | What it does |
| --- | --- |
| `box` | chooses a standard box; what is placed stays where it is |
| `shape` | sizes a `folded`, `extrusion` or `cabinet` box |
| `material` | the material and the finish; with neither, none |
| `mains` | whether it is fed from the mains; without `powered`, as the supplies say |
| `board` | where the board sits under the top; without `at`, not said |
| `place` | puts a thing through a panel, or moves it; what is not given stays as it was |
| `place_all` | places what of the circuit is not placed |
| `refit` | puts the board and everything place all places back where place all puts them for the box as it is now, and leaves the rest |
| `remove` | takes a thing off its panel |
| `legend`, `unlegend` | words on a panel |

An operation refuses only what cannot be: a box there is none of, a panel the box has not, a material the catalogue has not.

`fixtures/enclosures/` holds what these give for the overdrive in a 125B and the tube amplifier in a folded steel chassis, with their drawings in `drawn/`. After a change to placing or drawing, store them again with `DAUDIO_UPDATE_ENCLOSURES=1 cargo test -p daudio-core --test enclosures` and look at the drawings.
