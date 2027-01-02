# Footprints

A footprint is what a part is on a board: its pads, the room it takes (its courtyard) and a few lines of its outline. `daudio board footprints` lists the ones there are; with words it finds those whose name or description has them all (`daudio board footprints tube socket`), and with one's name it gives its pads.

## The ones that come with the app

They are made in `crates/core/src/board/footprint.rs`, for the parts an audio builder uses. **Each is held to a maker's sheet**, which is read and named below with the figures taken from it; one that has no sheet yet is said to be ours and not verified, here, by `daudio board footprints NAME`, and by `daudio board faults` for a board that uses it. No maker's or library's footprint file is read or copied: a figure is a fact, and the footprint is made here.

| | |
| --- | --- |
| `AXIAL-7.62` … `AXIAL-30.48` | A resistor lying down, by the distance between its leads: an eighth of a watt to five. |
| `AXIAL-FILM-13x6`, `-19x8`, `-26x10`, `-32x13`, `-40x17` | A film capacitor lying down, a lead at each end, by the body it takes: so long and so far across, in millimetres. Ours, held to no sheet. |
| `AXIAL-POLAR-20x10`, `-28x14`, `-36x16`, `-40x21`, `-50x26` | An electrolytic capacitor lying down, by the body it takes. Pad 1 is the positive, marked with a plus. Ours, held to no sheet. |
| `DO-35`, `DO-41`, `DO-7`, `DO-201` | Diodes. Pad 1 is the cathode. |
| `LED-3`, `LED-5` | Pad 1 is the cathode. |
| `DISC-2.5`, `DISC-5` | Ceramic capacitors. |
| `BOX-5` … `BOX-27.5` | Film capacitors in a box, by the distance between the leads. |
| `RADIAL-5` … `RADIAL-35` | Electrolytic capacitors, by the can's diameter. Pad 1 is the positive. |
| `TO-92`, `TO-126`, `TO-220`, `TO-247`, `TO-3` | Transistors. Pads 1 to 3 from the left with the flat or the label facing you; a TO-3's pad 3 is its case, at the two screws. |
| `DIP-8`, `DIP-14`, `DIP-16` | Dual in-line packages and their sockets. |
| `NOVAL`, `OCTAL` | Tube sockets for a board: pins counter-clockwise from the gap or the key, seen from above. |
| `POT-16`, `POT-16-40`, `POT-16-30` | A 16 mm potentiometer, by its terminal. Pad 2 is the wiper. |
| `POT-24` | A 24 mm potentiometer on pins for a board. Pad 2 is the wiper. Drawn after a maker's drawing and not held to it. |
| `POT-9`, `TRIM-3362` | A 9 mm potentiometer and a square trimmer. Pad 2 is the wiper. |
| `TOGGLE-3` | A miniature toggle switch. Pad 2 is the common. |
| `CHOKE-8` | A small inductor standing up. |
| `WIRE-1` … `WIRE-6` | Pads for wires that leave the board: a port, a transformer, a choke on the chassis. They are no part's, and are held to no sheet. |

A control or a lamp that is mounted on the board and comes through a panel says where: `panel` is the x and y of its shaft or lens from the footprint's middle, and the diameter of the hole it needs (the potentiometers, `TOGGLE-3`, the LEDs). Placing everything puts those on the back of the board with that point at a hole of the enclosure's face ([board-file.md](board-file.md)). One whose bush comes through a hole of its own in the board first (`POT-16-30`) is behind the board, on its front, and is drawn as it is seen from there.

`metal` says where a part's body is metal over the board on its own side and is no pad: each left, top, right, bottom from the footprint's middle, a round body as the square about it. The potentiometers have it (`POT-16`, `POT-16-40`, `POT-16-30`, `POT-24`, `POT-9`), from the bodies their sheets or drawings give; that the whole body is taken as metal is ours. Copper far from it in voltage is held from it, with the screws in the footprint's `holes` ([board-file.md](board-file.md), "Spacing for voltage").

`clear` is how far a part's body stands off the board on its pins. What is on the other side of the board may have its leads under a body that stands 1.5 mm clear or more (the 1.5 mm a cut lead is taken to stand out is ours); only `POT-16` does, by 1.6 mm. Its own pads are in the way of the other side's as anyone's are.

### The 16 mm potentiometer, by its terminal

Taiwan Alpha's sheet for the RV16AF gives, for each terminal, how far the shaft is from the row of three pins, which are 5 mm apart in holes of 1.2 mm:

| Footprint | Terminal | Shaft from the pins | |
| --- | --- | --- | --- |
| `POT-16` | RV16AF-41: pins bent back, long | 16 mm | The one pedals use, and the one a potentiometer gets where nothing says another. The pins' shoulders are 10.7 mm behind the face the body sits against and the body is 9.1 mm deep, so it stands 1.6 mm off the board (worked out from the sheet's two figures). |
| `POT-16-40` | RV16AF-40: pins bent back, short | 13.6 mm | The shoulders are 7.9 mm behind that face: the body reaches 1.2 mm past the board's near face, so the board has to end short of the body or be cut away under it. That is not checked. |
| `POT-16-30` | RV16AF-30: pins bent to the front | 10.9 mm | It is behind the board: its bush comes through a hole of 7.5 mm in the board, and its tab through one of 3 mm, 7.5 mm beside it. Both are holes with no copper. |

A part's record states its terminal in its `package` as the maker's order code does: `16 mm, RV16AF-30` is `POT-16-30`, `16 mm, RV16AF-40` is `POT-16-40`, and `16 mm` with neither is `POT-16`. Until 2026-12-29 `POT-16` had its shaft 7.5 mm from its pins, which is no terminal's figure. A board laid out then has each such part 8.5 mm from the hole it was put under: `daudio board faults` says so of each (the rule `panel`), `daudio enclosure check` says how far each hole is from its part, and nothing is moved for you.

### The sheet each is held to

All were read on 2026-12-29. A hole is at least 0.1 mm wider than the thickest lead its sheet has, across the corners of one that is not round; how much more is ours. Where a sheet gives the board's holes themselves, they are the sheet's.

| Footprint | Held to | The sheet's | Ours, or not read |
| --- | --- | --- | --- |
| `AXIAL-7.62` | Vishay MBA/SMA 0204 ([sheet](https://www.vishay.com/docs/28766/mbxsma.pdf)) | body 3.6 by 1.6 mm at most, lead 0.5 mm, leads 5 mm apart or more | pads 7.62 mm apart, hole 0.7 mm, outline 3.6 by 1.8 mm, and calling it an eighth of a watt |
| `AXIAL-10.16` | Vishay MBB/SMA 0207 (the same sheet) | body 6.5 by 2.5 mm at most, lead 0.6 mm, leads 10 mm apart or more | pads 10.16 mm apart, hole 0.8 mm, and calling it a quarter of a watt |
| `AXIAL-12.7` | none | | all of it: 9 by 3.2 mm, hole 0.8 mm. No sheet was read for a half-watt resistor of that size. |
| `AXIAL-15.24` | Vishay MBE/SMA 0414 (the same sheet) | body 11.9 by 4.2 mm at most, lead 0.8 mm, leads 15 mm apart or more | pads 15.24 mm apart, hole 1 mm |
| `AXIAL-20.32` | Vishay PR02 ([sheet](https://www.vishay.com/docs/28729/pr010203.pdf)) | body 10 by 3.9 mm at most (12 mm with the lacquer on its leads), lead 0.78 mm give or take 0.05 | pads 20.32 mm apart, outline 15 by 5 mm, hole 1 mm |
| `AXIAL-25.4` | Vishay PR03 (the same sheet) | body 16.7 by 5.2 mm at most (19.5 mm with the lacquer), lead 0.78 mm give or take 0.05 | pads 25.4 mm apart, outline 17 by 6 mm, hole 1 mm |
| `AXIAL-30.48` | none | | all of it: 24 by 8 mm, hole 1.2 mm. Vishay's sheet for its AC series was asked for and could not be fetched. |
| `DO-35` | Vishay 1N4148, DO-35 (DO-204AH) ([sheet](https://www.vishay.com/docs/81857/1n4148.pdf)) | body 3.4 by 1.75 mm at most, lead 0.55 mm at most | pads 7.62 mm apart, outline 4 by 1.9 mm, hole 0.8 mm |
| `DO-41` | Vishay 1N4001 to 1N4007, DO-41 (DO-204AL) ([sheet](https://www.vishay.com/docs/88503/1n4001.pdf)) | body 5.2 by 2.7 mm at most, lead 0.86 mm at most | pads 10.16 mm apart, hole 1 mm |
| `DO-7` | none | | all of it: 7.6 by 2.5 mm, pads 12.7 mm apart, hole 0.8 mm. A seller's sheet for a germanium diode in that case was asked for and could not be fetched. |
| `DO-201` | Vishay 1N5400 to 1N5408, DO-201AD ([sheet](https://www.vishay.com/docs/88516/1n5400.pdf)) | body 9.5 by 5.3 mm at most, lead 1.32 mm at most | pads 15.24 mm apart, hole 1.5 mm |
| `LED-3` | Kingbright WP710A10ID ([sheet](https://www.kingbrightusa.com/images/catalog/SPEC/WP710A10ID.pdf)) | the board's two holes of 0.9 mm, 2.54 mm apart; flange 3.2 mm; the shorter lead is the cathode | the hole of 3.2 mm in a panel; that the cathode is drawn at the flat |
| `LED-5` | Kingbright WP7113ID ([sheet](https://www.kingbrightusa.com/images/catalog/SPEC/WP7113ID.pdf)) | the board's two holes of 0.9 mm, 2.54 mm apart; flange 5.9 mm; the shorter lead is the cathode | the hole of 5.2 mm in a panel; that the cathode is drawn at the flat |
| `DISC-2.5` | Vishay K series, sizes 10 and 15 ([sheet](https://www.vishay.com/docs/45171/kseries.pdf)) | leads 2.5 mm apart give or take 0.8, lead 0.5 mm give or take 0.05, 4 mm wide and 2.6 mm thick at most | pads 2.54 mm apart, outline 4.5 mm long, hole 0.8 mm |
| `DISC-5` | Vishay K series, size 20 (the same sheet) | leads 5 mm apart give or take 0.8, lead 0.5 mm give or take 0.05, 5 mm wide and 3.2 mm thick at most | pads 5.08 mm apart, outline 7.5 mm long, hole 0.8 mm |
| `BOX-5` | WIMA MKS 2 ([sheet](https://www.wima.de/wp-content/uploads/media/e_WIMA_MKS_2.pdf)) | pins 5 mm apart, pin 0.5 mm, box 7.2 mm long | hole 0.8 mm; the box's width of 3.5 mm, one of the sheet's from 2.5 to 11 mm |
| `BOX-7.5` … `BOX-27.5` | WIMA MKP 10 ([sheet](https://www.wima.de/wp-content/uploads/media/e_WIMA_MKP_10.pdf)) | pins 7.5, 10, 15, 22.5 and 27.5 mm apart; pin 0.6 mm up to 10 mm apart and 0.8 mm from 15 mm on; boxes 10.3, 13, 18, 26.5 and 31.5 mm long | holes 0.8 mm (1 mm from 15 mm on); each box's width (4.5, 5.5, 7.5, 10.5, 13.5 mm) is one of the sheet's for its pitch (4 to 5.7, 4 to 6, 5 to 9, 6 to 11, 9 to 20 mm), and a wider one overhangs the outline |
| `RADIAL-5`, `RADIAL-6.3` | Panasonic FC-A ([sheet](https://industrial.panasonic.com/cdbs/www-data/pdf/RDF0000/ABA0000C1209.pdf)) | leads 2 and 2.5 mm apart for cans of 5 and 6.3 mm; lead 0.5 mm give or take 0.05; the can up to 0.5 mm over its name | holes 0.8 mm |
| `RADIAL-8` … `RADIAL-18` | Nichicon UVR ([sheet](https://www.nichicon.co.jp/english/series_items/catalog_pdf/e-uvr.pdf)) | leads 3.5, 5, 5, 7.5 and 7.5 mm apart for cans of 8, 10, 12.5, 16 and 18 mm; lead 0.6 mm (0.8 mm from 16 mm on); the can up to 0.5 mm over its name | holes 0.8 mm for the 8 mm can, 1 mm for the others |
| `RADIAL-22`, `-30`, `-35` | Nichicon LGU, snap-in ([sheet](https://www.nichicon.co.jp/english/series_items/catalog_pdf/e-lgu.pdf)) | the board's two holes of 2 mm, 10 mm apart; the can up to 1.5 mm over its name | |
| `TO-92` | onsemi case 29-11, TO-92 (TO-226), leads bent ([sheet](https://www.onsemi.com/pdf/datasheet/2n3903-d.pdf)) | leads 2.4 to 2.8 mm apart, lead 0.54 by 0.5 mm at most, body 5.2 mm across and 4.19 mm from flat to back at most | hole 0.9 mm; where the leads are between the flat and the back |
| `TO-126` | onsemi case 77-09, TO-225 ([sheet](https://www.onsemi.com/pdf/datasheet/bd135-d.pdf)) | leads 2.04 to 2.54 mm apart, lead 0.9 by 0.63 mm at most, body 7.8 by 3 mm at most | pads 2.54 mm apart, the most the sheet has; outline 8 by 3.3 mm; hole 1.2 mm |
| `TO-220` | onsemi case 221A ([sheet](https://www.onsemi.com/pdf/datasheet/tip41a-d.pdf)) | leads 2.54 mm apart (2.42 to 2.66), lead 0.96 by 0.61 mm at most, body 10.53 by 4.83 mm at most | hole 1.3 mm; where the leads are between the front and the tab |
| `TO-247` | Vishay IRFP240, TO-247AC ([sheet](https://www.vishay.com/docs/91210/irfp240.pdf)) | leads 5.46 mm apart, lead 1.4 by 0.89 mm at most, body 15.87 by 5.31 mm at most | hole 1.8 mm; where the leads are between the front and the back |
| `TO-3` | onsemi case 1-07, TO-204 ([sheet](https://www.onsemi.com/pdf/datasheet/2n3055-d.pdf)) | leads 10.92 mm apart and 16.89 mm from a screw; screws 30.15 mm apart; lead 1.09 mm at most; case 26.67 mm across at most and 39.37 mm long | holes 1.3 mm for the leads and 4.2 mm for the screws |
| `DIP-8` | Texas Instruments P (R-PDIP-T8), within JEDEC MS-001 ([sheet](https://www.ti.com/lit/ml/mpdi001a/mpdi001a.pdf)) | pins 2.54 mm apart, rows 7.62 mm apart, pin 0.53 by 0.25 mm, body 10.16 by 6.6 mm at most | hole 0.8 mm |
| `DIP-14`, `DIP-16` | Texas Instruments N (R-PDIP-T), within JEDEC MS-001 ([sheet](https://www.ti.com/lit/ml/mpdi002c/mpdi002c.pdf)) | the same pins and rows; body 19.69 by 6.6 mm at most for fourteen pins and for sixteen | hole 0.8 mm; the outline of sixteen, 20.32 mm long |
| `NOVAL` | Belton VT9-PT ([sheet](https://partsconnexion.com/product_images/downloads/BELTON-75293.pdf)) | the board's nine holes of 1.8 mm on a circle of 21 mm, 36 degrees apart, twice that between the last and the first; body 22.8 mm | pads of 3 mm. The tube's own pins are on a smaller circle, which the sheet does not give and a board does not need: a socket of another maker has its pins elsewhere. |
| `OCTAL` | Belton VT8-PT ([sheet](https://partsconnexion.com/product_images/downloads/BELTON-54795.pdf)) | the board's eight holes of 1.6 mm on a circle of 17.2 mm, 45 degrees apart; body 30 mm | pads of 2.8 mm. Not in the footprint: its saddle of 50 by 34 mm with two screws 40 mm apart, which the sheet draws 2.5 degrees off the pins without saying towards which pin. |
| `POT-16`, `POT-16-40`, `POT-16-30` | Taiwan Alpha RV16AF ([sheet](https://www.taiwanalpha.com/downloads?id=94&target=products); pages 43 to 45 of its catalogue) | as above; the body 17 mm across; the hole of 7.5 mm for the M7 bush | the outline between the body and the pins |
| `POT-9` | Taiwan Alpha RD901F-40-00D ([sheet](https://static.chipdip.ru/lib/057/DOC027057353.pdf), a seller's copy) | the board's three holes of 1 mm over 5 mm; the shaft and the two lugs 7.5 mm from them; body 9.5 mm across, 4.85 mm beyond the shaft and 6.5 mm before it; an M7 bush | worked out: the lugs 4.8 mm either side, from slots of 1.8 by 1.1 mm that the drawing has 11.4 mm over both. Ours: a round hole of 1.8 mm for each slot, and the hole of 7.2 mm in a panel |
| `AXIAL-FILM-…` | none | | Dimensions assumed, not read from a sheet: all of it, every size. The leads are 5 mm further apart than the body is long, taken up to the next tenth of an inch (20.32, 25.4, 33.02, 38.1 and 45.72 mm); holes 1 mm, 1.2 mm from a body of 36 mm on. No maker's sheet was read: the bodies of such capacitors differ from maker to maker, so the part's own body chooses the footprint. Measure the part before ordering. |
| `AXIAL-POLAR-…` | none | | Dimensions assumed, not read from a sheet: all of it, every size, made as the film ones are (25.4, 33.02, 43.18, 45.72 and 55.88 mm between the leads). Measure the part before ordering. |
| `POT-24` | none | | Dimensions assumed, not read from a sheet. Its layout follows the drawing of the RV24AF-40 in Taiwan Alpha's [sheet](https://www.taiwanalpha.com/downloads?id=104&target=products) for its 24 mm metal shaft series, looked at on 2027-01-02: the figures were taken off the drawing's picture by eye and none was held to the sheet. Assumed: the three holes of 1.2 mm, the circle of 18.8 mm about the shaft they are on, the 25 degrees between them, the body of 24 mm, the bush of M8. Ours: the pads of 2.4 mm and the hole of 8.5 mm in a panel. Measure the part before ordering. |
| `TRIM-3362` | Bourns 3362P ([sheet](https://www.bourns.com/docs/Product-Datasheets/3362.pdf)) | pins 2.54 mm apart, the wiper 2.54 mm out of their row; pin 0.46 mm give or take 0.03; body 6.6 by 6.99 mm | hole 0.8 mm; where the pins are under the body |
| `TOGGLE-3` | E-Switch 100 series, one pole, for a board ([sheet](https://configured-product-images.s3.amazonaws.com/Datasheets/100.pdf)) | the board's three holes of 1.85 mm, 4.7 mm apart; a bush of 1/4 inch over the middle one, in a hole of 6.35 mm | the outline of 13.2 by 8 mm, which was not read for one pole |
| `CHOKE-8` | Bourns RLB1014 ([sheet](https://www.bourns.com/docs/Product-Datasheets/RLB.pdf)) | leads 5 mm apart give or take 0.8, lead 0.65 mm, body 8.7 mm across give or take 0.5 | hole 0.9 mm |

A sheet is one maker's. A part of another maker in the same package may differ in what the standard leaves open, so hold the part in hand against the footprint (`daudio board footprints NAME` gives every pad, hole and the sheet) before a board is ordered. Tests hold the figures above to the footprints (`the_holes_are_where_the_sheets_have_them` in `footprint.rs`), and every hole to its lead.

## Which footprint a part gets

When a board is started or filled, each part of the circuit gets, in this order:

1. **Its part's package.** Where the component names a part the catalogue has ([parts.md](parts.md)) and the record's `package` says enough (`TO-92`, `DIP-8`, `DO-41`, `noval B9A`, `octal`, `16 mm, …` or `24 mm, …` for a potentiometer), that is its footprint. A potentiometer whose package says it has lugs to solder to and no pins for a board (`24 mm, solder lugs`) is not a part of the board: it gets `WIRE-3`, a pad for each of its wires, or is said to be off the board ([board-file.md](board-file.md)).

   **Its part's body**, where the package states one as two sizes: `axial 12 x 5 mm`, `axial 14x28`, `radial 16 x 31.5 mm`. The part's own body is taken before any rating, since parts of one rating are not of one size. A resistor that lies down gets the smallest `AXIAL-` footprint whose body is as long and as far across; a capacitor whose package starts with `axial` the smallest `AXIAL-FILM-` or, polarized, `AXIAL-POLAR-` one (the larger of the two sizes is the length, whichever is written first); a capacitor whose package starts with `radial` the can of the first size, its diameter. A body larger than any gets the largest, which `daudio board footprints NAME` shows is smaller than it. A capacitor whose package says `axial` and no body gets one of ours by its value and voltage: for a film one the smallest up to 2000 (microfarads times volts squared), then to 8000, 40 000 and 150 000; for an electrolytic one by the can a standing one of its value and voltage has (10, 12.5, 16 and 18 mm across, and the largest above).
2. **The one for its kind and what it must stand.** A resistor by the watts it must take, a capacitor by its value and the volts across it, a transistor by the watts it dissipates. What it must stand is, in this order:
   - its part's record: `power`, `voltage`;
   - **the run at rest**, where there is one of the circuit as it is: the voltage across the capacitor's two pins times 1.25, the dissipation of the resistor or the transistor times 2. These are the bill of materials' margins ([bom.md](bom.md)), so the footprint is the size of the part the bill asks for;
   - **the usual, ours**, where there is neither: a quarter of a watt for a resistor; for a capacitor half again the largest voltage the circuit's supplies give, and never under 16 V for a can or 63 V for a film one, the least such parts are commonly sold for; a `TO-92` for a transistor.

   A resistor's footprint is the axial one for its watts, from 7.62 mm between the leads at an eighth of a watt to 30.48 mm above three. Over half a watt and up to two it is `AXIAL-20.32`: the resistors sold for one watt are mostly 11 to 12.5 mm long and up to 5 mm across, which 15.24 mm between the leads leaves no room to bend for. That is ours, with no sheet read for such a resistor; `AXIAL-15.24` is held to its maker's small one-watt resistor and is for a part whose record states a body that fits it (11.9 by 4.5 mm). A capacitor up to 2.2 µF is a film box sized by microfarads times volts squared (a ceramic disc at a nanofarad or less under 100 V); above that, or polarized, a can as far across as the table of sizes in Nichicon's sheet for its UVR series has it (the sheet the cans of 8 to 18 mm are held to), for the least of its rated voltages that is enough (6.3 to 450 V) and the least of its values that is. Where the table has none the size is ours: under the least it lists, up to 100 V, a can of 5 mm to 250 (microfarads times volts), of 6.3 mm to 1000 and of 8 mm above; over the most it lists, a can that snaps in, of 22 mm to 2.2 times that, 30 mm to 5 times and 35 mm above; and over 450 V the row for 450 V, taken for as many microfarads more as the voltage squared is more. One maker's series is not every maker's: a part whose record states its can (`radial 16 x 31.5 mm`) gets that. A transistor is a `TO-92` up to 0.625 W, a `TO-126` up to 1.25 W and a `TO-220` above, which are what such cases stand in free air as they are usually rated, ours. Op-amps are `DIP-8` (`DIP-14` for more than two in a case), diodes `DO-35`, triodes `NOVAL`, pentodes and rectifiers `OCTAL`, potentiometers `POT-16`.
3. **Pads for wires** for what is not on a board: a transformer (`WIRE-4` to `WIRE-6`), and an inductor of a tenth of a henry or more (`WIRE-2`), which is iron and bolted to the chassis.

Voltage and current sources are in a circuit only to simulate it, and are no part of a board.

`daudio board new` and `daudio board fill` (and the tools `board_new` and `board_edit`) run the circuit at rest first, as `daudio board faults` does, so that a part with no rating on record is sized by what it must stand; `--no-run` (`run: false`) leaves it unrun. The backend's own `/api/board` runs nothing: it takes the last run at rest if the circuit is still the one that was run. The answer lists every footprint, and after them says which were sized by the run and for what (`sized by the run at rest, with the bill of materials' room …: C1 for 438 V, Q1 for 7.20 W`), which were sized by the usual for want of a record and a run (`sized by the usual, ours, …: C2 for 18.0 V`), and, where the circuit was not run, why not.

A board filled with no run can hold a footprint too small for its part. `daudio board faults` says so once the circuit runs (the rule `rating`: `R3 has the footprint AXIAL-10.16, the usual for 250 mW, and the run at rest asks 7.20 W of it: the usual for that is AXIAL-30.48`). It holds only footprints that are still the usual: one you said, and one from a part's record, are yours. Choose the part (`daudio circuit set Q28 part …`) or say the footprint (`daudio board footprint Q28 TO-247`).

A footprint can also be smaller than the body its part's own record states, whoever chose it, and `daudio board faults` says so with no run (the rule `body`: `C1 has the footprint AXIAL-FILM-19x8, which is made for a body of 19 by 8 mm, and its part FILM-A states a body of 26 by 10 mm (`axial 26 x 10 mm`): AXIAL-FILM-26x10 takes it`). It holds a package whose two sizes are known for what they are: `axial L x D`, which lies down, and `radial D x H`, a can that stands, whose height asks nothing of the board. A footprint sized by its body (`AXIAL-…`, `AXIAL-FILM-…`, `AXIAL-POLAR-…`, `RADIAL-…`) is held to the body it is made for; any other, one of your own too, to its courtyard, which a body must at least be inside, so a footprint that passes this way is not shown to fit. Where the body is larger than any footprint of its kind here, the part was given the largest, and the fault says that it needs one of its own. Pads for the wires of a part that is off the board are not held.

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
