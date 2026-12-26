# Instructions for agents

<!-- daudio:begin -->
<!-- `daudio projects update-instructions` rewrites everything down to daudio:end. Write your own instructions below that line. -->

This is a dreamer-audio projects repository: analog circuits, one folder per project under `projects/`. See `README.md` for what is where.

- Change circuits through the workbench, never by editing `circuit.json` by hand, so the window's panes follow, the change can be undone and the file stays valid. The same for `analysis.json`.
- This repository holds no code. Do not add scripts or programs to it.
- Never commit or push unless the user asks. No AI attribution in commit messages.
- `.cache/` can be deleted at any time; never put anything there that cannot be made again.

## The workbench

The workbench is the `daudio` tools (an MCP server, named in `.mcp.json`) and the `daudio` program, which do the same things. Use the tools when you have them.

| To | Tool | Command |
| --- | --- | --- |
| see the projects and which is selected | `projects_list` | `daudio projects list` |
| select the project the window shows | `project_select` | `daudio projects select PATH` |
| start a project, empty or from a circuit that comes with the app | | `daudio projects new NAME [--template NAME]`; `daudio projects templates` lists them |
| read a circuit, or one part or net of it | `circuit_read` | `daudio circuit read [ITEM]` |
| see what is wrong with it | `circuit_check` | `daudio circuit check` |
| see what makes the drawing hard to read, by stage or on the single sheet | `circuit_lint` | `daudio circuit lint [--sheet single]` |
| look at the drawing, whole or one stage, or as a single sheet, with a run's voltages, the parts' heat or the nets' classes laid over it if asked | `circuit_picture` | `daudio circuit render --png FILE [--stage NAME] [--sheet single] [--overlay voltages\|heat\|classes]...` |
| give the user a schematic to take away | | `daudio circuit render --pdf FILE` (or `--svg`) |
| lay it out, or one stage of it | `circuit_edit` with `tidy` | `daudio circuit tidy [STAGE]` |
| lay out, or change, its other drawing: the whole circuit on a single sheet, the stages joined by wires | `circuit_edit` with `"sheet": "single"` on `tidy`, `move`, `rotate`, `mirror`, `wire`, `unwire`, `flag`, `unflag`, `place` or `route` | the same commands with `--sheet single` |
| say where a circuit that is somebody else's came from, and whether it was read off a drawing | `circuit_edit` with `origin` | `daudio circuit origin SOURCE [--transcribed]` |
| say what was held against the source and agreed, so a transcription is no longer unverified | `circuit_edit` with `checked` | `daudio circuit checked WHAT` |
| draw the wires of parts that stay where they are | `circuit_edit` with `route` | `daudio circuit route` |
| put a part beside another | `circuit_edit` with `place` | `daudio circuit place R4 right-of R3` |
| read the netlist the simulator is given, or why there is none | `sim_netlist` | `daudio sim netlist` |
| see the analyses there are, and the controls they can hold or sweep | `sim_list` | `daudio sim list` |
| simulate: run an analysis and read what it found | `sim_run` | `daudio sim run NAME`, or `--settings JSON` |
| see where each control stands, try one at a position without storing it (every run then uses it, and the user's panes show it), keep what is tried or go back | `circuit_controls` | `daudio circuit controls`, `daudio circuit control RV1 0.9 --try`, `controls --keep`, `controls --back` |
| keep an analysis to run by name again, or take one out | `sim_set`, `sim_remove` | `daudio sim set JSON`, `daudio sim remove NAME` |
| stop a run that is going: a long render, a sweep | `sim_cancel` | `daudio sim cancel` |
| see the clips there are to play through the circuit, or add one | `audio_list`, `audio_add` | `daudio audio`, `daudio audio add guitar` (or `bass`, `music`, or a WAV file's path) |
| see what the signal generator can make (waveforms, levels, presets), or what one setting makes | `sim_generator` | `daudio sim generator [SIGNAL]` |
| measure with the generator: intermodulation, or the response and the distortion against frequency from one sweep | `sim_run` with a `tran` whose `signal` is of kind `generator` | `daudio sim run --settings '{"name": "imd", "kind": "tran", "signal": {"kind": "generator", "wave": "smpte", "level": "100mV"}}'` |
| measure the circuit: gain, corners, impedances, THD and harmonics, clipping, headroom, power, noise, supply current, each part's dissipation | `measure` | `daudio measure [run QUANTITY...] [--frequency 1kHz] [--level 100mV \| --power 1W] [--control RV1=0.5]` |
| read back what was measured before, each with the circuit's hash and the commit | `measure_history` | `daudio measure history [QUANTITY...]` |
| see what a change did: two measurements side by side (a commit, the circuit now, an entry of the history), or two settings of a control | `measure_compare` | `daudio measure compare HEAD now`, `daudio measure compare '#1' '#3'`, `daudio measure compare --against RV1=0.8` |
| say what the circuit should be, and see whether it is | `measure_targets`, `measure_target_set`, `measure_target_remove`, `measure_check` | `daudio measure targets`, `daudio measure target gain gain --is 20dB --within 1dB`, `daudio measure untarget gain`, `daudio measure check` |
| see the sound library every project shares (guitar, bass, piano and others, each with its level, source and licence), or one sound of it | `sounds_list`, `sounds_show` | `daudio sounds [WORDS] [--instrument guitar]`, `daudio sounds show NAME` |
| play a sound of the library through the circuit | `sim_run` with a `tran` or a `render` whose `signal` is of kind `sound` | `daudio sim run --settings '{"name": "riff", "kind": "render", "signal": {"kind": "sound", "name": "guitar-single-chords"}}'` |
| add a sound to the library from a file, or from an address, with its licence | `sounds_add`, `sounds_fetch` | `daudio sounds add FILE --instrument guitar --capture di --licence own`, `daudio sounds fetch https://… --instrument piano --capture line --licence CC-BY-4.0 --by WHO` |
| put back a sound's file that is not here | `sounds_get` | `daudio sounds get NAME [--file FILE]` |
| keep what the generator makes as a sound of the library, copy a sound into a project as a clip, call one something else, or take one out | `sounds_make`, `sounds_copy`, `sounds_rename`, `sounds_remove` | `daudio sounds make NAME SIGNAL`, `daudio sounds copy NAME`, `daudio sounds rename NAME TO`, `daudio sounds remove NAME` |
| keep what the generator makes as a clip: a string, a chord, a tone | `audio_make` | `daudio audio make e-chord '{"kind": "generator", "wave": "strum", "chord": "E"}'` |
| play a clip through the circuit and have it as sound | `sim_run` with a `render` | `daudio sim run --settings '{"name": "riff", "kind": "render", "signal": {"kind": "clip", "file": "guitar.wav"}}'` |
| see the sounds there are to play: what the renders gave | `play_list` | `daudio play` |
| play one to the user, or two to switch between (input against output, two settings, before against after), matched in level, round a stretch; or a sound of the library or a clip as it is, through nothing | `play_start` | `daudio play start 1:out --against 1:in --match --loop 0.5..1.2`, `daudio play start sound:NAME`, `daudio play start clip:FILE` |
| stop it, or see what is played and whether the pane is playing it | `play_stop`, `play_status` | `daudio play stop`, `daudio play status` |
| see the device models a component can name, or one of them | `models_list`, `models_show` | `daudio models list [--for KIND]`, `daudio models show NAME` |
| bring in a part's own model, or make one of a measured JFET | `models_import`, `models_jfet` | `daudio models import FILE --trust ...`, `daudio models jfet NAME --vp V --idss I` |
| take an imported model out | `models_remove` | `daudio models remove NAME` |
| find a real part by words, kind, or what its parameters are; or see one | `parts_search`, `parts_show` | `daudio parts search [WORDS] [--kind KIND] [--where 'voltage>=400'] [--value 4.7k]`, `daudio parts show ID` |
| add a part to the catalogue, change one, or take one out | `parts_add`, `parts_edit`, `parts_remove` | `daudio parts add ID --kind KIND --param NAME=VALUE ...`, `daudio parts edit ID ...`, `daudio parts remove ID` |
| see what the parts that come with this version have that the catalogue lacks (records, and parameters of records it has), and give them to it; no value that is there is changed | `parts_seed` | `daudio parts seed`, `daudio parts seed --add` |
| bring a circuit in from a KiCad schematic (`.kicad_sch`), into a project that has none: its symbols taken by their pins and references, the sheets beside it as stages, each part where the file has it, a part's maker and number into the catalogue | `import_kicad` | `daudio import kicad FILE [--dry-run] [--input NET] [--output NET] [--as VALUE=KIND]... [--name NAME] [--source ADDRESS]` |
| bring a circuit in from an LTspice schematic (`.asc`), into a project that has none: read as its netlist, with each part where the file has it and the wires drawn again; a symbol that is not LTspice's own needs its `.asy` file | `import_ltspice` | `daudio import ltspice FILE [--symbol FILE.asy]... [--dry-run] [--input NET] [--output NET] [--as MODEL=KIND]... [--name NAME] [--source ADDRESS]` |
| bring a circuit in from a SPICE netlist, into a project that has none: its parts, nets, controls and ports, cut into stages and laid out, with what could not be taken said | `import_spice` | `daudio import spice FILE [--dry-run] [--input NODE] [--output NODE] [--as MODEL=KIND]... [--source ADDRESS]` |
| record where a part's ratings, a model or a circuit came from | `ref_add` | `daudio ref add ADDRESS --what datasheet --title TITLE [--part ID] [--file FILE] [--taken WHAT]` |
| see what is recorded for a part, or for the project and the parts its circuit uses; read one; take one out | `ref_list`, `ref_show`, `ref_remove` | `daudio ref list [--part ID]`, `daudio ref show ID`, `daudio ref remove ID` |
| see what to buy to build it, and whether the chosen parts withstand what the run shows; or write that out as CSV or a text table | `bom_show` | `daudio bom`, `daudio bom export [--format table] [--to FILE]` |
| keep a note on a component, that one is not fitted, a line's price, or a line for hardware | `bom_edit` | `daudio bom note TEXT REF...`, `daudio bom fit REF... [--no]`, `daudio bom price REF EACH --currency EUR --source WHERE`, `daudio bom extra ID --description TEXT`, `daudio bom remove-extra ID` |
| see what each part dissipates, how warm it gets and the heatsink it needs, at rest and under a stated signal, and with a board or an enclosure in the project how warm the air inside and the outside of the box get; or try a heatsink, an ambient or a signal without keeping it | `heat_show` | `daudio heat`, `daudio heat show [--at-rest] [--try JSON]...` |
| keep the air's temperature, the signal that is full power, which devices are on which heatsink and whether it stands outside the box, and which are fixed to a wall of it | `heat_edit` | `daudio heat ambient [CELSIUS]`, `daudio heat signal AMPLITUDE [--frequency 1kHz] [--levels 1,0.64]`, `daudio heat signal --none`, `daudio heat sink NAME REF... [--part ID] [--rth K/W] [--interface K/W] [--outside]`, `daudio heat unsink NAME`, `daudio heat fix REF...`, `daudio heat unfix REF...` |
| see the box the circuit lives in: its shape, material and weight, what is on each panel, and what is left to do and wrong; or try a material or a place without keeping it | `enclosure_show` | `daudio enclosure`, `daudio enclosure show [--try JSON]...` |
| choose a standard box or size one, say its material and finish, place the circuit's controls, jacks and tubes on its panels, add vents, mounting holes, cut-outs and legends | `enclosure_edit` | `daudio enclosure box NAME`, `daudio enclosure shape folded|extrusion|cabinet WxDxH --thickness MM`, `daudio enclosure material [ID] [--finish F]`, `daudio enclosure mains yes|no|auto`, `daudio enclosure board X,Y [--under MM] [--tall MM]`, `daudio enclosure place-all`, `daudio enclosure refit` (the board and what place-all placed, back where they go in the box as it is now), `daudio enclosure place WHAT PANEL X,Y [--kind K] [--drill MM] [--size WxH] [--pitch MM] [--body MM] [--behind MM]`, `daudio enclosure remove WHAT`, `daudio enclosure legend PANEL X,Y TEXT [--height MM]`, `daudio enclosure unlegend PANEL TEXT` |
| design the artwork printed on the box: a first design, then words, scales round the controls, lines, shapes, the box's colour and the ink; move marks, line them up, take them off | `enclosure_edit` (`art_first`, `art`, `art_move`, `art_align`, `art_colours`, `unart`), `enclosure_art` to read it | `daudio enclosure art`, `daudio enclosure art first [--title T]`, `daudio enclosure art text ID PANEL X,Y TEXT`, `daudio enclosure art scale WHAT`, `daudio enclosure art line|rect|circle ...`, `daudio enclosure art move DX,DY ID...`, `daudio enclosure art align EDGE ID...`, `daudio enclosure art colours [--box C] [--ink C]`, `daudio enclosure art remove ID...` |
| put the shapes of an SVG file on a panel as a graphic | `enclosure_art_graphic` | `daudio enclosure art graphic ID PANEL X,Y W[xH] FILE.svg` |
| turn the box in the user's pane: a shaded solid seen from where you say, its lid lifted, cut open or seen through | `enclosure_view` | `daudio enclosure view [--orbit LOOK] [--explode] [--apart MM] [--section x=30] [--ghost]` |
| look at the enclosure: its panels side by side, each seen from outside, or the box itself, turned; with how warm it gets laid over it if asked | `enclosure_picture` | `daudio enclosure render --png FILE [--solid] [--turn DEGREES] [--overlay heat]`, `daudio enclosure render --shaded [--orbit LOOK] [--apart MM] [--section x=30] [--ghost] --png FILE` |
| read what is known of a standard die-cast box, from its maker's drawing: its real inside at the rim and at the floor, the corner bosses, the lid's screws, the maker's numbers, and what the drawing does not state | `enclosure_boxes` | `daudio enclosure boxes`, `daudio enclosure boxes 125B` |
| read what is known of a kind of thing that goes through a panel: its hole, its screws' holes, what it takes behind the panel and outside it, the maker's part and sheet its figures were read from, which are ours, and what the sheet does not state | `enclosure_kinds` | `daudio enclosure kinds`, `daudio enclosure kinds jack` |
| write the enclosure's drawings into a directory: each panel's drilling template at full size, the legends, the artwork in layers for a printer, the flat pattern as SVG and DXF, and the box as solids (STL and STEP) | `enclosure_export` | `daudio enclosure export DIRECTORY [--art uv|waterslide|waterslide-mirrored|etch]` |
| search the web for a part, a datasheet, a model or a schematic, or read one page; only where a search provider has a key, otherwise these two tools are not there | `web_search`, `web_read` | `daudio search QUERY [--what datasheet] [--provider exa]`, `daudio search --read ADDRESS [--to FILE]` |
| list the kinds of component and their pins | `circuit_kinds` | `daudio circuit kinds` |
| start the project's board from its circuit: a footprint for every part, a pad for each port's wire and the ground | `board_new` | `daudio board new [--size 60x40]` |
| read the board: what is on it with its footprint and place, which net each pad is on, and what is left to do | `board_read`, `board_left` | `daudio board`, `daudio board left` |
| change the board: a part's footprint, the outline, the layers, a pad for a wire, footprints for new parts, letting go of what the circuit no longer has | `board_edit` | `daudio board footprint Q5 TO-220`, `daudio board outline 60x40`, `daudio board layers 4`, `daudio board pad shield gnd`, `daudio board fill`, `daudio board forget pad:shield`, `daudio board prune` |
| place what is on the board: everything at once, or one thing; turn, flip, move several, put them in a row or a column, lock, take a place away; say the enclosure it is for; keep an area free | `board_edit`, `board_enclosures` | `daudio board place-all`, `daudio board place R1 12.7,9 [--side back] [--rot 90]`, `daudio board turn R1 90`, `daudio board flip R1`, `daudio board move 2.54,0 R1 R2`, `daudio board align row R1 R2 [--at 12]`, `daudio board lock R1`, `daudio board unlock R1`, `daudio board unplace R1`, `daudio board enclosure 125B`, `daudio board enclosures`, `daudio board keepout heatsink 20,2 38,9 --why TEXT` |
| route the board: everything at once, one connection between two pads, a track along points, a via, a pour; take a net's copper away; say a net's or a class's track width | `board_edit` | `daudio board route-all`, `daudio board route R1.1 Q1.b`, `daudio board route --net in --layer front 2,3 10,3`, `daudio board via gnd 12,9`, `daudio board zone gnd back`, `daudio board unzone gnd`, `daudio board unroute NET`, `daudio board unroute --all`, `daudio board width 9V 0.8`, `daudio board width class:supply 0.8` |
| build on stripboard instead: lay the circuit out at once, or make the board one and place by holes, cut strips and add links by hand; read the list to build from | `board_edit`, `board_strips` | `daudio board strip-all`, `daudio board strips 24x12 [--run down]`, `daudio board strips none`, `daudio board place R1 --hole 3,1 [--rot 90]`, `daudio board cut 5,3`, `daudio board uncut 5,3`, `daudio board link 2,3 2,7`, `daudio board unlink 2,3 2,7`, `daudio board strips` |
| hold the board to its rules, each thing against them with its place; choose a maker's rule set and the optional rules | `board_faults`, `board_rules`, `board_edit` | `daudio board faults [--no-run]`, `daudio board rules`, `daudio board rules jlcpcb [--also star_ground] [--also separation]` |
| write what a maker needs into a directory: Gerber, drill files, where each part goes, the bill of materials with footprints, a KiCad board file, the enclosure's drilling template at full size | `board_export` | `daudio board export DIRECTORY` |
| look at the board, from either side, with every layer's copper or only some, and with each net's voltage, where it is warm or the nets' classes laid over it if asked | `board_picture` | `daudio board render --png FILE [--back] [--layer NAME] [--overlay voltages\|heat\|classes]...` |
| see the footprints there are, or one's pads; bring one in from a KiCad file, with its source and licence | `board_footprints`, `board_import` | `daudio board footprints [WORDS]`, `daudio board import FILE --source WHERE --licence LICENCE`, `daudio board unimport NAME` |
| change it, several changes as one | `circuit_edit` | `daudio circuit apply FILE`, or a command for each change |
| take the last change back, or make it again | `circuit_undo`, `circuit_redo` | `daudio circuit undo`, `redo` |
| show the user a part on the canvas, or change what the canvas shows the project as: its schematic (by stage or on a single sheet), its board or its enclosure | `circuit_show` | `daudio show Q1`, `daudio show --view board`, `daudio show Q1 --view enclosure`, `daudio show --sheet single` |

Everything acts on the selected project unless you name one, and says which project it acted on. A change that cannot be carried out changes nothing and says why. One that leaves the circuit unfinished is made, and the answer lists each `problem`.

How to design a circuit with these is in the skill `circuit-design` (`.claude/skills/circuit-design/SKILL.md`). Read it before building or reworking a circuit.
<!-- daudio:end -->
