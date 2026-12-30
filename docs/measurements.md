# Measurements

Numbers about a circuit for an agent to reason from, kept so that "what did this change do" has an answer.

```sh
daudio measure                         # every quantity, under the usual conditions
daudio measure run gain thd clipping   # these
daudio measure run thd --power 1W      # the sine at the level that gives 1 W into the load
daudio measure run gain --control RV1=0.2
daudio measure history gain            # what was kept, the oldest first
daudio measure compare HEAD now        # the circuit as it is committed against as it is
daudio measure compare '#1' '#4'       # two entries of the history
daudio measure compare --against RV1=0.8 --only gain --only thd
daudio measure target gain gain --is 20dB --within 1dB
daudio measure target "clean at 1 W" thd --under 0.1% --power 1W
daudio measure check                   # each target: pass, FAIL, or not measured
```

A measurement is read out of an analysis's report ([analyses.md](analyses.md)): nothing here runs ngspice itself or works a number out of a signal. `crates/server/src/measure.rs` turns the conditions into the analyses that give the quantities asked for, and only those; `crates/core/src/measure.rs` has the types.

## What is measured

| Quantity | Unit | From | What it is |
| --- | --- | --- | --- |
| `gain` | dB | `ac`, 1 Hz to 1 MHz | The gain from the input to the output at `frequency`. |
| `low_corner`, `high_corner` | Hz | the same | Where the response is 3 dB under its largest, on each side. |
| `bandwidth` | Hz | the same | From one corner to the other. |
| `input_impedance`, `output_impedance` | Ω | the same | What the source sees and what the load sees, at `frequency`. |
| `thd` | % | `tran`, a sine | The harmonics, second to tenth, together against the fundamental, at `frequency` and `level`. |
| `harmonic.2` … `harmonic.5` | dB | the same | Each against the fundamental. |
| `output_level` | V rms | the same | The fundamental at the output. |
| `output_power` | W | the same | That level into the load's resistance. |
| `input_level` | V peak | the same | The source's own voltage the sine was measured at: `level`, or what `power` needed. |
| `clipping` | V peak | `tran`, sines of rising level | The source's voltage at which the distortion reaches `clips_at`. |
| `headroom` | dB | the same | How far `level` is under that. Negative for a circuit that is driven past it, as an overdrive is. |
| `max_output`, `max_power` | V rms, W | the same | The output where it clips, and that into the load. |
| `noise`, `input_noise` | V rms | `noise`, 20 Hz to 20 kHz | At the output, and as a signal at the input. |
| `signal_to_noise` | dB | the sine and the noise | The output at `level` over the noise. |
| `supply_current`, `supply_power` | A, W | `op` | What the supplies give together at rest. |
| `supply.NAME` | A | the same | Each supply's own current. |
| `output_rest` | V | the same | The direct voltage the output rests at. |
| `dissipation.REF` | W | the same | What each part dissipates at rest, where that is a milliwatt or more. |

`daudio measure what` lists them. A quantity that cannot be had is not given a number: it is said, with the reason ("the response is within 3 dB of its largest down to 1 Hz: there is no corner to give", "the distortion stays under 1 % up to 100 V at the source: it does not clip there", "the output has no load with a resistance"). An analysis that fails takes its own quantities with it and no others.

- **A corner** is 3 dB under the largest value of the response, as it is read off a plot. For one pole that is 0.24 % inside the half-power point.
- **Clipping** is where the distortion goes over `clips_at` and stays over. It is found in two passes: a millivolt to a hundred volts at the source, four levels to a decade, then seven levels between the last that is under the mark and the next, and a straight line between the last two. A hundred volts is a limit of ours and is said where nothing clips under it; a run that fails above ten volts leaves what was found below. A circuit that is over the mark lower down and comes back under it (one that distorts a middling signal where its halves cross) is given where it goes over for good, with a note of the level it was also over at. A circuit already past `clips_at` at a millivolt and at every level above is given that millivolt, with a note that it clips at or under it.
- **A sine** is run at 96 kHz, or at forty times its frequency where that is more, so that the distortion of a 10 kHz tone has its harmonics in it.
- **`power`** in place of `level` measures the sine at an output power: the level is found from what the last try gave, up to three times, until the output is within half a percent. A circuit that does not give that power is not measured at another level: the answer says what it gives. The search stops at 100 V at the source.

## Conditions

What a set of measurements is made under. Whatever is not said is the usual.

| | Usual | |
| --- | --- | --- |
| `frequency` | 1 kHz | Where the gain and the impedances are read, and the sine's own. |
| `level` | the input's own, or 100 mV | The source's own peak voltage for the sine. With none given it is the `level` the circuit's input port states, the largest its source gives; where the port states none it is 100 mV, which is ours and about what a guitar's pickup gives. The answer says which of the two it was. |
| `power` | | In place of `level`: the output power into the load. |
| `clips_at` | 1 % | The distortion that counts as clipping, from 0.01 % to 30 %. |
| `input`, `output` | the first ports | As an analysis has them. |
| `driver`, `load` | the ports' own | As an analysis has them. |
| `controls` | as the circuit has them | Potentiometers and switches held somewhere else: `{"RV1": 0.5, "SW1": "bright"}`. |

The same conditions are the same however they are written (`"1kHz"` or `1000`, said or left at the usual): `Conditions::key` writes them the one way they are kept by. A `level` that is given is the exception: it is kept even at 100 mV, since with none given the sine is the circuit's to say.

## The history

With the backend running, what is measured is kept in `bench.sqlite` (tables `measured` and `measurement`, migration 0006), which only the backend writes. Without it the command measures all the same and says that nothing was kept.

An entry is a circuit under some conditions:

- **The circuit** is the hash of its netlist, the name its runs are kept under (`daudio sim netlist --hash`). Moving a part on the drawing changes nothing; changing a value does.
- **The commit** is where the projects repository stood, and whether the circuit's file was other than that commit has it (`changed since`). An entry made on a circuit not yet committed takes the commit that has it, the next time that circuit is measured after it is committed, and then stays as it is.
- **Its place** (`#3`) is the order entries were first kept in, within the project. The day is the day it was first kept.

The same circuit under the same conditions is one entry, however often it is measured: more quantities fill it in, and a number that is already there as it is is not written again. Measuring what was measured leaves the database byte for byte as it was. There are no times of day and no counters, so the dump stays quiet. The history goes with a project when it is renamed or moved.

`daudio measure history` reads it without the backend.

## Comparing

`daudio measure compare A B` lays two measurements side by side, with how the second differs from the first: in decibels for a level, in times for a distortion, as a part for anything else. Each side is

- `now`: the circuit as it is;
- `#3`: an entry of the history, as it was kept;
- a commit of the projects repository (`HEAD`, `HEAD~1`, a hash, a branch): the circuit as that commit has it, read with `git show` and measured. It is the entry there already is for it, if it was measured before.

`daudio measure compare --against RV1=0.8` compares the circuit now under the conditions given and under those with a control held somewhere else: two settings of a control as a table.

## Targets

What a project wants of its circuit, in `targets.json` beside the circuit, which only `measure::write_targets` writes:

```json
{
  "version": 1,
  "targets": [
    { "name": "gain", "measure": "gain", "is": "20dB", "within": "1dB" },
    { "name": "clean at 1 W", "measure": "thd", "under": "0.1%", "conditions": { "power": "1W" } },
    { "name": "cool", "measure": "dissipation.Q5", "under": "500mW" }
  ]
}
```

A target has a name, the quantity, and what it should be: `is` with `within` (in the quantity's unit, or a part of `is`, `5%`), or `under`, or `over`, or both of those. Its `conditions` are the usual unless said.

`daudio measure check` measures what the targets ask for, each set of conditions once, and says of each target `pass`, `FAIL` with the value, or `not measured` with the reason. It ends in failure when one fails. What it measured is kept like any other measurement.

## For the agent

Each command is a tool of the same name: `measure`, `measure_history`, `measure_compare`, `measure_targets`, `measure_target_set`, `measure_target_remove`, `measure_check`.
