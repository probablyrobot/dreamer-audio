// Makes a circuit's sound ahead of the audio thread: a worker that runs
// the live engine's WebAssembly module (crates/live-wasm) and hands what
// it makes to the live worklet, which then only plays it.
//
// The worklet plays a model itself for as long as no block of it comes
// late. One that takes too much of a block's time is made here instead:
// a block that takes longer than it lasts is then no gap, since what is
// heard was made a little before. How much waits in the worklet follows
// from what the blocks are measured to take (the engine's `pace_*`,
// daudio_live::ahead), and is said.
//
// A model whose blocks take longer than they last on average cannot be
// kept up with. Where a signal goes round through it, the signal's
// whole round is worked out and played round as it was worked out: a
// knob turned is heard when the round has been worked out again, and
// until then what is heard is said to be the knobs as they were. Where
// a sound input goes through it nothing can be worked out ahead:
// nothing is played, and that is said.
//
// It is told, by the page:
//   { module, rate }                      the engine, once
//   { model, positions }                  a compiled circuit
//   { input, before }                     the source's volts, gone round;
//                                         what a block took before sound,
//                                         in microseconds, where known
//   { set: [[control, position], ..] }    knobs turned
//   { listen: true | false }              a sound input goes in, which
//                                         the worklet sends as it comes
//   { port }                              the way to the worklet
//   { playing }
// and by the worklet, with each block it plays:
//   { epoch, read, gaps, on, input }      of which line it says it, how
//                                         many samples it has played and
//                                         how often it found too few, the
//                                         side of a round it is wholly
//                                         on, what came in
// It tells the worklet:
//   { line: Float32Array }                the next volts
//   { depth }                             how many samples are to wait
//   { anew: epoch, at }                   the line begins anew, empty, at
//                                         this sample of the signal
//   { round: { length } }                 a round is played in its place
//   { side, at, samples }                 volts of a round's side
//   { heard: side }                       the side to be heard
//   { cannot }                            nothing is to be played
// and the page, four times a second, what the worklet says of a model it
// plays itself, and `state`, `ahead` (seconds that wait), `round`
// ({ length, takes, togo, sounding }, seconds) and `gaps`.
const BLOCK = 128;
const MOST = 4096;
// The most samples that are made to wait in the worklet: half of what
// its line holds (lib/live-worklet.js).
const HOLDS = 1 << 17;
// No side of a round.
const NONE = 2;
// How long it makes at a stretch before it looks at what it was told,
// in milliseconds.
const STRETCH = 8;

let engine = null;
let memory = null;
let into = null;
let out = null;
let rate = 48000;
let loaded = false;
let input = null;
let at = 0;
let port = null;
let playing = false;
let listening = false;
// What came in and is yet to go through the model.
let came = [];
// Samples handed to the worklet and samples it has played, how often it
// found too few and how often that was reckoned with here.
let sent = 0;
let read = 0;
let gaps = 0;
let reckoned = 0;
let wanted = 4 * BLOCK;
let toldDepth = 0;
let cannot = false;
let toldCannot = null;
let epoch = 0;
// A round that is being worked out: its length, the side that is made,
// the knobs and the circuit it is made with, how many samples are made
// with them and how many whole rounds; the side the worklet is wholly
// on, and since when that is waited for.
let round = null;
let on = NONE;
let turned = 0;
// What the blocks took since the page was last told.
let sum = 0;
let count = 0;
let worst = 0;
let lately = 0;
let held = 0;
let since = 0;
let before = null;

const clock = () => performance.now();

function views() {
  if (memory === engine.memory.buffer) return;
  memory = engine.memory.buffer;
  into = new Float64Array(memory, engine.live_input(), MOST);
  out = new Float64Array(memory, engine.live_output(), MOST);
}

// One block through the model: of what came in, or of the signal gone
// round. The volts that came out, and where in the signal it began.
function block(from) {
  views();
  const began = at;
  if (from) into.set(from.subarray(0, BLOCK));
  else {
    for (let i = 0; i < BLOCK; i += 1) {
      into[i] = input[at];
      at = at + 1 === input.length ? 0 : at + 1;
    }
  }
  const start = clock();
  engine.live_process(BLOCK);
  const took = clock() - start;
  engine.pace_took(took / 1000);
  sum += took;
  count += 1;
  if (took > worst) worst = took;
  views();
  return { began, volts: Float32Array.from(out.subarray(0, BLOCK)) };
}

// The line begins anew: what the worklet says of an older one is not of
// this.
function anew() {
  epoch += 1;
  round = null;
  sent = 0;
  read = 0;
  toldDepth = 0;
  toldCannot = null;
  port.postMessage({ anew: epoch, at });
}

// Which way it is played, and how much is to wait: as the native engine
// decides it (crates/cli/src/live_engine.rs).
function decide() {
  // Slower than the sound: said steadily of its blocks, or the line
  // runs dry as long as it can be made. And keeping up again likewise.
  const slow = engine.pace_slow() === 1 || (gaps !== reckoned && engine.pace_deepest() === 1);
  const keeps = engine.pace_keeps() === 1;
  if (gaps !== reckoned) {
    reckoned = gaps;
    engine.pace_dry();
  }
  if (listening) {
    if (round) anew();
    if (slow) cannot = true;
    else if (keeps) cannot = false;
  } else {
    cannot = false;
    if (round && keeps) anew();
    else if (slow && !round && input) {
      round = { length: input.length, side: 0, of: -1, since: 0, passes: 0, sounding: false, waits: null };
      on = NONE;
      port.postMessage({ round: { length: input.length } });
    }
  }
  // A block of the worklet's, and one each way for what is said between
  // the two; four blocks until a second of them is measured.
  const unknown = engine.pace_measured() === 1 ? 0 : 4 * BLOCK;
  wanted = Math.min(Math.max(Math.ceil(engine.pace_depth() * rate), 3 * BLOCK, unknown), HOLDS);
  if (wanted !== toldDepth) {
    toldDepth = wanted;
    port.postMessage({ depth: wanted });
  }
  if (cannot !== toldCannot) {
    toldCannot = cannot;
    port.postMessage({ cannot });
  }
}

// Makes the next block of the line. False where there is nothing to make
// now.
function lineStep() {
  if (listening) {
    const from = came.shift();
    if (!from) return false;
    const made = block(from);
    if (!cannot) {
      sent += BLOCK;
      port.postMessage({ line: made.volts }, [made.volts.buffer]);
    }
    return true;
  }
  if (sent - read >= wanted) return false;
  const made = block(null);
  sent += BLOCK;
  port.postMessage({ line: made.volts }, [made.volts.buffer]);
  return true;
}

// Makes the next block of the round. False where there is nothing to
// make now.
function roundStep() {
  if (round.waits !== null) {
    // The other side is made once the worklet is wholly on this one.
    if (on !== 1 - round.side && clock() - round.waits < 500) return false;
    round.waits = null;
  }
  if (round.of !== turned) {
    round.of = turned;
    round.since = 0;
    round.passes = 0;
  }
  // The second round with the same knobs began where the first ended,
  // as a signal does that goes round without end: it is the one that is
  // kept, and nothing more is made.
  if (round.passes >= 2) return false;
  const made = block(null);
  port.postMessage({ side: round.side, at: made.began, samples: made.volts }, [made.volts.buffer]);
  round.since += BLOCK;
  if (round.since >= round.length) {
    port.postMessage({ heard: round.side });
    round.sounding = true;
    round.passes += 1;
    round.since = 0;
    round.side = 1 - round.side;
    round.waits = clock();
  }
  return true;
}

function tell() {
  const now = clock();
  if (now - since < 250) return;
  since = now;
  if (count > 0) lately = sum / count;
  const solved = new Float64Array(engine.memory.buffer, engine.live_solved(), 4);
  held += solved[3];
  const share = lately > 0 ? lately / ((BLOCK / rate) * 1000) : engine.pace_share();
  const togo = round && round.passes === 0 ? ((round.length - round.since) / rate) * share : null;
  self.postMessage({
    made: true,
    state: cannot ? "cannot keep up" : togo !== null ? "catching up" : "playing",
    ahead: round || cannot ? null : wanted / rate,
    round: round ? { length: round.length / rate, takes: (round.length / rate) * share, togo, sounding: round.sounding } : null,
    cannot,
    gaps,
    mean: lately * 1000,
    worst: worst * 1000,
    block: BLOCK,
    over: engine.live_over(),
    delay: engine.live_delay(),
    solver: solved[0] > 0 ? solved[1] / solved[0] : null,
    most: solved[2],
    held,
    before,
    clock: "fine",
  });
  sum = 0;
  count = 0;
  worst = 0;
}

// Makes for a stretch, and then again once what it was told meanwhile
// has been taken: a turn of a knob waits no longer than a stretch.
const again = new MessageChannel();
let asked = false;
function soon() {
  if (asked) return;
  asked = true;
  again.port2.postMessage(0);
}
function run() {
  asked = false;
  if (!playing || !loaded || !port || (!input && !listening)) return;
  decide();
  const began = clock();
  let more = true;
  while (more && clock() - began < STRETCH) more = round ? roundStep() : lineStep();
  tell();
  if (more) soon();
}
again.port1.onmessage = run;

function fromWorklet(said) {
  if (said.epoch !== epoch) return;
  if (said.read !== undefined && !round) read = said.read;
  if (said.gaps !== undefined) gaps = said.gaps;
  if (said.on !== undefined) on = said.on;
  if (said.input && listening) {
    came.push(said.input);
    // Far too much waits: the oldest is dropped.
    if (came.length > 64) came.splice(0, came.length - 4);
  }
  run();
}

self.onmessage = (event) => {
  const told = event.data;
  try {
    if (told.module) {
      engine = new WebAssembly.Instance(new WebAssembly.Module(told.module), {}).exports;
      engine.live_init();
      rate = told.rate;
      memory = null;
    }
    if (told.model) {
      const where = engine.live_model(told.model.length);
      new Uint8Array(engine.memory.buffer, where, told.model.length).set(told.model);
      if (engine.live_load() !== 0) throw new Error("the compiled circuit was not taken");
      (told.positions ?? []).forEach((position, control) => engine.live_set_param(control, position));
      engine.live_settle();
      engine.live_solved();
      loaded = true;
      turned += 1;
    }
    if (told.input) {
      input = told.input;
      at = 0;
      before = Number.isFinite(told.before) ? told.before : null;
      // By what a block took before sound, until blocks are measured.
      engine.pace_new(BLOCK / rate, before === null ? NaN : (told.least ?? before) / 1e6);
      if (port) anew();
      round = null;
      held = 0;
    }
    if (told.set && loaded) {
      for (const [control, position] of told.set) engine.live_set_param(control, position);
      turned += 1;
    }
    if (told.listen !== undefined) {
      listening = told.listen === true;
      came = [];
    }
    if (told.port) {
      port = told.port;
      port.onmessage = (from) => {
        try {
          fromWorklet(from.data);
        } catch (error) {
          self.postMessage({ failed: String(error?.message ?? error) });
        }
      };
      anew();
    }
    if (told.playing !== undefined) {
      playing = told.playing;
      since = 0;
    }
    run();
  } catch (error) {
    self.postMessage({ failed: String(error?.message ?? error) });
  }
};
