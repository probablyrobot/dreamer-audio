# Circuit fixtures

Circuit files in the format `docs/circuit-file.md` describes.

| File | What it is |
| --- | --- |
| `booster.json` | The smallest circuit that uses every part of the format: one transistor, a volume control, a bright switch, three ports, two probes. |
| `overdrive.json` | An op-amp overdrive in the style of the TS808. 36 components. |
| `tube-amp.json` | A 50 W guitar amplifier in the style of the JTM45: six triode sections, two EL34s, an output transformer. 76 components. |
| `power-amp.json` | A fully complementary hi-fi power amplifier with 55 transistors. 173 components. |
| `broken/NAME.json` | `booster.json` with one thing wrong, and `broken/NAME.txt` with exactly what `daudio circuit check` says about it. |

The three large ones are the reference circuits of `fixtures/spice/` (M0-05), with the same net names, so a netlist made from one can be compared with the hand-written one. What changed on the way:

- Components are numbered as on a schematic (`R1`, `C2`, `V1a`), in the order of the netlist.
- Each pair of resistors that stood for a potentiometer is one `potentiometer`, with its setting in `controls`. All are linear, as the netlists were.
- The supplies, the test load and the loudspeaker are `ports`, not components. The tube amplifier's output transformer is one `transformer`; its winding resistances and inductances belong to its model.
- Node `0` is the net `gnd`.

None of them is placed yet: no component has a position, and no net has wires. Positions need the symbols (M2-02) and placement (M2-06).

`cargo test -p daudio-core` checks all of this; `daudio circuit format --check fixtures/circuits/*.json` checks that they are written the one way.

`pictures/` holds each circuit as the canvas draws it (`Scene::to_svg`). `netlists/` holds the SPICE netlist generated from each circuit.

The booster is placed and wired by hand. The other three are placed and wired by `daudio circuit tidy` and nothing else.

`built/booster.ops.json` is the list of operations that makes the booster from an empty project, and `built/booster.summary.txt` what `daudio circuit read` prints for it.
