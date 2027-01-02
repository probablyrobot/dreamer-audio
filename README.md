# dreamer-audio

An analog electronics workbench for [Dreamer](https://github.com/probablyrobot/dreamer): design, simulate and listen to pedal, amp and hi-fi circuits.

This is early. The design is in [issue #1](https://github.com/probablyrobot/dreamer-audio/issues/1), and the work is cut into issues by milestone.

## Building

The Rust toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on first use.

```sh
cargo build --locked
cargo test --locked
tools/build-web.sh
```

The last builds the analysis code for the pages (`crates/dsp-wasm` to `web/pkg/`, which is not in the repository). It needs the `wasm32-unknown-unknown` target and the `wasm-bindgen` of the version in `Cargo.lock`, and says how to get either if it is missing. Without it the analysis pane says that it is not built; everything else works.

## Installing

`daudio` is built and installed from this repository:

```sh
tools/build-web.sh
cargo install --locked --path crates/cli
```

The pages are part of the program, so the first line comes first.

### From Dreamer

The workbench is listed in Dreamer's app registry as `probablyrobot.audio`, a small app that is the way in:

```sh
dream app repo update
dream app install probablyrobot.audio
dream app launch probablyrobot.audio
```

It says whether `daudio` is installed and which version, whether the backend is running and for which projects repository, and lists the projects with the selected one marked; `o`, or its button, opens the workbench as `daudio up` does. On a machine without `daudio` it says how to build and install it. It does not install `daudio` itself: an app holds no program.

What it asks Dreamer for is two things, shown before it is installed: `terminal.run`, to run `daudio` in a pane split from its own for a moment and read what it prints, and `grants.current`, to learn which pane is its own. It reaches no other pane, no network and nothing of the environment, and it holds no address of the backend's pages and no token. It asks `daudio` when it opens and when `r` is pressed, not on a timer. The package is `dreamer-app/`; its version is this repository's.

## Running

```sh
daudio doctor
```

says what is missing on this machine, each with the command that fixes it: ngspice 47 or later, Dreamer's `dream`, a harness on `PATH`, git, and the projects repository; and, only to build from source, the `wasm32-unknown-unknown` target and `wasm-bindgen`. It exits 0 when nothing needed is missing, and `--json` gives the same as data.

```sh
daudio projects init
```

makes the projects repository, where your circuits live apart from the app: a directory under git with one commit, laid out as its own `README.md` describes. It is `~/Devel/dreamer-audio-projects` unless you name a directory, set `DAUDIO_PROJECTS`, or set `projects` in `~/.config/daudio/settings.toml`. A directory with anything else in it is never changed.

```sh
daudio projects new "fuzz face" --folder pedals
daudio projects new "my overdrive" --template overdrive   # daudio projects templates lists them
daudio projects list
```

A project is a folder with a `circuit.json`; folders nest to group projects. `daudio projects` also has `mkdir`, `rename`, `move`, `duplicate`, `delete` and `select`. `delete` moves to `.trash/` in the repository and never unlinks anything. With the backend running the commands go through it, so the panes follow; without it they work on disk. A project renamed, added or removed by hand or by git is picked up by the running backend as well.

```sh
daudio projects status
daudio projects commit pedals/"fuzz face"
daudio projects remote git@github.com:you/audio-projects.git
daudio projects sync
```

The projects repository is an ordinary git repository, and these are the commands for it. `status` shows what changed since the last commit, by project. `commit` takes one project (or folder) with the database, or everything; without `-m` its message is written from what changed. `sync` fetches, then fast-forwards or pushes; when both sides have new commits it stops, changes nothing, and says what to do. Nothing is committed or pushed unless you run these. They act on the projects repository itself and never on a git repository that holds it: a projects directory with no `.git` of its own is refused, and `daudio doctor` says so. Nothing of the repository may be a symbolic link: one is never followed. A project that holds one is refused by name; a repository where `refs/`, `sounds/`, the database, `.trash`, `.cache` or something in them is one is not opened; and `commit` and `sync` do nothing until the file itself is there.

`bench.sqlite` in the repository is the one database: so far the search index over project names, notes and parts (`daudio projects search WORDS`). It is versioned with the projects, and `git diff` shows it as text, through `daudio projects dump`. An unchanged library leaves the file unchanged, byte for byte.

```sh
daudio up
```

opens the workbench in Dreamer: the projects, a terminal running your harness over the bill of materials, the circuit over the chassis (the look of the box), and the analysis, as one tmux session named `audio`. A window opened before a pane was added has none of it: `up` says so, and closing the window and running it again gives one. It starts the backend if it is not running. Run again, it selects the open window, and if the backend has restarted since, loads the pages again from where it now listens.

- `--harness "COMMAND"` (or `DAUDIO_HARNESS`) names the harness to run in the terminal pane; the default is `claude`.
- It writes `workspaces/audio.yaml` in Dreamer's configuration directory, for your eyes only, since the page addresses carry the backend's token. It replaces only a file it wrote, and never touches `dreamer.yaml`.
- It needs Dreamer 0.18.2 or later, and says so when `dream` is missing or older.
- The session appears in the strip at the bottom of Dreamer's window; click it to show it.

The program is `daudio`. Its backend is one long-running process per projects repository, which every pane and the agent talk to:

```sh
daudio serve    # run the backend for ~/Devel/dreamer-audio-projects
daudio status   # is it running, on which port, for which projects repository
daudio stop     # stop it
```

`--projects DIR` (or `DAUDIO_PROJECTS`) names another projects repository for one command; `projects` in the settings file names it for all of them.

The backend listens on loopback only, on a port it chooses, and keeps that port across restarts when it can. It writes the port and a token to a file only you can read, in `$DAUDIO_RUNTIME_DIR`, else `$XDG_RUNTIME_DIR/daudio`, else `~/.local/state/daudio/run`. Everything except the pages themselves needs the token, and requests from another origin are refused. The token travels in a header only (a page's WebSocket offers it as a subprotocol), never in an address or a command line, where a log or the list of processes would show it. That file is a backend's only while it runs: the next one takes it away as soon as it starts. Beside that file it remembers which project is selected, so a restart comes back to it; a project that is gone by then is simply not selected.

A development build (`cargo run -p daudio-cli -- serve`) serves the pages from the source tree's `web/`, so an edit shows on reload; a release build serves the copies built into it. `--web-dir DIR` overrides both.

## Layout

| Path | What it is |
| --- | --- |
| `crates/core` | Types shared by everything. No I/O. |
| `crates/server` | The backend every pane and the agent talk to. |
| `crates/cli` | The `daudio` program. |
| `crates/dsp` | Analysis: spectra, distortion, levels, responses, resampling, WAV ([docs/dsp.md](docs/dsp.md)). Builds and is tested natively and as WebAssembly. |
| `web/` | The pages, served by the backend with no bundler. |

## License

Apache-2.0. See [LICENSE](LICENSE).

## Circuits

A project's circuit is one text file, `circuit.json`: components with their values and pins, nets, the settings of the controls, the ports to the world, probes and stages. [docs/circuit-file.md](docs/circuit-file.md) describes it.

```sh
daudio circuit check circuit.json     # what is wrong, by component and field
daudio circuit format circuit.json    # written the one way: one component per line
```

Components are drawn from one symbol library ([docs/symbols.md](docs/symbols.md)); `/symbols` on the backend shows every symbol in every rotation.

## Changing a circuit

Nobody edits `circuit.json` by hand. Every change is a typed operation, the same whether an agent, the command line or a page sends it:

```sh
daudio circuit read                      # the circuit in a few lines; `read Q1` for one part or net
daudio circuit add R3 resistor 10k 1=vcc 2=out --stage gain
daudio circuit connect out R3.2 C2.1
daudio circuit set R3 value 22k
daudio circuit control RV1 0.7
daudio circuit control RV1 0.9 --try     # tried, not stored: runs use it, the panes show it
daudio circuit controls                  # where each control stands; --keep stores what is tried, --back drops it
daudio circuit replace Q1 jfet_n c=d b=g e=s --model JN_LOW
daudio circuit apply changes.json        # several as one: all of them or none
daudio circuit undo                      # and redo, for as long as the backend runs
```

`daudio circuit --help` lists them all: components, pins and nets, controls, ports, probes, stages, placing and wires. A command says what it did and what the checks now find. One that cannot be carried out, such as a pin the part does not have, changes nothing and says why; `--strict` also refuses a change that would add a problem. The file is replaced in one step, so nothing ever reads half of one.

Commands act on the selected project, or on `--project PATH`. With no backend running they work on disk and need `--project`; undo needs the backend. Beyond the session, git is the history.

## Laying a circuit out

Nobody works out coordinates.

```sh
daudio circuit tidy            # lay out the whole circuit
daudio circuit tidy gain       # or one stage, where it is
daudio circuit route           # only draw the wires of the nets that have none, moving nothing
daudio circuit lint            # what still reads badly, and what to do about it
daudio circuit place R4 right-of R3
daudio circuit place Q2 below Q1 --pin c --faces up
daudio circuit tidy --sheet single     # the circuit's other drawing: all of it on one sheet
daudio circuit lint --sheet single
daudio circuit render --sheet single --pdf booster.pdf
```

`tidy` puts the stages in order, the signal left to right inside each, what hangs from a supply above the signal and what stands on ground below it. It draws a net as wires when the net stays inside one stage, joins few pins, and can be drawn horizontally and vertically around every symbol and label without crossing another wire. Every other net, and supplies and ground, are named at their pins. It replaces the places and wires that were there.

A circuit has a second drawing beside the staged one: the single sheet, with the stages side by side and joined by wires, the ground along the bottom and a supply along the top (`docs/circuit-file.md`). Every circuit has it; its places are kept in `circuit.json` under `single` once it is laid out or changed, and a change to the drawing with `--sheet single` changes it alone. A net keeps its name there only when it joins more than 8 pins, runs more than half the sheet, has no way through nothing, or crosses the most; `tidy --sheet single` says which.

`lint` finds parts with no place, symbols or text over each other, wires through symbols or text, diagonal wires, wires that run along or touch another net's, wire ends on nothing, more crossings than two plus one for every ten components, ground symbols pointing up, and a stage more than three times as wide as tall and twice as wide as its neighbours. Text is not measured: a letter is taken to be six tenths as wide as it is tall.

`place` puts one part beside another, in line with the pin they share. It looks only at those two parts; `lint` says if it landed on a third.

## Netlists

```sh
daudio sim netlist            # the SPICE netlist of the selected project's circuit
daudio sim netlist --hash     # the name its runs are kept under
```

`daudio-core` turns a circuit into a SPICE netlist (`crates/core/src/netlist.rs`): the models it uses, each once, from the model library; a source for each supply port; the input's source behind its impedance; the output's load; then the components. The ground net is node `0` and every other net keeps its name. The same circuit gives the same text byte for byte, wherever its parts are drawn, so a run can be kept under the netlist's hash.

A potentiometer is two resistors set by its control's rotation and its taper (a logarithmic track has a tenth of its resistance at half way). A switch is a contact of 10 mΩ or 1 GΩ. A transformer has winding resistance and a coupling of 0.9995; one whose value is only its impedances (`3.4k:8`, not `3.4k:8 40H`) gets a primary inductance that puts its low corner at 17 Hz. Its core saturates where its value (`sat=`) or its part's record says it does, and not otherwise. A loudspeaker is a voice coil and one resonance. A transformer and a loudspeaker that are parts of the catalogue are run with what their records state (`docs/parts.md`). A probe of a current reads a source of no voltage in series with the part.

A circuit that cannot be simulated is refused with the part or net it is about: what `daudio circuit check` finds, a model the library does not have or of the wrong sort, a net that no direct current can reach the ground from.

The netlists of the reference circuits are stored in `fixtures/circuits/netlists/`, and with ngspice installed a test holds each to the operating point of the netlist it was written from (`fixtures/spice/`).

## Models

```sh
daudio models list --for opamp        # the generic models that come with the app, and the imported ones
daudio models show 2N5088             # a part is not a model: says which generic model is of its class
daudio models import tl072.lib --for opamp --pins "out - + v- v+" --trust vendor --source https://...
daudio models find TL072              # where its maker's model may be had; --take ADDRESS fetches and imports it
daudio models verify QN_SMALL         # what a model does, beside the records of the parts that name it
daudio models jfet J201_A --vp -0.62 --idss 0.31m   # the JFET on the bench, from two readings
```

The models that come with the app (`crates/core/models/generic.lib`) are generic: typical of a class of parts, written for this repository, and no vendor's. A part's own model is imported into the projects repository's database with its source, its license, the day and how far to trust it (`vendor`, `measured` or `generic`), and never into the app. A subcircuit whose pins are in another order than the symbol's is given a pin map. Before a model is kept it is run in a small circuit of its kind, and one that does not do what its kind does is refused. `docs/models.md` has the list, the test circuits and the rest.

## Parts

A part is what can be bought; a model is how it is simulated. The catalogue (`docs/parts.md`) holds real parts with what a designer needs to choose one: ratings, package, pinout, datasheet, the model that simulates it, and the parts that can stand in for it. A new projects repository has a seed of common audio parts.

```sh
daudio parts search --kind capacitor --where 'voltage>=400'      # by kind and a range of a parameter
daudio parts search --kind resistor --value 4k7 --where 'power>=1'
daudio parts show TL072
daudio parts add BC337-40 --kind npn --param voltage=45 --model QN_GP --source "the maker's datasheet"
daudio parts edit BC337-40 --param gain_max=630
daudio parts remove BC337-40                                     # its record goes to .trash/parts
daudio parts missing                                             # which figures a run models that no part or value states, and what is run in their place
daudio parts seed                                                # what this version's seed has that the catalogue lacks
daudio parts seed --add                                          # give it those; no value that is there is changed
```

Parts are rows of the projects repository's `bench.sqlite`, a line of its diff for each thing said of one. The ratings in the seed are the usual ones for each number and were not fetched from the datasheets: check one that matters.

## Bringing a circuit in

```sh
daudio projects new screamer
daudio import spice ts808.cir --project screamer --dry-run   # what would be made
daudio import spice ts808.cir --project screamer --source https://example.org/ts808.cir
```

A SPICE netlist becomes a project's circuit (`docs/import.md`): its parts and nets, two resistors a parameter moves against each other as a potentiometer, closely coupled inductors as a transformer, a source to the ground as a supply or the input, cut into stages along the signal's way and laid out. What it cannot take it says by name and line; a model the file defines goes into the library (which needs the backend and ngspice), one it only names is looked for there, and one that is nowhere is listed to be found. The file is kept in the project's `refs/`.

An LTspice schematic comes in the same way, with its parts where the file has them:

```sh
daudio import ltspice fuzz.asc --project fuzz --dry-run
daudio import ltspice fuzz.asc --project fuzz --symbol TL072.asy   # a symbol that is not LTspice's own
```

A KiCad schematic too, with the sheets inside it read from beside it:

```sh
daudio import kicad preamp.kicad_sch --project preamp --dry-run
```

Its symbols are taken by their pins' names and their references (resistors, capacitors, potentiometers, diodes, transistors, operational amplifiers, valves), what is none of those is listed, each sheet is a stage, and a part's maker and number go into the catalogue.

An LTspice schematic is read as the netlist LTspice would make of it, so everything above holds; each part is put where the schematic has it, on this grid, and the wires are drawn again. LTspice's own symbols for the parts an audio circuit is drawn with are known; any other needs its `.asy` file, or what is drawn with it is left out and said.

## References

Where a part's ratings, a model or a circuit came from is recorded with what was fetched (`docs/references.md`): the address, what it is, the day, a SHA-256 of the file and what was taken from it. The workbench fetches nothing itself; the agent does, with its own tools, and records it.

```sh
daudio ref add https://www.ti.com/lit/ds/symlink/tl072.pdf --what datasheet --part TL072 \
    --title "TL07xx operational amplifiers" --taken "supply range, slew rate" --file ~/Downloads/tl072.pdf
daudio ref add https://www.example.org/boosters --what article --title "One-transistor boosters"
daudio ref list                       # the project's own, and those of the parts its circuit uses
```

A part's reference is the catalogue's; a project's own is `refs.json` in its folder. A little text is kept in the database, a PDF in `refs/`, and of a file above 16 MB only the address and the hash. On the canvas a component's part links to its datasheet.

## The bill of materials

A project can hold a board for its circuit ([docs/board-file.md](docs/board-file.md), [docs/footprints.md](docs/footprints.md)):

```sh
daudio board new --size 60x40      # a footprint for every part, a pad for each port's wire and the ground
daudio board                       # the board in words, and what is left to do
daudio board footprint Q5 TO-220   # say which footprint something has
daudio board footprints tube       # the footprints there are
daudio board left                  # what the circuit has that the board has not yet
daudio board enclosure 125B        # the box it is for, which gives it its outline
daudio board enclosure project     # or the room the project's own chassis leaves it
daudio board place-all             # controls at the box's holes, wires at the edges, the rest by stage
daudio board place R1 12.7,9 --rot 90          # or one thing at a time: turn, flip, move, align, lock
daudio board route-all             # every connection, on the front and the back
daudio board route R1.1 Q1.b       # or one; `zone gnd back` pours a ground plane
daudio board faults                # held to its rules: shorts, clearance, widths, holes, the edge
daudio board rules jlcpcb          # a maker's rules in place of the default
daudio board export ~/Desktop/overdrive        # Gerber, drill, placement, bill, KiCad, drilling template
daudio board strip-all             # or on stripboard: parts in holes, with the cuts and links
daudio board strips                # the list to build it from: cuts, links, every lead's hole
daudio board render --png board.png            # a picture of it, as the pane draws it
daudio board render --back --layer back --svg back.svg
```

The circuit pane shows the board too: **Schematic** and **Board** at the top (`S` and `B`) change the view, and what is picked in one stays picked in the other, a component or a net. On the board, copper is coloured by layer, thin lines are the connections still to make, and what has no place yet lies in a dashed box under the board. `X` turns the board over; each layer, the print and the unrouted lines can be hidden; pointing at a thing says what it is and what it measures. The pane remembers how each project was last looked at.

The board holds only what the circuit does not. A change to the circuit shows as work left on the board: a new part with no footprint, a part that is gone, connections not routed. `place-all` is a start to work from, the same every time: it leaves what is locked and what is kept free (`daudio board keepout`) alone, and what is in another's way or over the edge is said in what is left. `route-all` is a grid router for two layers, good enough for a pedal or a small amplifier: it keeps the rules' clearance, leaves unrouted what has no way and says so. `faults` measures the copper as drawn and says each thing against the rules with its place; with a run at rest it also holds each track to its current and the spacing of nets to the voltage between them. The files a maker needs are still to come.

What to buy is derived from the circuit, the catalogue and a run at rest (`docs/bom.md`), and never kept as a list.

```sh
daudio bom                                   # a line for each thing to buy
daudio circuit set C2 part C-FILM-63V        # choose a part
daudio bom price C2 0.21 --currency EUR --source "a shop's page"
daudio bom extra enclosure --description "1590B die-cast enclosure"
```

Where to buy it depends on where you are ([docs/buying.md](docs/buying.md)):

```sh
daudio bom region DE                         # this project is bought for Germany
daudio parts confirm TL072CP https://…       # a real part: its maker's number, named on a page
daudio bom source                            # look the real parts up at the sellers that send there
daudio bom buy --prefer fewest --builds 5    # what to buy from whom
daudio bom basket mouser --to mouser.txt     # the file to give to a seller; nothing is ordered
```

A price or a stock figure is what a seller's page said on the day, kept with the page and its own words: none is estimated or converted, and shipping is not known. Looking up needs a search provider's key.

A component with no part chosen is described by what the circuit needs ("any 22n capacitor, 400 V or more"). A chosen part is held against what the run shows it must withstand, and marked when it is rated for less. A project keeps notes, what is not fitted, prices and extra lines in `bom.json`.

## A production plan

What must hold before anything is ordered, what to order from whom, how to put it together and what a built unit is held to ([docs/build.md](docs/build.md)). It is worked out from the project each time and kept nowhere, so it is never typed apart from the circuit, the board, the enclosure and the bill.

```sh
daudio build                                 # the plan: its gates first
daudio build units 10                        # ten are built: quantities with spares
daudio build plan --to ~/builds/overdrive    # plan.md, checklist.md, plan.pdf, pictures, orders
daudio build check ~/builds/overdrive/plan.json   # fails once the project has changed
daudio build package --to ~/builds/overdrive-all  # the whole design: every file, a cover, a manifest, one archive
daudio build unit OD-0001 --reading vref=4.48 --result pass
```

Each gate says the command that shows it. The assembly's steps carry the board's picture with their parts marked; the test sheet's voltages are the run at rest's. The wires between jacks, footswitch and board are the usual true bypass, which no schematic says and the plan says is the workbench's own rule. The same plan is at `/plan` (`daudio url plan`). It orders nothing and certifies nothing.

## Heat

What each part dissipates, how warm it gets and the heatsink it needs (`docs/heat.md`). The watts come from runs, at rest and under a stated signal; the temperatures from the chosen parts' records. With a board or an enclosure in the project it goes on to where the heat ends up: the copper about a part, the air inside the box, its walls, and the outside against what a hand can touch, as a small network of thermal resistances that says what it rests on.

```sh
daudio heat signal 3.5                       # the input's peak voltage at full power
daudio heat sink main Q28 Q29 --part HS-0.6  # devices on one heatsink
daudio heat fix U3                           # a device on a wall of the enclosure
daudio heat                                  # each device's watts, temperature and state;
                                             # with a board or a box, the air inside and the outside
daudio board render --overlay heat --png warm.png  # each part's heat marked, with the legend
daudio heat show --try '{"op": "ambient", "celsius": 45}'
```

A device is `fine`, `warm`, `over` or `unknown`; what no record states is said, not guessed. The pane marks the same on the schematic, the board and the enclosure (**Heat**, `H`): one scale of colour for the share of its rating a part uses, the watts and the rating beside it, a sign for what is near or over, and a legend with the signal, the supply and the air the figures are for. It is a chain of thermal resistances, good to some ten kelvin, and every answer says what it rests on.

## Enclosures

The box the circuit lives in (`docs/enclosures.md`): a standard die-cast box or one of your own size, its material, and what comes through its panels.

```sh
daudio enclosure boxes 125B                  # what is known of a standard box, from its maker's drawing
daudio enclosure kinds jack                  # a kind of part: its hole, its sizes, whose sheet they are from
daudio enclosure box 125B                    # or: shape folded 430x200x60 --thickness 1.5
daudio enclosure material AL-DIECAST --finish powder
daudio enclosure place-all                   # the circuit's controls, jacks, tubes; a pedal's footswitch and lamp
daudio enclosure refit                       # an older enclosure: the board and those, where they go in the box now
daudio enclosure                             # the panels, the weight, what is left to do and wrong
daudio enclosure art first --title OVERDRIVE # artwork: a scale round each control, its name, a title
daudio enclosure art pattern waves top waves --clear 1.5   # a ground of waves, clear of every hole and word
daudio enclosure art wrap head box.svg       # a painting: one drawing over the top and the sides
daudio enclosure art look top --png top.png  # the face with what is on it drawn over, to look at
daudio enclosure art measure                 # how much of what is seen is which colour, and the brief held to it
daudio enclosure art generate top --by both  # pictures from OpenAI and FLUX, kept as candidates (needs their keys)
daudio enclosure art choose g2               # one of them becomes the picture of its panel
daudio enclosure finish --colour '#7a1f1f' --gloss gloss      # the look of the box
daudio enclosure finish RV1 --colour '#f2e8c9' --made-of plastic   # and of a knob, a lever, a lamp's lens
daudio enclosure hardware                    # the knobs and shafts there are, and whose figures they are
daudio enclosure knob RV1 davies-1900 --colour '#f2e8c9'      # a control's knob: refused if it does not go on the shaft
daudio enclosure render --shaded --orbit top --png face.png   # the box as a shaded solid, wearing it
daudio enclosure view --orbit front --ghost  # turn the solid in the pane
daudio enclosure export ~/made/overdrive     # templates at full size, artwork for a printer, STL and STEP, the flat pattern
```

With a key for OpenAI or Black Forest Labs in the environment (`OPENAI_API_KEY`, `BFL_API_KEY`), `daudio enclosure art generate` asks an image model for artwork for a panel or the whole box, from a prompt built round where the real knobs and jacks are; what comes back is kept as candidates, shown side by side on the box in the chassis pane, and one is chosen there or with `art choose`. Only the prompt goes to the provider, only when you ask for a picture, and the provider charges your account for it; `--dry` says what would be sent and sends nothing. Without a key the command says so and nothing else changes. Who is asked and with which model is `[images]` in the settings file (`docs/enclosures.md`).

It says what does not fit, what is in another's way behind the panels, a box that screens nothing, and what a build fed from the mains is missing. The hole sizes are the usual ones for such parts: measure the parts in hand before drilling. The box and its hardware are lines of the bill of materials.

## Searching the web

With a key for [Parallel](https://parallel.ai) or [Exa](https://exa.ai) in the environment (`PARALLEL_API_KEY`, `EXA_API_KEY`), `daudio search` looks for parts, datasheets, models and schematics, and the agent gets the same as tools (`docs/search.md`). Without one nothing changes: the agent uses its own tools.

```sh
daudio search "2N5088 datasheet" --what datasheet     # a maker's PDF first
daudio search 12AX7 --what model --provider both
daudio search --read https://www.example.com/page --to page.txt
```

Searching records nothing; what is used is recorded with `daudio ref add`. A key is only ever sent to its own provider.

## Running ngspice

`crates/server/src/sim/` runs a netlist in ngspice as a job: queued, watched, cancellable, stopped at a time limit, and with its results kept under the hash of what was run, so the same run is never made twice. What ngspice complains about is said about the circuit's parts: "the net mid (on it: C8 and C9) has no defined voltage". `docs/ngspice.md` has the details.

What the workbench reports is held to answers worked out by hand: RC corners, a loaded divider, op-amp stages, a common-emitter stage, a diode clipper, a tone stack and a triode stage, each within a stated tolerance, and the reference circuits against what is published of the designs they follow (`crates/server/tests/known_answers.rs`; the table is in `docs/ngspice.md`). One answer is not met, and is held as a bound instead: the tube amplifier gives about 90 W where its kind is rated 50 W, because the generic pentode clips later than a real one.

## Analyses

```sh
daudio sim list               # the project's analyses, and the controls they can hold or sweep
daudio sim run op             # the operating point: voltages, currents, dissipation
daudio sim run ac --rows 20   # frequency response, with 20 rows of its table
daudio sim run tran --csv out/        # a sine through the circuit; every table as CSV
daudio sim run --settings '{"name": "drive", "kind": "ac", "sweep": {"control": "RV1", "steps": 5}}'
daudio sim set '{"name": "hot", "kind": "tran", "controls": {"RV1": 1}}'   # keep one in analysis.json
daudio sim remove hot
daudio sim generator          # the signal generator: its waveforms, settings and presets
daudio sim run --settings '{"name": "imd", "kind": "tran", "signal": {"kind": "generator", "wave": "smpte"}}'
```

Six kinds: `op`, `ac`, `tran` (a sine, two tones, a step, a burst, an audio clip, a sound of the library or the signal generator at the input: its sweep gives the response and the distortion against frequency in one run, its two-tone pairs the intermodulation), `dc`, `transfer` (the output against the input: where a stage clips) and `noise`. Any of them can hold controls somewhere else than the circuit has them, or be run over a potentiometer's travel or a switch's positions. Each answers with a few lines and tables of numbers; `--json` gives all of it. One of each kind with its usual settings is there in every project without being written down. `dissipation` (what each part dissipates under a sine, at several levels) has no usual one: `daudio heat` runs it. `docs/analyses.md` has the settings and how each number is made.

The analysis pane has one source bar, always there: the generator, a sound of the library or a clip of the project, and **Play through the circuit**, which plays it through the circuit's live model as it goes, with the knobs turned while it sounds; **Render with ngspice** beside it renders it and plays what came out with what went in to switch to, and is what plays where no live model can be made of the circuit. The runs a project has made are kept in the cache and come back when the backend is started again.

**Live** beside it plays the source through the circuit's live model as it goes, so that a knob turned is heard at once (`docs/live.md`): a model compiled from the netlist, with each diode, transistor and JFET solved by its own model's equations at every step, and each valve and each op-amp that slews by its model's own expressions as they are written, held to ngspice by `daudio live check`. A transformer is played as its coupled windings; MOSFETs are not played yet, and a circuit as large as the tube amplifier compiles and takes several times too long to keep time (`docs/live.md` has what was measured, and what splitting a circuit did and did not do). `daudio live start --input` plays this computer's sound input through the circuit, behind a limiter that nothing turns off; `daudio live latency` measures the round trip, and `daudio live record` keeps what went in and came out as clips. `daudio parts live` keeps, beside a part, the figures it plays with and where they came from, and with `--stated` writes an op-amp's model from the gain-bandwidth and the slew rate its record states, and `daudio live spread` plays the circuit with its values drawn within their parts' tolerances. `--over 8` makes it step eight times a sample and not as often as is advised. `daudio live start`, `set`, `status` and `stop` do the same from the command, and `--native` plays it through this computer's sound output without the browser.

What a render gave is played in the analysis pane, from there or from the command:

```sh
daudio play                                      # the sounds there are
daudio play start 1:out --against 1:in --match   # what came out against what went in, equally loud
daudio play hear b
daudio play stop
```

Numbers to reason from, kept with the circuit they were measured on ([docs/measurements.md](docs/measurements.md)):

```sh
daudio measure                           # gain, corners, impedances, THD, clipping, headroom, power, noise, supply, dissipation
daudio measure run thd --power 1W        # the sine at the level that gives 1 W into the load
daudio measure compare HEAD now          # what the change since the last commit did
daudio measure target gain gain --is 20dB --within 1dB
daudio measure check                     # each target: pass, FAIL, or not measured
```

With the backend running, each measurement is kept in the database with the hash of the circuit and the commit of the projects repository; `daudio measure history` reads them back.

The sound library is shared by every project: guitar, bass, piano and other sounds, each with what a full-scale sample stands for, the source to model behind it (a guitar taken straight in sits behind its pickup, a piano behind a line output) and its licence. See [docs/sounds.md](docs/sounds.md).

```sh
daudio sounds                                    # what there is; twelve come with the app, synthesized
daudio sounds add strat.wav --instrument guitar --capture di --licence own --full-scale 400mV
daudio sounds fetch https://… --instrument piano --capture line --licence CC-BY-4.0 --by "A Player"
daudio sim run --settings '{"name": "riff", "kind": "render", "signal": {"kind": "sound", "name": "strat"}}'
```

A sound is kept only under a licence that allows it, and one without is refused. The analysis pane has the library under its source bar: search, look, preview, add a file, keep the generator's signal, rename, copy to the project and remove.

With the backend running, it makes the runs, so the window hears of them; without it, the command makes them itself. Either way a run that was made before is read from the repository's `.cache/sim/`.

## Pictures

```sh
daudio circuit render --pdf booster.pdf            # a sheet with a title block
daudio circuit render --svg booster.svg --dark     # the canvas's colours
daudio circuit render --stage gain --png gain.png  # one stage
daudio circuit render                              # the SVG, printed
daudio circuit render --overlay voltages --png rest.png   # with what a run at rest found
daudio board render --overlay classes --png nets.png      # the board, its nets by class
daudio enclosure render --solid --turn 200 --png box.png  # the box, seen from behind
```

Each view of a project is drawn the same way (`docs/views.md`): the schematic, the board, and the enclosure as its panels or as a box. `--overlay` lays over it what the pane can: `voltages`, `heat`, `classes`; the first two run the circuit.

The picture is the canvas's drawing, piece for piece, made by `daudio` itself: no window, no browser, no backend running. A file is dark on white unless `--dark` is given. Its title block has the circuit's name, the project, the commit the projects repository is at (with "changed since" if the circuit file differs from it) and the day; `--no-title` leaves it out. A PNG has 20 pixels to a grid step (`--scale`), fewer if its longest side would pass 12000.

Text is set in a sans-serif font found on the computer, so a PNG or PDF made on another computer can differ in its letters, and one made where there are no fonts has none. An SVG names no font of its own: it is shown in the reader's.

## The agent's tools

`daudio mcp` serves the workbench to an agent as tools, over the Model Context Protocol: `projects_list`, `project_select`, `circuit_read`, `circuit_check`, `circuit_lint`, `circuit_picture`, `sim_netlist`, `sim_list`, `sim_run`, `sim_cancel`, `audio_list`, `audio_add`, `audio_make`, `sim_generator`, `measure`, `measure_history`, `measure_compare`, `measure_targets`, `measure_target_set`, `measure_target_remove`, `measure_check`, `sounds_list`, `sounds_show`, `sounds_add`, `sounds_fetch`, `sounds_get`, `sounds_make`, `sounds_copy`, `sounds_remove`, `sounds_rename`, `play_list`, `play_start`, `play_stop`, `play_status`, `sim_set`, `sim_remove`, `models_list`, `models_show`, `models_import`, `models_find`, `models_verify`, `models_jfet`, `models_remove`, `parts_search`, `parts_show`, `parts_add`, `parts_edit`, `parts_remove`, `bom_show`, `bom_edit`, `bom_buy`, `bom_sellers`, `bom_offers`, `bom_offer`, `enclosure_show`, `enclosure_edit`, `enclosure_picture`, `enclosure_art`, `enclosure_art_graphic`, `enclosure_art_painting`, `enclosure_art_part`, `enclosure_art_image`, `enclosure_art_look`, `enclosure_art_candidates`, `enclosure_art_choose`, `enclosure_art_discard`, `enclosure_view`, `enclosure_boxes`, `enclosure_kinds`, `enclosure_hardware`, `enclosure_export`, `heat_show`, `heat_edit`, `import_spice`, `ref_add`, `ref_list`, `ref_show`, `ref_remove`, `circuit_kinds`, `circuit_edit`, `circuit_undo`, `circuit_redo`, `circuit_show`, `board_read`, `board_left`, `board_new`, `board_edit`, `board_footprints`, `board_picture` and `board_import`, and `web_search`, `web_read`, `bom_source` and `parts_confirm` where a search provider has a key, and `enclosure_art_generate` where an image provider has a key. Each does what the command of the same name does, through the same code, and every answer starts with the project it acted on. `circuit_picture` answers with an image, at most 1568 pixels on its longest side, and a line saying what it shows.

A projects repository tells a harness about them itself, so nothing in your own configuration changes:

- `.mcp.json` names the server. Claude Code asks once whether to use it.
- `AGENTS.md` (and `CLAUDE.md`, which imports it) says what the workbench is and lists the tools beside their commands.
- `.claude/skills/` holds a skill for each kind of work, which a harness finds by its description and reads when the work comes up:

  | Skill | For |
  | --- | --- |
  | `circuit-design` | designing or reworking a circuit and its drawing |
  | `parts-and-buying` | the parts catalogue, searching the web through Parallel or Exa where a key is set and with the harness's own tools where none is, references, the bill of materials, where to buy |
  | `simulation` | running analyses, measuring, targets, the generator, sounds, listening to a render |
  | `live-play` | playing the circuit live and holding the live model to ngspice |
  | `heat` | dissipation, heatsinks, how warm the box gets |
  | `board` | footprints and which are not verified, placing, routing, the rules, the files for a maker, stripboard |
  | `chassis` | the box, what goes through its panels, holes over the parts on the board, knobs, artwork drawn or made by an image model, its files |
  | `production` | the production plan and its gates, the design package, built units |
  | `circuit-import` | a circuit from a SPICE netlist, LTspice, KiCad or a published schematic |

  They are the files of `crates/server/src/projects/starting/`. A test holds them to the program: every tool and command a skill names exists with the options given, and every tool the agent has is named by some skill or listed in the test as left out, with the reason.

`daudio projects init` writes these. After updating dreamer-audio, `daudio projects update-instructions` brings them up to date in a repository that exists, and says each file it wrote. It keeps what you wrote:

- In `AGENTS.md` only the marked block is replaced, and in `.mcp.json` only its own entry.
- A skill that is not there is written. One that is as a build wrote it is replaced: each carries a line with the hash of the rest of it, and the one skill of earlier builds is known by its text.
- A skill you changed is left as it is. This build's text is written beside it as `SKILL.md.daudio`, which no harness reads as a skill, and the command says so each time it is run. Compare the two and carry over what you want, or `daudio projects update-instructions --replace NAME` puts this build's in place of yours.
- A skill of your own under another name is never touched.

## The circuit pane

The circuit pane draws the selected project's circuit and redraws when its file changes, whoever changed it; what changed is lit for a moment. It only shows: nothing is edited there.

- Drag or scroll to move, pinch or Ctrl-scroll to zoom, `F` to fit the whole circuit, `+` `-` and the arrows from the keyboard.
- Point at a component to see its value, model, stage and nets; click to keep that open, `Esc` to let go. A line picked in the bill of materials pane is outlined here.
- After `daudio sim run` of an `op` analysis, what it found lies over the drawing: point at a net for its voltage, or press **Voltages** (`V`) for all of them; a component's panel says what it carries and dissipates; a sign marks a transistor that is saturated or cut off and an op-amp output at a rail. The top line says which run it is from, and calls it stale once the circuit is no longer the one measured.
- `daudio show Q3` brings a component into view from anywhere; a stage (`daudio show "tone stack"`), a net, a port or a probe works the same way.
- **Schematic**, **Board** and **Enclosure** (`S`, `B`, `E`) change what the project is looked at as (`docs/views.md`); `daudio show --view board` does it from anywhere. What is picked stays picked from view to view. **One sheet** (`1`) changes the schematic between its stages and a single sheet (`daudio show --sheet single`); `daudio url sheet` gives the address of that sheet alone, to open beside the circuit. **Voltages**, **Heat** and **Classes** (`V`, `H`, `C`) lay what a run found, and the nets' classes, over whichever view has them. The enclosure opens as a shaded solid (**3D**, `3`) that the pointer turns, with its artwork on it: drag to turn, shift-drag to move, the wheel to come nearer, `L` for the lid off, `G` to see through the walls, `K` to cut it open, `R` to put the eye back. Without it, it is its panels side by side or, with **As a box** (`O`), the box drawn, turned with `[` and `]`. The pane remembers how each project was last looked at.

A component with no position in the file is still drawn, in a plain grid by stage, and each of its pins names its net. Wires, dots where they meet, ground and supply symbols come from the file ([docs/circuit-file.md](docs/circuit-file.md)).

`daudio url circuit` prints the page's address, to open it in a browser.

## The bill of materials pane

The pane under the agent's shows what to buy as a table ([docs/bom.md](docs/bom.md)): references, quantity, what, what the part sees at rest over what it is rated for, the price and a link to the datasheet. It is made for 28% of a window, and columns give way in a set order as it narrows.

- A mark in a line says what there is to look at: no part chosen, under-rated, little margin, no price.
- Press a header to sort, type to filter (`/`), **Marked** for only the lines with something wrong.
- Pick a line to have its components picked out on the canvas; pin a component on the canvas to pick its line. `Esc` lets go.
- **Buy in** is the country the project is bought for: the `Buy` column then says the seller and the cost of each line from the offers kept, for the lowest cost or the fewest sellers and for 1, 5 or 10 built, and **Basket** saves the file to give to a seller.
- **Measure** runs the circuit at rest, for what the parts must withstand. **CSV** saves the list, **Table** copies it as a text table for the notes; `daudio bom export` does the same from the command line.

`daudio url bom` prints the page's address.

## The projects pane

The narrow pane on the left is the tree of folders and projects, one line each. The selected project is highlighted; `●` marks a project with changes that are not committed, and the folders it is in. The last line is the branch and how far it is ahead of (`↑`) and behind (`↓`) its remote.

| Key | Does |
| --- | --- |
| `↑` `↓` `Home` `End` | move |
| `→` `←` | open or close a folder, or step into or out of it |
| `Enter` | select the project, or open or close the folder |
| `/` | search by name, notes and parts; the results replace the tree |
| `Esc` | leave the search |

Which folders are closed is remembered in the projects repository's `.cache/`.
