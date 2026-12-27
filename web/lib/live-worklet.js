// Plays a signal through a circuit's live model, block by block, on the
// audio thread: the live engine as a WebAssembly module with a few plain
// exports (crates/live-wasm), and nothing else.
//
// It is told, through its port:
//   { module: ArrayBuffer }                     the engine, once
//   { model: Uint8Array, positions: [..] }      a compiled circuit, put in
//                                               the place of the one that
//                                               plays, between two blocks
//   { input: Float32Array, scale }              the source's volts, gone
//                                               round; the volts that are
//                                               full scale going out
//   { set: [[control, position], ..] }          knobs turned
//   { measure: true }                           time a block, before sound
//   { playing }
// and tells, four times a second, how long a block takes:
//   { mean, worst, overruns, clipped, block, position, before, clock,
//     over, solver, most, held }
// in microseconds, or { failed } with what went wrong. `over` is how
// many times a sample the model steps; `solver` the steps the solver
// of the devices' equations took for a step of the model in that
// quarter of a second, `most` the most for one, `held` the steps it
// had no answer for since it started.
//
// Nothing is allocated while it plays: the engine's memory is written
// and read where the engine says.
const MOST = 4096;

// A worklet has no clock of its own in every browser. Where it has only
// the calendar's, whose steps are a millisecond, a block's time is the
// share of blocks a step falls in: right on average, and said as such.
const fine = typeof globalThis.performance?.now === "function";
const clock = fine ? () => globalThis.performance.now() : () => Date.now();

class Live extends AudioWorkletProcessor {
  constructor() {
    super();
    this.engine = null;
    this.memory = null;
    this.into = null;
    this.out = null;
    this.input = null;
    this.scale = 1;
    this.at = 0;
    this.playing = false;
    this.loaded = false;
    this.before = null;
    this.sum = 0;
    this.count = 0;
    this.worst = 0;
    this.overruns = 0;
    this.clipped = 0;
    this.held = 0;
    this.since = 0;
    this.port.onmessage = (event) => {
      try {
        this.set(event.data);
      } catch (error) {
        this.port.postMessage({ failed: String(error?.message ?? error) });
      }
    };
  }

  // The engine's memory moves when it grows: where to write and read is
  // asked again when it has.
  views() {
    if (this.memory === this.engine.memory.buffer) return;
    this.memory = this.engine.memory.buffer;
    this.into = new Float64Array(this.memory, this.engine.live_input(), MOST);
    this.out = new Float64Array(this.memory, this.engine.live_output(), MOST);
  }

  set(asked) {
    if (asked.module) {
      this.engine = new WebAssembly.Instance(new WebAssembly.Module(asked.module), {}).exports;
      this.engine.live_init();
      this.memory = null;
      this.loaded = false;
    }
    if (asked.model) {
      if (!this.engine) throw new Error("the live engine is not loaded");
      const at = this.engine.live_model(asked.model.length);
      new Uint8Array(this.engine.memory.buffer, at, asked.model.length).set(asked.model);
      if (this.engine.live_load() !== 0) throw new Error("the compiled circuit was not taken");
      (asked.positions ?? []).forEach((position, control) => this.engine.live_set_param(control, position));
      // A model put in starts where its knobs stand, at rest.
      this.engine.live_settle();
      this.loaded = true;
    }
    if (asked.input) {
      this.input = asked.input;
      this.scale = asked.scale > 0 ? asked.scale : 1;
      this.at = 0;
    }
    if (asked.set && this.loaded) {
      for (const [control, position] of asked.set) this.engine.live_set_param(control, position);
    }
    if (asked.measure && this.loaded && this.input && !this.playing) this.measure();
    if (asked.playing !== undefined) {
      if (asked.playing && !this.playing) {
        this.sum = 0;
        this.count = 0;
        this.worst = 0;
        this.overruns = 0;
        this.clipped = 0;
        this.held = 0;
        // What the solver did before this is not of what is heard.
        if (this.loaded) this.engine.live_solved();
      }
      this.playing = asked.playing;
      this.since = 0;
    }
  }

  // Blocks of the source through the model, one after another for
  // thirty milliseconds, and how long each took. Then as if never run.
  measure() {
    this.views();
    let blocks = 0;
    let at = 0;
    const began = clock();
    let now = began;
    while (now - began < 30 && blocks < 200000) {
      for (let n = 0; n < 16; n += 1) {
        for (let i = 0; i < 128; i += 1) {
          this.into[i] = this.input[at];
          at = at + 1 === this.input.length ? 0 : at + 1;
        }
        this.engine.live_process(128);
        blocks += 1;
      }
      now = clock();
    }
    this.before = ((now - began) * 1000) / blocks;
    this.engine.live_settle();
    this.engine.live_solved();
    // Said at once: a page that may not make sound yet has this much.
    this.port.postMessage({ before: this.before, clock: fine ? "fine" : "milliseconds" });
  }

  process(_, outputs) {
    const channels = outputs[0];
    const left = channels[0];
    if (!this.playing || !this.loaded || !this.input || !left) return true;
    const frames = Math.min(left.length, MOST);
    const began = clock();
    this.views();
    const { into, out, input } = this;
    let at = this.at;
    for (let i = 0; i < frames; i += 1) {
      into[i] = input[at];
      at = at + 1 === input.length ? 0 : at + 1;
    }
    this.at = at;
    this.engine.live_process(frames);
    const gain = 1 / this.scale;
    for (let i = 0; i < frames; i += 1) {
      let sample = out[i] * gain;
      if (!(sample <= 1)) {
        sample = sample > 1 ? 1 : 0;
        this.clipped += 1;
      } else if (sample < -1) {
        sample = -1;
        this.clipped += 1;
      }
      left[i] = sample;
    }
    for (let channel = 1; channel < channels.length; channel += 1) channels[channel].set(left);
    const took = (clock() - began) * 1000;
    this.sum += took;
    this.count += 1;
    if (took > this.worst) this.worst = took;
    if (took > (frames / sampleRate) * 1e6) this.overruns += 1;
    this.since += frames;
    if (this.since >= sampleRate / 4) {
      const solved = new Float64Array(this.engine.memory.buffer, this.engine.live_solved(), 4);
      this.held += solved[3];
      this.port.postMessage({
        over: this.engine.live_over(),
        solver: solved[0] > 0 ? solved[1] / solved[0] : null,
        most: solved[2],
        held: this.held,
        mean: this.sum / this.count,
        worst: this.worst,
        overruns: this.overruns,
        clipped: this.clipped,
        block: frames,
        position: this.at / sampleRate,
        before: this.before,
        clock: fine ? "fine" : "milliseconds",
      });
      this.since = 0;
      // With a clock of milliseconds the mean is of all the blocks since
      // it started: a quarter of a second of them says nothing.
      if (fine) {
        this.sum = 0;
        this.count = 0;
      }
      this.worst = 0;
    }
    return true;
  }
}

registerProcessor("daudio-live", Live);
