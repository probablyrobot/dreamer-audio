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
| `box` | a standard die-cast box, by name: `1590A`, `1590B`, `125B`, `1590BB` ([the board file](board-file.md) has their sizes) | nothing: it is only drilled |
| `folded` | a tray folded from one sheet: the top and four flanges, open underneath. An amplifier's chassis | one blank with four bend lines |
| `extrusion` | a length of extrusion, closed round its top, bottom and sides, with a panel at the front and one at the back | the two end panels |
| `cabinet` | six boards: a cabinet of wood, a box of acrylic | the six boards |

A box of one's own has a `size` (across, from back to front, and high) and a `thickness`. Lengths are whole micrometres in the file and in a change written as JSON, and millimetres in the command. A die-cast box's wall is taken to be 2 mm.

The panels are `top`, `bottom`, `front`, `back`, `left` and `right`. Each is seen from outside: the top and the bottom with the back edge up, the four sides with the top's edge up. A place on a panel is from its top left corner as it is seen. A pedal's face is its top, and its jacks' end its back; a tray has no bottom.

## What comes through a panel

An item is `what` it is for, its `kind`, its `panel` and the place of its middle. `what` is a component's reference (`RV1`; `V1` for the two halves `V1a` and `V1b`), a port's name (`in`), or a name of its own (`footswitch`, `vent`). Which controls and ports there are is read from the circuit each time and never copied into the file: what the circuit has and no panel does is left to do, and so is a control on a panel that the circuit no longer has.

| Kind | The hole | Behind the panel | Reaches in |
| --- | --- | --- | --- |
| `control` | 7.2 mm, a 16 mm potentiometer's bush | 17 mm | 25 mm |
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

These are the usual sizes of such parts, written from memory, and no maker's: **measure the part in hand before drilling**, and give an item its own `drill`, `size`, `body` (how wide behind the panel) and `behind` (how far it reaches in) where it differs.

What a circuit brings: each potentiometer is a `control`, each switch a `switch`, each LED a `lamp`, each input and output a `jack`, each tube a socket (`tube_noval` for a triode, `tube_octal` for a pentode or a rectifier, unless the chosen part's record states a `package` of `noval` or `octal`), and, where the box is not fed from the mains, its first supply a `socket`.

**Place all** (`place_all`) places everything of the circuit that is not placed yet, the same every time for the same box and circuit, and moves nothing.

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
| the board not inside the walls with 1 mm to spare, or its parts reaching below the floor | wrong |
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

While there is a box, the bill of materials ([bom](bom.md)) has a line for it and for what is on its panels: `enclosure`, `knob`, `jack-socket`, `supply-socket`, `footswitch`, `lamp-bezel`, `tube-socket-noval`, `tube-socket-octal`, `mains-inlet`, `fuse-holder`, `earth-stud`. They are derived each time and not kept. To price one, keep a line of the same name (`daudio bom extra enclosure --description ... --price ...`): it goes before the derived one.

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
| `remove` | takes a thing off its panel |
| `legend`, `unlegend` | words on a panel |

An operation refuses only what cannot be: a box there is none of, a panel the box has not, a material the catalogue has not.

`fixtures/enclosures/` holds what these give for the overdrive in a 125B and the tube amplifier in a folded steel chassis, with their drawings in `drawn/`. After a change to placing or drawing, store them again with `DAUDIO_UPDATE_ENCLOSURES=1 cargo test -p daudio-core --test enclosures` and look at the drawings.
