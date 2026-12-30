// What plays sound in a page: one or two sounds in time with each
// other, one of them heard, round a stretch, until stopped.
//
// A `Player` is given samples and told what to do with them; how they
// reach the loudspeaker is an engine's business. There are two. The
// first runs on the audio thread, a block at a time (an AudioWorklet).
// The second hands the browser whole buffers, where the first cannot be
// had. Both answer to the same few calls, which is all the pane knows.
//
// A page may not make sound until someone has clicked or typed in it.
// Until then a player is `waiting`, and starts by itself at the first
// click or key.

const SWITCH = 0.005; // seconds a switch between two sounds takes

// Blocks on the audio thread: lib/player-worklet.js.
class WorkletEngine {
  static async make(context, out) {
    await context.audioWorklet.addModule(new URL("./player-worklet.js", import.meta.url));
    return new WorkletEngine(context, out);
  }

  constructor(context, out) {
    this.name = "worklet";
    this.context = context;
    this.node = new AudioWorkletNode(context, "daudio-sounds", { outputChannelCount: [2] });
    this.node.connect(out);
    this.at = 0;
    this.node.port.onmessage = (event) => {
      this.at = event.data.position;
    };
  }

  load(sounds) {
    this.node.port.postMessage({ sounds });
  }

  set(asked) {
    this.node.port.postMessage(asked);
  }

  position() {
    return this.at;
  }

  close() {
    this.node.disconnect();
  }
}

// A circuit's live model on the audio thread: lib/live-worklet.js, which
// runs the live engine's WebAssembly module. It makes its sound as it
// goes; it is given a compiled circuit and the source's samples.
//
// A model that takes too much of a block's time is not played on the
// audio thread, where a block that comes late is a gap: the worklet asks
// to be fed, and a worker (lib/live-maker.js) makes the sound ahead of
// it with the same module. This keeps what both were given, so that the
// worker can be given it when it is asked for.
class LiveEngine {
  // `module()` gives the engine's WebAssembly module as bytes: the
  // page asks the backend for it, as it asks for everything.
  static async make(context, out, module) {
    const [bytes] = await Promise.all([
      module(),
      context.audioWorklet.addModule(new URL("./live-worklet.js", import.meta.url)),
    ]);
    // A copy of its own to hand over to the audio thread, and one for
    // what may have to make the sound ahead of it.
    return new LiveEngine(context, out, bytes.slice().buffer, bytes.slice().buffer);
  }

  constructor(context, out, module, spare) {
    this.name = "wasm";
    this.live = true;
    this.context = context;
    this.module = spare;
    // What it was given, for the worker; and the worker.
    this.given = {};
    this.maker = null;
    this.node = new AudioWorkletNode(context, "daudio-live", { numberOfInputs: 1, outputChannelCount: [2] });
    this.node.connect(out);
    this.at = 0;
    this.stats = null;
    this.failed = null;
    // The sound input that goes into it, while one does.
    this.heard = null;
    // What it gave back of a round trip and of a recording, for
    // whoever asked: taken once.
    this.trip = null;
    this.kept = null;
    // The largest each meter has said since it was last taken.
    this.most = {};
    this.node.port.onmessage = (event) => {
      if (event.data.failed) this.failed = event.data.failed;
      else if (event.data.feed) this.feed(event.data);
      else if (event.data.trip) this.trip = event.data.trip;
      else if (event.data.kept) this.kept = event.data.kept;
      else {
        this.stats = { ...(this.stats ?? {}), ...event.data };
        if (event.data.position !== undefined) this.at = event.data.position;
        // The engine's meters are of a quarter of a second each, and
        // whoever reads them reads less often: the largest since the
        // last reading is held, so that what sounded between two
        // readings is not missed by where they happened to fall.
        for (const name of ["inPeak", "outPeak"]) {
          const now = event.data[name];
          if (Number.isFinite(now) && now !== null) this.most[name] = Math.max(this.most[name] ?? 0, now);
        }
      }
    };
    this.node.port.postMessage({ module }, [module]);
  }

  load() {}

  tell(asked) {
    // A new signal is a new start: played on the audio thread again,
    // until that is found too slow for it.
    if (asked.input) this.unfeed();
    for (const name of ["model", "input", "listen"]) if (asked[name] !== undefined) this.given[name] = asked[name];
    if (asked.positions) this.given.positions = [...asked.positions];
    if (asked.playing !== undefined) this.playing = asked.playing;
    if (asked.set && this.given.positions) for (const [control, position] of asked.set) this.given.positions[control] = position;
    this.node.port.postMessage(asked);
    if (!this.maker) return;
    if (asked.model) this.maker.postMessage({ model: asked.model, positions: asked.positions });
    if (asked.set) this.maker.postMessage({ set: asked.set });
    if (asked.listen !== undefined) this.maker.postMessage({ listen: Boolean(asked.listen) });
    if (asked.playing !== undefined) this.maker.postMessage({ playing: asked.playing });
  }

  // The worklet asked to be fed: a worker is given the engine and all
  // that the worklet was, and a way to it.
  feed({ before, least }) {
    if (this.maker || !this.given.model || !this.given.input) return;
    try {
      this.maker = new Worker(new URL("./live-maker.js", import.meta.url));
    } catch (error) {
      this.failed = `what makes the sound ahead of the audio thread did not start: ${error.message}`;
      return;
    }
    const maker = this.maker;
    maker.onmessage = (event) => {
      if (this.maker !== maker) return;
      if (event.data.failed) this.failed = event.data.failed;
      else this.stats = { ...(this.stats ?? {}), ...event.data };
    };
    maker.onerror = (event) => {
      if (this.maker === maker) this.failed = `what makes the sound ahead of the audio thread stopped: ${event.message ?? "an error"}`;
    };
    const between = new MessageChannel();
    maker.postMessage({ module: this.module.slice(0), rate: this.context.sampleRate });
    maker.postMessage({ model: this.given.model, positions: this.given.positions });
    maker.postMessage({ input: this.given.input, before, least });
    maker.postMessage({ listen: Boolean(this.given.listen) });
    maker.postMessage({ port: between.port1 }, [between.port1]);
    maker.postMessage({ playing: this.playing === true });
    this.node.port.postMessage({ fed: between.port2 }, [between.port2]);
  }

  // Played on the audio thread again.
  unfeed() {
    if (!this.maker) return;
    this.maker.terminate();
    this.maker = null;
    this.node.port.postMessage({ fed: null });
  }

  // Of what a player asks of an engine, this one has only `playing`.
  set(asked) {
    if (asked.playing === undefined) return;
    this.playing = asked.playing;
    this.node.port.postMessage({ playing: asked.playing });
    this.maker?.postMessage({ playing: asked.playing });
  }

  position() {
    return this.at;
  }

  // Connects this computer's sound input, as it comes: the browser's
  // echo cancelling, noise suppression and automatic gain are asked
  // off, since each of them changes what is played. Says what the
  // browser gave, in its words.
  async listen() {
    this.deaf();
    if (!navigator.mediaDevices?.getUserMedia) {
      throw new Error("this pane cannot hear a sound input: the browser it is gives a page none");
    }
    let stream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false, channelCount: 1, latency: 0 },
        video: false,
      });
    } catch (error) {
      const why =
        error?.name === "NotAllowedError"
          ? "it was not allowed to"
          : error?.name === "NotFoundError"
            ? "there is no sound input"
            : String(error?.message ?? error);
      throw new Error(`this pane cannot hear a sound input: ${why}`);
    }
    const track = stream.getAudioTracks()[0];
    const got = track?.getSettings?.() ?? {};
    // What was asked off and is on all the same is said: it is in the
    // sound.
    const still = ["echoCancellation", "noiseSuppression", "autoGainControl"].filter((name) => got[name] === true);
    const node = this.context.createMediaStreamSource(stream);
    node.connect(this.node);
    this.heard = {
      stream,
      node,
      name: `${track?.label || "the browser's sound input"}${still.length > 0 ? `, with the browser's ${still.join(" and ")} still on` : ""}`,
      latency: Number.isFinite(got.latency) ? got.latency : null,
    };
    return this.heard.name;
  }

  // Lets the sound input go.
  deaf() {
    if (!this.heard) return;
    this.heard.node.disconnect();
    for (const track of this.heard.stream.getTracks()) track.stop();
    this.heard = null;
  }

  close() {
    this.node.port.postMessage({ playing: false });
    this.unfeed();
    this.deaf();
    this.node.disconnect();
  }
}

// Whole buffers, looped by the browser.
class BufferEngine {
  constructor(context, out) {
    this.name = "buffer";
    this.context = context;
    this.out = out;
    this.buffers = [];
    this.sources = [];
    this.levels = [];
    this.region = null;
    this.side = 0;
    this.gains = [1, 1];
    this.began = null;
  }

  load(sounds) {
    this.halt();
    this.buffers = sounds.map((samples) => {
      const buffer = this.context.createBuffer(1, samples.length, this.context.sampleRate);
      buffer.copyToChannel(samples, 0);
      return buffer;
    });
  }

  span() {
    const length = Math.min(...this.buffers.map((buffer) => buffer.duration));
    return this.region ?? [0, length];
  }

  halt() {
    for (const source of this.sources) {
      source.stop();
      source.disconnect();
    }
    this.sources = [];
    this.levels = [];
    this.began = null;
  }

  begin() {
    this.halt();
    const [from, to] = this.span();
    const when = this.context.currentTime + 0.02;
    this.buffers.forEach((buffer, n) => {
      const source = this.context.createBufferSource();
      source.buffer = buffer;
      source.loop = true;
      source.loopStart = from;
      source.loopEnd = to;
      const level = this.context.createGain();
      level.gain.value = n === this.side ? this.gains[n] : 0;
      source.connect(level).connect(this.out);
      source.start(when, from);
      this.sources.push(source);
      this.levels.push(level);
    });
    this.began = when;
  }

  set(asked) {
    if (asked.side !== undefined) this.side = asked.side;
    if (asked.gains) this.gains = asked.gains;
    const moved = asked.region !== undefined && String(asked.region) !== String(this.region);
    if (asked.region !== undefined) this.region = asked.region;
    if (asked.playing === false) return this.halt();
    if (asked.playing && (asked.restart || moved || this.began === null)) return this.begin();
    this.levels.forEach((level, n) => {
      level.gain.setTargetAtTime(n === this.side ? this.gains[n] : 0, this.context.currentTime, SWITCH / 3);
    });
  }

  position() {
    if (this.began === null) return this.span()[0];
    const [from, to] = this.span();
    return from + (Math.max(0, this.context.currentTime - this.began) % (to - from));
  }

  close() {
    this.halt();
  }
}

export class Player {
  // `prefer`: "worklet" or "buffer". `onState(state)` is told `playing`,
  // `waiting`, `stopped` or `failed` whenever that changes.
  constructor({ prefer = "worklet", onState = () => {} } = {}) {
    this.prefer = prefer;
    this.onState = onState;
    this.context = null;
    this.engine = null;
    this.state = "stopped";
    this.said = null;
    this.wanted = { playing: false, side: 0, gains: [1, 1], region: null };
    this.unlock = () => {
      if (this.context && this.context.state !== "running") {
        this.context.resume().then(() => this.settle());
      }
    };
    // The first click or key in the page lets it make sound.
    for (const kind of ["pointerdown", "keydown"]) {
      document.addEventListener(kind, this.unlock, { capture: true });
    }
  }

  tell(state, said = null) {
    if (state === this.state && said === this.said) return;
    this.state = state;
    this.said = said;
    this.onState(state);
  }

  // A context at `rate`, with what is heard passing through a tap.
  async ready(rate) {
    if (this.context && this.context.sampleRate === rate) return;
    this.engine?.close();
    await this.context?.close();
    // At the sounds' own rate, so that nothing here resamples them.
    this.context = new AudioContext({ sampleRate: rate, latencyHint: "interactive" });
    this.engine = null;
    // What is heard passes through here on its way out, so that a
    // meter can be given the samples that are sounding.
    this.tap = this.context.createAnalyser();
    this.tap.fftSize = 2048;
    this.tap.connect(this.context.destination);
    this.held = new Float32Array(this.tap.fftSize);
    // And a longer stretch of the same, for a spectrum of what is
    // played live.
    this.wide = this.context.createAnalyser();
    this.wide.fftSize = 8192;
    this.tap.connect(this.wide);
    this.long = new Float32Array(this.wide.fftSize);
  }

  // Plays a circuit's live model: `model` its bytes, `positions` where
  // its controls stand, `input` the source's volts at `rate`, gone
  // round, `scale` the volts that are full scale going out, `module()`
  // the engine's WebAssembly module as bytes. What was playing stops.
  // With `listen: { fullScale }` this computer's sound input goes in, in
  // the signal's place, `fullScale` the volts its full scale stands for.
  async live({ model, positions, input, scale, into, rate, module, listen = null }) {
    try {
      await this.ready(rate);
      if (!this.engine?.live) {
        this.engine?.close();
        this.engine = null;
        if (!this.context.audioWorklet) throw new Error("this browser has no audio worklet, which live play needs");
        this.engine = await LiveEngine.make(this.context, this.tap, module);
      }
      this.scale = scale;
      this.engine.failed = null;
      this.engine.stats = null;
      this.engine.tell({ playing: false });
      this.engine.tell({ model, positions });
      this.engine.tell({ input, scale, into });
      this.engine.tell({ measure: true });
      if (listen) await this.engine.listen();
      else this.engine.deaf();
      this.engine.tell({ listen });
      this.wanted.playing = true;
      this.engine.set({ playing: true });
      this.settle();
    } catch (error) {
      this.tell("failed", error.message);
      throw error;
    }
  }

  // Turns the live model's controls: [[control, position], ..].
  liveSet(pairs) {
    if (this.engine?.live) this.engine.tell({ set: pairs });
  }

  // Puts another compiled circuit in the place of the one that plays.
  liveSwap(model, positions) {
    if (this.engine?.live) this.engine.tell({ model, positions });
  }

  // What the live engine last said of its blocks, or what went wrong;
  // the sound input that goes in, and what the browser says of its own
  // delays, in seconds.
  // The largest the live engine's two meters have said since this was
  // last asked, of full scale: `{ inPeak, outPeak }`, each there only if
  // its meter said anything. Asking takes them: the next is of what
  // sounds from now.
  livePeaks() {
    if (!this.engine?.live) return {};
    const most = this.engine.most ?? {};
    this.engine.most = {};
    return most;
  }

  liveStats() {
    if (!this.engine?.live) return null;
    const seconds = (value) => (Number.isFinite(value) && value >= 0 ? value : null);
    return {
      ...(this.engine.stats ?? {}),
      failed: this.engine.failed,
      rate: this.context.sampleRate,
      input: this.engine.heard?.name ?? null,
      claimed: { base: seconds(this.context.baseLatency), output: seconds(this.context.outputLatency), input: seconds(this.engine.heard?.latency) },
    };
  }

  // Times a round trip: `probe` goes out, and what comes in for
  // `listen` samples from its first is kept. Gives what was sent and
  // what was heard, or null if what plays stopped first.
  async liveTrip(of, probe, listen) {
    if (!this.engine?.live) return null;
    const engine = this.engine;
    engine.trip = null;
    engine.tell({ trip: { of, probe, listen } });
    for (let waited = 0; waited < 60; waited += 1) {
      await new Promise((done) => setTimeout(done, 50));
      if (this.engine !== engine) return null;
      if (engine.trip?.of === of) {
        const found = engine.trip;
        engine.trip = null;
        return found;
      }
    }
    return null;
  }

  // Starts keeping what goes in and what comes out.
  liveRecord() {
    if (this.engine?.live) this.engine.tell({ record: true });
  }

  // Stops, and gives what was kept: frames of two numbers, what went in
  // and what came out, of full scale. Null if what plays stopped first.
  async liveKeep(of) {
    if (!this.engine?.live) return null;
    const engine = this.engine;
    engine.kept = null;
    engine.tell({ keep: of });
    for (let waited = 0; waited < 100; waited += 1) {
      await new Promise((done) => setTimeout(done, 50));
      if (this.engine !== engine) return null;
      if (engine.kept?.of === of) {
        const found = engine.kept.frames;
        engine.kept = null;
        return found;
      }
    }
    return null;
  }

  // The last stretch of what is played live, in volts, or null.
  liveBlock() {
    if (!this.engine?.live || !this.wide || this.state !== "playing") return null;
    this.wide.getFloatTimeDomainData(this.long);
    return { samples: this.long, scale: this.scale, rate: this.context.sampleRate };
  }

  // Takes the sounds: Float32Arrays at one `rate`. What was playing
  // stops.
  async load(sounds, rate) {
    try {
      await this.ready(rate);
      if (this.engine?.live) {
        this.engine.close();
        this.engine = null;
      }
      if (!this.engine) {
        this.engine =
          this.prefer === "worklet" && this.context.audioWorklet
            ? await WorkletEngine.make(this.context, this.tap).catch(() => new BufferEngine(this.context, this.tap))
            : new BufferEngine(this.context, this.tap);
      }
      this.engine.load(sounds);
      this.wanted.playing = false;
    } catch (error) {
      this.tell("failed", error.message);
      throw error;
    }
  }

  // Plays, stops, switches, or goes round another stretch: any of
  // `{ playing, side, gains, region, restart }`.
  set(asked) {
    Object.assign(this.wanted, asked, { restart: undefined });
    if (!this.engine) return;
    this.engine.set(asked);
    this.settle();
  }

  // Says what is so: playing only once the browser lets sound out.
  settle() {
    if (!this.context || !this.engine) return;
    if (!this.wanted.playing) return this.tell("stopped");
    if (this.context.state === "running") return this.tell("playing");
    this.tell("waiting");
    this.context.resume().then(
      () => {
        if (this.wanted.playing && this.context.state === "running") {
          // What waited starts from where it was asked to.
          this.engine.set({ ...this.wanted, restart: true });
          this.tell("playing");
        }
      },
      () => {},
    );
  }

  // The samples that are sounding now, as they go out: a short block,
  // or null when nothing is playing. What they amount to is for whoever
  // asks to work out.
  block() {
    if (!this.tap || this.state !== "playing") return null;
    this.tap.getFloatTimeDomainData(this.held);
    return this.held;
  }

  // Seconds into the sound.
  position() {
    return this.engine ? this.engine.position() : 0;
  }

  // Whether what plays is a circuit's live model.
  get isLive() {
    return this.engine?.live === true;
  }

  get engineName() {
    return this.engine?.name ?? "";
  }
}
