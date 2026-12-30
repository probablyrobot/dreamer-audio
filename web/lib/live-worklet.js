// Plays a signal through a circuit's live model, block by block, on the
// audio thread: the live engine as a WebAssembly module with a few plain
// exports (crates/live-wasm), and nothing else.
//
// It is told, through its port:
//   { module: ArrayBuffer }                     the engine, once
//   { model: Uint8Array, positions: [..] }      a compiled circuit, put in
//                                               the place of the one that
//                                               plays, between two blocks
//   { input: Float32Array, scale, into }        the source's volts, gone
//                                               round; the volts that are
//                                               full scale going out, and
//                                               going in
//   { set: [[control, position], ..] }          knobs turned
//   { listen: { fullScale } | null }            the sound input that is
//                                               connected to it goes in, in
//                                               the signal's place; the volts
//                                               its full scale stands for
//   { trip: { of, probe, listen } }             time a round trip: play the
//                                               probe, and keep what comes
//                                               in for so many samples
//   { record: true }                            keep what goes in and comes
//                                               out, for two minutes at most
//   { keep: of }                                stop, and give it back
//   { measure: true }                           time a block, before sound
//   { fed: MessagePort | null }                 the model is made ahead of
//                                               this thread by a worker
//                                               (lib/live-maker.js) and only
//                                               played here; or here again
//   { playing }
// and tells, four times a second, how long a block takes:
//   { mean, worst, overruns, clipped, block, position, before, clock,
//     over, solver, most, held, delay, inPeak, outPeak, inClipped,
//     recorded }
// and, when they are done, { trip: { of, sent, heard } } and
// { kept: { of, frames } }: frames of two numbers, what went in and what
// came out, of full scale.
//
// What goes out goes through the engine's limiter (live_give): there is
// no other way out of here, and nothing that is told turns it off.
// in microseconds, or { failed } with what went wrong. `over` is how
// many times a sample the model steps; `solver` the steps the solver
// of the devices' equations took for a step of the model in that
// quarter of a second, `most` the most for one, `held` the steps it
// had no answer for since it started.
//
// Nothing is allocated while it plays: the engine's memory is written
// and read where the engine says.
//
// It plays the model itself for as long as no block comes late and a
// block took no more than half of what it lasts before sound started.
// Else it asks to be fed ({ feed: true }) and is silent until it is:
// what makes the sound then tells it what is to wait here before it is
// heard, and it says with each block how much it has played.
const MOST = 4096;
// How many samples the line from what makes the sound holds.
const LINE = 1 << 18;
// No side of a round.
const NONE = 2;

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
    this.fullIn = 1;
    this.at = 0;
    this.playing = false;
    this.loaded = false;
    this.before = null;
    this.least = null;
    this.sum = 0;
    this.count = 0;
    this.worst = 0;
    this.overruns = 0;
    this.clipped = 0;
    this.held = 0;
    this.since = 0;
    // A sound input in the signal's place, and what its full scale is.
    this.listen = null;
    this.inClipped = 0;
    // A round trip being timed, and a tape.
    this.trip = null;
    this.tape = null;
    this.taped = 0;
    // Fed by what makes the sound ahead: the way to it, the line it
    // fills and how much of it is to wait, or the round it works out.
    this.fed = null;
    this.waits = false;
    this.line = null;
    this.epoch = 0;
    this.wrote = 0;
    this.read = 0;
    this.depth = 4 * 128;
    this.primed = false;
    this.gaps = 0;
    // A round that is played in the line's place: the engine reads it
    // (`heard_*`, daudio_live::round), and its two sides are in the
    // engine's memory.
    this.round = null;
    this.cannot = false;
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
      this.engine.live_ends(sampleRate);
      this.memory = null;
      this.loaded = false;
    }
    if (asked.fed !== undefined) {
      if (this.fed) this.fed.onmessage = null;
      this.fed = asked.fed;
      this.waits = false;
      this.round = null;
      this.engine?.heard_end();
      this.cannot = false;
      this.gaps = 0;
      if (this.fed) {
        this.line ??= new Float32Array(LINE);
        this.fed.onmessage = (event) => this.take(event.data);
      }
    }
    if (asked.listen !== undefined) {
      this.listen = asked.listen && asked.listen.fullScale > 0 ? { fullScale: asked.listen.fullScale } : null;
    }
    if (asked.trip) {
      this.trip = { of: asked.trip.of, probe: asked.trip.probe, heard: new Float32Array(asked.trip.listen), at: 0 };
    }
    if (asked.record) {
      // Made now, between two blocks, and not while one is played.
      this.tape = new Float32Array(2 * 120 * sampleRate);
      this.taped = 0;
    }
    if (asked.keep !== undefined) {
      const frames = this.tape ? this.tape.slice(0, 2 * this.taped) : new Float32Array(0);
      this.tape = null;
      this.taped = 0;
      this.port.postMessage({ kept: { of: asked.keep, frames } }, [frames.buffer]);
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
      // The volts that are full scale going in, as the backend says.
      this.fullIn = asked.into > 0 ? asked.into : this.scale / 4;
      this.at = 0;
      // A new start: played here again, until that is found too slow.
      this.waits = false;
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
        this.inClipped = 0;
        // What waited for the output while nothing played is not
        // played now.
        this.read = this.wrote;
        this.primed = false;
        // What the solver did before this is not of what is heard, nor
        // what the meters saw.
        if (this.loaded) {
          this.engine.live_solved();
          this.engine.live_ends(sampleRate);
        }
      }
      this.playing = asked.playing;
      this.since = 0;
    }
  }

  // What makes the sound ahead says: the line begins anew, more of it,
  // how much is to wait, a round and its sides, or that nothing is to be
  // played.
  take(said) {
    if (said.anew !== undefined) {
      this.epoch = said.anew;
      // Where in the signal the line's first sample is.
      this.at = said.at ?? 0;
      this.wrote = 0;
      this.read = 0;
      this.primed = false;
      this.round = null;
      this.engine.heard_end();
    }
    if (said.line) {
      const { line } = this;
      let at = this.wrote % LINE;
      for (let i = 0; i < said.line.length; i += 1) {
        line[at] = said.line[i];
        at = at + 1 === LINE ? 0 : at + 1;
      }
      this.wrote += said.line.length;
    }
    if (said.depth !== undefined) this.depth = said.depth;
    if (said.cannot !== undefined) this.cannot = said.cannot;
    if (said.round) {
      this.engine.heard_new(said.round.length);
      this.round = { length: said.round.length, memory: null, sides: [null, null] };
    }
    if (said.copy && this.round) this.engine.heard_copy(said.copy[0], said.copy[1]);
    if (said.samples && this.round) {
      const side = this.side(said.side);
      let at = said.at % this.round.length;
      for (let i = 0; i < said.samples.length; i += 1) {
        side[at] = said.samples[i];
        at = at + 1 === this.round.length ? 0 : at + 1;
      }
      this.engine.heard_ends(said.side, said.end);
    }
    if (said.ask && this.round) this.engine.heard_ask(said.ask.serial, said.ask.side, said.ask.from, said.ask.soft ? 1 : 0);
  }

  // A side of the round, where the engine keeps it: asked again when
  // the engine's memory has moved.
  side(which) {
    const round = this.round;
    if (round.memory !== this.engine.memory.buffer) {
      round.memory = this.engine.memory.buffer;
      round.sides = [0, 1].map((side) => new Float32Array(round.memory, this.engine.heard_side(side), round.length));
    }
    return round.sides[which];
  }

  // The next volts of what was made ahead, where the engine reads what
  // comes out: of the round, or of the line once enough waits in it.
  // Silence where there is too little. Says how many were taken from
  // the line.
  pull(out, frames) {
    const round = this.round;
    if (this.cannot) {
      // Nothing plays: what waits is not played later.
      out.fill(0, 0, frames);
      this.read = this.wrote;
      this.primed = false;
      return 0;
    }
    if (round) {
      // Where the engine reads what comes out is where it writes it.
      this.engine.heard_pull(frames);
      return 0;
    }
    const waiting = this.wrote - this.read;
    if (!this.primed) {
      if (waiting < Math.max(this.depth, frames)) {
        out.fill(0, 0, frames);
        return 0;
      }
      this.primed = true;
    }
    const there = Math.min(waiting, frames);
    let at = this.read % LINE;
    for (let i = 0; i < there; i += 1) {
      out[i] = this.line[at];
      at = at + 1 === LINE ? 0 : at + 1;
    }
    this.read += there;
    if (there < frames) {
      // It ran dry: a gap, and it is let fill again.
      out.fill(0, there, frames);
      this.gaps += 1;
      this.primed = false;
    }
    return there;
  }

  // Asks to be fed, and is silent until it is.
  feed() {
    if (this.waits || this.fed) return;
    this.waits = true;
    this.port.postMessage({ feed: true, before: this.before, least: this.least });
  }

  // Blocks of the source through the model, one after another for
  // thirty milliseconds, and how long each took. Then as if never run.
  measure() {
    this.views();
    let blocks = 0;
    let at = 0;
    const began = clock();
    let now = began;
    let least = Infinity;
    while (now - began < 30 && blocks < 200000) {
      const from = now;
      for (let n = 0; n < 16; n += 1) {
        for (let i = 0; i < 128; i += 1) {
          this.into[i] = this.input[at];
          at = at + 1 === this.input.length ? 0 : at + 1;
        }
        this.engine.live_process(128);
        blocks += 1;
      }
      now = clock();
      // The least sixteen took: on a computer that is busy the mean is
      // of that too. A clock of milliseconds times no sixteen.
      if (fine) least = Math.min(least, ((now - from) * 1000) / 16);
    }
    this.before = ((now - began) * 1000) / blocks;
    this.least = Number.isFinite(least) ? least : this.before;
    this.engine.live_settle();
    this.engine.live_solved();
    // Said at once: a page that may not make sound yet has this much.
    this.port.postMessage({ before: this.before, clock: fine ? "fine" : "milliseconds" });
    // A block that took more than half of what it lasts is not played
    // on this thread: it is made ahead.
    if (this.least > 0.5 * (128 / sampleRate) * 1e6) this.feed();
  }

  process(inputs, outputs) {
    const channels = outputs[0];
    const left = channels[0];
    if (!this.playing || !this.loaded || !this.input || !left) return true;
    // Asked to be fed, and not fed yet: silence.
    if (this.waits && !this.fed) return true;
    const frames = Math.min(left.length, MOST);
    const began = clock();
    this.views();
    const { into, out, input, tape, trip, fed } = this;
    // What goes in: the sound input, or the signal gone round. `came`
    // is the input's own samples, of full scale, where there is one.
    const came = this.listen ? (inputs[0]?.[0] ?? null) : null;
    if (this.listen) {
      for (let i = 0; i < frames; i += 1) into[i] = came ? came[i] : 0;
      if (tape) {
        for (let i = 0; i < frames && this.taped + i < tape.length / 2; i += 1) tape[2 * (this.taped + i)] = into[i];
      }
      this.engine.live_take(frames, this.listen.fullScale);
    } else if (fed) {
      // What is made ahead goes round there. Here it is only known
      // where in the signal what is heard is: that is what went in,
      // for a tape.
      const from = this.round ? this.engine.heard_at() : this.at;
      if (tape) {
        const gain = 1 / this.fullIn;
        for (let i = 0; i < frames && this.taped + i < tape.length / 2; i += 1) tape[2 * (this.taped + i)] = input[(from + i) % input.length] * gain;
      }
    } else {
      let at = this.at;
      for (let i = 0; i < frames; i += 1) {
        into[i] = input[at];
        at = at + 1 === input.length ? 0 : at + 1;
      }
      this.at = at;
      if (tape) {
        // Of a signal gone round, full scale going in is its largest.
        const gain = 1 / this.fullIn;
        for (let i = 0; i < frames && this.taped + i < tape.length / 2; i += 1) tape[2 * (this.taped + i)] = into[i] * gain;
      }
    }
    if (fed) {
      const taken = this.pull(out, frames);
      if (!this.listen) this.at = this.round ? this.engine.heard_at() : (this.at + taken) % input.length;
      fed.postMessage({
        epoch: this.epoch,
        read: this.read,
        gaps: this.gaps,
        on: this.round ? this.engine.heard_on() : NONE,
        at: this.round ? this.engine.heard_at() : 0,
        seen: this.round ? this.engine.heard_seen() : 0,
        ...(this.listen ? { input: Float32Array.from(into.subarray(0, frames)) } : {}),
      });
    } else this.engine.live_process(frames);
    // While a round trip is timed the probe goes out in the circuit's
    // place, and what comes in is kept for it.
    if (trip && trip.at < trip.heard.length) {
      for (let i = 0; i < frames && trip.at < trip.heard.length; i += 1) {
        trip.heard[trip.at] = came ? came[i] : 0;
        out[i] = (trip.at < trip.probe.length ? trip.probe[trip.at] : 0) * this.scale;
        trip.at += 1;
      }
      if (trip.at >= trip.heard.length) {
        this.trip = null;
        this.port.postMessage({ trip: { of: trip.of, sent: trip.probe, heard: trip.heard } }, [trip.heard.buffer]);
      }
    }
    // Out through the limiter: samples of full scale, none over its
    // ceiling.
    this.engine.live_give(frames, this.scale);
    for (let i = 0; i < frames; i += 1) left[i] = out[i];
    if (tape) {
      const room = Math.min(frames, tape.length / 2 - this.taped);
      for (let i = 0; i < room; i += 1) tape[2 * (this.taped + i) + 1] = out[i];
      this.taped += Math.max(room, 0);
    }
    for (let channel = 1; channel < channels.length; channel += 1) channels[channel].set(left);
    this.since += frames;
    if (fed) {
      // What the blocks take is said by what makes them: here only what
      // is heard, and the meters.
      if (this.since >= sampleRate / 4) {
        const seen = new Float64Array(this.engine.memory.buffer, this.engine.live_seen(), 4);
        this.inClipped += seen[2];
        this.clipped += seen[3];
        this.port.postMessage({
          inPeak: this.listen ? seen[0] : null,
          outPeak: seen[1],
          inClipped: this.inClipped,
          recorded: this.tape ? this.taped / sampleRate : null,
          clipped: this.clipped,
          position: this.at / sampleRate,
        });
        this.since = 0;
      }
      return true;
    }
    const took = (clock() - began) * 1000;
    this.sum += took;
    this.count += 1;
    if (took > this.worst) this.worst = took;
    if (took > (frames / sampleRate) * 1e6) {
      this.overruns += 1;
      // A block came late: from here on it is made ahead.
      this.feed();
    }
    if (this.since >= sampleRate / 4) {
      const solved = new Float64Array(this.engine.memory.buffer, this.engine.live_solved(), 4);
      this.held += solved[3];
      const seen = new Float64Array(this.engine.memory.buffer, this.engine.live_seen(), 4);
      this.inClipped += seen[2];
      this.clipped += seen[3];
      this.port.postMessage({
        delay: this.engine.live_delay(),
        inPeak: this.listen ? seen[0] : null,
        outPeak: seen[1],
        inClipped: this.inClipped,
        recorded: this.tape ? this.taped / sampleRate : null,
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
