# Changelog

## Unreleased

- Changed: a transient of a circuit that has no input is run, where it was refused for want of one: with no `signal`, it is what the circuit does from nothing once its supplies are switched on, with how often its output repeats (`daudio-dsp`'s new `repeats`) or where it ends. An oscillator is seen no other way, since at rest it is balanced. ngspice is held to a sixteenth of a sample in such a run: an edge taken in one step came out with spikes of ten times the supply in it.
- Changed: clipping is looked for up to a hundred volts at the source and not ten, and is where the distortion goes over the mark and stays over, not the first level over it. A buffer on 18 V either side was told it does not clip; a stage that distorts a middling signal where its halves cross was told it clips there. The hundred volts is said to be a limit of ours where nothing clips under it.
- Changed: a transient with a sine, two tones or a burst runs at forty times its highest tone where that is more than 96 kHz, and says so. At 96 kHz two diodes clipping a 10 kHz sine were given 21.4 % of distortion and a second harmonic they do not make; they make 28.9 %. Where a `rate` that was asked for leaves harmonics out, a note says which are read.
- Changed: at rest a transistor is saturated when its collector is nearer its emitter than half of what its base is forward of it, and not under 0.2 V whatever it is made of: a germanium transistor working with 180 mV across it was called saturated. A warning that one is cut off says that the microamp it goes by is a limit of ours and that a stage meant to carry less is not at fault. The parts that are not judged at rest (JFETs, MOSFETs, tubes, diodes) are named in a note.
- Fixed: a circuit fed by a voltage or a current source that is a part, and not a supply port, was told of no supply, that the part's dissipation could not be worked out, and a supply current of nothing. A source that is a part is said with the supplies.
- Fixed: a `load` given with a net as the `output` went on the first output port, so that what was loaded was not what was read, and nothing said so. It goes on the net; with a probe it goes on the first output port and a note says so.
- Fixed: a sweep's response stopped at 10 Hz and 25 kHz whatever the sweep. It is read as far as the sweep goes.
- Changed: a transient or a dissipation with no `signal` says that the sine of 1 kHz and 100 mV it used is the usual, and a guitar's.
- Changed: two diodes in series are played live. A node that only diodes hold was refused, since the engine solves the linear part of a circuit by itself; each diode's junction there is split, a megohm in the linear part and as much taken out of the diode's own current, which leaves the circuit what it was. A node that only transistors hold (a cascode, the power amplifier's output stage) is still refused, by the part's name.
- Changed: how often a live model steps is advised from more than a small signal up to 10 kHz with the knobs as they stand. Its gain is judged from 20 Hz to 20 kHz, from the input's own net on, with each control at each end as well; and for a circuit that bends a signal, so are the fundamental and the harmonics of a sine at the levels it is held at. A circuit that clips hard was advised too few steps (1.6 dB from ngspice at a harmonic at two, 0.04 dB at eight), and a passive one once a sample where that was 7 dB out at 20 kHz. Where eight is advised the advice says how far each lesser number is. **This costs time: the overdrive, the preamp and the tube amplifier are advised 8 at 48 kHz where they were advised 4, and the preamp as advised takes 105 % of real time on the computer it took 54 % on.** `--over 4` plays it as before, and the check says what that costs: 0.46 dB from ngspice above 10 kHz, within the limit.
- Changed: a live model meets the limit against ngspice only if its gain is within 0.5 dB from 20 Hz to 20 kHz; it was judged to 10 kHz, and the octave above only said.
- Changed: most of what the tube amplifier's live model was found to differ from ngspice by, and whose reason was not found, was the stepping: 4.9 dB at a harmonic of a 1 V sine at the four steps it was advised is 1.5 dB at eight. What is left is stated with its figures.
- Changed: full scale going out of what plays live follows the circuit: the largest it gives for a sine as large as what goes in, with each control at each end, and four times what goes in where the circuit gives less. It was four times what goes in whatever the circuit, and the limiter takes no sample to be more than sixteen times full scale, so a circuit with more than 36 dB of gain was cut flat by the limiter and not by itself. Full scale going in is told to whoever plays as its own figure.
- Changed: the sine a live model is held to ngspice with is 10 mV, 100 mV and 1 V only where the circuit bends a volt. Where it does not, as a line stage or a power amplifier, the three levels are raised tenfold at a time until it does, a hundredfold at most, and the answer says the levels.
- Changed: a zener that names no model, and whose part has none, is not played live: it was played as one of 9.1 V, the usual of its kind, whatever the circuit was for. A fit of a diode's subcircuit says when it found no breakdown within the 95 V it looks to.
- Changed: a circuit too large for a live model is told so when it is compiled, with the limits, which are ours: 64 controls, and matrices of 262144 numbers. It was told by whichever engine would not take the model, in words about positions.
- Added: live play at 176.4 and 192 kHz.
- Changed: a live model that was made is remembered while the backend runs, with the full scale found for it, so that one thing played makes its model once and not for the start, for what says what plays and for what keeps a recording each. Making one plays sines through it, which takes four seconds for the tube amplifier; `daudio live start` waits up to two minutes for it and no longer ten seconds.
- Fixed: `tools/build-web.sh` copied the live engine's module from `target/` whatever `CARGO_TARGET_DIR` said, so that with one set the pages were given an older build as the new one.
- Changed: nothing in the product may be tuned to the circuits that come with it, and an audit of the code for that found what follows. A rule in `AGENTS.md` keeps it so, with circuits made for the purpose: generated ones, a chain of stages drawn by a seed and each held to ngspice as the reference circuits are, at a sample rate drawn by the seed too, and awkward ones made by hand (one part, forty controls, no input, supplies either side of the ground) that go through everything derived from a circuit.
- Changed: a transformer says what it is itself. Its value may state, after the impedances, its primary's inductance, its windings' resistances and its couplings (`10k:600 12H rp=820 rs=45 k=0.998 kh=0.99`). One that stated only its impedances was given the winding resistances and the couplings of one output transformer, the tube amplifier's, with no way to say others; those are now the usual, said to be ours and of what. A SPICE file's transformer keeps its file's own resistances and coupling where it was given the usual with a note that they differed.
- Changed: a speaker load may state its voice coil's `inductance`, the `resonance` of its cone and that resonance's `q` (`daudio circuit add-port ... --load speaker --resonance 32Hz --q 3.1`). Every speaker was the tube amplifier's twelve-inch guitar loudspeaker scaled to its impedance, resonating at 63 Hz whatever it was.
- Fixed: a circuit of one part was refused its ground. A ground with one pin on it was said to join nothing, though every source, load and supply returns to it.
- Fixed: a production plan found the board's ground pad only if the ground was called `gnd`, `0` or `ground`, and wrote `the board's pad gnd` whatever it was called; wired every supply's socket by its positive pole, one under the ground too; took a lamp that is a part of the circuit for the lamp of a bypass; left a footswitch unwired without a word where the circuit has more than one input or output; and called a build low-voltage from its supply ports alone. It finds the ground by its class, puts a negative supply's negative pole on its pad, wires only a lamp the circuit has not, says what it leaves unwired and why, and asks the run at rest whether any net is above 60 V: with no run it says that nobody has said it is a low-voltage build.
- Fixed: place all on a standard box gave every circuit a pedal's footswitch and lamp, a socket for its first supply only, a second jack of a kind under the first and through the panel's edge, and every tube in one place. A footswitch and its lamp are placed only for a circuit a bypass goes between (one input, one output, not the mains); every supply has its socket; more jacks and sockets than a pedal's are set out across the end, and tubes in a row.
- Fixed: a live model that gave no number at all for a frequency or a harmonic was found to differ from ngspice by nothing and to meet its limit, since the largest of the differences was taken in a way that passes over what is no number. A model asked for at a rate that is not offered was made at 48 kHz and held as if it were the rate asked; it is refused.
- Changed: a live model's refusal of a node that only devices hold names the part the node is inside (`a node inside Q5`, where it said `the node q5#2`) and says the commonest case, two diodes in series. When a clipped sine does not meet the limit against ngspice, the answer says that the advice on how often to step is from a small signal, and to hold it again stepping more often.
- Fixed: the analysis pane shifted by two lines now and then when Play through the circuit was pressed, and again when the sound was stopped. What is playing was written under the source bar only while something played, and arrived before or after what the render made, whichever answer was first; and the pane's own line (`Nothing has run yet`, `Waiting for the backend…`) took its two lines only while it had something to say, so the first run of a project moved the generator and everything under it up. Both now keep their two lines whether or not they say anything, as the level beside the meter keeps its height; what is longer than its room ends in an ellipsis and is whole in its title, and only why a thing failed is as long as it needs to be. A test makes each order of arrival happen by holding one answer back, and holds every frame of both.
- Fixed: a circuit file whose `rot` was not 0, 90, 180 or 270 (360, say), or whose place was near the end of what a number holds, ended the request that drew it instead of being drawn. Whatever can be read is drawn: such a thing is shown not turned, or at the sheet's edge, and the circuit's problems say which. A place is now within 1 000 000 of the origin either way, said as a problem beyond that and in `schema/circuit.schema.json`. The router takes of a wire what lies where it looks for ways and no longer its whole box, which for a slanted wire across a sheet was more than could be counted.
- Fixed: a switch's position holding a quote, a backslash or a control character was written between bare quotes, so `daudio circuit format` and every change to such a circuit wrote a file that was not JSON, or one with a key nobody wrote. A position is written as every other text is.
- Fixed: `daudio up` now and then said its backend did not start, and a `daudio status` beside a starting backend could stop it. Whoever asked whether a backend runs did so by taking the backend's own lock for a moment, and a backend that tried the lock at that moment took the question for another backend and gave up. A question now reads the backend's file first and asks the lock only shared, which makes nothing and which two questions do not refuse each other; and a backend tries for its lock for half a second before it says another one runs.
- Fixed: after a backend was killed its file stayed until the next one had started, and a command run in between said `not answering` and advised ending a process by a number that could be another program's by then. The file goes as soon as the next backend holds the lock, also when that start then fails, and nothing is called not answering unless its file is still there under a lock still held.
- Changed: the backend's token is in no command line and no request line. `daudio up` gives a restarted backend's addresses to Dreamer on `dream rpc`'s input (`web.navigate`) where it ran `dream browser ADDRESS#token=...`, which any user of the computer could read in the list of processes; and a page's WebSocket offers the token as a subprotocol (`Sec-WebSocket-Protocol: daudio, token.…`), where it was in `/ws?token=`. A token in an address is no longer taken at all.
- Fixed: with no answer from `dream config-dir`, or one that is not a whole path, the workspace file with the token was written under the directory `daudio up` was run in; `up` now stops and says so. Two posts at once to one key of a pane's small state could fail on the one temporary name they shared. A request that panicked while it held the database left its lock poisoned, and every request after it panicked too: the lock is now taken whatever happened under it.
- Fixed: the booster that comes as a reference circuit and a template rested saturated, 0.13 V on its collector, and amplified nothing. Its 2.2 MΩ bias resistor goes from the collector to the base in place of from the supply: the collector rests near 4 V (3.4 V to 4.6 V for a gain of 300 to 700), and a known answer holds it there. Its drawing, netlist, board and stripboard are stored again; a project made from the template before is not changed.
- Fixed, from a review of the simulation's path:
  - The phase the AC summary gives at a mark between two points of the sweep went the long way round where the phase wraps: +179° and -179° either side of the mark gave about 0° for an inverting stage. It goes the short way (`response::angle_at`). The table's column was right.
  - A net named `gnd` that is not the ground was the ground in the netlist, since ngspice takes `gnd` for node 0: such a net is now a node of another name.
  - A result read from the cache counts as used, and the cache of results is held to 1 GiB: the ones read longest ago go, and so does the directory of a run that never finished. A run whose result could not be kept (a full disk) failed after it had run; it is given as it was, and leaves no directory behind.
  - `models_import`, `import_spice`, `import_ltspice`, `import_kicad` and `ref_add` read a `file` named from the projects repository that climbed out of it with `..` or led out through a link. Such a path is refused; a file elsewhere is named whole.
  - A run ngspice finished after getting over a singular matrix by stepping was failed for the line it printed. It is a run, with a note; a net no direct current reaches is refused as before.
  - A pure tone whose cycle is no whole number of samples (440 Hz at 96 kHz) measured with harmonics it did not have, which put a floor under every distortion figure at such a frequency. The tone and its harmonics are fitted together and the floor is gone.
  - A raw file whose first plot had no points and was followed by another was read as one plot still being written, the next plot's header taken for its numbers.
- Fixed: a package was not the same bytes across a midnight, because the schematic's corner carried the day it was written. `daudio build package --day 2027-01-31` (and `day` in `build_package`) gives the day a package is of; without it it is today. The cover and the manifest state it, and the same project on the same day is the same bytes.
- Fixed: what a circuit file may hold is checked where it was not. A port's `net` is a net's name; a source's or a load's resistance is 1 mΩ to 100 GΩ, so a 0 Ω load is said, and its inductance and capacitance, a supply's voltage and resistance have their ranges; a pickup needs its inductance; a model's name is a name; the sections of one device are of one kind, but for a triode and a pentode in one envelope. A value is read more strictly: `4 7k` is no longer 47k (a space stands only before the prefix or the unit), `meg` is no longer mega (`M` or `Meg`, as the document says), and a number too large to count with is none. A text with a control character is a problem, and whatever a file holds, a drawing, a picture and a message are made without such characters: one in a part's name made the drawing something no browser read. A pane puts a piece of a drawing into the page only if it reads as one (`web/lib/piece.js`).
- Fixed: the circuit pane's Enclosure view showed the last project's box as a shaded solid when the selected project had no enclosure. Nothing a pane holds of one project's box, board or plan is kept when another is selected: the solid's triangles, the board's layer buttons, a lamp's words and the plan's sections go with it.
- Fixed: nothing in a projects repository is followed out of it. A symbolic link is never read for the search index or copied into a file of the repository's own; a folder that is a link is no folder, so nothing is made in it or moved into it; a project that holds a link is refused by name until the file itself is there; a repository in which something the projects share is a link (`refs/`, `sounds/` and what is in them, the database, `.trash`, `.cache` and the directories in them the app writes through, the instructions the app writes) is not opened at all, with the link named; `daudio projects commit` and `sync` do nothing while there is one; and a sync looks at what the remote has before taking it, and takes nothing that holds a link. git is run only on a directory that is a repository itself and is told to look no higher, so a projects directory inside another work tree no longer has that one committed to, fetched or pushed; `daudio doctor` says so, and names a link. A path given to `commit` is a path and not a pattern: `daudio projects commit 'a*'` no longer takes `ab` with it. A sync on no branch says so; a remote's address that begins with `-` is refused; a copy that fails leaves no half of a project where it was to be (what was made is in `.trash/`); and a change of case alone no longer replaces an empty folder of the other spelling where case tells names apart.
- Fixed, each found through a page test that failed now and then on a busy computer:
  - In the chassis pane, a figure typed into one of a place's two fields could be undone by the other typed straight after it: the second change took the first field's text, which a draw of the box as it was had written back. Each field now moves the thing along its own way only, worked out when the change's turn comes.
  - In the chassis pane, a thing just put on a panel was sometimes not picked: the pane reads the box again after its own change and again at the backend's word of it, and whichever was asked first ended without the box read. Whoever waits for a reading now waits for the newest.
  - The analysis pane's input and output meters showed only the last quarter of a second at each of its two tellings a second, so a short sound between them (a beep twice a second) could read as silence for as long as the two kept in step. What is told is now the largest since the last telling.
  - In the projects pane, search results that came again for a longer query put the keyboard's row back on the first, under a row already moved to. The same results now leave it where it is.
- Fixed in the pages:
  - The circuit pane showed RV1's control name and setting for RV10 and RV12 too: a control was matched to any component whose reference began with its own. It is its own component's, or its device's sections'.
  - A circuit pane of no size (hidden, say) gave a view of infinite height, and after a pan a view box that was not numbers until Fit was pressed. A pane of no size now leaves the view as it is.
  - A drag in the circuit pane that the browser took away (`pointercancel`) stuck: the view went on following the pointer. It ends the drag, and letting go after it is no click.
  - The circuit pane fitted the drawing again each time its connection came back, also after the view had been moved by hand, and let go of what was pinned.
  - In the projects pane, two answers that overlapped could leave the older tree, or the older count of changes, on screen.
  - In the projects pane, Enter pressed within the moment before a typed search was made acted on the list as it was before: it now makes the search and chooses from that.
- A Dreamer app, `probablyrobot.audio`, in `dreamer-app/`: the way into the workbench from Dreamer, so that it can be listed in Dreamer's app registry. It says whether `daudio` is installed, whether its backend runs and for which projects repository, lists the projects with the selected one, and opens the workbench; without `daudio` it says how to install it. It asks for `terminal.run` on its own pane and `grants.current`, and holds no token.
- The whole design as one package. `daudio build package --to DIR` (and `build_package`) writes the schematic by stage and as a single sheet, the bill of materials with where to buy, the board's files for a maker, the enclosure's drawings, drilling templates, STL and STEP, the artwork's print files, pictures of the finished box from several sides and of each painted panel, and the production plan into one folder, with a cover, a manifest of every file with its hash and what it was made from, and one archive of it all. Each file is the one its own command writes. The cover names the design, its version and the commit of the projects repository and states the gates; a design that is not ready is packaged and says so. The same project gives the same bytes: a PDF's objects are now put in one order whatever order its writer gave them.
- A painting on the box, from a description. `daudio enclosure art painting` lays a whole illustration drawn as SVG over a panel under everything else, with its shapes' own colours; `art wrap` lays one drawing over the top and the four sides, the box unfolded about its top; `art part` works on a named group of it (moved, recoloured, drawn again, put in front or behind, taken out). `art brief` keeps what was asked for with the design, and `art measure` draws the artwork and says how much of what is seen each family of colour takes and whether the dominant one asked for does: a brief that is not met, and a word that cannot be read on the painting, are wrong in the check, which also says what a painting goes under. `art look` is a panel with what is on it drawn over, and the agent's tools (`enclosure_art_painting`, `enclosure_art_part`, `enclosure_art_image`, `enclosure_art_look`) give the picture back with every change. `art image` places a PNG or a JPEG, kept in the project's `art/` and held to the pixels to an inch it comes to. No image model is called. The starting instructions tell an agent to draw, look and correct.
- Artwork from a description. `daudio enclosure art palette` names colours, to say wherever a colour is asked; `art pattern` lays stripes, waves, chevrons, diamonds, dots or noise over a panel, the same every time for the same seed, and with `--clear` cut away round every hole, knob and word; `art gradient` runs a panel from one colour to another; `--font deco` writes words in lettering of ours drawn as strokes. `art order` says which mark lies over which, `art keep`, `compare`, `take` and `drop` keep a design by a name beside the box's, and `art suits` says what UV printing, a decal, etching and a screen cannot make of it. The check says a pattern too fine, a ground over the words and words too like what they lie on; a scale's tick that would lie on a hole, as on a potentiometer's tab's, is not drawn. `enclosure export` writes each panel's artwork as a PDF beside its SVG, and for `--art screen` a film for each ink. No font and no pattern is added from anywhere or fetched.
- What stands on a panel is drawn as what it is: a control's washer, nut, bush and shaft, a switch's leaning bat, a jack's bush with its hole, a footswitch's domed button, a lamp's bezel and lens. A control's knob is chosen with `daudio enclosure knob RV1 davies-1900` (and `knob` in `enclosure_edit`, and in the chassis pane) among the ones `daudio enclosure hardware` lists: five of Davies Molding's by the sizes its catalogue gives, and three of ours. One that does not go on the control's shaft is refused, one that sweeps into its neighbour is said by the check, and the knob chosen is in the shaded picture, the STL and STEP files and the bill of materials. Every shape is ours, made from a few figures; no maker's model is added.
- A chassis pane, under the circuit in `daudio up` and at `daudio url chassis`: the box as a shaded solid that turns, its panels side by side, and a list of what is on them. A thing is picked, moved by a drag or by its place in millimetres, given another kind or panel, taken off or put on, and what is then wrong with the real box is said beside it. Everything it changes is an enclosure operation, the same a command gives.
- `daudio enclosure finish [WHAT]` (and `finish` in `enclosure_edit`) says how the box and the things on it look: the box's colour and gloss, and the colour, what it is made of and the gloss of a control's knob, a switch's lever, a lamp's lens. The shaded picture and the panes draw it, with a sheen for the gloss. It is looks only: no check, weight or price changes with it.
- Every pane's controls are enabled in one place and say why when they are off, and a pane whose backend failed once asks again by itself and is not left empty: the bill of materials, the circuit pane and the controls page were found empty after one failed request by a test that presses at random, which now runs over every pane.
- Live play takes transformers as coupled windings, so the tube amplifier compiles; it is held to ngspice and takes three to five times too long to play. `daudio live check --split` looks for cuts that let a circuit's devices be solved in smaller groups and plays the circuit split only if the split model meets the limits against ngspice. What was measured, and that it made no circuit playable that was not, is in `docs/live.md`.
- Live play takes valves and op-amps that slew: a source of a model that is set by an expression is played as the expression is written, so a triode, a pentode and an op-amp's input stage are the same text in ngspice and live. Three triodes and a tone stack play at four steps a sample, natively and in the pane.
- `daudio parts live ID --stated` writes an op-amp's model from the gain-bandwidth, the slew rate and what else its record states, and makes it the part's; a tube's figures are read from its model. The OP07 is in the seed with its maker's figures, and `OPAMP_IDEAL` is in the library: only a gain, and said to be ideal where it plays.
- A diode whose model is a subcircuit with a source set by an expression is played as written, where it was refused.
- `daudio live start --input` plays this computer's sound input through the circuit as it comes, natively and in the pane, with meters for both ends, a warning when the input clipped, and a limiter before the sound output that nothing turns off. `daudio live latency` measures the round trip with a probe, and `daudio live record` and `keep` write what went in and what came out as clips of the project.
- `daudio parts live` keeps, beside a diode, a transistor or a JFET of the catalogue, the figures the live engine plays for it and where they came from: read from its model's card, fitted to a diode's subcircuit by running it in ngspice, or somebody else's figures made the part's model. Figures of LiveSPICE and of two measured germanium transistors come with the app under their own licences, none in use until taken.
- A device that names no model plays its part's, or the usual one of its kind, and is said to.
- `daudio live spread` plays a circuit with its values drawn within their parts' tolerances and says how far its gain, its response and its clipping move, offline through ngspice too.

## 0.2.0 (2026-12-28)

Live play and chassis design. Built from source, as before.

### Live play

- The live engine plays a circuit as its knobs are turned: natively as the main path, and in the pane as WebAssembly. It is held to ngspice for each circuit it plays.
- Real parts: a part's SPICE model reduced to the figures the engine plays, kept with their source and licence (`daudio parts live`), with seed figures for 46 parts. `daudio live spread` draws every value within its tolerance.
- Tubes play by their models' own expressions, and op-amps by their gain-bandwidth and slew rate, so two real op-amps differ live as they do in ngspice.
- An instrument through the circuit: `daudio live start --input`, a limiter before the output that cannot be turned off, the round trip measured (`daudio live latency`), and recording.
- Coupled windings and a proposer that splits a circuit into stages (`daudio live check --split`).

### Chassis design

- A chassis pane (`daudio url chassis`): the box as a solid that turns, its panels laid flat, everything on it listed and edited, moved by dragging, with a finish for the box and each thing on it (`daudio enclosure finish`).
- Real shapes for the hardware, and a control's knob chosen among eight by kind and by real part, held to its shaft (`daudio enclosure knob`, `daudio enclosure hardware`).
- Artwork from a description: palettes, patterns, gradients, an art-deco lettering, variants, a check of what can be made, and print files.
- A full painting on the box: a drawn illustration over a panel or wrapped round the sides, worked on in parts, looked at after every change, and held to its brief by the measured share of each colour (`daudio enclosure art painting`, `look`, `brief`, `measure`).
- The whole design as one package (`daudio build package`).

### Robustness

- No press in any pane ends in an error or a dead control: one place decides what is enabled and says why, a failed request is asked again, and random presses are part of the tests.
- A press that starts a run no longer shifts the analysis pane.

### Known limits

- A whole tube amplifier and the large power amplifier do not play in real time; they are rendered offline.
- Live play and instrument input have been tested against stand-in devices, not heard through real hardware. A Dreamer pane on macOS cannot open the microphone.
- Nothing has been sent to a printer or a board maker.

## 0.1.0 (2026-12-27)

The first version: an analog electronics workbench for Dreamer, for pedals, amplifiers and hi-fi circuits. It is built from source; no built programs are published.

### The workbench

- `daudio up` opens one Dreamer window: the projects, a terminal running your harness, the bill of materials, the circuit and the analysis. `daudio serve` is the backend they talk to, and `daudio doctor` says what a machine is missing.
- `daudio mcp` gives an agent the workbench as tools, with instructions written into the projects repository.
- The panes share one look, drawn from one set of tokens.

### Projects

- Circuits live in a projects repository apart from the app: an ordinary git repository with one SQLite database that `git diff` shows as text. `daudio projects` makes, renames, moves, duplicates, deletes, searches, commits and syncs; nothing is committed or pushed unless you ask.
- New projects can start from a template, and the selected project is remembered across a restart.

### Circuits

- A circuit file with a symbol library, a canvas drawn as SVG, and typed changes one at a time, for the agent and by hand.
- Placement, routing and a linter; pictures of a circuit for the agent and for export.
- The schematic by stage or on a single sheet, with a page of its own (`daudio url sheet`).
- Import of SPICE netlists, LTspice schematics and KiCad schematics, and of published circuits with their origin recorded.

### Simulation and analysis

- Netlists for ngspice, run by the backend: operating point, AC, transient, DC, transfer, noise and dissipation, over sweeps of a control too, with a library of device models, held to answers worked out by hand.
- Results on the canvas and in the analysis pane: scope, response, spectrum, distortion and spectrogram.
- A signal generator of sixteen waveforms, clips, and a sound library of guitar, piano and other sounds with their sources and licences.
- Rendering sound through a circuit, playing it in the pane, and comparing two sounds.
- Controls turned from the pane or a page of their own (`daudio url controls`), tried and not stored until kept.
- Measurements for the agent, kept with their history and held against a project's targets.

### Live play

- A live engine in Rust, compiled for the pane as WebAssembly and natively, held to ngspice: linear circuits, diodes, LEDs, zeners, bipolar transistors and JFETs, with oversampling of 2, 4 and 8 times. Tubes, real op-amp models and instrument input are not in this version.

### Parts and buying

- A catalogue of real parts with what each withstands and the model that simulates it, and references fetched from the web and recorded.
- Web search through Parallel or Exa when a key is in the environment.
- The bill of materials derived from the circuit, with its pane and export.
- Where to buy: a region for a project or the repository, sellers, offers read from sellers' pages, a plan by seller, and baskets. Nothing is ordered.

### Board

- A board file with footprints, shown in the circuit pane; placing and routing by the agent or all at once; a rule check.
- Stripboard layouts held to the circuit.
- What a maker needs: Gerber, drill and placement files, a KiCad board, and a drilling template.

### Heat and enclosures

- Dissipation, junction temperature and heatsinks for each part, on the board and in the enclosure.
- Standard boxes with their makers' dimensions, and jacks, switches, pots and lamps from their makers' sheets, checked for fit.
- The enclosure as a shaded solid that turns, with STL and STEP files, materials, finishes and artwork.

### Production

- A production plan (`daudio build plan`): readiness gates, orders, assembly steps with pictures, wiring, a test sheet, and a log of built units.

### Known limits

- Sound in a Dreamer pane starts only after a click in it, and live play there has little time to spare on larger circuits.
- The files written for board makers and for CAD programs have been read back by the project's own tests, not yet opened in the makers' tools.
- Linux is built and tested in CI; the panes have been used on macOS only.
