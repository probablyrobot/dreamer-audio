# Analyses

What a designer asks of a circuit, as `daudio sim run NAME` and the tool `sim_run`. Each answers with a few lines to read and tables of the numbers behind them. The code is `crates/server/src/sim/analyses.rs`; the settings' types are `crates/core/src/analysis.rs`.

## The kinds

For one number (a gain, a corner, where it clips) without reading a report, and for keeping numbers across changes, see [measurements.md](measurements.md): it is made from these analyses.

| Kind | What it gives | Its settings, and what they are if not said |
| --- | --- | --- |
| `op` | The operating point: the voltage of every net, the current each supply gives (a supply port, or a part that is a voltage or a current source, by its reference), the current through and the dissipation of every part. Warnings for what at rest is likely a mistake, by rules that are ours: a transistor saturated (its collector nearer its emitter than half of what its base is forward of it, which is the same rule for silicon and for germanium), or cut off (it carries under 1 µA: a current, since nothing in a circuit says how little a stage is meant to carry, and the warning says that one meant to carry less is not at fault), an op-amp whose output is at a rail (its inputs more than 20 mV apart). Only bipolar transistors and op-amps are judged: a JFET, a MOSFET, a tube and a diode are named in a note as not judged. | |
| `ac` | Gain and phase from `reference` to `output` over frequency, the band within 3 dB of the largest gain, and the impedance the circuit shows its source and its load. | `start` 10 Hz, `stop` 100 kHz, `points` 20 in a decade, `reference` the input port's net |
| `tran` | What `output` does over time with `signal` at the input. For a sine: the gain and the distortion, harmonic by harmonic. For two tones: what they make together. For the signal generator: the measure that goes with its waveform. For a step: where it goes and how fast. For a burst: how long the circuit takes to come back. For a clip: levels. With no `signal`, on a circuit that has no input to drive (an oscillator, a supply): what it does from nothing once its supplies are switched on, each supply port going from nothing to its voltage over a microsecond, with how often `output` repeats if it does and where it ends if it does not. | `signal` a sine of 1 kHz at the `level` the input port states, the largest its source gives, or at 100 mV where it states none, which is ours and about what a guitar's pickup gives; a note says which was used; `time` 20 ms (three times a burst; the length of a clip); `rate` 96 kHz, or forty times the highest tone of a sine, two tones or a burst where that is more, said in a note |
| `dc` | `output` as the direct voltage of `source`, an input or a supply port, is swept. | `source` the first input; `start` and `stop` −1 V and 1 V for an input, 0 and its voltage for a supply; `points` 101 |
| `transfer` | `output` against the input over one cycle of a sine: the slope where the input crosses nothing, and how far the output follows it in a straight line. It finds where a stage clips behind capacitors, which a `dc` sweep cannot. | `signal` a sine of 1 kHz and 1 V |
| `noise` | The noise at `output` over a band, the same referred to the input, and its density. | `start` 20 Hz, `stop` 20 kHz, `points` 20 in a decade |
| `dissipation` | What each part dissipates on average with a sine at the input, at each of `levels` shares of its amplitude: a table with the most of each part, the share it was at, and a column for each share. An output stage is warmest well under full power; this finds where. It is what [heat](heat.md) reads. A second table, `swing`, has the least and the most each net was at over all of every run: what copper on a board is spaced for (see [the board](board-file.md)). There is no usual one: only the project can say what level is full power. | `signal` a sine of 1 kHz at the input's stated `level`, or at 100 mV where it states none (ours, a guitar's, and said in the answer), `levels` 1, 0.8, 0.64, 0.5 and 0.35, `time` twenty cycles |
| `render` | Sound through the circuit, written as sound: what `output` gives with a clip, or the signal generator, as the source's voltage, as a WAV at `rate`, beside the clip as it went in at the same rate. Levels of both, and an envelope (the largest of each hundredth of a second). See [Rendering sound](#rendering-sound). | `signal` must be a clip or a generator; `time` the clip's length, or the generator's (2 s at least); `rate` 48 kHz; `oversample` 4; `output_full_scale` the clip's |

Every kind also takes:

- `input`: the input port that is driven; the first if not said. Other inputs are held at nothing.
- `output`: an output port, a probe or a net; the first output port if not said. A `load` goes where the output is read: on the output port that is named, or on the net that is named, as an output there for that run, which a note says. Where a probe is named it goes on the first output port, which a note says too.
- `controls`: potentiometers and switches held somewhere else than the circuit has them, for this analysis only: `{"RV1": 0.8, "SW1": "on"}`.
- `sweep`: the same analysis at several settings of one control: `{"control": "RV1", "steps": 5}`, `{"control": "RV1", "values": [0, 0.3, 1]}`, or `{"control": "SW1"}` for every position. The answer has a line and a set of tables for each setting. A `tran` with a sine can also sweep the signal itself, `{"control": "amplitude", "values": ["10m", "100m", "1"]}` or `{"control": "frequency", "values": ["100", "1k", "10k"]}`: that gives distortion against level or against frequency, as one more table, `distortion` (the input, the frequency, the output, THD and its even and odd parts in percent, the second and the third harmonic in dB). `amplitude` and `frequency` are therefore not names for a control of the circuit to be swept by.
- `driver` and `load`: what is on the other side of the input and of the output for this analysis, in place of what the circuit's ports say. A source is `{"kind": "pickup", "resistance": "8k", "inductance": "3", "capacitance": "500p"}` (the coil's resistance and inductance in series, the cable's capacitance across), `"line"` with its output `resistance`, or `"ideal"`. A load is `"resistive"` with a `resistance` and any `capacitance` beside it, or `"speaker"` with its nominal `resistance` and, where they are known, its `inductance`, `resonance` and `q` ([the circuit file](circuit-file.md) says what is taken where they are not).
- `volume`: a guitar's volume control between the pickup and the cable, `{"pot": "500k", "at": 0.5}`. `at` is the part of the resistance under the wiper, from 0 to 1: not the knob's angle, since an audio taper at half way is near 0.1.
- `reltol`: the simulator's relative tolerance. Its usual 0.001 is too coarse for distortion far below a percent; give 1e-5 or less.
- `temperature`: the temperature the circuit is at, in degrees Celsius, from -55 to 150; 27 if not said, which is where every model's figures are given. See "At another temperature" below.
- `limit`: how long a run may take, a minute if not said.

Quantities are written as on a schematic, `"1kHz"`, `"100mV"`, `"20ms"`; a bare number is in the base unit. Amplitudes are peak.

## On the drawing

When the backend is running, what the last `op` run found lies over the circuit pane: each net's voltage under the pointer, or all at once with **Voltages** (or `v`); what a part carries and dissipates in its panel; a sign on each part a warning is about. The pane says which run it is from. When the circuit's netlist is no longer the one that was measured, what is shown is marked stale until `op` runs again; moving a part on the drawing changes no netlist. A swept `op` is many operating points, and none of them is laid over the drawing. The analysis pane shows what the last run of any kind said, and what the circuit's probes read at rest.

A part over its rated voltage or power is not warned of yet: a part has no ratings until the parts catalogue gives it some.

## Signals

| `kind` | Settings |
| --- | --- |
| `sine` | `frequency`, `amplitude` |
| `two_tone` | `frequencies` (two), `amplitude` of each |
| `step` | `from`, `to`; `at` (a tenth of the run), `rise` (1 µs) |
| `burst` | `frequency`, `amplitude`, `cycles`; then silence |
| `clip` | `file`, a WAV in the project's `audio/` (uncompressed; channels are mixed to one); `full_scale`, the voltage a full-scale sample stands for (1 V). At most 5 seconds in a `tran`; a `render` takes the whole clip. |

| `sound` | `name`, a sound of the library ([sounds.md](sounds.md)); `full_scale`, if other than its record says. Its record's source is put behind it unless `driver` says another. As long as a clip may be. |
| `generator` | The signal generator: a `wave` and its settings. See [The signal generator](#the-signal-generator). |

## The signal generator

One description of a signal, used the same way wherever a signal is wanted: as what the source does in a `tran`, as what a `render` plays, and as a clip made of it (`daudio audio make`). The same settings make the same samples every time: noise and a plucked string take a `seed`.

```json
{"name": "imd", "kind": "tran", "signal": {"kind": "generator", "wave": "smpte", "level": "-10dBV"}}
```

| `wave` | What it is | Its settings |
| --- | --- | --- |
| `sine` | A sine. | `frequency` (1 kHz) or `note`, `phase` |
| `square` | High for `duty` of each cycle (a half). | `frequency` or `note`, `duty`, `phase` |
| `triangle`, `sawtooth` | A triangle; a sawtooth, rising. | `frequency` or `note`, `phase` |
| `pulse` | High for `width` seconds of each cycle. | `frequency` or `note`, `width`, `phase` |
| `white`, `pink` | Noise: as much in every hertz, or in every octave. | `seed` |
| `multitone` | Sines together. | `tones`, each a `frequency` and a `level` in decibels against the others; or a usual `set`, `octaves` (31.5 Hz to 16 kHz) or `thirds` (25 Hz to 20 kHz) |
| `smpte` | 60 Hz and 7 kHz, four to one. | |
| `ccif` | 19 kHz and 20 kHz, equal. | |
| `sweep` | A sine rising from `start` (20 Hz) to `stop` (20 kHz) over the run: an equal time in each octave, or with `linear` in each hertz. | `start`, `stop`, `linear` |
| `burst` | `cycles` (10) of a sine, then silence; it comes in and goes out over `edge` cycles (none). | `frequency` or `note`, `cycles`, `edge`, `phase` |
| `impulse` | One sample of the level, at `at` (1 ms). | `at` |
| `step` | From nothing to the level at `at` (1 ms), over `rise`. | `at`, `rise` |
| `pluck` | A plucked string at a note (`E2` if none is given), heard by a pickup at `position` along it, from 0 at the bridge to 0.5 in the middle (0.15), falling to a thousandth in `decay` (2 s). | `frequency` or `note`, `position`, `decay`, `seed` |
| `strum` | The strings of a guitar `chord` (`E`, `Em`, `A`, `Am`, `D`, `Dm`, `G`, `C`) plucked `apart` (30 ms) one after another. | `chord`, `apart`, `position`, `decay`, `seed` |

Every one also takes `level`, `offset` (a steady voltage added to all of it), `fade_in`, `fade_out` and `full_scale`. A setting the waveform has not is a mistake, and is said to be one.

- **Level.** `100mV` and `0.1` are a peak; `1Vrms`, `-10dBV` and `+4dBu` a root mean square (0 dBV is 1 V, 0 dBu 0.7746 V); `-6dBFS` a peak against `full_scale`, 1 V if not said. 100 mV peak if no level is given. A root mean square is turned into a peak by the waveform's own shape, so `-10dBV` reads 316 mV on a meter whatever the wave; a burst, an impulse, a step and a string have no steady level, and take a peak. Noise's level is its root mean square either way. Several tones are sized so that the most they can add up to is the peak: `smpte` at 100 mV is 80 mV of 60 Hz and 20 mV of 7 kHz. A string's peak is its largest sample.
- **A square, a triangle, a sawtooth and a pulse** are made of their harmonics up to half the rate, so nothing folds back; under 10 Hz there are too many of them, and one so low is refused. A sine goes as low as is wanted.
- **A note** stands for a frequency: a letter, `#` or `b` if it has one, and its octave. `A4` is 440 Hz, `E2` a guitar's lowest string.
- **Nothing folds back.** A square, a triangle, a sawtooth and a pulse are made of their harmonics up to half the rate they are sampled at, and no further. Such a square overshoots its edges by a tenth: that is the waveform, not an error of level. It also holds a little less power than a square with all its harmonics (0.4 % less by a meter for 1 kHz at 96 kHz).
- **How it reaches the simulator.** A plain sine is written as SPICE's own. Anything else is given as samples at the run's `rate`, the source moving in a straight line from one to the next and the simulator stopping at each. A signal that reaches higher than a quarter of the `rate` is refused, with the rate it needs: under four points to a cycle it is no longer the waveform. Near that limit the straight lines themselves take a little off the top (1.3 dB at 20 kHz at 96 kHz); what is reported is against the input as the simulator saw it, so a response is not bent by it.
- **The source behind it** is the input's own: a `driver` of kind `pickup`, with its resistance, inductance and cable, makes the generator stand in for a guitar; a `line` gives it an output resistance. The generator's signal is the source's own voltage, before that.
- **How long.** `time`, or what the waveform needs: 20 ms; 0.3 s for `smpte`; 0.5 s for noise and a multitone; 1 s for a sweep; 2 s for a string and 3 s for a strum. A `render` takes at least 2 s.

What a `tran` measures goes with the waveform:

| `wave` | What is reported |
| --- | --- |
| `sine` | The gain and the harmonics, as for a `sine` signal. |
| `smpte` | The two tones as they came out, and the intermodulation as SMPTE measures it: what the low tone puts to either side of the high one, against the high one. The table `intermodulation` has every product up to the fourth order (`f2-f1`, `f2+2f1`, `2f2-f1`...), each in decibels against the high tone. |
| `ccif` | The difference tone at 1 kHz against the two tones added, and the third-order products at 18 kHz and 21 kHz. The table is against the two tones added. |
| `sweep` | The table `response` (gain and phase at each third of an octave, as far as the sweep goes but for the third at each end) and the table `distortion` (THD, its even and odd parts, and the second and third harmonic against frequency), from the one run. A linear sweep gives the response only. |
| `white`, `pink` | The response, each frequency read over a third of an octave, from 50 Hz up. Rougher than a sweep's: noise is never the same from one band to the next. |
| `multitone` | The gain at each tone, in the table `tones`. |
| the others | How large the output is against the input, by root mean square and by peak. |

**Distortion from a sweep.** Because a logarithmic sweep spends the same time in each octave, what the circuit makes at twice the sweep's frequency is the sweep itself come early by a fixed time, at three times by another: dividing what came out by the sweep gives an answer for each harmonic, ahead of the circuit's own, and each is cut out and read (Farina's method). The harmonics are read against the sweep as it was made and the fundamental that came out, not against the voltage at the input, so a pickup's resonance is not taken for distortion. Two limits come with it, and the report says where they fall: a harmonic is read only up to a third of an octave under `stop` (the fifth harmonic of 4 kHz is at 20 kHz), and nothing under ten cycles in the time the sweep takes to rise by a factor of e (69 Hz for a second from 20 Hz to 20 kHz; a longer `time` reaches lower). On the overdrive a test holds it to a sine held at 250 Hz, 1 kHz and 4 kHz: to 0.1 dB in gain and 0.3 dB in the third harmonic. A circuit still settling (a capacitor charging) or one whose distortion depends on what came before reads differently from a held sine; a held sine is the reference.

`daudio sim generator` lists all of this and the presets, and with a signal says what it makes:

```sh
daudio sim generator '{"kind": "generator", "wave": "sine", "level": "-10dBV"}'
# sine -10dBV: peaks at 447 mV, 316 mV rms, over its first 3.00 ms
daudio audio make e-chord '{"kind": "generator", "wave": "strum", "chord": "E", "level": "300mV"}'
```

## Rendering sound

```sh
daudio audio add guitar
daudio sim run --settings '{"name": "riff", "kind": "render",
  "signal": {"kind": "clip", "file": "guitar.wav"},
  "driver": {"kind": "pickup", "resistance": "8k", "inductance": "3", "capacitance": "500p"},
  "volume": {"pot": "500k", "at": 1}}'
```

- **A sound of the library** (`{"kind": "sound", "name": "guitar-single-chords"}`) plays the same way as a clip, and brings its own calibration: its record says what full scale stands for and what source to model, so a guitar taken straight in arrives behind a pickup and a piano behind a line output without the analysis saying so. `signal.full_scale` and `driver` go before the record. [sounds.md](sounds.md) has the library.
- **Clips** are WAV files in the project's `audio/`: uncompressed, any rate, channels mixed to one. `daudio audio` lists them, and `daudio audio add` brings in a file or one of the three that come with the app. Those three (`guitar`, `bass`, `music`) are synthesized by `crates/server/src/audio.rs`, the same every time: they are not recordings, and stand in until the user has their own.
- **Calibration.** A clip is the voltage of the source before its own impedance: what a pickup's coil makes, or a line output unloaded. A full-scale sample stands for `signal.full_scale`, 1 V if not said. What is written is the output's voltage over `output_full_scale`, the same as the clip's if not said; a power amplifier's output passes that, the answer says so, and a larger `output_full_scale` writes it lower. The files are 32-bit floating point, so nothing is lost by passing full scale but a player will clip it.
- **The source and the load** are the ports' own unless `driver`, `volume` and `load` say others. A pickup's inductance with the cable's capacitance and the circuit's input impedance makes the resonance a guitar has; into a low input impedance the treble goes, as it does on the bench.
- **Oversampling.** The circuit is simulated at `oversample` times `rate` (1, 2, 4 or 8; 4 if not said), the source moving in a straight line between its points, and the result is filtered and brought down to `rate`. What clipping makes above half of `rate` is then taken off and not folded back under it.
- **A cabinet** (`cabinet`, a WAV in `audio/`) is an impulse response the sound is convolved with after the run. It is outside the simulation: the circuit is not loaded by it, and the answer says so. The sound without it is written too.
- **Where the sound goes.** Into the cache (`.cache/sim/audio/` of the projects repository), under the hash of the netlist and the settings that made it, so the same render is not made twice. The answer gives the files' paths.
- **How long.** A run gives at most 4 million points: 20 s of sound at 48 kHz and 4 times. A pedal renders a second of sound in a few seconds; a tube amplifier takes many times longer. `limit` is how long a run may take. The backend says how far a run is (`run.progress`), and `daudio sim cancel` stops it.

A sine rendered this way and measured with `daudio-dsp` gives the THD the `tran` analysis gives for the same sine, which a test holds.

## Playing sound

```sh
daudio play                                   # what there is to hear
daudio play start 7:out --against 7:in --match
daudio play hear b
daudio play start --loop 0.5..1.2
daudio play status
daudio play stop
```

- **What there is to hear** are the sounds of the renders whose reports are kept (the last sixteen of a project; they are written into the cache, so a backend started again has them): what came out (`7:out`), what went in (`7:in`), with a cabinet what came out before it (`7:dry`), and for a render made over a sweep the same for each setting (`7.2:out` is the second). The number is the report's. `daudio play` lists them with their length and level. A sound of the library is heard as it is, through nothing, by `sound:NAME` (`daudio play start sound:guitar-single-notes`), and a clip of the project by `clip:FILE`: that is how a source is listened to before anything is run.
- **One sound or two.** One is played, or two in time with each other with one of them heard: A and B. Switching goes to the same moment of the other over five milliseconds, so that there is no click. That is how the input is held against the output, one setting of a control against another (a render with a `sweep`), and the circuit before a change against after it (the same render run again: both reports are kept). Two sounds must be at one `rate`.
- **Matched in level** (`--match`), the louder of the two is brought down to the other's root mean square, never the quieter up: louder is easily taken for better. The levels are those of the files, measured by `daudio-dsp`.
- **Round and round.** It goes round the whole sound, or a stretch of it (`--loop 0.5..1.2`, in seconds, at least 10 ms), until it is stopped. Asked to start what is already playing, it goes on from where it is, with the changes: that is how the stretch or the matching is changed from a command.
- **Who plays.** The backend makes no sound. It holds what is to be played, in memory, and the analysis pane plays it; so playing needs the window. The pane says back what it is doing, and `daudio play status` says that: playing and where, or waiting, or that no pane has answered. A browser lets a page make sound only after someone has clicked or typed in it. Started from a command into a pane nobody has touched, it waits and says so, and starts at the first click.
- **What cannot hear says so.** A command and an agent's tool start and stop the playing and say what is played; whether it sounds right is for whoever listens, and anything said about the sound is from the measurements.
- **In the pane** the source bar is always there, under the header: the source (the generator, a sound of the library, a clip of the project), how much of it to render, **Play through the circuit**, which plays it through the circuit's live model (`docs/live.md`), and **Render with ngspice**, which asks for a `render` named `play` of that source and then for its output to be played with its input as B. Where no live model can be made of the circuit the first says so and does what the second does. While the run goes the bar says so and has Cancel. **Play the source alone** plays a sound or a clip as it is, with no run; for the generator it renders first and plays what went in. Beside them: Stop, which of the two is heard (in, out), the matching, the loop, and a meter of what is sounding (the root mean square and the highest sample of the block going out, worked out by `daudio-dsp`). Under the bar is the panel of the source that is chosen. The bar asks only what `daudio sim run` and `daudio play` ask, so what an agent starts shows there. **Compare two renders** keeps the two sounds of any kept renders, Play and Stop, which is heard, the matching, and the loop: **Loop what the scope shows** takes the stretch the scope is zoomed to when the scope shows the render that is A, and dragging across the spectrogram picks one there. The stretch is marked on both. The scope, the spectrum and the spectrogram draw a render from the files it wrote, as volts, as they draw a transient.
- **How it is played.** Behind one small interface (`web/lib/player.js`) are two engines. The first runs on the audio thread a block at a time (an AudioWorklet, `web/lib/player-worklet.js`) and keeps between blocks all it needs to go on; the second gives the browser whole buffers, where the first cannot be had (`?engine=buffer` in the pane's address asks for it). Sound is played at the rate it was rendered at; the browser brings it to the device's. A sample past full scale is held to full scale as it is played.

## Turning the controls

A control can be tried at a position without storing it. A trial position is held by the backend, in memory only: every run is made with it in place of the stored one, every pane shows it, and `circuit.json` is as it was. It is stored when somebody says to keep it, as one change to the circuit that can be undone; going back drops it; a backend that stops forgets it.

```sh
daudio circuit control RV1 0.9 --try   # try Drive nearly full; needs the running backend
daudio circuit controls                # each control: where it stands, the resistance each side of the wiper, the taper, and what is stored
daudio circuit controls --back RV1     # one control back to stored; --back alone, all of them
daudio circuit controls --keep         # store what is tried in circuit.json
```

The agent's tool is `circuit_controls`, with `ref` and `setting`, `back` or `keep`.

The analysis pane's **Controls** strip, under the source bar, has a knob for each potentiometer, a trimmer apart from the panel's, and keys for a switch's positions. A knob is dragged, turned by the wheel or by the arrow keys (a hundredth a step; a fifth of that with shift; Page Up and Down a tenth; Home and End the ends), and a double click types its position. The pointer is where it stands and the short mark outside the cap is where it is stored; beside it are its position, the resistance each side of the wiper and its taper, as the backend gives them. The strip's lamp says `trial positions: not stored` while any is tried. **Keep these positions** stores them and **Back to stored** drops them; **stored** under one knob puts that one back.

While **the runs follow** is ticked, a turned knob makes again what the pane shows: the newest run at rest and the newest frequency response at once, the newest transient and the newest render when the knob has rested for most of a second. A run is made again as it was made, by its number (`again` in the request to `/api/sim/run`), on the circuit as it is tried now; an analysis that holds a control itself (`controls`) still holds it. Until the new run arrives the old one is drawn dimmed and its view says that it is stale; a long one that a further turn has overtaken is stopped, and **Cancel** stops one by hand. If the sound that is playing was that render's, the new render's takes its place, the same side heard and matched as before: it starts again from its beginning, and does not change in time.

**Hold as A** takes what has run at the present positions as the thing to compare with: the views are laid against those runs (their **against**), so the response at the next position is drawn over the held one, dashed, and under the response the pane says how much more gain there is where it is largest and at 100 Hz, 1 kHz and 10 kHz. **Let A go** ends it. **sweep** on a knob runs the frequency response at five positions across its travel.

The page `/controls` (`daudio url controls` prints its address) is the build's face alone, narrow enough to stand beside the other panes and turned by a finger as well as a pointer. Where the project has an enclosure, it is the box's top at its own proportions, each knob where its hole is, with the footswitch and the lamp drawn where they are; otherwise the controls are in a row. The circuit has no bypass, so the footswitch switches nothing and the lamp is lit. It sets the same trial positions through the same route, and follows the ones set elsewhere.

A measurement (`daudio measure`) is made on the stored circuit, because it is kept by the hash of what it was made on: a trial position is not measured.

## What ran, and what is showing

The backend keeps the last sixteen reports of each project, and writes each into the cache (`.cache/runs/`, a directory for each project) as it is made: a backend started again reads them back, so the pane shows what was run before, and a new run is numbered after them. Like everything in the cache they can be made again, and nothing of a project is lost with them. What was found at rest for the drawing is not kept that way: the first run at rest puts it back.

Each view of the pane says which run it is drawn from and when (`from play, 13:01`), and that it is stale when the circuit, or the position of a control, has changed since. **showing**, in the header, lists the kept runs: choosing one draws that run in the views it feeds, until a new run arrives. When nothing has run, the pane says what to press.

## `analysis.json`

A project keeps its named analyses in `analysis.json`, beside its circuit:

```json
{
  "format": 1,
  "analyses": [
    {
      "name": "response",
      "kind": "ac",
      "start": "20Hz",
      "stop": "20kHz"
    },
    {
      "name": "clipping",
      "kind": "tran",
      "signal": {
        "kind": "sine",
        "frequency": "1kHz",
        "amplitude": "500mV"
      },
      "sweep": {
        "control": "RV1",
        "steps": 3
      }
    }
  ]
}
```

An analysis says only what differs from its kind's usual settings. One of each kind, named after the kind and with the usual settings, is there without being written: `daudio sim run op` works in every project. An analysis in the file of the same name replaces it.

`daudio sim set` and `daudio sim remove` (the tools `sim_set` and `sim_remove`) write the file, whole and in one step. A setting that means nothing to a kind, a quantity that cannot be read and a name that is not one are refused before anything is written or run.

## How each is made

- **Every run is a job of the runner** (`docs/ngspice.md`), kept under the hash of its netlist and analysis. Asking again for what has been run reads it. A sweep's runs are made side by side.
- **Dissipation.** A resistor's and a transistor's are ngspice's own. A diode's is its current times its voltage. A part that is a subcircuit (an op-amp, a tube) has a source of no voltage put at each pin, and its dissipation is the sum over its pins of voltage times current. A test holds the sum of all parts to what the supplies give, on the three reference circuits.
- **Input impedance** is the voltage at the input over the current into the circuit, without what the source's own capacitance takes.
- **Output impedance** comes from a second run with the input silent and one ampere pushed into the output. The load is on in that run, and is taken out of the result by arithmetic, from the same numbers the netlist writes for it.
- **Transient results are resampled** to even steps of `1/rate` by a cubic through the four nearest points; the simulator is held to steps no longer than that, and to a sixteenth of that in a run that the supplies start: what starts by itself mostly switches, and an edge taken in one step as long as a sample came out with spikes of ten times the supply in it.
- **A sine's distortion** is read from the second to the ninth harmonic, as far as they are under half the rate. Where a `rate` that was asked for leaves some of them out, a note says which are read and that the figure is of those alone.
- **How often something repeats** is `daudio-dsp`'s `repeats`, over the second half of the run: nothing where it rises through the middle of its swing fewer than four times, or where a cycle is more than 2 % from the mean.
- **Distortion** is measured over whole cycles in the second half of the run, so that what the start stirred up has settled. Lengthen `time` if the circuit settles slowly.
- **Dissipation under signal** is a run for each level, with a part's power at each moment found as at rest (above), resampled to even steps, and its mean taken over the whole cycles of the second half of the run. What goes into a capacitor or an inductor comes out again, and is counted as nothing.
- **A transfer curve** is the sixth cycle of the sine, a thousand points. If the output leads or lags the input the curve is a loop, and the answer says so instead of reading a slope from it.
- **Noise** includes the source's own resistance, as it does on the bench.

## In the analysis pane

The analysis pane draws what the selected project's runs found. The backend keeps the last sixteen reports of each project, in memory only, and the pane shows for each view the newest run that has what the view draws:

| View | From | What it shows |
| --- | --- | --- |
| Scope | a `tran`, or a `render` | The input, the output and the probes over time; every setting of a sweep. |
| Response | an `ac`, or a `tran` with the generator's sweep or noise | Gain, and under it the phase as one line. The −3 dB points, and at the cursor the gain, the phase and the group delay. |
| Spectrum | a `tran`, or a `render` | The output's spectrum through the window chosen, in dBV or dBu. For a sine, its harmonics are marked, with THD, THD+N, and the even and odd parts. |
| Distortion | a `tran` sweeping `amplitude` or `frequency`, or one with the generator's sweep | THD and its even and odd parts against what was swept. |
| Spectrogram | a `tran`, or a `render` | The output's level over time and frequency. |

Above the views is the **generator**: a preset, the waveform, its level with the unit, the waveform's own settings, and how long to run for. Under them a small display shows what the settings make, with its peak and its root mean square; both come from the backend (`POST /api/sim/signal`), which makes them as a run would. Settings that make nothing say why in place of the display's reading. **Run** puts the signal through the circuit as a `tran` named `generator`, which is then drawn like any run. The panel is as it was left when the pane comes back. To keep a setting with the project, `daudio sim set` it: the panel writes nothing into a project.

Under the generator is the **sounds** panel, the library ([sounds.md](sounds.md)): a search, an instrument to keep to, the sound chosen with its picture, its levels and its licence, and the level and the source its record gives, which can be set another way for a run without changing the record. **Run** plays it through the circuit as a `tran`, **Render** as a `render`. A WAV or FLAC file dropped on the panel is added to the library once what it is and its licence have been said. The picture and the levels are the backend's (`GET /api/sounds/picture`).

Under that, once a render has run, is the **sound** panel: see [Playing sound](#playing-sound).

A pane tall enough shows them under one another; a shorter one has a tab for each. A run of another kind than the last takes the pane to its own view. **against** lays an earlier run of the same kind under the newest, dashed: run, change the circuit, run again, and both are there. A view of a run made before the circuit last changed says it is stale.

The wheel zooms about the pointer, a drag moves, a double click shows everything again; the pointer is a cursor with a readout under the plot. Choosing another window, unit or block size, zooming, and reading at the cursor run nothing again: the pane works those out itself from the run's samples, with the DSP crate built to WebAssembly ([dsp.md](dsp.md)), the same code that made the report's own numbers.

Signal measurements (level, harmonics, the band of a response, resampling, reading WAV; all of them in [dsp.md](dsp.md)) are in `crates/dsp`, which the analysis pane will use as WebAssembly for the same numbers.

## At another temperature

`daudio sim run NAME --temp DEGREES` (`sim_run` with `temperature`) runs an analysis at that temperature in place of its own; an analysis's settings may say one (`"temperature": 60`). `--temp` given more than once runs it at each in turn, so `--temp 0 --temp 50` is a cold and a hot corner, each answer under its temperature, and with `--csv` each one's tables under its temperature's name.

The deck then says `.options temp=`, and ngspice puts every device there by its own model's figures:

- **What moves:** each diode, transistor, JFET and MOSFET, in a subcircuit too: a junction's drop (about 2 mV a degree), its leakage, its gain where the model says how that moves (`XTB`), its resistances where it says (`TRS1` and the like). The figures are the model's own; a generic model that states none of them moves only as the device equations do.
- **What does not:** resistors, capacitors, inductors, transformers and potentiometers are what they are at 27 degrees, since no part's record says how they move. A tube's model does not change with temperature, nor does the input stage of the op-amp model that comes with the app, which is written as an expression.
- **One temperature for everything.** What a part warms itself by is not in it: a power transistor on a small heat sink is hotter than the box, and `daudio heat` says by how much; run the analysis at that temperature to see the circuit there, which puts every other part there too.
- **Live play is always at 27 degrees** (`docs/live.md`), and the answer of a run at another temperature says so.

A run at 27 degrees says nothing of temperature in its deck and is the run it always was, kept under the same name. The answer of any other says in a note what was and was not moved.
