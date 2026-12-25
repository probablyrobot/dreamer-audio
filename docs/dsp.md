# Signal analysis

Every number the workbench reports about a signal is worked out in one crate, `crates/dsp` (`daudio-dsp`). The backend calls it natively; the analysis pane runs the same code as WebAssembly: `crates/dsp-wasm` gives the pages what they need of it, and `tools/build-web.sh` builds that into `web/pkg/`. It has no threads, files or clocks, depends on nothing, and takes samples as `f64` (sound read from a file is `f32`).

| Module | What it gives |
| --- | --- |
| `fft` | The Fourier transform of a power of two of points, and back. Windows: none, Hann, Hamming, Blackman-Harris (four terms), flat top. `spectrum`: the amplitude and phase at each bin, with the window's gain taken out, so a tone on a bin reads its amplitude through any window. `averaged`: the power average over blocks half over each other, which brings noise to its true level. From a spectrum: its peak (between bins too), the root mean square in a band, noise in a root hertz. |
| `tone` | One frequency in a signal, exactly, when the block holds whole cycles of it (`whole_cycles`, `whole_cycles_of`). Harmonics by order, their level against the fundamental, the even ones and the odd ones apart, THD. `thd_and_noise`: everything that is not the tone or the mean. `two_tone`: what two tones made together, by order, as SMPTE measures it (sidebands on the high tone), as CCIF does (the difference tone), and the third-order products beside the tones. |
| `level` | Highest, lowest, mean, root mean square with and without the mean; peak, crest factor, headroom to a clipping level in decibels, power into a load; how much of a signal sits flat at its limits. |
| `response` | From gain over frequency: the band within so many decibels of the peak, with its corners, and the value at a frequency. From phase: the whole turns put back, and group delay. `of_signal`: gain and phase at chosen frequencies from what went in and what came out, for a sweep or noise. |
| `spectrogram` | Spectra of one block after another. |
| `resample` | Samples at uneven times as even ones (what a simulation gives); and one sampling rate as another, with what the new rate cannot hold taken out, 100 dB down. |
| `signal` | Signals of known content: a sine, a sweep with an equal time in each octave, noise that is the same every time. |
| `wav` | Reading uncompressed WAV of 8 to 32 bits and 32 or 64-bit floating point; writing 16 or 24 bits or 32-bit floating point. |

## What the numbers mean

- An **amplitude** is a peak: a sine of 1 V peak reads 1. A root mean square is said to be one.
- A **phase** is that of a cosine, in radians.
- **THD** is the harmonics together against the fundamental. **THD+N** is everything else in the signal against the fundamental, both as root mean squares.
- **Headroom** is how far the signal's peak is under the most it can swing, in decibels: negative when it is over.
- A window widens every tone and all noise by its noise bandwidth; `rms_between` and `density` take that out, so they are right for both.
- `of_signal` reads each frequency over a band (a twelfth of an octave is usual). A sweep holds more of the lower half of any band than of the upper, so where a response falls 6 dB an octave it reads 0.03 dB high. Its gain is power out over power in: noise the circuit adds reads as gain.
- `response::between` is what lies between two marks set on a curve: how far apart they are, how much the curve changed, the octaves between two frequencies, and one over the distance, which for two marks in time is the frequency of what repeats once between them.

## Tests

Each measure is tested on a signal made to hold a known amount of what it measures: a tone with harmonics of stated levels, noise of a stated root mean square, two tones with stated products, a sweep through a filter whose response is known in closed form. The tolerances are written beside their reasons.

The same tests run as WebAssembly:

```sh
cargo test -p daudio-dsp                                   # natively
cargo test -p daudio-dsp --target wasm32-unknown-unknown   # as WebAssembly, in Node
```

The second is Rust's own test harness built for the target and run by `crates/dsp/wasm-test.mjs`, which `.cargo/config.toml` names as the target's runner. That target has nothing to print with, so the run says only that every test passed, or that one did not; run natively to read which. The runner also refuses a program that imports anything, since a page will give it nothing.
