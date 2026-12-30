# The look

The bench is made to read like a piece of lab equipment: panels with displays set in them, figures in a fixed-width face, a colour only where it says something. All of it comes from the custom properties at the head of `web/style.css`; no page has a colour or a face of its own.

| Token | Is |
| --- | --- |
| `--panel`, `--well` | The panel controls sit on, and the darker display: the drawing's sheet and the plots |
| `--ink`, `--faint`, `--line` | Text and signal nets; what is secondary; rules and the graticule |
| `--mark` | What is picked, pointed at or pressed, and the marker on a plot |
| `--supply`, `--ground` | Nets that are a supply, and the ground |
| `--probe-0` to `--probe-5` | The circuit's first probe, its second, and so on: on the drawing and as its trace in every plot. The Okabe-Ito set, which stays apart for the common colour-vision deficiencies |
| `--ok`, `--changed`, `--bad` | States, for lamps and marks |
| `--heat-0` to `--heat-4` | The heat's scale, the coolest step first: the share of what a part may dissipate, in quarters, and over it ([heat](heat.md#how-it-is-marked-on-a-drawing)) |
| `--sans` | Prose and titles |
| `--mono` | Every figure, reference, value, net name, unit and status line, with tabular figures |

`scene::DARK` (`crates/core/src/scene.rs`) holds the same colours, so that `daudio circuit render --dark` gives what the canvas shows, and `scene::PAPER` the ones for a white sheet. A test holds `DARK` to the stylesheet.

Against the display (`--well`) the text colours have a contrast of 6:1 or more (`--ink` 14:1, `--faint` 6.2:1) and every colour that draws a line 4.7:1 or more; the paper palette is 5:1 or more on white. The heat's steps are 4.9:1 or more against the display, and on a white sheet have darker colours of their own (`mark::ON_PAPER`), 5:1 or more.

- **A lamp** (`.lamp`, with `data-lamp` of `ok`, `warn`, `bad` or `run`) is a state as a small light with its word beside it: a run that is stale, a circuit with problems, changes not committed. A state is never told by colour alone. The lamp of a run in progress is the only thing that moves unasked, and it does not under reduced motion.
- **The sheet** has a grid of dots, one a step, thinning to every fifth and tenth as the view widens; under it a status line with where the pointer is in grid steps and how many pixels a step is; in its corner the title block a picture file carries, word for word.
- **A plot** has a graticule with decade and minor lines on a logarithmic axis, a cursor that is read out, and a marker: a click sets it and a click on it takes it away. With one set, a second line says what lies between it and the cursor (`daudio-dsp`'s `response::between`). The legend puts a trace out of the plot and its readout, and back.

Fonts are the computer's own; none is fetched or added.

![The projects pane](look/projects.png)
![The circuit pane](look/circuit.png)
![The bill of materials pane](look/bom.png)
![The analysis pane: scope](look/analysis-scope.png)
![The analysis pane: response](look/analysis-response.png)
