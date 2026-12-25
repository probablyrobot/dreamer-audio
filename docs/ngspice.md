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

As a subprocess in batch mode (`ngspice -b deck.cir`), one process per run. Measured against the shared library on the reference circuits, the subprocess costs about 40 ms to start and is otherwise as fast; a run is cancelled by ending the process; and several runs use several cores.

Its exit status does not say whether a run worked. A floating node or an ignored line still exits 0. A run is good when the vectors asked for are in its output and its messages hold none of ngspice's failure texts ("singular matrix", "timestep too small", "stepping failed", "Error on line").

## Measuring it

`tools/ngspice-bench.py` runs the reference circuits in `fixtures/spice/`: operating point, AC sweep, and a transient run of audio at 48 kHz times an oversampling factor, and prints a table.

```sh
tools/ngspice-bench.py
tools/ngspice-bench.py --library /opt/homebrew/lib/libngspice.dylib   # the shared library as well
```
