# ngspice

dreamer-audio simulates with [ngspice](https://ngspice.sourceforge.io/). It is developed and measured against **ngspice 47**.

## Installing it

**macOS**

```sh
brew install ngspice
ngspice --version    # ngspice-47
```

Homebrew's `ngspice` formula also installs the shared library (`libngspice`), which dreamer-audio does not use.

**Linux**

Your distribution's package may be older than 47; check with `ngspice --version` after installing it (`apt install ngspice`, `pacman -S ngspice`, `dnf install ngspice`). To build 47 from the release tarball:

```sh
curl -LO https://downloads.sourceforge.net/project/ngspice/ng-spice-rework/47/ngspice-47.tar.gz
tar xf ngspice-47.tar.gz && cd ngspice-47
./configure --disable-debug --enable-xspice --enable-cider --enable-osdi --with-readline=no
make -j"$(nproc)" && sudo make install
```

The Linux steps are written from ngspice's own instructions and have not been run for this project yet.

## How it is driven

As a subprocess in batch mode, one process per run: `ngspice -n -b -r out.raw deck.cir` (`crates/server/src/sim/`). Measured against the shared library on the reference circuits, the subprocess costs about 40 ms to start and is otherwise as fast; a run is cancelled by ending the process; and several runs use several cores.

**A run is a job.** It waits in a queue until a processor is free, runs, and ends with results or a reason. The backend says `run.started`, `run.progress` and `run.finished` over the WebSocket. A job can be cancelled while it waits or runs, and is stopped when it reaches its time limit.

**It runs in a directory of its own**, which is also its home, with nothing of the environment but the path, and `-n`: nobody's `.spiceinit` is read.

**A deck with a model written for PSpice is read as PSpice.** ngspice takes its PSpice behaviour (`ngbehavior=psa`) only from a `.spiceinit` it reads before the deck, not from the deck. So a run whose netlist has such a model (`docs/models.md`, the check) is started without `-n`, with a `.spiceinit` of one line that the runner writes into that run's own directory: the only one there is to read, since that directory is the run's home. Any other run removes the file and is started with `-n` as before. ngspice 47 reads `VALUE =`, `TABLE`, `LIMIT()` and `POLY()` as it is; `IF()` and `STP()` it takes only that way. The whole deck is then read so, and a test holds our own decks to the same answers either way: the reference circuits of transistors and op-amps to the last digit, the tube amplifier to a part in a thousand million, since ngspice then works out the tubes' expressions in another order (`a_model_written_for_pspice_is_found_to_be_one_and_run_as_one`).

**Progress is read from the raw file.** ngspice writes results as it computes them, so the newest time (or frequency) in the file against the analysis's end says how far the run is.

**Its exit status does not say whether a run worked.** A floating node or an ignored line still exits 0, and after a singular matrix ngspice may go on and print numbers. A run is good when the raw file has points and what ngspice printed has none of its complaints. A singular matrix it got over is not one: it meets it at its first guess, every voltage zero, where a net's only way onward conducts nothing yet, and a gmin or source stepping that it says it completed ends with the circuit as it is, solved; the run then carries a note. One that only its transient start got past is a net no direct current reaches, and stays a complaint. A complaint is said about the circuit's own parts through the netlist's map: a singular matrix names the net and the components on it, a model that is not there names the component, a transient run that stops names the net or part it stopped at.

**A run that does not converge is tried again** with help, in this order, and its results say which was needed: stepping the supplies up (`gminsteps=0 srcsteps=200 itl1=500`), gmin stepping (`gminsteps=200 itl1=500 itl2=500`), and for a transient run a longest step an eighth of the step asked for. Help is not tried for what it cannot cure, such as a floating net or a missing model.

**Results are kept** in the projects repository's `.cache/sim/`, one directory for each run, named by the hash of the netlist, the analysis and ngspice's version. The same run asked for again is read, not run. Runs that failed are not kept. The directory can be deleted at any time. It is held to 1 GiB (`KEPT_BYTES` in `sim/runner.rs`, a figure of ours): when a run is kept and when a backend starts, the results read longest ago go until what is left fits, never the newest, and so does the directory of a run that was never finished and is a day old. Rendered sound (`audio/`) is not counted and not removed. A run that cannot be kept, the disk being full, is still given as the run it was.

**The version is checked** when the first run is made. An ngspice other than 47 runs, and every result carries a note that it may differ.

## Checked against known answers

`crates/server/tests/known_answers.rs` holds what the workbench reports to answers worked out without a simulator, each with its tolerance and the reason for it written beside it. The answer is computed in the test from the circuit's values, by the formula a designer would use, so what is under test is the netlist, ngspice, the reading of its results and the analysis that reports them.

| Circuit | Held to | Within |
| --- | --- | --- |
| RC low-pass and high-pass | the divider they are, at every frequency; the corner; the impedances | 0.01 dB, 0.1°; 0.02 dB at the corner; 0.1 % |
| Loaded voltage divider | voltage, supply current, dissipation | one part in a million |
| Inverting and non-inverting op-amp stage | −Rf/Rin and 1 + Rf/Rg; the band's end at the gain-bandwidth over the gain | 0.01 dB, 0.1°; 0.5 dB at the corner |
| Common-emitter stage | bias from the divider with 0.65 V and the model's current gain; gain of Rc over Re and 26 mV/Ic | 3 % (the 0.65 V); 0.2 dB |
| Diode clipper | the diode equation solved at the top of the wave | 0.5 % |
| Tone stack | its node equations solved at every frequency | 0.01 dB, 0.1° |
| Cathode-biased triode | Koren's equation on the load line | 0.5 % |
| Overdrive (`fixtures/circuits/overdrive.json`) | the published gain of the clipping amplifier, 21.5 dB to 41.4 dB, and its corners at 720 Hz and 5.7 kHz (R.G. Keen, geofex.com; ElectroSmash), with the diodes at rest and the op-amp's own gain | 0.3 dB across the audio band |
| Tube amplifier | the 50 W its kind is rated for | not met: held between 50 W and 100 W. It gives about 90 W; see `docs/models.md` on the pentodes |
| Power amplifier | nothing is published of it: its own design's gain of 23, flat over the audio band, output at rest | 0.5 dB; 20 mV |

They need ngspice. CI builds the pinned one (`tools/build-ngspice.sh`, which checks the source against a hash) in a job of its own and runs every test that makes a simulation there with `DAUDIO_SIM_TESTS=required`. The main job has no ngspice and skips them with a note.

## Measuring it

`tools/ngspice-bench.py` runs the reference circuits in `fixtures/spice/`: operating point, AC sweep, and a transient run of audio at 48 kHz times an oversampling factor, and prints a table.

```sh
tools/ngspice-bench.py
tools/ngspice-bench.py --library /opt/homebrew/lib/libngspice.dylib   # the shared library as well
```
