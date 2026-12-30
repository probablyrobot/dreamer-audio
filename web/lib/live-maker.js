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
// round is worked out ahead and what is heard is read from it, behind
// where it is made (the engine's `round_*`, daudio_live::round, which
// says what to make next and what to tell the worklet). A knob turned
// is heard when enough is made from a place a little ahead of what is
// heard, where the model is put back to the state it had there; until
// then what is heard is said to be the knobs as they were. Where a
// sound input goes through it nothing can be worked out ahead: nothing
// is played, and that is said.
//
// Slower than the sound is said at once of the blocks before any sound
// and of the first second, and after that of three seconds of blocks;
// keeping up again of three seconds that leave time spare. While a
// round that is whole is played and nothing is made, blocks nobody
// hears are timed for that (`trialStep`).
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
//   { epoch, read, gaps, on, at, seen, input }
//                                         of which line it says it, how
//                                         many samples it has played and
//                                         how often it found too few; the
//                                         side of a round it is on, where
//                                         in the round, and the last it
//                                         was asked that it has taken;
//                                         what came in
// It tells the worklet:
//   { line: Float32Array }                the next volts
//   { depth }                             how many samples are to wait
//   { anew: epoch, at }                   the line begins anew, empty, at
//                                         this sample of the signal
//   { round: { length } }                 a round is played in its place
//   { copy: [from, to] }                  one side of it is made a copy
//                                         of the other
//   { side, at, samples, end }            volts of a side, and where what
//                                         was made of it ends now (-1:
//                                         the round is whole)
//   { ask: { serial, side, from, soft } } go over to a side at a place
//                                         of the round, or do not (a
//                                         side of -1)
//   { cannot }                            nothing is to be played
// and the page, four times a second, what the worklet says of a model it
// plays itself, and `state`, `ahead` (seconds that wait), `round`
// ({ length, takes, togo, sounding }, seconds: how long after a knob is
// turned it is heard, and how long until what is heard is the knobs as
// they are) and `gaps`.
const BLOCK = 128;
const MOST = 4096;
// The most samples that are made to wait in the worklet: half of what
// its line holds (lib/live-worklet.js).
const HOLDS = 1 << 17;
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
// A round that is being worked out, and the knobs as they are: they go
// to the model when the engine says where.
let round = null;
let positions = [];
// Where in the signal the blocks nobody hears are, by which a round
// that is whole is measured; and until when none are made, after a
// second of them that left no time spare.
let tried = 0;
let rests = 0;
let cold = 0;
// How many seconds that is (daudio_live::ahead::AGAIN).
const AGAIN = 8;
// What the blocks took since the page was last told.
let sum = 0;
let count = 0;
let worst = 0;
let lately = 0;
let longest = 0;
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
  // The knobs that waited for their place in a round go to the model.
  engine?.round_end();
  engine?.trial_end();
  if (loaded) positions.forEach((position, control) => engine.live_set_param(control, position));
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
      round = { length: input.length };
      tried = at;
      rests = 0;
      cold = 0;
      engine.trial_end();
      engine.round_new(input.length, at);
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

// The pace as the round is planned with: what a block takes of what it
// lasts, by the mean of the blocks before sound until blocks are
// measured (the pace has their least until then); how many samples a
// stretch of blocks may fall behind that; and how many samples what the
// worklet said may be behind where it is, with what it is asked on its
// way: a stretch here, and blocks either way.
function pace() {
  let share = engine.pace_share();
  if (engine.pace_measured() !== 1 && before !== null) share = Math.max(share, before / 1e6 / (BLOCK / rate));
  const slack = Math.ceil(engine.pace_behind() * rate);
  const late = Math.ceil((rate * (STRETCH + 4)) / 1000) + Math.ceil(2 + share) * BLOCK;
  return [share, slack, late];
}

// Does what the engine says is next for the round, and makes a block
// where that is next. False where there is nothing to make now.
function roundStep() {
  // Asked first, and read where the engine's memory is after it: a
  // state that is kept may have made it grow.
  const next = engine.round_next(...pace());
  const [copyFrom, copyTo, serial, side, from, soft, , knobs, made, place] = new Float64Array(engine.memory.buffer, next, 10);
  if (copyFrom >= 0) port.postMessage({ copy: [copyFrom, copyTo] });
  if (serial >= 0) port.postMessage({ ask: { serial, side, from: Math.max(from, 0), soft: soft === 1 } });
  if (knobs === 1) positions.forEach((position, control) => engine.live_set_param(control, position));
  if (made < 0) return false;
  at = place;
  const volts = block(null);
  const end = engine.round_made(BLOCK);
  port.postMessage({ side: made, at: volts.began, samples: volts.volts, end }, [volts.volts.buffer]);
  return true;
}

function tell() {
  const now = clock();
  if (now - since < 250) return;
  since = now;
  // Where no block was timed since this was last said, what is said
  // is of the last that were.
  if (count > 0) [lately, longest] = [sum / count, worst];
  const solved = new Float64Array(engine.memory.buffer, engine.live_solved(), 4);
  held += solved[3];
  let says = null;
  if (round) {
    const said = engine.round_says(...pace());
    const [sounding, togo, delay] = new Float64Array(engine.memory.buffer, said, 3);
    says = { length: round.length / rate, takes: delay / rate, togo: togo < 0 ? null : togo / rate, sounding: sounding === 1 };
    // What a second of its blocks took of what it lasts, the least and
    // the most of the last few; and, where blocks nobody hears are not
    // timed for a while, for how long yet.
    const [least, most] = [engine.pace_least(), engine.pace_most()];
    if (least >= 0) Object.assign(says, { least, most });
    if (engine.round_whole() === 1 && rests > now) says.again = (rests - now) / 1000;
  }
  const togo = says ? says.togo : null;
  self.postMessage({
    made: true,
    state: cannot ? "cannot keep up" : togo !== null ? "catching up" : "playing",
    ahead: round || cannot ? null : wanted / rate,
    round: says,
    cannot,
    gaps,
    mean: lately * 1000,
    worst: longest * 1000,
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

// A round that is whole is played without the model: nothing is made,
// so nothing says what a block takes now, and a model that was slow
// only while it settled, or while the computer did something else,
// would be played round for ever with its knobs late. So blocks are
// made that nobody hears, of a copy of the model, and timed as the
// others are: three seconds of them that leave time spare, and the
// model is played in time again (`decide`). A second of them that
// leaves none, and it is left for a while; the first second after
// that while is not counted. False where none is made
// now.
function trialStep() {
  if (engine.round_whole() !== 1) {
    engine.trial_end();
    return false;
  }
  const now = clock();
  if (now < rests) return false;
  views();
  for (let i = 0; i < BLOCK; i += 1) {
    into[i] = input[tried];
    tried = tried + 1 === input.length ? 0 : tried + 1;
  }
  const start = clock();
  engine.trial_process(BLOCK);
  const took = clock() - start;
  // The first second of them after a wait is made and not counted:
  // the thread and the copy start cold (daudio_live::ahead::AGAIN).
  if (cold > 0) cold -= 1;
  else if (engine.pace_took(took / 1000) === 1 && engine.pace_spare() !== 1) {
    rests = clock() + AGAIN * 1000;
    cold = engine.pace_window();
    engine.trial_end();
  }
  sum += took;
  count += 1;
  if (took > worst) worst = took;
  return true;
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
  while (more && clock() - began < STRETCH) more = round ? roundStep() || trialStep() : lineStep();
  tell();
  if (more) soon();
}
again.port1.onmessage = run;

function fromWorklet(said) {
  if (said.epoch !== epoch) return;
  if (said.read !== undefined && !round) read = said.read;
  if (said.gaps !== undefined) gaps = said.gaps;
  if (said.on !== undefined && round) engine.round_heard(said.on, said.at ?? 0, said.seen ?? 0);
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
      positions = [...(told.positions ?? [])];
      positions.forEach((position, control) => engine.live_set_param(control, position));
      engine.live_settle();
      engine.live_solved();
      loaded = true;
      // No state that was kept of the round is of this circuit.
      engine.round_another();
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
      // A knob set to where it stands was not turned: nothing is made
      // again for it.
      const turned = told.set.filter(([control, position]) => positions[control] !== position);
      for (const [control, position] of turned) positions[control] = position;
      // Where a round is worked out, the engine says where in it the
      // knobs go to the model.
      if (round && turned.length > 0) {
        engine.round_turned();
        // The copy that is timed is of the knobs as they were.
        engine.trial_end();
      }
      else if (!round) for (const [control, position] of turned) engine.live_set_param(control, position);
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
