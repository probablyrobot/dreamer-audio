# Signal analysis

Every number the workbench reports about a signal is worked out in one crate, `crates/dsp` (`daudio-dsp`). The backend calls it natively; the analysis pane runs the same code as WebAssembly: `crates/dsp-wasm` gives the pages what they need of it, and `tools/build-web.sh` builds that into `web/pkg/`. It has no threads, files or clocks, depends on nothing, and takes samples as `f64` (sound read from a file is `f32`).

| Module | What it gives |
| --- | --- |
| `delay` | The probe a round trip is timed with, and where in what was heard it lies: to the sample, with how far that delay stands above the others and how much of what was heard there is the probe's. A burst of something else, and a probe fainter than what it came back in, are not taken for it. |
| `fft` | The Fourier transform of a power of two of points, and back. Windows: none, Hann, Hamming, Blackman-Harris (four terms), flat top. `spectrum`: the amplitude and phase at each bin, with the window's gain taken out, so a tone on a bin reads its amplitude through any window. `averaged`: the power average over blocks half over each other, which brings noise to its true level. From a spectrum: its peak (between bins too), the root mean square in a band, noise in a root hertz. |
| `tone` | One frequency in a signal, exactly, when the block holds whole cycles of it (`whole_cycles`, `whole_cycles_of`). `fitted`: the mean and several frequencies found together by least squares, exact whatever stretch of them the block is. Harmonics by order, fitted together so that a cycle that is no whole number of samples (440 Hz at 96 kHz) leaves nothing of the fundamental among them, their level against the fundamental, the even ones and the odd ones apart, THD. `thd_and_noise`: everything that is not the tone or the mean. `two_tone`: what two tones made together, by order, as SMPTE measures it (sidebands on the high tone), as CCIF does (the difference tone), and the third-order products beside the tones. `repeats`: how often a signal that nothing drives repeats, from its rises through the middle of its swing, each found between two samples; nothing where it rises fewer than four times or a cycle is more than `REPEATS_WITHIN` (2 %) from the mean, which is ours. |
| `level` | Highest, lowest, mean, root mean square with and without the mean; peak, crest factor, headroom to a clipping level in decibels, power into a load; how much of a signal sits flat at its limits. |
| `response` | From gain over frequency: the band within so many decibels of the peak, with its corners, and the value at a frequency. From phase: the angle at a frequency between two points, the short way round (`angle_at`), so that +179° and -179° have 180° between them and not 0°; the whole turns put back, and group delay. `of_signal`: gain and phase at chosen frequencies from what went in and what came out, for a sweep or noise. `of_sweep`: the gain and each harmonic against frequency from one logarithmic sweep. |
| `spectrogram` | Spectra of one block after another. |
| `resample` | Samples at uneven times as even ones (what a simulation gives); and one sampling rate as another, with what the new rate cannot hold taken out, 100 dB down. |
| `generator` | The signal generator: a waveform at an amplitude, with an offset, a phase and fades. Sine; square with a duty, triangle and sawtooth, made of their harmonics under half the rate so that nothing folds back; white and pink noise from a seed; sines together; a sweep, logarithmic or linear; a burst with shaped edges; an impulse; a step; plucked strings one after another, heard by a pickup at a place along them (Karplus and Strong's string). `crest` is what turns a root mean square into the waveform's peak. |
| `signal` | Signals of known content: a sine, a sweep with an equal time in each octave, noise that is the same every time. |
| `wav` | Reading uncompressed WAV of 8 to 32 bits and 32 or 64-bit floating point; writing 16 or 24 bits or 32-bit floating point. |

## What the numbers mean

- An **amplitude** is a peak: a sine of 1 V peak reads 1. A root mean square is said to be one.
- A **phase** is that of a cosine, in radians.
- **THD** is the harmonics together against the fundamental. **THD+N** is everything else in the signal against the fundamental, both as root mean squares.
- **Headroom** is how far the signal's peak is under the most it can swing, in decibels: negative when it is over.
- A window widens every tone and all noise by its noise bandwidth; `rms_between` and `density` take that out, so they are right for both.
- `of_signal` reads each frequency over a band (a twelfth of an octave is usual). A sweep holds more of the lower half of any band than of the upper, so where a response falls 6 dB an octave it reads 0.03 dB high. Its gain is power out over power in: noise the circuit adds reads as gain.
- `of_sweep` divides what came out by the sweep as it was made and cuts each harmonic's answer out of the result (Farina's method). A harmonic is read against the fundamental that came out at the frequency that made it, and only up to a third of an octave under where the sweep stops. The answers lie closer together as the order rises: one is cut from a quarter of the way back to the next, so a circuit that rings for longer than that blurs them, and a slower sweep sets them further apart. The gain is against what the input saw, which need not be the sweep itself.
- A **generator's amplitude** is the peak of the waveform as it is drawn; for noise it is the root mean square. A square of a finite number of harmonics overshoots its edges by a tenth of its height (Gibbs), and holds a little less power than one with all of them.
- `response::between` is what lies between two marks set on a curve: how far apart they are, how much the curve changed, the octaves between two frequencies, and one over the distance, which for two marks in time is the frequency of what repeats once between them.

## Tests

Each measure is tested on a signal made to hold a known amount of what it measures: a tone with harmonics of stated levels, noise of a stated root mean square, two tones with stated products, a sweep through a filter whose response is known in closed form, a sweep through something that squares and cubes a known part of it. Each of the generator's waveforms is held to its known spectrum or statistics: a square's odd harmonics at 4/(kπ) with nothing at the even ones or folded back, a triangle's and a sawtooth's, pink noise 3 dB an octave under white, the two-tone pairs at their levels, a sweep through a wire giving back a flat response, a string at its note. The tolerances are written beside their reasons.

The same tests run as WebAssembly:

```sh
cargo test -p daudio-dsp                                   # natively
cargo test -p daudio-dsp --target wasm32-unknown-unknown   # as WebAssembly, in Node
```

The second is Rust's own test harness built for the target and run by `crates/dsp/wasm-test.mjs`, which `.cargo/config.toml` names as the target's runner. That target has nothing to print with, so the run says only that every test passed, or that one did not; run natively to read which. The runner also refuses a program that imports anything, since a page will give it nothing.
