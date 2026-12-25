# Analyses

What a designer asks of a circuit, as `daudio sim run NAME` and the tool `sim_run`. Each answers with a few lines to read and tables of the numbers behind them. The code is `crates/server/src/sim/analyses.rs`; the settings' types are `crates/core/src/analysis.rs`.

## The kinds

| Kind | What it gives | Its settings, and what they are if not said |
| --- | --- | --- |
| `op` | The operating point: the voltage of every net, the current each supply gives, the current through and the dissipation of every part. Warnings for what at rest is likely a mistake: a transistor saturated (under 0.2 V from collector to emitter with its base driven) or cut off (under 1 µA), an op-amp whose output is at a rail (its inputs more than 20 mV apart). | |
| `ac` | Gain and phase from `reference` to `output` over frequency, the band within 3 dB of the largest gain, and the impedance the circuit shows its source and its load. | `start` 10 Hz, `stop` 100 kHz, `points` 20 in a decade, `reference` the input port's net |
| `tran` | What `output` does over time with `signal` at the input. For a sine: the gain and the distortion, harmonic by harmonic. For two tones: what they make together. For a step: where it goes and how fast. For a burst: how long the circuit takes to come back. For a clip: levels. | `signal` a sine of 1 kHz and 100 mV, `time` 20 ms (three times a burst; the length of a clip), `rate` 96 kHz |
| `dc` | `output` as the direct voltage of `source`, an input or a supply port, is swept. | `source` the first input; `start` and `stop` −1 V and 1 V for an input, 0 and its voltage for a supply; `points` 101 |
| `transfer` | `output` against the input over one cycle of a sine: the slope where the input crosses nothing, and how far the output follows it in a straight line. It finds where a stage clips behind capacitors, which a `dc` sweep cannot. | `signal` a sine of 1 kHz and 1 V |
| `noise` | The noise at `output` over a band, the same referred to the input, and its density. | `start` 20 Hz, `stop` 20 kHz, `points` 20 in a decade |
| `render` | A clip of sound through the circuit, written as sound: what `output` gives with the clip as the source's voltage, as a WAV at `rate`, beside the clip as it went in at the same rate. Levels of both, and an envelope (the largest of each hundredth of a second). See [Rendering sound](#rendering-sound). | `signal` must be a clip; `time` the clip's length; `rate` 48 kHz; `oversample` 4; `output_full_scale` the clip's |

Every kind also takes:

- `input`: the input port that is driven; the first if not said. Other inputs are held at nothing.
- `output`: an output port, a probe or a net; the first output port if not said.
- `controls`: potentiometers and switches held somewhere else than the circuit has them, for this analysis only: `{"RV1": 0.8, "SW1": "on"}`.
- `sweep`: the same analysis at several settings of one control: `{"control": "RV1", "steps": 5}`, `{"control": "RV1", "values": [0, 0.3, 1]}`, or `{"control": "SW1"}` for every position. The answer has a line and a set of tables for each setting. A `tran` with a sine can also sweep the signal itself, `{"control": "amplitude", "values": ["10m", "100m", "1"]}` or `{"control": "frequency", "values": ["100", "1k", "10k"]}`: that gives distortion against level or against frequency, as one more table, `distortion` (the input, the frequency, the output, THD and its even and odd parts in percent, the second and the third harmonic in dB). `amplitude` and `frequency` are therefore not names for a control of the circuit to be swept by.
- `driver` and `load`: what is on the other side of the input and of the output for this analysis, in place of what the circuit's ports say. A source is `{"kind": "pickup", "resistance": "8k", "inductance": "3", "capacitance": "500p"}` (the coil's resistance and inductance in series, the cable's capacitance across), `"line"` with its output `resistance`, or `"ideal"`. A load is `"resistive"` with a `resistance` and any `capacitance` beside it, or `"speaker"` with its nominal `resistance`.
- `volume`: a guitar's volume control between the pickup and the cable, `{"pot": "500k", "at": 0.5}`. `at` is the part of the resistance under the wiper, from 0 to 1: not the knob's angle, since an audio taper at half way is near 0.1.
- `reltol`: the simulator's relative tolerance. Its usual 0.001 is too coarse for distortion far below a percent; give 1e-5 or less.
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

## Rendering sound

```sh
daudio audio add guitar
daudio sim run --settings '{"name": "riff", "kind": "render",
  "signal": {"kind": "clip", "file": "guitar.wav"},
  "driver": {"kind": "pickup", "resistance": "8k", "inductance": "3", "capacitance": "500p"},
  "volume": {"pot": "500k", "at": 1}}'
```

- **Clips** are WAV files in the project's `audio/`: uncompressed, any rate, channels mixed to one. `daudio audio` lists them, and `daudio audio add` brings in a file or one of the three that come with the app. Those three (`guitar`, `bass`, `music`) are synthesized by `crates/server/src/audio.rs`, the same every time: they are not recordings, and stand in until the user has their own.
- **Calibration.** A clip is the voltage of the source before its own impedance: what a pickup's coil makes, or a line output unloaded. A full-scale sample stands for `signal.full_scale`, 1 V if not said. What is written is the output's voltage over `output_full_scale`, the same as the clip's if not said; a power amplifier's output passes that, the answer says so, and a larger `output_full_scale` writes it lower. The files are 32-bit floating point, so nothing is lost by passing full scale but a player will clip it.
- **The source and the load** are the ports' own unless `driver`, `volume` and `load` say others. A pickup's inductance with the cable's capacitance and the circuit's input impedance makes the resonance a guitar has; into a low input impedance the treble goes, as it does on the bench.
- **Oversampling.** The circuit is simulated at `oversample` times `rate` (1, 2, 4 or 8; 4 if not said), the source moving in a straight line between its points, and the result is filtered and brought down to `rate`. What clipping makes above half of `rate` is then taken off and not folded back under it.
- **A cabinet** (`cabinet`, a WAV in `audio/`) is an impulse response the sound is convolved with after the run. It is outside the simulation: the circuit is not loaded by it, and the answer says so. The sound without it is written too.
- **Where the sound goes.** Into the cache (`.cache/sim/audio/` of the projects repository), under the hash of the netlist and the settings that made it, so the same render is not made twice. The answer gives the files' paths.
- **How long.** A run gives at most 4 million points: 20 s of sound at 48 kHz and 4 times. A pedal renders a second of sound in a few seconds; a tube amplifier takes many times longer. `limit` is how long a run may take. The backend says how far a run is (`run.progress`), and `daudio sim cancel` stops it.

A sine rendered this way and measured with `daudio-dsp` gives the THD the `tran` analysis gives for the same sine, which a test holds.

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
- **Transient results are resampled** to even steps of `1/rate` by a cubic through the four nearest points; the simulator is held to steps no longer than that.
- **Distortion** is measured over whole cycles in the second half of the run, so that what the start stirred up has settled. Lengthen `time` if the circuit settles slowly.
- **A transfer curve** is the sixth cycle of the sine, a thousand points. If the output leads or lags the input the curve is a loop, and the answer says so instead of reading a slope from it.
- **Noise** includes the source's own resistance, as it does on the bench.

## In the analysis pane

The analysis pane draws what the selected project's runs found. The backend keeps the last sixteen reports of each project, in memory only, and the pane shows for each view the newest run that has what the view draws:

| View | From | What it shows |
| --- | --- | --- |
| Scope | a `tran` | The input, the output and the probes over time; every setting of a sweep. |
| Response | an `ac` | Gain, and under it the phase as one line. The −3 dB points, and at the cursor the gain, the phase and the group delay. |
| Spectrum | a `tran` | The output's spectrum through the window chosen, in dBV or dBu. For a sine, its harmonics are marked, with THD, THD+N, and the even and odd parts. |
| Distortion | a `tran` sweeping `amplitude` or `frequency` | THD and its even and odd parts against what was swept. |
| Spectrogram | a `tran` | The output's level over time and frequency. |

A pane tall enough shows them under one another; a shorter one has a tab for each. A run of another kind than the last takes the pane to its own view. **against** lays an earlier run of the same kind under the newest, dashed: run, change the circuit, run again, and both are there. A view of a run made before the circuit last changed says it is stale.

The wheel zooms about the pointer, a drag moves, a double click shows everything again; the pointer is a cursor with a readout under the plot. Choosing another window, unit or block size, zooming, and reading at the cursor run nothing again: the pane works those out itself from the run's samples, with the DSP crate built to WebAssembly ([dsp.md](dsp.md)), the same code that made the report's own numbers.

Signal measurements (level, harmonics, the band of a response, resampling, reading WAV; all of them in [dsp.md](dsp.md)) are in `crates/dsp`, which the analysis pane will use as WebAssembly for the same numbers.
