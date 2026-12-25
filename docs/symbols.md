# The symbol library

A drawing for every kind of component, as data, in `crates/core/src/symbol.rs`. The backend serves it at `/api/symbols`, and `web/lib/symbols.js` draws from it.

## Rules

- **One grid.** Coordinates are grid steps; `y` grows downwards. Every pin is on a grid point, in every rotation. The origin is the point a component's `at` names.
- **One stroke weight**, `STROKE` (0.16 of a grid step), with round ends and joins. Two text sizes: `REFERENCE_TEXT` for `R1`, `VALUE_TEXT` for `4.7k`.
- **Rotation** is counter-clockwise, by 0, 90, 180 or 270 degrees; a mirror is left to right, before the rotation.
- **The resistor is the ANSI zigzag**, and so are the potentiometer and trimmer.
- Two-pin parts lie flat at rotation 0 with pins six steps apart; sources stand upright. Three-pin semiconductors have their control pin on the left and are four steps tall; tubes have the plate on top.

## What a symbol is

| Field | |
| --- | --- |
| `id`, `name` | |
| `kinds` | The component kinds it draws. The first symbol that lists a kind is the one that kind is drawn with. |
| `pins` | Name and grid point of each. The names are the kind's pin names in the circuit file. |
| `outline` | Paths in SVG syntax, absolute commands `M L H V A Q Z` only, in grid units; each stroked, and filled where `fill` is set. |
| `bounds` | Left, top, right, bottom of the unrotated drawing. |
| `labels` | For each rotation, where the reference and the value go and which end of the text that point is. Text is always upright. |

Labels are placed by a rule (`place`): on sides of the drawing that have no pins, so text never lies on a wire: above and below a part lying flat, to the right of one standing. The op-amp and the transformers have pins on every side and are placed by hand.

## The symbols

Resistor, potentiometer, trimmer, capacitor, polarized capacitor, inductor, transformer (plain, output with a primary centre tap, power with a secondary centre tap), diode, LED, zener, NPN, PNP, N and P JFET, N and P MOSFET, op-amp (with supply pins, and as a section of a dual without), triode and pentode (each also with heater; the pentode also with a suppressor pin), rectifier tube (also with heater), switches SPST and SPDT, voltage and current source.

Not components, so with no kind: DPDT switch and 3PDT footswitch drawn whole with a dashed link, jack, speaker, signal ground, chassis ground, supply rail, probe. In the circuit file a multi-pole switch is one `switch_spdt` section per pole; whether the canvas draws the sections apart or as one of these is its decision (M2-03).

## Looking at them

`/symbols` on the backend draws every symbol in every rotation on the grid, with pins marked and named and sample labels in place:

```sh
daudio status --json   # port and token
open "http://127.0.0.1:PORT/symbols#token=TOKEN"
```

`DAUDIO_PAGE_SHOTS=DIR cargo test -p daudio-server --test pages the_symbol` saves a picture of that page.

## Adding one

Add it to `library()`. The tests in the same file hold it to the rules: pins on the grid and distinct in all rotations, a line ending on every pin, labels off the pins, and for a symbol with a kind, exactly that kind's pins.
