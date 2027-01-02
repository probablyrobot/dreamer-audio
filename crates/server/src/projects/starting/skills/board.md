---
name: board
description: Make the board for a circuit with the daudio tools. Covers a printed board with footprints, placing, routing, design rules and the files a maker takes (Gerber, drill, placement, a KiCad board), or a stripboard built by hand. Use when the user asks for a PCB, a layout, a footprint, a stripboard, Gerber files, or whether a board can be made.
---

<!-- daudio:skill -->

# The board

The order: the circuit right and simulated first, then `board_new`, footprints, the enclosure and placing, routing, `board_faults`, and only then the files. `board_read` gives what is on the board at any time.

When the user wants a board, `board_new` starts one from the circuit: every part gets a footprint, each port a pad for its wire, and the ground one. Read what it answers. The footprint of a part the catalogue has is its package's; the rest are the usual for the kind and the rating, and a default is only that: a power transistor or a large resistor with no part chosen gets a small footprint. Where a part's record states its body (`axial 26 x 10 mm`, `radial 16x31.5`) and the footprint is smaller, `board_faults` says so (`body`) and names the footprint that takes it, or says that none here does and the part needs one of its own. Choose the part in the circuit (`circuit_edit`, `set` its `part`) or say the footprint (`board_edit`, `footprint`), and tell the user which were defaults.

The board holds only what the circuit does not. Never copy a net or a part into it: change the circuit, then read `board_left`, which says what the board now has to do (a new part with no footprint, a part that is gone, a pin no pad is settled for, connections not routed). `fill` gives new parts their footprints and `prune` lets go of what the circuit no longer has. Which pad a transistor's pin is on comes from its part's `pinout`; with no part the commonest order is taken, so name the part before trusting it. A footprint from a KiCad file comes in with `board_import`, with where it is from and the licence its source states; do not guess one.

Not everything of a circuit goes on its board. In a tube amplifier the transformers, the choke, the filter cans, the sockets of the power tubes and the controls stay on the chassis; ask the user what does before placing, and follow what the enclosure already has through its panels. Say it with `{"op": "off", "ref": "T1", "where": "the chassis"}` (a port with `"port"`, and a net that is wired point to point and gets no copper, such as a heater's, with `"net"`). Such a part needs no footprint and no place. Each of its pins has a wire to the board's pad on its net, and the answer says which; where it says a pin has no pad, make one with `{"op": "pad", "name": NAME, "net": NET}` and place it where the wire leaves the board. `board_read` lists what is off the board with the pad of each pin: tell the user that list, since it is what they solder. `{"op": "on", "ref": "T1"}` puts one back.

`board_picture` shows you the board as the user's pane draws it: copper coloured by layer, thin lines for the connections still to make, and what has no place yet in a dashed box under the board. The user sees the same in the circuit pane, under Board.

To place it: say the enclosure if there is one (`{"op": "enclosure", "name": NAME}`; `board_enclosures` lists them), which gives the outline, or `{"op": "enclosure", "name": "project"}` for the project's own box of any shape, a chassis folded from sheet as much as a die-cast one: the board takes the largest room under its top that is inside the walls and clear of what is on the panels, the box is told where the board sits, and `enclosure_show` then says whether it fits; keep free what must stay free (`{"op": "keepout", "name": "heatsink", "area": [20000, 2000, 38000, 9000], "why": "the heatsink"}`; a pour is held back from other copper by voltage when it is made, and `board_faults` says which pads it then no longer joins (`pour`): lay a track to those; add `"no_pour": true` to one kept for voltage or for hardware that touches the board, so that no pour comes into it either); where a part's metal body or mounting hardware is on a net and not on the chassis, say so (`{"op": "metal", "ref": "RV1", "net": "gnd"}`), since copper far from it in voltage is kept from it; say the holes it is held by before placing (`{"op": "hole", "at": [3500, 3500], "drill": 3200, "clear": 2000}`: `clear` is the room of the screw's head or the standoff, which copper keeps out of; ask the user for the screws and where the box or the chassis has them, and do not invent them); then `{"op": "place_all"}`. It puts controls and lamps on the back where they come through the box's face, pads for wires at the edges and the rest on the front by stage, and says what did not fit. Then look at `board_picture` and mend by hand what you see: `place`, `turn`, `flip`, `move`, `align`, and `lock` what must stay before placing all again. Lengths in operations are whole micrometres. Read what is left after each change: `overlap`, `keepout` and `place` lines say what is in another's way, in an area kept free, or over the edge. The boxes' sizes are the usual ones, not a maker's drawing: tell the user to hold their box against the drilling before it is drilled.

To route it: `{"op": "route_all"}` makes every connection it finds a way for, on the front and the back, and says what it could not. It lays nothing in a keep-out or in the room a hole keeps clear, and the check faults a track laid there by hand. It moves nothing, so when connections are left, move or turn a part that is in the way (`unroute` the nets about it first), or make the hard one yourself with `{"op": "route", "from": "R1.1", "to": "Q1.b"}` before routing all again. Give a net that carries real current its width before routing (`{"op": "width", "net": "out", "width": 1200}`): the usual is 0.3 mm for a signal and 0.6 mm for a supply, and the check knows only the current at rest. A ground plane is `{"op": "zone", "net": "gnd", "layer": "back"}`.

When the board passes and the user wants it made, `board_export` with a directory they name writes the files a maker takes (Gerber, drill, where each part goes, the bill with footprints), a KiCad board file, and the drilling template for the box as a PDF to print at 100 %. Ask where they want them; nothing goes into the project. Say plainly that the box's holes are the usual places and sizes and are to be held against the parts in hand, and that a ruler goes on the template's own before drilling.

For a small circuit somebody will build by hand, stripboard is the other way: `{"op": "strip_all"}` puts every part in holes with the cuts and links that make it the circuit, and controls off the board on wires. It replaces every place, so do it in place of placing and routing, not after. Holes are `[across, down]` from 1 at the top left, seen from the parts' side. To change what it gave: `{"op": "place", "ref": "R1", "hole": [3, 1], "rot": 270}` puts a part's first lead in a hole, `{"op": "cut", "at": [5, 3]}` cuts a strip, `{"op": "link", "from": [2, 3], "to": [2, 7]}` joins two. `board_strips` is the list to build from; give it to the user with the picture from both sides. `board_faults` says whether the stripboard is the circuit, as it does for copper.

Then `board_faults`, every time before you say a board is done: it measures the copper and says each short, each thing too near, each track too thin, each hole too small, with its place. `board_rules` lists the makers' rule sets; `{"op": "rules", "set": "jlcpcb"}` holds the board to one, and `"also": ["star_ground", "separation"]` asks for the optional rules. Ask for them before `route_all`: it then keeps a supply's track 1 mm from a signal's, and under a star joins each stage's ground in itself and says that the way from each stage back to the ground's pad is left for you: lay each with `{"op": "route", "net": "gnd", "points": [...]}`, ending apart from the others on the pad, and run `board_faults` to see that the star is whole. In a tube circuit run it with the circuit runnable, so that spacing is held to the voltages: between nets, to the board's edge and to a screw in one of its holes. A net is taken where it rests, and as far as it swings where the project keeps a signal for its heat (`heat_edit`), so keep one for an amplifier: a plate goes far above where it rests. What the circuit does not model, say: `{"op": "volts", "net": "heater", "volts": "6.3", "ac": true}` is a winding's alternating voltage by its root mean square, taken by its peak; ask the user for the figure and do not guess one. Each fault says which figure it went by, and the note under them whose the distances are: the tool's own, after IPC-2221's table for bare conductors, and no safety standard's. Never name a standard's distance yourself. If the user gives a table from a standard they hold, `{"op": "spacing", "name": "...", "rows": [[150, 1600], [300, 3200]]}` holds it beside the tool's figures, as they gave it and under the name they gave. It is a rule of thumb for making a board, not a statement that a high-voltage design is safe, and say that to the user.

## Footprints

`board_footprints` lists the footprints there are, by words, and one by its name with every pad, its holes with no copper, where it comes through a panel, and the maker's sheet it is held to. One that no sheet was read for says it is ours and not verified, and `board_faults` names each such footprint on the board in a note: tell the user which they are, and that the part in hand is to be held against the footprint before the board is ordered. A sheet is one maker's; a part of another maker in the same package may differ.

A potentiometer's footprint goes by its terminal, which sets how far its shaft is from its pins: read the three there are with `board_footprints` and ask the user which part they have before placing. A board whose potentiometers were placed for an older figure is said by the check (`panel`); nothing is moved for you, so move the parts and route again, or let the enclosure drill where the shafts are (the skill `chassis`).

## Before you say a board is done

- `board_left` says nothing is left, or you have told the user what is.
- `board_faults` says no fault, with the circuit runnable so that widths and spacing are held to its currents and voltages.
- You have looked at `board_picture` from both sides.
- You have said which footprints were defaults and which are not verified.

## What not to do

- Do not write places or tracks into `board.json` by hand.
- Do not export for a maker a board that has faults without saying so.
- Do not call a high-voltage board safe: the spacing rule is a rule of thumb for making it.

## The other skills

Each is beside this one, in `.claude/skills/NAME/SKILL.md`. Read the one for the work before starting it.

- `circuit-design`: designing or reworking a circuit and its drawing.
- `parts-and-buying`: the parts catalogue, searching the web for parts, datasheets and models, references, the bill of materials and where to buy.
- `simulation`: running analyses, measuring, targets, the signal generator, sounds and listening to a render.
- `live-play`: playing the circuit live, holding the live model to ngspice, an instrument through it.
- `heat`: what each part dissipates, heatsinks, how warm the box gets.
- `chassis`: the enclosure: the box, what goes through its panels, knobs, artwork, its files.
- `production`: the production plan, its gates, the design package, logging built units.
- `circuit-import`: bringing a circuit in from a SPICE netlist, LTspice, KiCad or a published schematic.
