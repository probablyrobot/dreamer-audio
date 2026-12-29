---
name: chassis
description: Design the enclosure of a build with the daudio tools. This is how to choose a standard die-cast box or size a chassis, its material and finish, place controls, jacks, switches, lamps, tubes and transformers on its panels, hold the holes over the parts on the board, choose knobs, design the artwork (lettering, scales, patterns, a painting drawn as vectors), and write the drilling templates, artwork and solids. Use when the user asks for a box, a chassis, a front panel, a drilling template, knobs, or how the build will look.
---

<!-- daudio:skill -->

# The chassis

The order: the box and its material, `place_all`, then holes held to the parts in hand and to the board, then hardware, then the artwork, then the files. Read `enclosure_show` after every change: it says what is left to do and what is wrong.

## The box and what goes through it

When the user wants to build it, give the circuit a box with `enclosure_edit`: a standard die-cast one by name for a pedal (`{"op": "box", "name": NAME}`; `enclosure_boxes` lists them), or one sized for the job (`{"op": "shape", "kind": "folded", ...}` for an amplifier's chassis, `extrusion`, `cabinet`). Then its material, `{"op": "place_all"}`, and read `enclosure_show`. Look at it with `enclosure_picture`: `flat` for every panel with its holes, `solid` with a `turn` for the box as it will stand.

- Place all is a start, the same every time, and it moves nothing. Move things with `place` until nothing is said to be wrong; a place is from the panel's top left corner as it is seen from outside, in micrometres.
- Ask the user what they have before settling a hole. The sizes are the usual ones for such parts and no maker's: say so when you hand over a template, and tell them to measure the part in hand. Give an item its own `drill`, `body` and `behind` when they tell you.
- The material is a part of the catalogue of kind `material` (`parts_search` with that kind). Use `try` in `enclosure_show` to compare: it changes the weight, the cost where the record states a price, and whether the box screens. Do not invent a price; add `cost_per_kg` and `cost_currency` to the record from what the user pays.
- A box that does not conduct screens nothing: say what the check says, and do not call a wooden or acrylic box quiet without a lining joined to ground.
- A supply over 60 V makes it a build fed from the mains. The check only reminds of the inlet, the fuse and the earth; it certifies nothing. Say that plainly, and never tell the user a mains build is safe.
- `enclosure_kinds` says what each kind of thing through a panel is checked as: a maker's part with the sheet its figures were read from, or sizes that are ours, and what the sheet does not state, which is not checked. The part in hand may be another: give its item its own `drill`, `size`, `body` and `behind`, and it is then checked as that, with nothing taken for what lies outside the panel. A tube's socket and a mains inlet bring their two screws' holes; a `foot` is stuck on and has no hole. A depth is behind the face the part sits against: a part put in from behind reaches the panel's thickness further in from outside, and the check counts that.
- `enclosure_hardware` lists the knobs there are for a control and the shafts a control can have, with whose figures each is: a maker's catalogue with its page and the day, or ours. Its shapes are ours and for the look. Ask the user which shaft their potentiometer has before choosing a knob for it: the usual one is only assumed, and a quarter-inch knob on a 6 mm shaft sits a little off its middle, which the answer says.
- `enclosure_boxes` says what is known of a standard die-cast box from its maker's drawing, and where from: read it before choosing a box. The inside is narrower at a pedal's face than at the lid, there is a boss in each corner for the lid's screws, and what the drawing does not state is listed, not guessed. A potentiometer gets a second, small hole for its tab. A transformer on a chassis is placed as a `transformer` with the mounting centres of its own maker's drawing as its size: find the drawing, do not guess them.
- To see the box as it will be, ask `enclosure_picture` for the `shaded` look: from the `top` for the face, `three-quarter` for the whole, with `apart` and `ghost` to see the board inside. `enclosure_view` turns the same solid in the user's pane.
- With a board in the project, a control, a switch or a lamp that is soldered to the board comes through the top where the board has it, and place all takes its hole from there. `enclosure_show` faults a hole that is not over its part, with both places and how far apart they are, as after a part was moved on the board or the board in the box. Then either move the part on the board (the skill `board`) or `{"op": "refit"}`, which puts the board and what place all placed back where they go and leaves the rest. Say where the board sits when it is not where it is taken to be: `{"op": "board", ...}` with how far it hangs under the top and how tall its parts stand.

## The artwork

- The artwork: start with `{"op": "art_first", "title": "..."}` in `enclosure_edit`, which puts a scale round each control with its name over it and the title where there is room, then say the colours (`art_colours`) and change marks by their `id` (`art` with the same `id` replaces one; a name the user wants in place of `RV1` is the `text` of `name-RV1`). Read `enclosure_show` after: a mark under a knob or a nut, by an edge, too small to print or too like the box is wrong. A logo comes from an SVG file with `enclosure_art_graphic`; only its paths are taken. Then look at the shaded picture from the top. The knob's size and the least letters are round figures: tell the user to ask whoever prints it.
- The look: `{"op": "finish", "colour": "#7a1f1f", "gloss": "gloss"}` is the box's colour and how much it shines, and with `"what": "RV1"` the colour, `made_of` (`plastic`, `metal`) and `gloss` (`matte`, `satin`, `gloss`) of what of that thing stands out of its panel: a control's knob, a switch's lever, a lamp's lens. `none` puts the usual back. It is looks only: no check changes with it, and a colour is not a part to buy. The user has a chassis pane (`daudio url chassis`) that shows the box turning with its finish and artwork, where they can pick, move and finish things by hand: what they change there is in `enclosure_show` the next time you read it. Look yourself with `enclosure_picture`, shaded.
- Artwork from what the user says they want ("a dark teal box with a cream wave pattern and art-deco lettering"): give the colours names (`art_palette`: `teal`, `cream`) and say the names from then on; `art_colours` with the box's and the ink; `art_first` with the title and `"font": "deco"`; then the ground, an `art` whose mark is `{"kind": "pattern", "pattern": "waves", "pitch": 5000, "weight": 500, "seed": 3, "clear": 1500}` in the ink's colour. `clear` is what keeps a pattern off every hole, knob and word: leave it out only for a pattern that is to run under them, in a colour the words can be read on. A pattern or a gradient goes under the rest by itself. Read `enclosure_show`, look at the shaded picture from the top, and try another `seed`, `pitch` or `turn`. The `deco` lettering is ours, drawn as strokes: capitals, figures and a few signs, and a word it cannot write is refused by its letters. Before changing a design the user liked, `art_keep` it under a name; `enclosure_art` with `compare` says how two differ, and `art_take` brings one back. `enclosure_art` with `suits` says what UV printing, a decal, etching and a screen cannot make of it; its figures are round ones of ours, so tell the user to ask the shop. No font and no pattern is fetched from anywhere.
- A painting, when the user wants a picture on the box and not a pattern ("a psychedelic box inspired by Hendrix's head, with plugs, dominant red"). Work as a painter does: draw, look, correct.
  1. Keep the brief first: `{"op": "art_brief", "said": "<their words>", "subject": "...", "mood": "...", "dominant": "red"}` in `enclosure_edit`. `dominant` is a family of colour: red, orange, yellow, green, cyan, blue, purple, pink, black, white, grey.
  2. Read `enclosure_show` for the panel's size and where each knob, jack, lamp and switch is, and compose round them: the painting goes under them, so nothing that matters may lie under a knob, and they can be part of the picture (a knob as an eye, the lamp as a jewel, a jack as a plug in the drawing).
  3. Draw the whole illustration yourself as one SVG in millimetres of the panel (its `viewBox` is the panel's width and height in millimetres, which `enclosure_show` gives), in flat shapes with their own colours, every figure in a group with an `id` (`sky`, `face`, `eyes`, `plugs`): those are the parts you correct afterwards. Use `path`, `circle`, `ellipse`, `rect`, `line`, `polygon`, `polyline`, `fill`, `stroke`, `opacity`, `transform`; no text (draw letters as paths, or add a `text` mark over the painting), no gradients, filters or pictures: what is not taken is said. Give it to `enclosure_art_painting` as `svg`. For the whole box, one drawing with `over`: the box unfolded about its top, the sides as deep as the box is high.
  4. Look at the picture that comes back, as you would at a canvas: is the subject there, does it read at the size of a pedal, what is hidden under a knob, is the dominant colour the one asked for (the measure is under the picture). Then correct by part with `enclosure_art_part` (`by`, `recolour`, `svg` to draw one again, `to`, `remove`), and look again. Several rounds are usual; do not stop at the first.
  5. Put the names and the title over it as `text` marks in an ink that reads there, read `enclosure_show` (a word that cannot be read on the painting, a brief that is not met and a mark under a knob are wrong), and look at `enclosure_picture` with the `shaded` look for the box as it will stand.
  A painting is printed (UV or waterslide), not etched or screened.

<!-- daudio:image-models begin -->
<!-- What an image model makes for the box is said between these two marks. -->
- A picture of pixels the user has (a painted or a generated image file) goes on with `enclosure_art_image`; the check says its pixels to an inch. `enclosure_art_look` shows a panel's artwork with what is on the panel drawn over it and measures its colours. You have no tool that makes a picture of pixels: say so if asked, and draw it as shapes instead.
<!-- daudio:image-models end -->

## The files

- `enclosure_export` writes the templates, the legends, the artwork for a printer (`art` says how it is put on: `uv` unless said), the box as STL and STEP, and the flat pattern where the user says. The flat pattern's bends rest on an assumed radius and K factor, printed with it: the shop's own figures go before them.

## What not to do

- Do not hand over a template without saying which sizes are a maker's and which are ours, and that the part in hand is measured first.
- Do not call a box screened, or a mains build safe.
- Do not invent a price, a transformer's mounting centres or a shaft.

## The other skills

Each is beside this one, in `.claude/skills/NAME/SKILL.md`. Read the one for the work before starting it.

- `circuit-design`: designing or reworking a circuit and its drawing.
- `parts-and-buying`: the parts catalogue, searching the web for parts, datasheets and models, references, the bill of materials and where to buy.
- `simulation`: running analyses, measuring, targets, the signal generator, sounds and listening to a render.
- `live-play`: playing the circuit live, holding the live model to ngspice, an instrument through it.
- `heat`: what each part dissipates, heatsinks, how warm the box gets.
- `board`: a printed board or a stripboard: footprints, placing, routing, the rules, the files for a maker.
- `production`: the production plan, its gates, the design package, logging built units.
- `circuit-import`: bringing a circuit in from a SPICE netlist, LTspice, KiCad or a published schematic.
