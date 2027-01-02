# The production plan

What must hold before anything is ordered, what to order from whom, how to put the thing together, how to wire it and what a built unit is held to. It is worked out from the project each time it is asked for (`build::derive`, `crates/core/src/build.rs`) and kept nowhere: nothing is typed into it apart from the project, so it cannot say something the circuit, the board, the enclosure or the bill does not.

```sh
daudio build                          # the plan, printed
daudio build plan --to ~/builds/od    # written as files
daudio build check ~/builds/od/plan.json
daudio build units 10
```

The page `/plan` (`daudio url plan`) shows the same plan with its pictures, and asks for it again whenever the project changes.

## Out of date

A plan says what it was made from: one short name (`of`) worked out from the project's `circuit.json`, `board.json`, `enclosure.json`, `bom.json`, `heat.json`, `targets.json`, `build.json` and what the batch is bought for. Change a resistor and the name is another. `daudio build check PLAN.JSON` compares a written plan's name with the project's now, and fails with `is out of date` when they differ. A run is not part of the name: running the circuit fills in figures and changes nothing that was decided.

## Readiness

Nine gates, each `pass`, `fail` or `not known`, each with what was found and the command that shows it. The plan is ready only when every one passes; `not known` is not a pass.

| Gate | Passes when | Shown by |
| --- | --- | --- |
| `circuit` | `Circuit::problems` finds nothing | `daudio circuit check` |
| `targets` | every target of the project is met; not known with no target (`daudio measure targets`) or nothing measured | `daudio measure check` |
| `board` | the board is its circuit, with nothing left to do (`daudio board left`), and passes its rule set; not known without a board (`daudio board new`) | `daudio board faults` |
| `footprints` | each chosen part that states a package has that package's footprint on the board | `daudio board footprints` |
| `enclosure` | nothing is left and nothing is wrong in the enclosure, the board's fit included; not known without one (`daudio enclosure box NAME`) | `daudio enclosure` |
| `heat` | no part is over its limit; not known without a run at rest of the circuit as it is | `daudio heat` |
| `bill` | every line is a real part: a maker, the maker's number, a datasheet, the page it was confirmed on ([buying.md](buying.md)) | `daudio bom` |
| `offers` | a region is set (`daudio bom region CC`) and every line has an offer there; where none was looked up, `daudio bom source` | `daudio bom buy` |
| `sources` | nothing recorded of the project's references is wrong, and a circuit that is somebody else's has been checked against its source (`daudio circuit show`) | `daudio ref list` |

## Orders

In the order to place them: the longest lead time a page stated first. A lead time no page stated is `not known`, and so is shipping.

- **Parts, by seller**, for the project's region ([buying.md](buying.md)): the plan of the offers kept, for the whole batch. The quantity of a line is what is fitted in every unit and its spares. `daudio build plan --to DIR` writes each seller's order as `order-SELLER.txt`, the same text `daudio bom basket` gives. Nothing is ordered.
- **The board**, from a maker: how many, its size and layers, its thickness and finish (1.6 mm and HASL unless the project says others), the rule set it was checked against. The files are `daudio board export`'s ([fabrication.md](fabrication.md)). A stripboard is bought as a piece with its holes.
- **The enclosure**: the box, what comes through its panels as its kinds' records have it, its drilling from the template, its artwork ([enclosures.md](enclosures.md)).

Costs are summed by currency, for the batch and for one unit, as far as pages said; nothing is converted.

### Spares

Ours, and said in every plan:

| Kind | Bought beyond what is fitted |
| --- | --- |
| resistors, small capacitors, diodes, LEDs | one in ten more, and never fewer than two |
| electrolytic capacitors, trimmers, transistors | one in twenty more, and never fewer than one |
| everything else | none; one from ten units on |

## Assembly

Steps in order, the lowest parts first: resistors, diodes, integrated circuits, small capacitors, transistors and lamps, trimmers, electrolytic capacitors, inductors and transformers, controls and switches on the board, tube sockets; a kind that is none of these comes after them, in a step of its own. The order is by kind, a rule of ours: no record states a part's height. A stripboard's cuts come first, then its links.

A step lists each part by its reference, its value and its part, and where it is on the board in millimetres from the board's top left corner as seen from the front, and says what has a way round. With it goes the board's picture with that step's parts ringed and named (`board::scene::picture_marked`: the same drawing as every other picture of the board). Every component of the circuit is in one step and one only; a part in two sections is one thing to solder.

Then the box: drilling from the template, mounting what goes through the panels, the wiring, the final assembly.

## Wiring

Every wire that is on no board, with what it carries and how long to cut it. Between jacks, a footswitch of three poles and the board it is the usual true bypass: the input's tip to one pole, the output's tip to another, the third for the lamp. **No schematic says these wires, so they are a rule of ours**, and the plan says so. So is the lamp through its resistor, which is in no bill until it is added as an extra line. Which contact of the supply's socket is positive no record says; the plan says to measure.

The wiring follows the circuit, not a pedal: the ground is the net of that class whatever it is called, and a supply under the ground has its negative pole on its pad and its positive on the ground. The bypass is wired only between one input and one output with a jack each; a footswitch on a box whose circuit has more of either is said to be left unwired, with the counts. The lamp wired through the footswitch is one the box has and the circuit has not: a lamp that is a component of the circuit is wired as its schematic says.

What stands off the board on wires has a wire for each of its pins: a part whose footprint on the board is pads for wires (`WIRE-2` to `WIRE-6`: a transformer, a choke of a tenth of a henry or more, a control or a switch that a stripboard puts off the board, or anything `daudio board footprint` says is wired) is listed from each of those pads to the pin the pad is for, carrying the net the circuit has there. Nothing in these is a rule of ours but the length. It has a length where the enclosure has the thing on a panel; where it does not, a note says that its wires have none. A thing that is on a panel and has a footprint of its own on the board that does not come through the panel (a tube's socket, say) is not listed, and a note says so for each: nothing says whether it stands on the board there or is wired to it.

What the board says is off it (`off` in `board.json`, [board-file.md](board-file.md#what-is-off-the-board)) has a wire from each pin to the board's pad on its net, with a length where the enclosure has a place for the thing and the pad has one on the board. Where the net has several pads the wire names them all and has no length: which one is the builder's to choose. A pin whose net has nothing on the board is wired to other things off it, as the schematic says; the plan counts those in a note and works out no wire for them. A port that is off the board is wired this way and not as a jack or a socket to its pad.

A length is the straight line between the two ends where the enclosure and the board put them, with 30 mm of slack, rounded up to 10 mm: an estimate, to be measured in the box before the first wire is cut. The diagram is boxes for the things and a numbered line for each wire; it is not a picture of the inside of the box.

## Test and set-up

- **Before power:** joints, the way round of each part that has one, no short across the supply.
- **First power:** the supply's current and the voltage of each net, from the run at rest of the circuit as it is. Each with what it may be: a voltage a tenth either way and never closer than 0.1 V; the current a fifth either way and never closer than 0.1 mA. The tolerances are ours. Without a run the sheet has no figures and says how to get them; none is made up. A net at nothing is not on the sheet.
- **Signal:** the project's targets, each with what the design gives.
- **Trimmers**, a **listening** check, and the **record** to fill in for a unit: a line for each reading.

## Safety

What the circuit's voltages call for, in plain words: a supply from the mains, a supply above 60 V, any net the run at rest found above 60 V (a circuit makes voltages its supply ports do not state, behind a transformer, a rectifier or a converter), or an enclosure that says it holds mains. It is called a low-voltage build only where a run at rest found every net low; with no run it says that nobody has said so, and how to run one. It reminds; it certifies nothing, and says so.

## Batch and the log of units

What one unit is kitted with, and serial numbers: a prefix (the project's name unless it says another) and a number of four digits.

A built unit is logged with `daudio build unit SERIAL --reading NAME=VALUE ... --result pass`: its serial number, the day, what was read by the test sheet's names, pass or fail, a note, and what the plan it was built to was made from. The answer says which readings are outside what the sheet allows. The log is two tables of `bench.sqlite` (`unit`, `unit_reading`), written only by the backend; logging the same record again writes nothing. `daudio build built` lists it.

## What a project keeps

`build.json`, changed by a `BuildOp` and written only by `crates/server/src/build.rs`, which writes nothing when nothing changed:

```json
{
  "format": 1,
  "units": 10,
  "thickness": "1.0",
  "finish": "ENIG",
  "serial": "OD"
}
```

| Operation | Command |
| --- | --- |
| `{"op": "units", "units": 10}` | `daudio build units 10` |
| `{"op": "board", "thickness": "1.0", "finish": "ENIG"}` | `daudio build board --thickness 1.0 --finish ENIG` |
| `{"op": "serial", "prefix": "OD"}` | `daudio build serial OD` |

## What is written

`daudio build plan --to DIR`, into a directory somebody names and never one inside a projects repository:

| File | What |
| --- | --- |
| `plan.md` | the whole plan, with its pictures by name |
| `checklist.md` | the same as boxes to tick |
| `plan.pdf` | the document on A4, with the headings as its outline |
| `plan.json` | the plan as data: what `daudio build check` reads |
| `step-N.svg` | the board with step N's parts marked |
| `wiring.svg` | the wiring's diagram |
| `order-SELLER.txt` | what to give each seller |

The same project gives the same bytes: no date, path or version is in any of them. In the PDF the text is written as its outlines, and each page's list of what it uses is put in order, because the PDF writer names fonts and lists resources in an order that is another each time it runs. The text of the PDF can therefore not be searched or copied; the Markdown can.

## The package

`daudio build package --to DIR` (and `build_package`) writes everything a finished design is into one folder, and one archive of that folder beside it, from the project as it stands:

| In it | What | Written by |
| --- | --- | --- |
| `cover.md`, `cover.pdf` | the design's name, its version, the commit of the projects repository, whether it is ready, each gate, what is not there, the artwork's brief and measure, and what each folder holds | the package |
| `schematic/` | the schematic by stage and as a single sheet, each as SVG and PDF | `daudio circuit render` |
| `bom/` | the bill of materials as CSV and as a table, and what to buy where as far as pages said | `daudio bom`, `daudio bom buy` |
| `board/` | the board's Gerber, drill and placement files and its KiCad board (`docs/fabrication.md`) | `daudio board export` |
| `enclosure/` | each panel's drilling template, the legends, the artwork's print files and proofs for every panel that has any, the box as STL and STEP with what is on it, a flat pattern where there is one (`docs/enclosures.md`), and `NAME-artwork.txt`: the brief, the marks and the measure of the colours | `daudio enclosure export`, `daudio enclosure art`, `art measure` |
| `pictures/` | the finished box as a shaded solid from three-quarter, the top, the front, the back and the left, and each panel's artwork with what is on the panel drawn over | `daudio enclosure render --shaded`, `daudio enclosure art look` |
| `plan/` | the production plan, as above | `daudio build plan` |
| `manifest.json` | the same as the cover as data, and each file with its SHA-256, its size, what it is and what of the project it was made from | the package |
| `NAME.tar` | all of it under `NAME/`, the manifest first and then each file in the manifest's order | the package |

Every file comes from the writer its own command has: nothing is made a second way, so a file in a package is the file that command gives. `--art` says how the artwork is put on the box (`uv` unless said), `--no-run` runs nothing, as for a plan, and `--day` says the day the package is of.

**The version** is the plan's `of`: a hash of the project's files, the pictures its artwork places among them, and of what is bought where. Another version is another design. **The commit** is the projects repository's, with whether the project's files were other than that commit's; a repository with no commit says so. The package commits nothing.

**A design that is not ready is packaged all the same**, and its cover begins `NOT READY` with how many gates do not pass and how many parts of a finished design are not there (a project with no board has no board's files; one with no offers kept has no buying). A gate that is `unknown` is not a pass.

**The same project on the same day gives the same bytes.** The day is the one thing in a package that is not the project's: `--day 2027-01-31` gives it, and without it it is today, asked of the clock once. The schematic's corner carries it, the age of what a page said of an offer is counted to it, and the cover and the manifest (`day`) state it. No other date, no path and no program's version is in any file. The archive is a tar written here: every file nobody's, of no time, readable by all. A PDF's objects are numbered and written in the order they are come to from its root (`render::settled`), because the PDF writer numbers and orders them otherwise each time it runs; nothing of an object is changed but its number.

**It is written only where somebody names**: into a directory that is made if it is not there and must be empty, and never one inside a projects repository.

A test packages the overdrive with a painting on it, holds the manifest to the files and the archive to the folder with a reader of its own, and packages it again to the same bytes (`crates/cli/tests/build.rs`).

## What it does not do

- It orders nothing, and asks no maker for a price.
- It does not know a part's height, a wire's gauge or colour, or a lead time no page stated.
- It does not check that a real part's footprint fits beyond its package's name.
- The page is at its own address and is not one of the bench's panes.
