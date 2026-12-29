# Footprints

A footprint is what a part is on a board: its pads, the room it takes (its courtyard) and a few lines of its outline. `daudio board footprints` lists the ones there are; with words it finds those whose name or description has them all (`daudio board footprints tube socket`), and with one's name it gives its pads.

## The ones that come with the app

They are made in `crates/core/src/board/footprint.rs` from the usual dimensions of each package, for the parts an audio builder uses:

| | |
| --- | --- |
| `AXIAL-7.62` … `AXIAL-30.48` | A resistor lying down, by the distance between its leads: an eighth of a watt to five. |
| `DO-35`, `DO-41`, `DO-7`, `DO-201` | Diodes. Pad 1 is the cathode. |
| `LED-3`, `LED-5` | Pad 1 is the cathode. |
| `DISC-2.5`, `DISC-5` | Ceramic capacitors. |
| `BOX-5` … `BOX-27.5` | Film capacitors in a box, by the distance between the leads. |
| `RADIAL-5` … `RADIAL-35` | Electrolytic capacitors, by the can's diameter. Pad 1 is the positive. |
| `TO-92`, `TO-126`, `TO-220`, `TO-247`, `TO-3` | Transistors. Pads 1 to 3 from the left with the flat or the label facing you; a TO-3's pad 3 is its case, at the two screws. |
| `DIP-8`, `DIP-14`, `DIP-16` | Dual in-line packages and their sockets. |
| `NOVAL`, `OCTAL` | Tube sockets: pins counter-clockwise from the gap or the key, seen from above. |
| `POT-16`, `POT-9`, `TRIM-3362` | Potentiometers with pins for the board, and a square trimmer. Pad 2 is the wiper. |
| `TOGGLE-3` | A miniature toggle switch. Pad 2 is the common. |
| `CHOKE-8` | A small inductor standing up. |
| `WIRE-1` … `WIRE-6` | Pads for wires that leave the board: a port, a transformer, a choke on the chassis. |

A control or a lamp that is mounted on the board and comes through a panel says where: `panel` is the x and y of its shaft or lens from the footprint's middle, and the diameter of the hole it needs (`POT-16`, `POT-9`, `TOGGLE-3`, the LEDs). Placing everything puts those on the back of the board with that point at a hole of the enclosure's face ([board-file.md](board-file.md)).

They are drawn from the packages' standard dimensions and not from any one maker's drawing. Before a board is ordered, hold the footprints of the parts that matter against their datasheets.

## Which footprint a part gets

When a board is started or filled, each part of the circuit gets, in this order:

1. **Its part's package.** Where the component names a part the catalogue has ([parts.md](parts.md)) and the record's `package` says enough (`TO-92`, `DIP-8`, `DO-41`, `noval B9A`, `octal`, `16 mm, …` for a potentiometer), that is its footprint.
2. **The one for its kind and what it must stand.** A resistor by the watts it must take, a capacitor by its value and the volts across it, a transistor by the watts it dissipates. What it must stand is, in this order:
   - its part's record: `power`, `voltage`;
   - **the run at rest**, where there is one of the circuit as it is: the voltage across the capacitor's two pins times 1.25, the dissipation of the resistor or the transistor times 2. These are the bill of materials' margins ([bom.md](bom.md)), so the footprint is the size of the part the bill asks for;
   - **the usual, ours**, where there is neither: a quarter of a watt for a resistor; for a capacitor half again the largest voltage the circuit's supplies give, and never under 16 V for a can or 63 V for a film one, the least such parts are commonly sold for; a `TO-92` for a transistor.

   A resistor's footprint is the axial one for its watts, from 7.62 mm between the leads at an eighth of a watt to 30.48 mm above three. A capacitor up to 2.2 µF is a film box sized by microfarads times volts squared (a ceramic disc at a nanofarad or less under 100 V); above that, or polarized, a can sized by microfarads times volts. A transistor is a `TO-92` up to 0.625 W, a `TO-126` up to 1.25 W and a `TO-220` above, which are what such cases stand in free air as they are usually rated, ours. Op-amps are `DIP-8` (`DIP-14` for more than two in a case), diodes `DO-35`, triodes `NOVAL`, pentodes and rectifiers `OCTAL`, potentiometers `POT-16`.
3. **Pads for wires** for what is not on a board: a transformer (`WIRE-4` to `WIRE-6`), and an inductor of a tenth of a henry or more (`WIRE-2`), which is iron and bolted to the chassis.

Voltage and current sources are in a circuit only to simulate it, and are no part of a board.

`daudio board new` and `daudio board fill` (and the tools `board_new` and `board_edit`) run the circuit at rest first, as `daudio board faults` does, so that a part with no rating on record is sized by what it must stand; `--no-run` (`run: false`) leaves it unrun. The backend's own `/api/board` runs nothing: it takes the last run at rest if the circuit is still the one that was run. The answer lists every footprint, and after them says which were sized by the run and for what (`sized by the run at rest, with the bill of materials' room …: C1 for 438 V, Q1 for 7.20 W`), which were sized by the usual for want of a record and a run (`sized by the usual, ours, …: C2 for 18.0 V`), and, where the circuit was not run, why not.

A board filled with no run can hold a footprint too small for its part. `daudio board faults` says so once the circuit runs (the rule `rating`: `R3 has the footprint AXIAL-10.16, the usual for 250 mW, and the run at rest asks 7.20 W of it: the usual for that is AXIAL-30.48`). It holds only footprints that are still the usual: one you said, and one from a part's record, are yours. Choose the part (`daudio circuit set Q28 part …`) or say the footprint (`daudio board footprint Q28 TO-247`).

## Which pin is on which pad

A footprint's pads are numbered as the package's are. Which pin of a component is on which pad is the part's business: a BC549 and a 2N3904 are both TO-92 and their leads differ.

| Kind | Where its pins are |
| --- | --- |
| Resistors, capacitors, inductors, potentiometers, trimmers | Pin `1` on pad 1, and so on. |
| Diodes, LEDs, zeners | The cathode `k` on pad 1. |
| Polarized capacitors | `+` on pad 1. |
| An SPDT switch | The common `c` on pad 2. |
| Transistors | By the part's `pinout`, its leads from the left: `EBC`, `CBE`, `DSG`. With no part, the commonest for the package: `EBC` for a bipolar TO-92, `DSG` for a JFET, `BCE` for TO-220 and TO-247, `ECB` for TO-126. |
| An op-amp in eight pins | Alone: `-` 2, `+` 3, `v-` 4, `out` 6, `v+` 7. Two (`U1a`, `U1b`): out 1, − 2, + 3 and + 5, − 6, out 7, with `v-` 4 and `v+` 8. |
| Four op-amps in fourteen | The usual quad: `v+` 4, `v-` 11. |
| A twin triode on `NOVAL` (12AX7, 12AT7, 12AU7) | `a`: plate 1, grid 2, cathode 3; `b`: 6, 7, 8. The heater for 6.3 V: `h1` on pads 4 and 5 together, `h2` on 9. |
| A pentode on `NOVAL` (EL84) | `g1` 2, `k` 3, heater 4 and 5, `p` 7, `g2` 9. |
| A pentode on `OCTAL` (6V6, 6L6, EL34, KT88) | `g3` 1, heater 2 and 7, `p` 3, `g2` 4, `g1` 5, `k` 8. |
| A rectifier on `OCTAL` (5Y3, 5U4, 5AR4) | Heater 2 and 8, plates 4 and 6, cathode 8. |
| A transformer | `p1`, `p2`, `s1`, `s2`, then the centre taps, on pads 1 to 6. |

A part whose pins are elsewhere says so in its record's `pinout`, written out: `p=7 g=2 k=3 h1=4/5`, with `a.p=1` for one section's pin and `/` between two pads joined to one pin.

Where nothing settles a pin's pad, nothing is guessed: `daudio board left` says which pin, and until then that part's pads are on no net. The same is said when two pins of different nets would share a pad.

## A footprint of your own

```sh
daudio board import Jack_6.35mm.kicad_mod --source "KiCad Connector_Audio library" --licence "CC-BY-SA-4.0 with the KiCad library exception"
daudio board footprint port:in Jack_6.35mm
```

A KiCad footprint file (`.kicad_mod`) is read for its pads (names, places, shapes, sizes, holes), the lines and circles of its front silkscreen, its front courtyard and its mounting holes. Text, 3D models, paste and mask are not taken. It is kept in the project's `board.json` with where it came from and the licence its source gives it under; both must be said, and a licence is never guessed. Its name is the file's own unless `--name` says another, and it cannot take the name of one that comes with the app.

No maker's or library's footprint is added to this repository: the ones in `fixtures/` and the tests are written for it.
