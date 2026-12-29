# Models to import

Device models in the forms they come in from outside, for the tests of `daudio models import`. All five were written for this repository (Apache-2.0); none is a vendor's model, and none claims to match a datasheet. A real part's model belongs in a projects repository, never here.

| File | What | Why it is here |
| --- | --- | --- |
| `2n5088-class.lib` | A `.model` of a high-gain small-signal NPN | The plainest import: one line, pins in the device's own order |
| `tl072-class.lib` | A JFET-input op-amp as a `.subckt`, with a `.model` beside it that it uses | Its pins are in another order than ours (`out inn inp vn vp`), so it needs a pin map, and it brings a second model with it |
| `12ax7-class.lib` | A high-mu triode as a `.subckt` with a `.model` inside it | Its pins are cathode, grid, plate |
| `diode-macro.lib` | A diode as a `.subckt` whose junction is a source that follows an equation | The live engine cannot play it part by part, so a card is fitted to it (`daudio parts live`) |
| `zener-macro.lib` | A zener of 150 V as a `.subckt` whose junction is a source that follows an equation both ways | The fit of a card has to look as far back as the part's record says it holds, which is further than it looks where a record says nothing |
