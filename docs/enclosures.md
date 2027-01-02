# Enclosures

The box a circuit lives in: its shape, what it is made of, what comes through its panels, what is left to do and wrong with it, and the drawings it is made from. `daudio enclosure` says and changes it, and the tools `enclosure_show`, `enclosure_edit` and `enclosure_export` do the same.

The code is `crates/core/src/enclosure/` (the types, the one way the file is written, the operations, the checks and the drawings, with no I/O) and `crates/server/src/enclosure.rs` (the one writer of `enclosure.json`). The schemas are `schema/enclosure.schema.json` and `schema/enclosure-op.schema.json`.

```sh
daudio enclosure box 125B                       # a standard die-cast box
daudio enclosure material AL-DIECAST --finish powder
daudio enclosure place-all                      # controls, jacks, footswitch, lamp
daudio enclosure                                # the box, its panels, what is left and wrong
daudio enclosure export ~/made/overdrive        # templates at full size, legends, artwork, flat pattern, STL and STEP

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

| Kind | Checked as | The hole | Behind the panel | Reaches in | Outside the panel |
| --- | --- | --- | --- | --- | --- |
| `control` | Taiwan Alpha RV16AF, the 16 mm metal shaft series | 7.5 mm, and 7.8 mm to its left a hole of 3 mm for the tab that keeps it from turning | 17 mm | 9.1 mm from the panel's inside | a knob of 15 mm, which is ours |
| `switch` | E-Switch 100 series, two poles, 1/4-40 bush | 6.35 mm | 12.7 by 11.43 mm | 12.85 mm from the panel's inside | not known |
| `jack` | Lumberg KLB 3, enclosed, put in from behind | 9.2 mm | 14.75 by 14.6 mm | 22 mm from the panel's inside | not known |
| `socket` | Lumberg NEB/J 21 C, put in from the front | 12.8 mm (the sheet's has two flats 11.8 mm apart) | 16.17 mm, the corners of its nut | 16.3 mm | a flange of 16 mm |
| `footswitch` | Taiwan Alpha SF17020F-0302-21R-L, three poles | 12.5 mm, which is ours: the sheet gives none | 19.6 by 17 mm | 19.7 mm from the panel's inside | a washer of 16 mm |
| `lamp` | Bivar MPC5, a holder for a 5 mm LED | 8 mm | 9 mm, ours | 12 mm, ours | a flange of 10 mm |
| `tube_noval` | Belton VT9-ST-1 | 19 mm, ours, and two holes of 3.4 mm for its screws, 28 mm apart | 23.6 mm | 16.5 mm | not known |
| `tube_octal` | Belton VT8-ST | 26 mm, ours, and two holes of 3.4 mm for its screws, 40 mm apart | 50 by 34 mm | 22.8 mm | not known |
| `mains` | Schurter 6100-3, an IEC C14 inlet screwed on from the front | a cut-out of 28 by 20 mm, and two holes of 3.5 mm, 40 mm apart | 28 by 20 mm | 20.5 mm | a flange of 48 by 23 mm |
| `fuse` | Schurter FEF 0031.1081 | 12.7 mm (the sheet's has a flat 12 mm across) | 16.2 mm | 33 mm | a collar of 15 mm |
| `bond` | an M4 earth stud | 4.3 mm, ISO 273 fine | 9 mm | 6 mm, ours | a washer of 9 mm |
| `mount` | an M3 screw | 3.2 mm, ISO 273 fine | 7 mm | | a washer of 7 mm |
| `vent` | | holes of 4 mm, spread over its `size`, a `pitch` apart (twice the hole if not said) | | | |
| `hole` | | 3.2 mm | | | |
| `cutout` | | its `size` | | | |
| `transformer` | | four holes of 4.5 mm (ISO 273 medium for an M4 bolt) on the mounting centres its `size` gives, which are its maker's drawing's: without them it is refused | | | |
| `foot` | Hammond 1421T2, a flat round foot that sticks on | none | | | 13 mm across, 4 mm tall |

**A kind is a maker's part as its sheet has it**, and `daudio enclosure kinds` (`enclosure_kinds`) says of each which: the part, the address of the sheet and the day it was read (all on 2026-12-26), which figure is the sheet's, which is worked out from the sheet's and how, which is ours, and what the sheet does not state. What a sheet does not state is filled in nowhere: it is in the check's *to know* list for each kind that is used, and nothing is checked for it. The records are `ITEM_KINDS` in `crates/core/src/enclosure/mod.rs`; no maker's drawing is in the repository.

- **A depth is behind the face the part sits against.** A part put in from behind (a potentiometer, a toggle, a jack, a footswitch) sits against the panel's inside, and reaches the panel's thickness further in from outside: the check and the solid count that. One put in from the front is measured from the panel's outside.
- **What lies outside** (a knob, a washer, a collar, a flange) is checked against its neighbours' and the panel's edge. Where the sheet gives no size for the nut and washer, that is not known and not checked.
- **Screws beside a part** (a tube's socket, the inlet) are holes of their own in every drawing and file, on a line across the panel as it is seen; a socket cannot yet be turned.
- **What a drill does not make**: a keyway, a flat in a hole. The template shows the round hole, and the kind says what the sheet draws.
- **The part in hand may be another.** Measure it before drilling, and give its item its own `drill`, `size`, `body` (how wide behind the panel) and `behind` (how far it reaches in): it is then checked as that, with no screws beside it and nothing taken for what lies outside. A `control` that says its own `drill` gets no tab's hole.
- **Read again on 2026-12-29**, each hole against its sheet: the potentiometer's 7.5 mm with its tab 7.8 mm beside (the sheet's hole of 3 mm for the tab is the one it gives for a board), the toggle's 6.35 mm for a 1/4 inch bush, the jack's 9.2 mm, the supply socket's 12.8 mm with flats 11.8 mm apart, the lamp holder's 0.315 inch (8 mm), and the footswitch's body of 19.6 by 17 mm, whose sheet still gives no hole. None differed.
- Also read, and not what a kind is: Switchcraft's 11, an open jack with a body of 19.1 mm that reaches 25.4 mm in. Two of them and a supply socket do not go across the end of a 125B between its bosses (49 mm); the slimmer KLB 3 does, with 1 mm between.

What a circuit brings: each potentiometer is a `control`, each switch a `switch`, each LED a `lamp`, each input and output a `jack`, each tube a socket (`tube_noval` for a triode, `tube_octal` for a pentode or a rectifier, unless the chosen part's record states a `package` of `noval` or `octal`), and, where the box is not fed from the mains, its first supply a `socket`. In what is fed from the mains each transformer of the circuit is a `transformer`, bolted to the chassis: place all does not place it, because where its bolts go is its maker's drawing's to say, and it is left to do until it is placed with them.

**Place all** (`place_all`) places everything of the circuit that is not placed yet, the same every time for the same box and circuit, and moves nothing. On a standard box a footswitch and the lamp that says the circuit is in are placed only for a circuit with one input and one output that is not fed from the mains, which is what a bypass goes between; any other gets neither, and one is added by hand where it is wanted. Every supply has its socket. A circuit with more jacks or sockets than a pedal's one of each has them all across the end, each in the middle of its share of the width (the inputs, the supplies, the outputs), and tubes in a row across the middle; whether they have room there the check says. In a box too narrow for three across, a second jack or socket of a kind is beside the first by what its kind takes of a panel and the millimetre there is to be between two.

On a chassis that is sized, the front has the input, the controls and switches and the lamp, the back the mains, its fuse, the earth, the supplies and the outputs, the top the tubes. Each is one row where the panel is wide enough for them all, by the widest of them and the millimetre between two, and as many rows as that takes where it is not, each row with its share of the panel's height: forty controls on a front of 430 mm are two rows of twenty. Whether the rows have room down the panel is the check's to say, and it names what is in the way of what.

Where place all sets the board in a box, it is taken to hang 10.7 mm under the top and its parts to stand 12 mm from it. The first is where a board stands on the long pins of 16 mm potentiometers, whose shoulders are 10.7 mm behind the face the part sits against (Taiwan Alpha, RV16AF-41); the second is ours. A footprint has no height and nothing of a board says how it is held, so neither follows from the project. The answer says both, and `board` with `under` and `tall` says what yours does.

**A hole is over its part.** A control, a switch or a lamp that is soldered to the board comes through the top where the board has it: the part's place on the board, through the board's place in the box, seen from outside (the board is seen from its back, so left and right change places). Place all takes each such hole from there. The check faults a hole that is more than 0.1 mm from its part, with both places and how far apart they are, as after the part or the board was moved; `refit` puts the hole over it, or the part is moved on the board.

**Refit** (`refit`, `daudio enclosure refit`) is for an enclosure whose places were made for other figures of its box, as one made before the standard boxes were their makers': it puts the board and everything place all places back where place all puts them now, says which it moved, and leaves what is the enclosure's own (a vent, a hole, a legend) where it is. A board that is small enough for the box and only in the wrong place is said to be so, with the wall it is too near, where it would fit, and this operation.

- In a standard box: the controls through the top where the project's board has them, if it is laid out for that box, and where its template would have them if not; a lamp under them and a footswitch near the front, as a pedal has them; the jacks and the supply through the back, the input on the right seen from above (in a box under 60 mm wide, through the sides). The board is taken to sit where the box's template has it.
- In a box of one's own size: across the front the input, the controls and the lamp; across the back, seen from behind, the mains inlet, its fuse and the earth stud where it is fed from the mains, the supply, and the outputs; the tubes in a row on the top, a third of the way from the back.

It is a start. Move a thing with `place`; a place over the edge or in another's way is taken, and said as wrong.

`legend` writes words on a panel, the middle of their baseline at a place, 3 mm tall unless said.

## The artwork

What is printed, etched or stuck on the box is part of `enclosure.json`: `artwork`, with the colour of the box under it, the ink, and marks on panels. Each mark has a name of its own, by which it is changed, moved and taken off, and is one of:

| Mark | What it is |
| --- | --- |
| `text` | words: the foot of their line at a place, at its middle unless `align` says `left` or `right`, so tall, turned if said |
| `scale` | ticks round a control from one end of its travel to the other, with what is written at each end. It goes where its control goes. A potentiometer turns 300 degrees, as its maker's sheet has it (Taiwan Alpha's 16 mm series, read 2026-12-26), and the ticks run from seven o'clock round by twelve to five |
| `line`, `rect`, `circle` | a line so wide; a rectangle or a circle, filled, or an outline so wide |
| `graphic` | the shapes of an SVG file in one colour, at a place and a size |
| `pattern` | a ground: lines or dots over the whole panel in one colour, `pitch` apart and `weight` wide, turned if said. With `clear` it keeps that far from everything on its panel and every other mark; without, it runs under them |
| `gradient` | a ground: the whole panel going from the mark's colour `to` another, down the panel or turned |

```sh
daudio enclosure art first --title OVERDRIVE     # a scale round each control, its name over it, a title
daudio enclosure art colours --box '#2f3338' --ink '#f2f2f2'
daudio enclosure art text model top 32.75,112 "MK II" --height 2.5
daudio enclosure art scale RV1 --ticks 11 --from 0 --to 10
daudio enclosure art graphic bolt top 32.75,86 7 ~/art/bolt.svg --colour '#e8a23d'
daudio enclosure art move 0,-2 title bolt
daudio enclosure art align centre title bolt
daudio enclosure art remove bolt
daudio enclosure art                             # what there is
```

### From a description

"A dark teal box with a cream wave pattern and art-deco lettering" is five commands:

```sh
daudio enclosure art palette teal '#0f4c4c'      # a colour by a name
daudio enclosure art palette cream '#f2e8c9'
daudio enclosure art colours --box teal --ink cream
daudio enclosure art first --title OVERDRIVE --font deco
daudio enclosure art pattern waves top waves --pitch 5 --weight 0.5 --seed 3 --clear 1.5 --colour cream
```

**A palette** is names for colours, for whoever designs: a name is said wherever a colour is asked, and what is written into a mark is the colour it stood for then. A name given another colour takes with it everything that was the old one (`daudio enclosure art palette cream '#e8d8a0'`), which is how a whole design is tried in another colour; `none` forgets the name and changes nothing else.

**The patterns** are made here from lines and dots, the same every time for the same panel and the same figures; none is anybody's drawing, and nothing is fetched:

| Pattern | What it is |
| --- | --- |
| `stripes` | straight lines |
| `waves` | lines that rise and fall, four pitches to a wave; with a `seed`, each begins somewhere of its own |
| `chevrons` | lines in a zigzag |
| `diamonds` | two sets of lines that cross |
| `dots` | dots in rows, each row half a step along from the last |
| `noise` | dots scattered by chance, the same for the same `seed` |

A pattern with `clear` is cut away round every hole (as far as what covers it: a knob, a nut, a washer), round every word and scale and every other mark, each made larger by that much, so that it keeps off them wherever they are moved to afterwards: it is worked out again each time it is drawn. A ground goes under everything that is no ground by itself, and a gradient under the patterns.

**The lettering** is `sans`, the computer's own sans serif, or `deco`: letters of ours (`crates/core/src/enclosure/letters.rs`), each a few strokes of one width with the bars set low, as the lettering of the 1920s and 1930s was. They are drawn as paths, so they are the same in every program and at every printer, and a word's width is known exactly. There are capitals (a small letter is written as its capital), figures, a space and `- + / . : ! '`; a word with anything else is refused by its letters. No font is added to the repository and none is fetched.

**Which lies over which** is the order of the marks, the first lowest: `daudio enclosure art order ID front|back|up|down`.

**A design is kept by a name** beside the box's own (`variants` in the file), to be compared and taken again:

```sh
daudio enclosure art keep teal-waves
daudio enclosure art palette cream '#e8d8a0'     # try it in another colour
daudio enclosure art compare teal-waves          # how they differ, and what the check says of each
daudio enclosure art take teal-waves             # the kept one is the box's again
daudio enclosure art drop teal-waves
```

**What each way of making it holds** is `daudio enclosure art suits`: a gradient is printed in colour or not at all and is left out of what is etched or screened, and each way is taken to hold a least line and a least letter:

| Way | Least line | Least letters |
| --- | --- | --- |
| `uv`, `waterslide` | 0.15 mm | 1.2 mm |
| `etch` | 0.25 mm | 1.5 mm |
| `screen` | 0.3 mm | 2 mm |

Those are round figures of ours, to ask a shop about, and no shop's.

A graphic's file is data. Only the `d` of each of its paths and its `viewBox` are taken; nothing in it is followed: no script, style, link, picture or `transform`, and what was not taken is said. Draw its shapes as paths first (a drawing program's "object to path"). The paths are kept in the project's file with the name of the file they came from; whose the drawing is, is the user's to know.

The artwork is one drawing wherever it is seen: on the flat panels, on the shaded solid with nothing where a hole is, and in the files written for whoever prints it. A control is taken to wear a knob 15 mm across and whatever is held by a nut to be covered 2.5 mm round its hole; letters of 1.2 mm and lines of 0.15 mm are taken to be the least a printer holds. Those are round figures of ours, said with the check: ask whoever prints it. There is no picture for a background and no area kept clear by hand. Words in `sans` are drawn by whatever program opens the SVG, in its own letters: for a printer, turn them to outlines there, or write them in `deco`.

### A picture that may be cut

A mark is checked as something to be read whole: within 1.5 mm of its panel's edge or over it, or under a knob, a nut or a washer, it is wrong. That is right for a title, a control's name, a scale and a line, and wrong for a picture that is meant to run off the panel or to have a lamp's bezel sit in it. A graphic is both kinds of thing (a logo to be read, a figure across a corner), so its kind does not decide: the design says it.

```sh
daudio enclosure art graphic figure top 52,102 36 ~/art/figure.svg --may-be-cut
daudio enclosure art cut figure          # of a mark that is there already
daudio enclosure art cut figure --not    # to be whole again
```

In the file the mark has `"may_be_cut": true`; a mark without the word is as it always was, and so is a file written before there was one. It can be said of a graphic, and of a rectangle or a circle that is filled; of letters, a scale, a line or an outline it is refused, and a pattern, a gradient, a painting and an image need no such word, being grounds with a rule of their own. Laid again under the same name (`art` with its `id`), a mark keeps it.

Such a picture is cut at the panel's edge wherever it is drawn: on the solid, on the panels side by side, in `art look` and the pictures, and in every file for whoever prints or etches it ([What is written out](#what-is-written-out)). On the solid and in the pictures nothing of it is where a hole is, and the knobs, nuts and lamps are over it; on the panels side by side it is drawn under what is on its panel, where another mark is drawn over.

The check then says what there is to know in place of what is wrong:

```text
the mark `figure` runs over the right and bottom edges of the top and is cut there: about 44 % of the rectangle it takes is off the panel
the mark `figure` on the top goes under lamp's flange: about 15 % of the rectangle it takes on the panel is not seen
```

The shares are of the rectangle the mark takes, counted at 64 places each way, and not of its ink: a figure that fills little of its rectangle may lose more or less than is said, so look at the picture. With nothing of it left to see (wholly off the panel, or wholly under what is on it) it is wrong. Whether it can be read against the box is checked as of any mark.

### A painting

Patterns and lettering are the floor. A face, or the whole box, takes a full illustration made from a sentence: "a psychedelic box inspired by Hendrix's head, with plugs, dominant red". Whoever designs it draws the picture as SVG, puts it on by a command, looks at what came of it, and corrects it:

```sh
daudio enclosure art brief --said "a psychedelic box ... dominant red" --subject "a head with a great mane, plugs in its ears" --mood psychedelic --dominant red
daudio enclosure art painting head top head.svg          # over the whole top, under everything else
daudio enclosure art wrap head box.svg                   # or one drawing over the top and the four sides
daudio enclosure art look top --png top.png              # the panel with what is on it drawn over: look at it
daudio enclosure art measure                             # how much of what is seen is which colour
daudio enclosure art part head                           # its parts, from the back
daudio enclosure art part head mouth --move 0,-1.4       # one part moved,
daudio enclosure art part head band --recolour '#22c7c0=#ffd23f'   # recoloured,
daudio enclosure art part head curls --redraw curls.svg  # drawn again from a file,
daudio enclosure art part head plugs --to front          # put in front, or taken out with --remove
daudio enclosure render --shaded --png box.png           # the box as it will stand
```

![The overdrive in its 125B, painted from that sentence](look/painted-overdrive.png)

That box was made so: `fixtures/enclosures/painted/red-mane.svg` is the drawing, ours and made for it, and a test goes through the commands (`the_overdrive_is_painted_from_a_description_by_commands_alone`).

**A painting** is a mark like any other (`kind: painting`), over its whole panel and under every other mark on it. What is taken of the drawing is its shapes: `path`, `circle`, `ellipse`, `rect`, `line`, `polygon` and `polyline`, each with its `fill`, its `stroke` and `stroke-width`, its `opacity` and whatever `transform` it stands under, written into the project's file as outlines of moves, lines and curves. Sixteen colours have their names; any other is `#rrggbb` or `#rgb`. Nothing in the file is followed or run: no script, style sheet, link, picture or reference; an entity is not opened; a fill that is a gradient or a pattern of the file's is not taken; what stands in `defs` is not drawn; and what was not taken is said by name. Letters are drawn as paths, or written with a text mark over the painting. A drawing is at most 2 MB and 4000 shapes. The file's `viewBox` is its sheet, and the sheet is made as large as covers the panel, about its middle: draw in millimetres of the panel (its size is in `daudio enclosure`) and what is drawn round a knob is round the knob. Whose a drawing is, and whom it is of or after, is the user's to know: nothing here asks.

**A part** is a group of the drawing with an `id` (the outermost, where groups are nested); a shape in no such group is of no part. A part is moved by so much on the panel, recoloured (one colour for another, or `all` it has), drawn again from a file's shapes on the painting's own sheet, put in front of the other parts or behind them, or taken out. A part that is not there is made by drawing it. Given again under its name, a painting is replaced whole.

**A wrap** is one drawing over several panels: the box unfolded about its top, the front below the top, the back above it, the left and the right beside it, each joined to the top by its own upper edge and as deep as the box is high. A 125B (65.5 by 121.2 by 39.8 mm) unfolds to a sheet of 145.1 by 200.8 mm with the top's corner at 39.8, 39.8. `art wrap ID FILE` puts a painting on each panel, called `ID-PANEL`, each showing its own part of the one sheet, so that a line drawn over an edge goes on down the side; `--over` says which panels. A part of a wrapped painting is worked on by the name the wrap was given, on every side at once. A test draws each side and holds the pixels on both sides of each edge of the top to each other (`crates/server/tests/enclosure.rs`).

**It works round the real box.** The painting goes under the knobs, the jacks, the footswitch and the lamp, and is not there where a hole is. The check says what each painting goes under and how much of its panel is not seen for that; the things on a panel and their places are in `daudio enclosure`, and `art look` draws each as the circle it covers, so a knob can be made an eye and a lamp a jewel. Every other mark is still held to what it was: a word under a knob or over a hole is wrong, as before.

**The designer sees what it made.** `daudio enclosure art look PANEL --png FILE` is the panel at ten pixels to a millimetre: the box's colour, the artwork, and over it what is on the panel. `daudio enclosure render --shaded` is the box as it will stand. The agent's tools give the picture back with every change to a painting (`enclosure_art_painting`, `enclosure_art_part`, `enclosure_art_image`, `enclosure_art_look`), with the measure beside it.

**The brief** is what was asked for, kept with the design (`brief` in the artwork): the words as they were said, the subject, the mood, and the family of colour that is to take most. It goes with a kept artwork into `variants`.

**The measure.** `daudio enclosure art measure` draws each panel that has artwork, at four pixels to a millimetre on the box's colour, leaves out what is a hole or under the thing on it, and counts each pixel into a family of colour. It says how much of what is seen each family takes, panel by panel and over all of them, and whether the brief's dominant one is the one that takes most; where it is not, that is wrong, with both figures. The families and their rule are ours (`daudio enclosure art families`):

| Family | A colour is of it when |
| --- | --- |
| `black` | it has under a fifth of full light |
| `white`, `grey` | it has under a sixth of full colour: white over four fifths of full light, grey under |
| `red` | its hue is within 15° of 0° (345° to 15°) |
| `orange` | 15° to 45° |
| `yellow` | 45° to 70° |
| `green` | 70° to 165° |
| `cyan` | 165° to 200° |
| `blue` | 200° to 260° |
| `purple` | 260° to 300° |
| `pink` | 300° to 345° |

So a dark red is red and a maroon is red; a pale pink that is nearly white is white. A printer's inks are not a screen's colours: the measure is of the drawing.

**Words on a painting** are held to what is under them where they lie, not to the box's colour: the painting is drawn without the marks over it, and where more than a quarter of what is under a word, a scale's figures or a line is too like its ink (a contrast under 2.5 to 1), that mark is wrong. A word that lies wholly on a filled rectangle or circle is held to that plate's colour instead.

**A picture of pixels** is a layer too (`kind: image`): a PNG or a JPEG, painted or generated by whatever made it, over the whole panel or with its middle and its size.

```sh
daudio enclosure art image photo top face.png                     # over the whole top
daudio enclosure art image sun bottom sun.png --at 32.75,60 --size 20x10
```

The file is copied into the project's `art/` under the first sixteen digits of its SHA-256 and `.png` or `.jpg`, written only by the backend's `enclosure.rs`, and `enclosure.json` names it there with its size in pixels; a file that is not what its name says is not read, one over 20 MB is not kept, and nothing of a picture is followed. The check says how many pixels to an inch a picture comes to at the size it is printed: under 150 is wrong, under 300 is said, and a picture whose file is gone is wrong. Those two figures are ours, to ask a shop about. A picture comes from whoever has it, or from an image model that is asked for one: [A picture from an image model](#a-picture-from-an-image-model).

### A picture from an image model

`daudio enclosure art generate` asks an image model for pictures for a panel, or for the whole box, and keeps what comes back as **candidates**: pictures that are on no panel, and no part of what the project's repository versions, until one is chosen. Two providers can be asked, each only where its key is in the environment:

| `--by` | Who | Key | The model asked, unless the settings say another | The others that can be set |
| --- | --- | --- | --- | --- |
| `openai` | OpenAI | `OPENAI_API_KEY` | `gpt-image-2.6-flare` | `gpt-image-2.6-sunburst`, `gpt-image-2.5-flare`, `gpt-image-2.5-sunburst` |
| `bfl` | Black Forest Labs (FLUX) | `BFL_API_KEY` | `flux-3.1-image` | `flux-3-image` |

```sh
daudio enclosure art brief --said "a grey heron standing in reeds at dusk, as a linocut print" --dominant blue
daudio enclosure art generate top --dry              # what would be sent where, and nothing sent
daudio enclosure art generate top --by both          # one picture of each provider, from the brief
daudio enclosure art generate top --by bfl --count 3 --prompt "reeds and water, nothing else"
daudio enclosure art generate --wrap                 # one picture for the box unfolded about its top
daudio enclosure art generate top --like sketch.png  # one recognisably close to a picture of yours
daudio enclosure art generate --more g2 --by both    # more like the candidate g2, of each provider
daudio enclosure art generate --more g2 --prompt "the sky a little darker"
daudio enclosure art generate top --like-artwork     # like the artwork the top has now
daudio enclosure art models                          # the models, their sizes, and who has a key
daudio enclosure art candidates                      # what is kept: who made each, when, how fine
daudio enclosure art candidate g2 --png g2.png       # one on its panel, with what is on the panel over it
daudio enclosure art candidate g2 --shaded --png g2-box.png    # the box as it would stand with it
daudio enclosure art choose g2                       # it is the picture of its panel
daudio enclosure art choose g2 --back                # off again; it stays a candidate
daudio enclosure art discard g1 g3                   # forget some
```

**Who is asked.** `--by openai`, `--by bfl`, or `--by both` for each of them at once, to compare. Without `--by` it is the settings' `provider`, and without that the first that has a key, OpenAI before Black Forest Labs. A provider whose key is absent is said to be absent and is never asked; with no key at all every one of these commands that would ask says so, names the two variables, and sends nothing. `daudio doctor` says which providers have a key.

**Nothing is sent unless a picture is asked for.** No other command, no pane and nothing the backend does asks an image model. What goes to the provider is the prompt, the model's name, the size and how many; with a picture to be like (below), that picture's pixels too. Nothing else of the project goes with it. The provider charges the key's account for each picture: this program knows no price and states none. The command says what goes to whom before it sends anything, each time, and `--dry` says it and sends nothing. The agent's tool `enclosure_art_generate` sends only with `send`; without it the answer is what would be sent, and the agent's instructions have it tell the user before the first request of a project.

**The prompt is built from the box.** The words are the kept brief's (what was said, the subject, the mood, the dominant colour), or `--prompt`'s. Round them the request says that this is flat artwork for print and not a photograph of a device, which face it is for and its size in millimetres, how the box is made, its finish and its colour, and each thing that stands on the face with how wide it stands and where its middle is, in hundredths of the face from the left and from the top, so that nothing that matters is put under a knob; and that the picture is to hold no letters, since the names are printed over it as marks. For a wrap it says where each panel lies on the sheet. `--exact` sends the prompt as it is. A prompt is at most 8000 characters, a limit of ours: it is kept whole with the candidate.

**The size.** A picture is asked for at the proportions of what it is for and at 300 pixels to an inch of it, the figure the check takes a print to want; `--ppi` says another, from 50 to 600. Where the model makes fewer pixels than that asks, or none of that shape, the nearest it does make is asked for and the command says how many to an inch that comes to. The sizes are each provider's documentation's: OpenAI's models take edges that are multiples of 16 up to 3840, a shape between 1:3 and 3:1 and 655,360 to 8,294,400 pixels; `flux-3.1-image` takes 250,000 to 16,822,272 pixels with no side under 177 and a shape within 8:1; `flux-3-image` takes sides of 256 to 6256. A picture of up to 4,194,304 pixels is asked for as a PNG and a larger one as a JPEG, ours, so that the file stays one a project can keep. At most 4 pictures are asked of a provider at once, a limit of ours.

**Like another picture.** When what is wanted is "like this one", the picture itself goes with the prompt, and what comes back is to be recognisably close to it, not a new idea from a description of it. Three things can be the picture to be like:

| | What goes with the prompt |
| --- | --- |
| `--like FILE` | a PNG or JPEG of yours |
| `--more ID` | a candidate's picture, for the panel that candidate is for: "more like this one" |
| `--like-artwork` | a drawing of the artwork the panel has now, without what stands on the panel |

Each provider takes it its own documented way, and the command says which before it sends: OpenAI by its image edits (`POST /v1/images/edits`, the picture in `images`), Black Forest Labs in `images` of the same request, which then edits from it. Round the picture the prompt says what to keep of it (what it is of, where each thing lies, its colours and how much each takes, the manner it is drawn in) and what may differ: `--prompt`'s words, as they were said, or nothing but small things when no prompt is given. The kept brief's words go along as what the picture was first asked for, and the box's faces and hardware as always.

What goes is never the file: the picture is read, drawn, and its pixels written again as a PNG, at most 4,194,304 of them, so whatever else the file held (where and with what a photograph was taken, a text, bytes after its end) stays here, and a file that is no picture is refused. From the command line `--like` names a file anywhere, since the user is the one naming it. The agent's tool takes no file at all, wherever it is: tools can put files into the projects repository themselves (a picture laid on a panel is copied into the project's `art/`, and stays there when it is taken off), so where a file lies says nothing of who chose to send it. A `like` given to the tool is refused with nothing sent, and the user names the file themselves. The same holds by the way round: the tool does not send "the artwork as it is" where that artwork holds a picture, a graphic or a painting other than a picture a model made here. Any of those may have come from a file through a tool, and nothing kept with a mark says where it came from that an operation could not write too, so none is trusted: lettering, scales and patterns go from a tool, and the rest the user asks for. A tool cannot name a picture a candidate (`art_candidate` is refused in `enclosure_edit`), so a file a tool laid on a panel does not reach a provider as artwork or as "more like it". From the command line all of it goes, since the user asks.

With each picture that comes back the command says how close it came, by two measures of ours: how much of the two pictures is in the same families of colour (the families the dominant colour is measured in), and how alike light and dark lie in them, from 1 for the same layout to 0 for nothing in common, each picture laid on 16 by 16 fields. They are said beside the pictures and are no verdict: there is no pass mark, since no figure of ours can be defended as the line between close and not. The two pictures are looked at side by side, and one that has drifted is asked for again. A candidate cut over several panels is kept only as its sides and cannot be the picture to be like.

**A wrap** is one picture at the proportions of the box unfolded about its top (`--wrap`, or `--wrap top,front,back`), cut into a picture for each panel it covers, each turned as its side is seen from outside. What of the sheet is on no panel is cut away.

**A candidate** is kept with its name (`g1`, `g2`, one past the highest there is), who made it, the model, the prompt as it was sent, the moment, and what the picture that went with the prompt was called if one did. A box keeps at most 24, a limit of ours.

**What is versioned and what is not.** A picture becomes part of the project when it is chosen, and not before:

| | Its picture | Who made it, the model, the prompt | In the projects repository |
| --- | --- | --- | --- |
| A candidate on no panel | `art/candidates/` | `art/candidates/candidates.json` | ignored: the folder holds a `.gitignore` of its own that ignores everything in it, so the repository's own `.gitignore` is not touched and a repository made by an earlier build needs nothing done |
| A chosen candidate | `art/` | `candidates` in `enclosure.json` | versioned: a clone has the box as it was designed, with the picture and where it came from |

`choose` moves the picture and the record from the first row to the second, and `choose --back` moves them back, unless something on the box still shows the picture. A record names its picture by a picture's name only (sixteen digits of its hash and what it is): a `candidates.json` that names anything else, as a path out of the folder, is refused when it is read, and nothing is moved or removed for it. `discard` forgets a candidate and removes its picture; one that is on the box stays on it, as a picture like any other with its file in `art/`. Pictures nobody chose cost money to make and are in no commit: copy `art/candidates/` yourself if they are to outlive the folder.

**Choosing.** `choose` lays a candidate on its panel as the mark `generated-PANEL`, a picture of pixels like any other, over the whole panel and under the words; a wrapped one on each of its panels. The candidate chosen before for that panel gives way to it, and both stay candidates. `choose --back` takes it off, and the box is as it was. Which candidate is the chosen one is read from the marks and kept nowhere else. A chosen picture is held to every check a picture is: its pixels to an inch, the words over it, the brief's dominant colour, what a way of making the box cannot print.

**A provider's failure** is told in the provider's own words with what to do: a prompt its moderation blocked (other words; the same fail again), a key it does not accept, an account without credit, a limit (wait), a model it does not know, no answer in time. A failure leaves the project as it was. Where two providers were asked and one failed, the other's pictures are kept and the failure is said beside them. A request that timed out may still be charged by the provider, and the message says so. OpenAI is given 300 seconds, since its guide says a complex prompt may take two minutes; Black Forest Labs makes a picture as a task that is asked after every second and a half for up to 300 seconds.

**Keys.** A key comes only from the environment. It is never written to the settings file, the project, a candidate, a log or a page, and never passed on a command line. It goes in one header of the requests to its own provider (`Authorization` for OpenAI, `x-key` for Black Forest Labs) and nowhere else; no redirect is followed; whatever a provider answers has the key taken out before it is shown. Black Forest Labs answers a request with the address to ask after the task at, and then with the address of the picture: each is read once by the parser the request itself uses, and asked only if that reading is `https` on a host that is `bfl.ai` or ends in `.bfl.ai`, with nobody named before the host and no port; what is asked is that reading and never the text. The picture is fetched without the key. OpenAI is asked only at its one address. The requests are made by `daudio` itself, the command or `daudio mcp` for the tool, in `crates/server/src/imagegen.rs`; the backend and the pages still ask the network for nothing. `DAUDIO_OPENAI_URL` and `DAUDIO_BFL_URL` are for the tests' stand-ins: only `http://127.0.0.1:PORT` or `http://localhost:PORT` is taken from them, so setting one cannot send a key anywhere else.

**The settings** (`settings.toml` in `$DAUDIO_CONFIG_DIR`, else `$XDG_CONFIG_HOME/daudio`, else `~/.config/daudio`) say who is asked and with which model. No key is ever in that file.

```toml
[images]
provider = "both"                     # openai, bfl or both; without it, the first that has a key
openai_model = "gpt-image-2.6-sunburst"
bfl_model = "flux-3-image"
bfl_region = "us"                     # global (api.bfl.ai), eu or us
```

A model that is not one of the table's is refused with the ones there are, before anything is sent: a model's sizes are part of what is known of it.

**Black Forest Labs' model.** `flux-3.1-image` is asked because it is the newest image model its documentation names: the [release notes](https://docs.bfl.ml/release-notes) have "FLUX 3.1 Image" under December 3, 2026 as "now generally available for text-to-image generation", with no image model after it (the entries since are for video and tools), and the documentation's first page says "Start with FLUX 3", "our latest model family". It is asked in its `quality` mode, the one the reference gives when none is said. Its integration guide says FLUX 3.1 Image is "not yet hosted in EU/EEA regions" and to use `api.bfl.ai` or `api.us.bfl.ai` for it: with `bfl_region = "eu"` and this model the command refuses before anything is sent and says so, and nothing is silently asked elsewhere or of another model. For processing in the EU only, set `bfl_model = "flux-3-image"` with it, which is hosted there.

**What a model is not asked.** Black Forest Labs' `grounding`, which lets the model search the web for a prompt, is sent as off. Nothing of a provider's answer but the picture is kept. No test asks a real provider: each is a stand-in on the test's own computer that answers with `fixtures/images/`. `crates/cli/tests/generate_real.rs` asks the real ones for one small picture each; it is ignored unless run by name with `DAUDIO_REAL_IMAGE_TESTS=1` and a key, and CI never runs it.

**The providers' interfaces.** The requests and the reading of the answers follow each provider's documentation as it was read on 2026-12-29:

| | OpenAI | Black Forest Labs |
| --- | --- | --- |
| A picture | `POST https://api.openai.com/v1/images/generations` with `model`, `prompt`, `n`, `size` (`WIDTHxHEIGHT`), `output_format`; the pictures are `data[].b64_json` | `POST https://api.bfl.ai/v1/flux-3.1-image` (or `/v1/flux-3-image`) with `prompt`, `width`, `height`, `grounding`, and for FLUX 3.1 `output_format`; the answer's `polling_url` is asked with `GET` until `status` is `Ready`, and the picture is fetched from `result.sample` |
| With a reference | `POST /v1/images/edits` with the same and `images: [{ "image_url": "data:image/png;base64,..." }]` | the same request with `images: [BASE64]` |
| A refusal | an HTTP status with `error.message` and `error.code`; `moderation_blocked` comes with `error.moderation_details` | an HTTP status with `detail`; or a task whose `status` is `Request Moderated`, `Content Moderated`, `Error` or `Task not found`, with `details` |
| Pages read | [Create image](https://developers.openai.com/api/reference/resources/images/methods/generate), [Create image edit](https://developers.openai.com/api/reference/resources/images/methods/edit), [Image generation](https://developers.openai.com/api/docs/guides/image-generation), [Error codes](https://developers.openai.com/api/docs/guides/error-codes) | [Integration guidelines](https://docs.bfl.ml/api_integration/integration_guidelines), [Errors](https://docs.bfl.ml/api_integration/errors), [Generate an image with FLUX 3.1](https://docs.bfl.ml/api-reference/utility/generate-an-image-with-flux-3-1), [Generate an image with FLUX 3](https://docs.bfl.ml/api-reference/utility/generate-an-image-with-flux-3), [Get result](https://docs.bfl.ml/api-reference/utility/get-result), [FLUX 3.1 Image](https://docs.bfl.ml/flux_3_1/flux31_image_overview), [Edit and control with FLUX 3.1 Image](https://docs.bfl.ml/flux_3_1/flux31_image_edit), [Release notes](https://docs.bfl.ml/release-notes) |

An answer that is not in the form read here is said to be so, and nothing is guessed from it. A model's name, a size or a path that a provider has since changed shows as that provider's refusal, in its words.

**What a way of making it holds.** A painting and a picture are colour all over: they go into what is printed (`uv`, `waterslide`) and are left out of what is etched or screened, and `daudio enclosure art suits` says so.

**What is stored.** A painting's shapes are in `enclosure.json` as they were taken, and a wrapped one's on each side it is on: the painted overdrive's file is 200 kB.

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

## The look

How the box and the things on it look is said with `finish`, for the shaded picture, the solid in the panes and the chassis pane. It is looks only: nothing is weighed, priced or checked by it, and the real box's checks are the same with any finish.

| Of | What is said | Where nothing is said |
| --- | --- | --- |
| the box | `colour` (`#rrggbb`, the same colour the artwork lies on) and `gloss` | the colour of its `finish` (bare metal, a blue paint, a dark powder coat, grey anodising, a varnished wood), and that finish's gloss: `gloss` for painted and varnished, `matte` for powder, `satin` for the rest |
| a thing on a panel | `colour`, `made_of` (`plastic` or `metal`) and `gloss`, of the one piece of it that stands furthest out of its panel: the knob of a control, the lever of a switch, the cap of a footswitch, the lens of a lamp, the front of an inlet | its kind's usual: a dark plastic knob (`satin`), bright metal (`gloss`), a red lens (`gloss`) |

A gloss is `matte`, `satin` or `gloss`: how much of the light a surface gives back as a sheen (none, 0.15 and 0.4 of it, falling off as the sixteenth power of how nearly the face lies half way between the light and the eye). These figures are ours, chosen for the picture; no maker's finish is measured by them. `made_of` changes what the piece is drawn as and nothing else: what the box is made of is its `material`. A thing of which nothing stands out of its panel (a vent, a cut-out) has nothing to finish, and saying one for it is refused. `none` puts back the usual. A thing keeps its finish when it is moved.

## Knobs and what else stands on a panel

A control has a plain knob until one is chosen: `daudio enclosure knob RV1 davies-1900` (the operation `knob`). `daudio enclosure hardware` (`enclosure_hardware`) lists the knobs and the shafts with where each figure came from.

| Knob | What it is | Across | Tall | Hole | Whose |
| --- | --- | --- | --- | --- | --- |
| `plain` | a plain round knob | 15 mm | 15 mm | 6 mm | ours |
| `davies-1900` | Davies 1900, a small round instrument knob | 1/2 in | 5/8 in | 1/4 in | Davies Molding, catalog 56, page 26 |
| `davies-1510` | Davies 1510, a short pointer bar | 3/4 in | 9/16 in | 1/4 in | the same, page 27 |
| `davies-1400` | Davies 1400, a small round knob with a pointer | 27/32 in | 13/32 in | 1/4 in | the same, page 27 |
| `davies-1470` | Davies 1470, a large round knob with a pointer | 1 1/8 in | 1/2 in | 1/4 in | the same, page 27 |
| `davies-1910` | Davies 1910, a small skirted knob | 3/4 in | 1/2 in | 1/4 in | the same, page 29 |
| `chicken-head` | a tall bar that ends in a point | 23 mm | 14 mm | 6 mm | ours |
| `aluminium` | a turned aluminium knob | 14 mm | 14 mm | 6 mm | ours |

The catalogue was read on 2026-12-27 in the copy a distributor keeps (`https://media.onlinecomponents.com/productfiles/mf-dav/daviesmoldinglrcatalog.pdf`): the maker's own site refuses to be read by a program. Of a maker's knob the catalogue's are its A (the widest it is, its pointer with it), its B (its height), its C and the 1/4 in plain moulded hole. C is the width at the top of a round one and the body of a skirted one, as the drawings show; of a knob with a pointer it is taken to be from its back to the middle of its shaft, which is read off a drawing that has no words. The catalogue does not state the depth of the hole, and lists each with and without a set screw. **Every shape is ours**: a few rings stacked, made from those figures, for the look; no maker's drawing or model is in the repository. A pointer points straight up its panel: where a control stands is not an enclosure's to say.

A control's shaft is one of Taiwan Alpha's sheet for the RV16AF (its page of metal shaft types, read 2026-12-27): `round-6` (R), `flat-6` (F, 4.5 mm across the flat), `knurled-6` (K, knurled and slotted) and `round-6.35` (R1). The sheet names none as the usual: `round-6` while none is said is ours. Whether a knob goes on is a rule of ours: a set screw holds it on a round or a flatted shaft that its hole is no narrower than and at most 0.4 mm wider than, and on no knurled one, for which there is no knob here. A knob that does not go on is refused, by the operation and in a file. A quarter-inch hole on a 6 mm shaft goes on, with the 0.35 mm said in the answer and among what is to know.

A knob chosen is what lies outside the panel round its control: the circle it sweeps as it is turned, which for one with a pointer is twice the longer of its two ends. It is checked against its neighbours and the panel's edge like any other, and the artwork's scale is drawn round it; choosing one is never refused for where it is. It is a line of the bill by its name (`knob-davies-1900`), and it is in the shaded picture and the STL and STEP files.

What else stands on a panel is drawn as what it is, from its kind's own sizes (`daudio enclosure kinds`) and ours where they say nothing: a control's washer, nut, bush and shaft; a switch's bush and a bat that leans; a jack's nut and its bush with the hole a plug goes into; a footswitch's washer, nut and domed button; a lamp's bezel and domed lens; a tube's glass; a foot. A control's tab hole has no screw's head in it. These are for the look and are checked as before, by their kind's record.

## The chassis pane

`daudio up` opens a **Chassis** pane under the circuit, and `daudio url chassis` prints its address for a pane or a browser of its own. It shows the box as a shaded solid that turns with the mouse, its panels side by side as the circuit pane's enclosure view draws them, a list of what is on them, and what the check finds. Everything in it is changed by the operations below, the same a command and the agent's `enclosure_edit` give:

- the box, its material, its finish, its colour and its gloss, in the row at the top;
- a thing is picked on a panel, on the solid or in the list; its kind, its panel, its place in millimetres from the panel's left and top, its colour, what it is made of and its gloss are changed beside the list, a control's knob and shaft are chosen there among the ones there are, and **Take it off** removes it;
- a thing is moved by dragging it on its panel: where it is let go is its place, to the half millimetre;
- **Something more** puts a thing of a kind in the middle of a panel, to be dragged from there; **Place all** places what of the circuit is not placed.

- the artwork's marks are listed under the things, each with its kind and its panel and a box, **May be cut**, that says of a graphic or a filled shape that it is a picture that may be cut ([A picture that may be cut](#a-picture-that-may-be-cut)); the box of a mark that cannot be one is off and says why;
- **Pictures made for it** lists the candidates an image model made ([A picture from an image model](#a-picture-from-an-image-model)), side by side: each as the box would stand with it on its panel and the real knobs, switches and lamps over it, with who made it, the model and how many pixels to an inch it comes to. **Choose** makes one the picture of its panel, **Take off** takes the chosen one off again, and **Discard** forgets one. The pane asks no model, and has no press for more like one: pictures are made by `daudio enclosure art generate` (with `--more ID` for more like a candidate) or by the agent, and appear here when they are kept. Each picture is shaded by the backend (`/api/enclosure/candidate`), from the project's own files.

The pane refuses no place: a thing over an edge, in another's way or under a mark of the artwork is put there, and the lamp and the list under it say what is then wrong with the real box, as `daudio enclosure` does. A change made by a command while the pane is open is shown without being asked for. A picked thing keeps its own colours on the solid, and is marked on its panel and in the list.

## What is checked

`daudio enclosure` prints three lists. *Left to do* is what is unfinished; *wrong* is what cannot stay as it is, and makes the command exit with 1; *to know* is what the answer rests on.

| What | Said as |
| --- | --- |
| a control, port, tube or LED of the circuit that is through no panel | left |
| a control, switch, jack or tube socket on a panel for something the circuit has not | left |
| no box, no material, or where the board sits not said while there is a board. For the board it says the largest room under the top that nothing on a panel reaches into, where that is, and whether the board fits in it. A thing behind a panel that ends above where the board hangs (a control 9.1 mm deep over a board 10.7 mm under the top) is not in the board's way and is not counted: the answer names each such thing over the room with how far it reaches, and says that the board is taken to go under it and that the room its lugs and wires need is not checked | left |
| the board fits where it sits: its size and place, and how far it is from the nearest wall; and the things over it that end above it and were not counted, as above | to know |
| the board laid out for one standard box and the enclosure another | left |
| a thing too near a panel's edge: what is behind the panel would be in the wall | wrong |
| two things in each other's way, on one panel or round a corner behind two | wrong |
| two things on one panel whose outlines are nearer than 1 mm | wrong |
| what lies outside the panel round two things' holes (a knob, a washer, a collar, a flange) in each other's way | wrong |
| what lies outside the panel round a thing's hole over the panel's edge | wrong |
| a kind that is used whose maker's sheet does not state something (a nut's size, the thickest panel): what, and that it is not checked | to know |
| a thing's name that has no clear place beside it: under it, above it, right or left of it, on the panel and under no other thing or name | wrong |
| a word of a legend that lies over a hole | wrong |
| a mark of the artwork under a control's knob, or under what lies outside the panel round another thing's hole: its washer, collar or flange as its kind has it, and 5 mm more than its hole where its sheet gives none | wrong |
| a mark within 1.5 mm of its panel's edge, or over it | wrong |
| a picture that may be cut ([A picture that may be cut](#a-picture-that-may-be-cut)) over its panel's edge, or partly under a knob or what lies outside the panel round a thing's hole: what is cut off and what is hidden, each as a share of the rectangle the mark takes | to know |
| a picture that may be cut with nothing of it left to see: wholly off its panel, or wholly under what is on it | wrong |
| letters under 1.2 mm high, or a line under 0.15 mm wide | wrong |
| a mark too like what it lies on to be read (a contrast under 2.5 to 1): the box's colour, either end of a gradient under it, or a pattern that runs under it with no `clear` | wrong |
| a scale's tick that would lie on a hole of its panel or within 0.4 mm of one (a potentiometer's tab has its hole at nine o'clock): it is not drawn | to know |
| a pattern drawn under 0.15 mm wide, or leaving less than that between its lines | wrong |
| a pattern of more than 20000 lines or dots on its panel | wrong |
| a pattern or a gradient that lies over a mark that is no ground | wrong |
| what a painting or a picture over its whole panel goes under, and how much of the panel is not seen for it | to know |
| a word, a scale's figures or a line over a painting or a picture, where more than a quarter of what is under it is too like its ink (a contrast under 2.5 to 1); one that lies wholly on a filled plate is held to the plate | wrong |
| the brief's dominant family of colour not the one that takes most of what is seen of the artwork: both figures | wrong |
| the brief's dominant family the one that takes most, and how much; or no artwork yet to hold it to | to know |
| a picture that comes to under 150 pixels to an inch at the size it is printed, or whose file is not in the project's `art/` | wrong |
| a picture that comes to under 300 pixels to an inch | to know |
| `deco` lettering whose strokes are under 0.15 mm wide (nine hundredths of its height: letters under 1.7 mm) | wrong |
| a scale round a control that is not on its panel | wrong |
| a thing in the board's way, unless it is soldered to the board | wrong |
| the board not inside the walls with 1 mm to spare, or its parts reaching below the floor; in a standard box the walls are where the maker's drawing has them at the board's depth, nearer than at the rim | wrong |
| in a standard box, the board or a thing behind a panel where a corner boss of the lid's screws is | wrong |
| a box that does not conduct round a circuit with an input: it screens nothing | wrong |
| a metal box that nothing joins to ground (no jack, no earth stud) | left |
| fed from the mains with no inlet, no fuse holder, or, in metal, no earth stud | left |

A thing's name is written in one place for every drawing (`Enclosure::labels`): the view, the drilling template and a picture all ask there, so a name is never under another thing in one and clear in another. `place_all` puts a pedal's lamp a row's pitch under its controls, clear of their outlines and of their names.

**The board's room.** The room a box leaves a board is the largest rectangle under its top that is inside the walls with 1 mm to spare and 1 mm clear of every thing on a panel that reaches in where the board and its parts would be: between the board's near face, as far under the top as `board` says or 10.7 mm, and the top of its parts, as tall as `board` says or 12 mm. What stands on the outside of a panel, as a transformer bolted on a chassis does, is in nobody's way inside; what is soldered to the board and comes through a panel is the board's own. `daudio board enclosure project` gives the board that room as its outline and says here where it sits ([board-file.md](board-file.md)). `daudio enclosure render` draws the board where it sits, dashed, with its size, on the top as it is seen through it; with `--overlay heat` the heat's own drawing of the board is in its place.

Each thing is taken as a block: as wide as its kind is behind the panel and as deep as it reaches in, from the panel's inside where it is put in from behind. In a standard box the board is 26 mm under the jacks' end where the jacks come through it: a jack reaches 22 mm in from a wall of 2 to 3 mm. The board is a block too: its outline's rectangle, `under` the top's inside (11 mm unless said, where board-mounted potentiometers hang it) and `tall` (12 mm unless said) with its parts. That is coarse, and errs towards saying that things meet.

A circuit with a supply over 60 V is taken to be fed from the mains; `daudio enclosure mains yes|no|auto` says otherwise. **Mains is only reminded of here.** Creepage and clearance of the wiring, the fuse's rating and the earth's continuity are not checked: they are checked on the build, by someone who knows how.

## What is written out

`daudio enclosure export DIRECTORY` writes into a directory somebody names, never into a project:

| File | What it is |
| --- | --- |
| `NAME-panel-PANEL.pdf` | a drilling template for each panel with anything on it, at full size: each hole with its middle marked, what it is for and its size, and a 100 mm line to hold a ruler to. A page of A4 where the panel fits one, and a page as large as the panel needs where it does not |
| `NAME-legend-PANEL.svg` | the words on a panel at full size, the panel's edge and holes drawn thin to lay it by |
| `NAME-art-PANEL-PROCESS.svg` | a panel's artwork at full size, the page being the panel, in layers a printer's program shows by name. With `--art uv` (unless said): `white`, every mark in one ink for the white a UV printer lays first, `colour` over it, and `drill`, the panel's edge and each hole with a cross at its middle, to lay the print by and not to print. With `waterslide`: `colour` with the box's colour carried 2 mm past the edge, `cut` and `drill`; `waterslide-mirrored` is the same the other way round, for a decal laid face down. With `etch`: `etch` in one colour, and `drill`. With `screen`: a layer `screen-N-RRGGBB` for each ink in the order they are first used, drawn black as a film is, and `drill`. A mark the way cannot make is left out, and said with the file. A picture that may be cut is in every one of these layers cut at the panel's edge, the `white` under it too: nothing of it is past the page, in the 2 mm a waterslide's colour is carried past the edge either. Like a painting it is not cut away where a hole is: the hole is drilled through it, and `drill` shows where |
| `NAME-art-PANEL-PROCESS.pdf` | the same sheet as a PDF at full size |
| `NAME-art-PANEL-proof.pdf` | the same as it will look with the holes drawn, to print on paper at 100 % and hold to the box |
| `NAME-body.stl`, `NAME-lid.stl` | the box as solids in millimetres, every hole through its wall: closed meshes, each edge shared by two triangles. A cast box is a body and a lid; a tray, an extrusion or a cabinet is a body |
| `NAME-hardware.stl` | what is on the box as it is drawn, each piece a closed mesh: the knobs chosen, the washers and nuts, the bushes, the levers, the lenses. Shapes of ours, for the look: no maker's model |
| `NAME.step` | the box's solids as STEP (AP214), as flat faces (`FACETED_BREP`), and each piece of what is on it by its name (`RV1 knob 5`) |
| `NAME-flat.svg`, `NAME-flat.dxf` | what is cut flat, seen from outside, in millimetres. In the DXF the cuts are on the layer `CUT` and the bends on `BEND` |

Print a template at 100 %, with no fitting to the page, and measure its line before drilling through it.

A folded tray's blank is its top with a flange on each edge and the corners cut away, the four bends down. Each bend is taken to have an inside radius of the sheet's thickness and a K factor of 0.4, which takes `2 (r + t) - (π/2)(r + 0.4 t)` from the two outside lengths it joins: 2.701 mm in 1.5 mm sheet. **Ask the shop for its own figures**; a blank made to these will be within a few tenths of a millimetre of the size asked, not exact. The corners are open and nothing joins them. An extrusion's flat pattern is its two end panels at the box's outside size, not the profile's inside; a cabinet's is its six panels at their outside sizes, with nothing taken off for how they are joined.

The solids are the box as its record has it: walls as thick as they are, a cast box's inside tapering from its floor to its rim as the maker's drawing gives the two, and its lid with the holes of its screws. They have no rounded corners and no bosses (the bosses are drawn in the view as blocks of their own): a drawing's radii are not all stated, and none is guessed. A hole too near an edge or across another is left out of the solid and said. Tests read the STL and the STEP back with readers that share nothing with their writers, to the box's size and the count of its holes (`crates/core/tests/solids.rs`). The STEP file has not been opened in a CAD program by us: say if yours refuses it.

## How it is looked at

`daudio enclosure render` draws the box as the circuit pane shows it ([views](views.md)): its panels side by side, each seen from outside, or with `--solid` the box itself from in front and above, turned by `--turn` degrees. These are pictures to look at, with no ruler on them: what a drill follows is the template above.

With `--shaded` the picture is of the solids, lit, with what is on the box and in it and its artwork on its panels: `--orbit` says where it is seen from (`three-quarter`, `top`, `bottom`, `front`, `back`, `left`, `right`, or degrees round and up as `-35,35`), `--apart MM` lifts the lid, `--section x=30` cuts it open and `--ghost` sees through its walls. `daudio enclosure view` with the same words turns the box in the running pane. What stands on the box (knobs, nuts, jacks, the footswitch, the lamp) is drawn at the round sizes of its kind, to look at and not to measure.

## In the bill

While there is a box, the bill of materials ([bom](bom.md)) has a line for it and for what is on its panels: `enclosure` (a standard box with its maker's number for the natural finish), `lid-screw` (the screws a standard box comes with, noted as such), `knob`, `transformer-bolt` (four for each transformer bolted on), `jack-socket`, `supply-socket`, `footswitch`, `lamp-bezel`, `tube-socket-noval`, `tube-socket-octal`, `mains-inlet`, `fuse-holder`, `earth-stud`, `socket-screw` (two M3 screws for each tube's socket and for the inlet), `foot`. A line names the maker's part its kind is checked as (`6.35 mm jack socket for a panel: checked as Lumberg KLB 3`) where every item of that kind is that part: it is the part the holes and the fit were checked for, and no order for it; the plain knob is ours and names none, and a knob that was chosen is a line of its own, by its maker's number where it has one (`knob-davies-1900`: `Davies Molding 1900 knob, 12.7 mm across and 15.875 mm tall, for a shaft of 6.35 mm`). They are derived each time and not kept. To price one, keep a line of the same name (`daudio bom extra enclosure --description ... --price ...`): it goes before the derived one.

## The file

`enclosure.json`, beside the circuit:

```json
{
  "format": 1,
  "shape": { "kind": "box", "name": "125B" },
  "material": "AL-DIECAST",
  "finish": "powder",
  "gloss": "satin",
  "board": { "at": [3000, 22000], "under": 10700, "tall": 12000 },
  "items": [
    { "what": "RV1", "kind": "control", "panel": "top", "at": [53000, 33000],
      "finish": { "colour": "#f2e8c9", "made_of": "plastic", "gloss": "satin" } },
    { "what": "footswitch", "kind": "footswitch", "panel": "top", "at": [33000, 101000] },
    { "what": "in", "kind": "jack", "panel": "back", "at": [11000, 19750] }
  ],
  "legends": [
    { "panel": "top", "at": [33000, 24000], "text": "OVERDRIVE" }
  ]
}
```

It is written one way: the items by panel and then by name, so the same box is the same bytes. `mains`, `gloss`, `variants` and a thing's `finish`, `knob` and `shaft` are there only where they were said; the artwork's marks are in the order they lie, the first lowest; the box's colour is the artwork's `colour`, and what was asked for its `brief`. A painting's shapes are in the file; a picture of pixels is a file of the project's `art/` beside it, which the mark names. `candidates` are the pictures an image model made that are on the box, each with its `id`, its `sides` (a `panel`, the `file` in `art/` and its `pixels`), `by`, `model`, `prompt`, `made` and, where a picture went with the prompt, `like`; they are there only while there are any. The candidates that are on no panel are written the same way in `art/candidates/candidates.json`, with their pictures beside it, which the projects repository ignores ([What is versioned and what is not](#a-picture-from-an-image-model)). A file that does not read says why (`fixtures/enclosures/broken/`).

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
| `finish` | how a thing looks where it stands out of its panel (`what`, with `colour`, `made_of`, `gloss`), or without `what` the box's `colour` and `gloss`; one not given is as it was, and `none` is the usual again |
| `knob` | the knob on a control's shaft and the shaft (`what`, with `knob`, `shaft`), each one of `daudio enclosure hardware`; one not given is as it was, and `none` is the usual again |
| `legend`, `unlegend` | words on a panel |
| `art` | a mark of the artwork on a panel, new or in place of the one of that `id` |
| `unart` | takes marks off, by their names |
| `art_move`, `art_align` | moves marks by so much; lines them up by their `left`, `centre`, `right`, `top`, `middle` or `bottom` |
| `art_cut` | says of marks (`ids`) that each is a picture that may be cut, or with `may` false that it is not |
| `art_colours` | the colour of the box under the artwork, and the ink; `none` is the usual one again |
| `art_first` | a first design: a scale round each control with the name the circuit gives the control over it (its reference where the circuit names none), and a title where there is room; with `font`, in that lettering. A scale is marked 0 and 10 at its ends, ours, since the circuit gives a control a name and no range: the answer says so, and `art` with the scale's `from` and `to` says others |
| `art_palette` | a colour by a `name`; given again, everything that was the old colour is the new; `none` forgets the name |
| `art_order` | a mark `to` the `front`, the `back`, `up` or `down` |
| `art_keep`, `art_take`, `art_drop` | keeps the artwork under a `name`; makes a kept one the box's; forgets one |
| `art_wrap` | one painting `over` several panels, the box unfolded about its top: a painting on each, called `ID-PANEL` |
| `art_part` | one `part` of a painting, on every side of a wrapped one: moved `by` so much, its colours changed (`recolour`), drawn again (`shapes`), put `to` the `front` or the `back`, or taken out (`remove`) |
| `art_brief` | what was asked for: `said`, `subject`, `mood`, `dominant`; one not given is as it was, and `none` forgets it |
| `art_candidate` | keeps a picture the project has as a candidate, on no panel: its `sides`, `by`, `model`, `prompt`, `made`, `like`. `daudio enclosure art generate` gives it, after it has kept the file |
| `art_choose` | makes the candidate `id` the picture of its panel (`generated-PANEL`), in place of the one chosen before; with `back`, takes the chosen one off again |
| `art_discard` | forgets the candidates `ids` and removes their pictures; one that is on the box stays on it, with its file |

An operation refuses only what cannot be: a box there is none of, a panel the box has not, a material the catalogue has not, a finish for a thing of which nothing stands out, a knob for what is no control or one that does not go on its shaft, a candidate there is none of.

`fixtures/enclosures/` holds what these give for the overdrive in a 125B and the tube amplifier in a folded steel chassis, with their drawings in `drawn/`. After a change to placing or drawing, store them again with `DAUDIO_UPDATE_ENCLOSURES=1 cargo test -p daudio-core --test enclosures` and look at the drawings.
