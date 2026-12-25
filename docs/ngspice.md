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

**Progress is read from the raw file.** ngspice writes results as it computes them, so the newest time (or frequency) in the file against the analysis's end says how far the run is.

**Its exit status does not say whether a run worked.** A floating node or an ignored line still exits 0, and after a singular matrix ngspice may go on and print numbers. A run is good when the raw file has points and what ngspice printed has none of its complaints. A complaint is said about the circuit's own parts through the netlist's map: a singular matrix names the net and the components on it, a model that is not there names the component, a transient run that stops names the net or part it stopped at.

**A run that does not converge is tried again** with help, in this order, and its results say which was needed: stepping the supplies up (`gminsteps=0 srcsteps=200 itl1=500`), gmin stepping (`gminsteps=200 itl1=500 itl2=500`), and for a transient run a longest step an eighth of the step asked for. Help is not tried for what it cannot cure, such as a floating net or a missing model.

**Results are kept** in the projects repository's `.cache/sim/`, one directory for each run, named by the hash of the netlist, the analysis and ngspice's version. The same run asked for again is read, not run. Runs that failed are not kept. The directory can be deleted at any time.

**The version is checked** when the first run is made. An ngspice other than 47 runs, and every result carries a note that it may differ.

## Measuring it

`tools/ngspice-bench.py` runs the reference circuits in `fixtures/spice/`: operating point, AC sweep, and a transient run of audio at 48 kHz times an oversampling factor, and prints a table.

```sh
tools/ngspice-bench.py
tools/ngspice-bench.py --library /opt/homebrew/lib/libngspice.dylib   # the shared library as well
```
