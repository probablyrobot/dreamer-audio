// Live play: the source through the circuit's live model, as it goes,
// with the knobs turned while it sounds.
//
// The section starts nothing of its own. What is played live is what
// the backend was asked (`/api/live`), by this pane's Live button or by
// `daudio live start`; the pane asks the backend for the compiled
// circuit and the samples that go in, gives both to the player's live
// engine, and tells the backend how long a block takes. A knob turned,
// here, on the controls page or by a command, is a trial position as
// ever: the pane hears of it and turns the engine's, and nothing is
// rendered. What is drawn is the sound that is going out, measured by
// the DSP crate.
import { able } from "./lib/able.js";
import { request, requestBytes, send } from "./lib/bench.js";
import { Plot, traceColour } from "./lib/plot.js";

// Samples a second asked for where the source has no rate of its own.
const RATE = 48000;
// How much of what is going out the scope shows, in seconds.
const SHOWN = 0.01;
// A round trip's probe: how loud it goes out, of full scale, and for
// how long what comes in is kept after its first sample, in seconds.
const PROBED = 0.25;
const LISTENED = 0.5;

// Whether what is heard is in time, where the model is made ahead of the
// sound output and not in its callback: the lamp's kind, its words and
// what is being done. `said` is what whoever plays says: `state`,
// `ahead` (seconds that wait), `round` (the signal's round worked out
// ahead), `gaps`, and a block's `mean` in microseconds. Null where it is
// played in the callback itself.
function inTime(by, said) {
  const lasts = ((said.block || 128) / said.rate) * 1e6;
  if (said.state === "cannot keep up") {
    return [
      "bad",
      `cannot keep up${by}: a block takes ${said.mean.toFixed(0)} us of the ${lasts.toFixed(0)} us it lasts (${((100 * said.mean) / lasts).toFixed(0)} %), and a sound input cannot be worked out ahead. Nothing is played`,
      "cannot keep up",
    ];
  }
  if (said.round) {
    const { togo, takes, sounding } = said.round;
    // Under a second in milliseconds: a knob may be heard a twentieth
    // of a second later, and that is not 0.1 s.
    const lasts = (seconds) => (seconds < 0.9995 ? `${(1e3 * seconds).toFixed(0)} ms` : `${seconds.toFixed(1)} s`);
    if (togo !== null && togo !== undefined) {
      return [
        "warn",
        sounding
          ? `catching up${by}: what is heard is the knobs as they were, and as they are in about ${lasts(togo)}`
          : `catching up${by}: nothing is heard yet, and the first sound is in about ${lasts(togo)}`,
        "catching up",
      ];
    }
    return ["run", `playing live${by}, worked out ahead: a knob turned is heard ${lasts(takes)} later`, "playing"];
  }
  if (said.ahead !== null && said.ahead !== undefined) {
    const gaps = said.gaps > 0 ? `, ${said.gaps} ${said.gaps === 1 ? "gap" : "gaps"}` : "";
    return ["run", `playing live${by} in time, ${(1e3 * said.ahead).toFixed(0)} ms after the model made it${gaps}`, "playing"];
  }
  return null;
}

// The backend's words for a pane: what it marks as a name with backticks,
// for a terminal, is a plain word here.
const plain = (text) => String(text ?? "").replaceAll("`", "");

// The live engine's WebAssembly module, as bytes: the one built to do its
// arithmetic two numbers at a time where this browser takes it (the same
// samples in less time), and the plain one where it does not, or where
// there is no other.
async function engineBytes() {
  const at = (name) => new URL(`./pkg/${name}`, import.meta.url).pathname;
  try {
    const paired = await requestBytes(at("daudio_live_paired.wasm"));
    if (WebAssembly.validate(paired)) return paired;
  } catch {
    // The plain one, below.
  }
  return requestBytes(at("daudio_live.wasm")).catch(() => {
    throw new Error("the live engine is not built: run tools/build-web.sh in the source tree, then reload");
  });
}

const bytesOf = (hex) => Uint8Array.from(hex.match(/../g) ?? [], (pair) => parseInt(pair, 16));

// `root` is the section. `project()` gives the selected project, `dsp`
// the DSP crate, `sound()` the pane's player panel (whose `engine` is
// the one thing that touches the browser's audio).
// A lamp's kind, words and doing, with what the solver could not find:
// `held` steps of the model since it began to play had no answer and
// kept the last one, which is not what the circuit does there. It is
// said in the lamp's own line and is a warning, whatever else the line
// says; a line that is worse than a warning stays that.
export function kept([kind, text, doing], held) {
  if (!(held > 0)) return [kind, text, doing];
  const steps = held === 1 ? "1 step of the model had no answer and kept the last" : `${held} steps of the model had no answer and kept the last`;
  return [kind === "bad" ? "bad" : "warn", `${text} · ${steps}: what is heard there is not the circuit`, doing];
}

export function live(root, { bar, project, dsp, sound, onChange = () => {} }) {
  const find = (name) => root.querySelector(`[data-live-${name}]`);
  // The sound input's own bar: what starts it, times it and records it.
  const [inLamp, inPlay, inFull, inNative, inTrip, inRecord, inSays] = ["state", "play", "full", "native", "trip", "record", "says"].map((name) =>
    bar.querySelector(`[data-live-in-${name}]`),
  );
  const [lamp, says, outside, taken, heldSays, heldRows, check, figures, over, advice] = [
    "state",
    "says",
    "outside",
    "taken",
    "held-says",
    "held",
    "check",
    "figures",
    "over",
    "advice",
  ].map(find);
  const plots = {
    scope: new Plot(find("scope"), { x: { unit: "s" }, y: { unit: "V" } }),
    spectrum: new Plot(find("spectrum"), { x: { log: true, unit: "Hz" }, y: { unit: "dBV", plain: true, floor: 150 } }),
  };

  // What the backend says is asked, the asking that is loaded, and what
  // the model that plays was made of.
  let state = null;
  let loaded = null;
  let made = null;
  let failed = null;
  // Why no live model can be made of the circuit, where the backend
  // refused the last asking for that.
  let unmade = null;
  let applying = 0;
  // Whether this pane has seen it play, how many stops asked here are
  // yet to be answered, what the backend says ended it, and so why it
  // stopped where this pane did not stop it.
  let seen = false;
  let stopping = 0;
  // How many times something asked of the backend here was begun or
  // answered: what an asking of what plays is given after one of
  // those may be older than what the pane knows.
  let changes = 0;
  let ended = null;
  let why = null;
  // What was last said of the blocks, in the backend's words.
  let told = "";
  // The check against ngspice: null, "going", or what it found.
  let held = null;
  let heldOf = null;
  let last = null;
  // How many times the picture of what is going out was drawn.
  let drawn = 0;
  // The two ends of what plays, in the backend's words; the round trip
  // this pane last timed, which asking to time and to keep it has
  // done, and whether it is at either now.
  let ends = null;
  let trip = null;
  let timed = 0;
  let timing = false;
  let taping = false;
  let keptOf = 0;
  let keeping = false;
  // Why the last thing asked of a playing that goes on was not done.
  let refused = null;

  const query = () => `?project=${encodeURIComponent(project())}`;
  const playing = () => state?.playing === true;
  // Played by a process of the backend's, and not in this pane.
  const native = () => state?.asked?.engine === "native";
  const engine = () => sound()?.engine ?? null;

  function word() {
    if (failed) return ["bad", `cannot play live: ${failed}`, "failed"];
    if (!playing()) return why ? ["warn", `stopped, and not from this pane: ${why}`, "stopped"] : ["ok", "stopped", "stopped"];
    if (native()) {
      const heard = state.heard;
      if (!heard) return ["run", "the native engine is starting", "loading"];
      if (heard.state === "failed") return ["bad", `cannot play live: ${heard.said ?? "the native engine stopped"}`, "failed"];
      return kept(inTime(" by the native engine", heard) ?? ["run", "playing live by the native engine", "playing"], heard.held);
    }
    if (loaded !== state.serial) return ["run", "loading", "loading"];
    const now = engine()?.state;
    if (now === "waiting") {
      return ["warn", "waiting for a click in this pane: a page may not make sound before one", "waiting for a click"];
    }
    const stats = engine()?.liveStats();
    if (stats?.failed) return ["bad", `cannot play live: ${stats.failed}`, "failed"];
    // Made ahead of the audio thread: in time, catching up, or not at all.
    const ahead = stats?.made ? inTime("", stats) : null;
    if (ahead) return kept(ahead, stats.held);
    if (stats?.overruns > 0) {
      return kept(["warn", `playing live, ${stats.overruns} ${stats.overruns === 1 ? "block" : "blocks"} late`, "playing"], stats.held);
    }
    return kept(["run", "playing live", "playing"], stats?.held);
  }

  // The input's bar: each control with why it cannot be used now.
  function showInput() {
    bar.hidden = project() === null;
    const none = project() === null ? "No project is selected." : "";
    const listening = playing() && Boolean(state.asked?.input);
    inLamp.dataset.lamp = !listening ? "ok" : ends?.clipped ? "warn" : "run";
    inLamp.textContent = !listening ? "no input is played" : ends?.clipped ? "the input clipped" : "the input is played";
    able(inPlay, none, "Plays this computer's sound input through the circuit as it comes. What goes out goes through a limiter that nothing turns off.");
    able(
      inFull,
      none || (listening ? "The input is playing: what its full scale stands for is said when it starts." : ""),
      "The voltage a full-scale sample of the interface stands for, like 1.5V. 1 V is assumed if this is empty.",
    );
    able(
      inNative,
      none || (listening ? "The input is playing: what plays it is said when it starts." : ""),
      "A process of the backend's plays it through this computer's sound output, with no browser between.",
    );
    able(
      inTrip,
      none ||
        (!playing()
          ? "Nothing is played live."
          : !listening
            ? "What plays has no sound input, and a round trip ends in one."
            : state.recording
              ? "It is recording: the probe would be in it."
              : timing
                ? "The round trip is being timed."
                : ""),
      "Plays a short sweep out of the sound output and times it back in at the input: the output must reach the input, by a cable or through the air.",
    );
    inRecord.textContent = playing() && state.recording ? "Keep the recording" : "Record";
    able(
      inRecord,
      none || (!playing() ? "Nothing is played live." : keeping ? "The recording is being written." : ""),
      playing() && state.recording
        ? "Stops, and writes what went in and what came out as two clips of the project."
        : "Keeps what goes in and what comes out, for two minutes at most.",
    );
    inSays.textContent = [
      failed ? `cannot play live: ${failed}` : null,
      refused,
      playing() ? ends?.levels : null,
      playing() ? ends?.trip : null,
      listening ? ends?.claims : null,
      state?.kept?.said,
    ]
      .filter(Boolean)
      .join(" · ");
  }

  function show() {
    showInput();
    root.hidden = state === null && made === null;
    const [kind, text, doing] = word();
    lamp.dataset.lamp = kind;
    lamp.textContent = text;
    lamp.dataset.doing = doing;
    says.textContent = playing() ? [made?.said, told].filter(Boolean).join(" · ") : "";
    // Where the check found it outside the limit at every stepping
    // there is, that is said beside what plays, and not only among the
    // check's figures.
    // In brief, the furthest and how many more: the pane is narrow.
    // The whole list is the line's title, and the check's own words.
    const out = playing() && held && held !== "going" && held.outside ? held : null;
    outside.textContent = out ? plain(out.outside_short ?? out.outside) : "";
    outside.title = out ? plain(out.outside) : "";
    // How often the model steps is what was asked, and the backend's
    // advice is beside it in the backend's words.
    able(
      over,
      !playing() ? "Nothing is played live: how often the model steps is chosen while it plays." : "",
      "How many times a sample the model steps. The more often, the less of what a clipping part makes above half the rate folds back, and the longer a block takes.",
    );
    const asked = playing() && state.asked?.over ? String(state.asked.over) : "";
    if (over.value !== asked && document.activeElement !== over) over.value = asked;
    advice.textContent = playing() && made?.advice ? `${made.over === made.advised ? "" : `It steps ${made.over} times a sample as asked. `}${made.advice}.` : "";
    taken.replaceChildren(
      ...(made?.taken ?? []).map((one) => {
        const row = document.createElement("li");
        row.textContent = `${one.ref}, ${one.is}: ${one.from}`;
        if (!one.part || one.usual) row.dataset.usual = "yes";
        return row;
      }),
      ...(made?.left_out ?? []).map((one) => {
        const row = document.createElement("li");
        row.className = "left-out";
        row.textContent = `left out of every ${one.kind}: ${one.what}`;
        return row;
      }),
      ...(made?.split ? [made.split, ...(made.cut ?? []).map((one) => `cut ${one}`)] : []).map((text) => {
        const row = document.createElement("li");
        row.className = "left-out";
        row.textContent = text;
        return row;
      }),
    );
    able(
      check,
      project() === null ? "No project is selected." : held === "going" ? "The check is going: it runs ngspice at five positions of each knob." : "",
    );
    if (held === null || held === "going") {
      heldSays.textContent = held === "going" ? "Holding the live model to ngspice…" : "";
      heldSays.dataset.lamp = held === "going" ? "run" : "";
      heldRows.replaceChildren();
    } else if (held.failed) {
      heldSays.textContent = `Not held to ngspice: ${plain(held.failed)}`;
      heldSays.dataset.lamp = "warn";
      heldRows.replaceChildren();
    } else {
      heldSays.textContent = plain(held.said);
      const meets = held.held.every((one) => one.meets) && (held.bent ?? []).every((one) => one.meets);
      heldSays.dataset.lamp = meets ? "ok" : "warn";
      heldSays.dataset.meets = String(meets);
      // A harmonic that is not judged is in brackets, as the backend says of each.
      const levels = (all, judged) =>
        all
          .map((level, at) => {
            const text = level === null ? "none" : level.toFixed(1);
            return judged?.[at] === false ? `(${text})` : text;
          })
          .join(" ");
      heldRows.replaceChildren(
        ...held.held.map((one) => {
          const row = document.createElement("li");
          const where = one.control === "" ? "as it stands" : `${one.control} at ${one.position}`;
          row.textContent = `${where}: ${one.to_10k.toFixed(3)} dB to 10 kHz, ${one.to_20k.toFixed(3)} dB to 20 kHz${one.meets ? "" : ", over the limit"}`;
          if (!one.meets) row.dataset.over = "yes";
          return row;
        }),
        ...(held.bent ?? []).map((one) => {
          const row = document.createElement("li");
          row.dataset.bent = "yes";
          const where = one.control === "" ? `${one.level} V` : `${one.level} V, ${one.control} at ${one.position}`;
          row.textContent = `${where}: fundamental ${one.fundamental.toFixed(3)} dB, harmonics ${one.harmonics.toFixed(3)} dB${one.why ? `, ${one.why}` : ""}; distortion ${(100 * one.thd_live).toFixed(3)} % and ngspice's ${(100 * one.thd_ngspice).toFixed(3)} %; harmonics from the second, dB from the fundamental, those not judged in brackets: ${levels(one.live, one.judged)} and ngspice's ${levels(one.ngspice, one.judged)}`;
          if (!one.meets) row.dataset.over = "yes";
          return row;
        }),
      );
    }
    onChange();
  }

  // The compiled circuit of what is asked, as the circuit is tried now.
  const model = () => request(`/api/live/model${query()}&rate=${RATE}`);

  // Does what the backend says is to be played live.
  async function apply() {
    const mine = ++applying;
    // A play that this pane saw and did not stop has stopped: by what
    // the backend says ended it, or by a stop asked somewhere else, or
    // the backend holds nothing of it because it was started anew. A
    // stop asked here is this pane's until it is answered, whatever
    // the pane is told of the play meanwhile.
    if (playing()) [seen, why] = [true, null];
    else if (seen) {
      seen = false;
      why = stopping > 0
        ? null
        : (ended ??
          (state
            ? "a stop was asked somewhere else: in another pane, by the command daudio live stop, or by an agent"
            : "the backend holds no live play of this project any more: it was started again since, and what plays live is not kept from one run of it to the next"));
    }
    const player = engine();
    if (!player) return show();
    if (!playing()) {
      if (player.isLive) {
        player.set({ playing: false });
        player.engine?.deaf?.();
      }
      loaded = null;
      told = "";
      ends = null;
      taping = false;
      return show();
    }
    if (loaded === state.serial) {
      more();
      return show();
    }
    failed = null;
    trip = null;
    ends = null;
    taping = false;
    timed = state.latency ?? 0;
    keptOf = state.keep ?? 0;
    if (native()) {
      // The backend's process plays it: this pane only says so.
      if (player.isLive) player.set({ playing: false });
      loaded = state.serial;
      try {
        const next = await request(`/api/live/made${query()}`);
        if (mine === applying) made = next;
      } catch {
        // What it is made of is asked for again with the next asking.
      }
      return show();
    }
    show();
    try {
      const next = await model();
      const volts = await requestBytes(`/api/live/input${query()}`);
      if (mine !== applying) return;
      await player.live({
        model: bytesOf(next.model),
        positions: next.controls.map((control) => control.at),
        input: new Float32Array(volts.buffer, volts.byteOffset, Math.floor(volts.byteLength / 4)),
        scale: next.scale,
        into: next.into,
        rate: next.rate,
        listen: next.listen ? { fullScale: next.listen.full_scale } : null,
        module: engineBytes,
      });
      if (mine !== applying) return;
      made = next;
      loaded = state.serial;
    } catch (error) {
      if (mine !== applying) return;
      // Where a pane cannot hear, the backend's own process can.
      failed = error.message.startsWith("this pane cannot hear") ? `${error.message}. The native engine can: tick "by the native engine" and play the input again` : error.message;
    }
    show();
    // Each circuit is held to ngspice once, by itself, while it plays.
    if (made && heldOf !== made.shape) holdToNgspice();
  }

  // What is asked of a playing that goes on, done by this pane where
  // this pane plays it: a round trip timed, a recording started, a
  // recording handed to the backend to be written.
  function more() {
    if (!playing() || native() || loaded !== state.serial || !engine()?.isLive) return;
    if ((state.latency ?? 0) > timed && !timing) time();
    if (state.recording && !taping) {
      taping = true;
      engine().liveRecord();
    }
    if ((state.keep ?? 0) > keptOf && !keeping) keep();
  }

  async function time() {
    const of = state.latency;
    const serial = state.serial;
    timed = of;
    timing = true;
    show();
    try {
      const rate = engine().liveStats().rate;
      // The probe and where it is found are the DSP crate's.
      const probe = dsp.probe(rate);
      const found = await engine().liveTrip(of, Float32Array.from(probe, (sample) => PROBED * sample), Math.round(LISTENED * rate) + probe.length);
      if (!found) trip = { of, said: "what played stopped before it was timed" };
      else {
        const where = dsp.delay_of(Float64Array.from(found.sent), Float64Array.from(found.heard));
        if (where.length === 0) trip = { of, said: "nothing at all came in at the sound input: it is silent" };
        else if (where[3] === 1) trip = { of, samples: where[0], stands: where[2], agrees: where[1] };
        else trip = { of, stands: where[2], agrees: where[1] };
      }
    } catch (error) {
      trip = { of, said: error.message };
    }
    timing = false;
    if (state?.serial !== serial) trip = null;
    await hear();
  }

  async function keep() {
    const of = state.keep;
    keptOf = of;
    keeping = true;
    taping = false;
    show();
    const about = `${query()}&of=${of}&rate=${engine().liveStats().rate}`;
    try {
      const frames = await engine().liveKeep(of);
      if (frames) await send(`/api/live/kept${about}`, new Uint8Array(frames.buffer, frames.byteOffset, frames.byteLength));
      else await send(`/api/live/kept${about}&said=${encodeURIComponent("what played stopped before it was kept")}`, new Uint8Array(0));
    } catch {
      // Whoever asked is told that nothing came of it when they ask.
    }
    keeping = false;
    await refresh();
  }

  async function refresh() {
    if (project() === null) {
      state = null;
      made = null;
      held = null;
      heldOf = null;
      return apply();
    }
    for (;;) {
      const known = changes;
      try {
        const answer = await request(`/api/live${query()}`);
        // Something was asked of the backend here since, or answered:
        // this may be of before it, so it is asked again.
        if (known !== changes) continue;
        state = answer.live;
        ended = answer.ended ?? null;
      } catch {
        // No answer this once: what was asked is still so.
      }
      break;
    }
    await apply();
  }

  async function change(op) {
    const stop = op.op === "stop";
    if (stop) stopping += 1;
    if (op.op === "start") why = null;
    changes += 1;
    try {
      state = (await request("/api/live", { project: project(), ...op })).live;
      failed = null;
      refused = null;
    } catch (error) {
      if (op.op === "start" && error.code === "no_live_model") {
        // Whoever asked says it, and what is played in its place.
        unmade = error.message;
        failed = null;
        state = state ? { ...state, playing: false } : null;
      } else if (op.op === "start" || op.op === "stop") {
        failed = error.message;
        state = state ? { ...state, playing: false } : null;
      } else {
        // What goes on goes on: only this was not done.
        refused = error.message;
      }
    }
    changes += 1;
    try {
      await apply();
    } finally {
      if (stop) stopping -= 1;
    }
  }

  // A knob was turned or the circuit changed: the engine's knobs are
  // turned to where the circuit's stand, or the changed circuit is put
  // in. One asking at a time; a turn during one is followed after it.
  let turning = false;
  let again = false;
  async function turned() {
    if (!playing() || native() || loaded !== state.serial || !engine()?.isLive) return;
    if (turning) {
      again = true;
      return;
    }
    turning = true;
    try {
      do {
        again = false;
        const serial = state.serial;
        // A model that steps eight times a sample steps as often as
        // any is advised to, and one whose stepping was chosen is not
        // advised: made of the same, it is this circuit's model with
        // the knobs turned, whatever making the model again says of
        // its stepping. So the knobs are turned at once, and the model
        // is made after, for what else it says.
        if (made?.still && (made.over === 8 || Boolean(state.asked?.over))) {
          const stand = await request(`/api/live/stand${query()}&rate=${RATE}`).catch(() => null);
          if (!playing() || state.serial !== serial) break;
          if (stand?.still === made.still) {
            engine().liveSet(stand.controls.map((control, index) => [index, control.at]));
          }
        }
        const next = await model();
        if (!playing() || state.serial !== serial) break;
        const positions = next.controls.map((control) => control.at);
        if (next.shape === made.shape) {
          engine().liveSet(positions.map((position, control) => [control, position]));
        } else {
          engine().liveSwap(bytesOf(next.model), positions);
          held = null;
        }
        made = next;
        failed = null;
      } while (again);
    } catch (error) {
      failed = error.message;
    } finally {
      turning = false;
    }
    show();
    if (made && heldOf !== made.shape && held !== "going") holdToNgspice();
  }

  async function holdToNgspice() {
    if (project() === null || held === "going") return;
    const of = made?.shape ?? null;
    held = "going";
    show();
    try {
      const stepping = made?.over ? `&over=${made.over}` : "";
      // As long as the backend gives a check, which it says with the
      // model: how long one takes is the circuit's and the computer's.
      held = await request(`/api/live/check${query()}&rate=${made?.rate ?? RATE}${stepping}`, undefined, { limit: 1000 * (made?.held_within ?? 1800) });
    } catch (error) {
      held = { failed: error.message };
    }
    heldOf = of;
    show();
  }
  check.addEventListener("click", holdToNgspice);
  inPlay.addEventListener("click", () => {
    // Inside the click, so that the browser lets the sound out.
    sound()?.engine.unlock();
    const full = inFull.value.trim();
    change({ op: "start", input: full === "" ? {} : { full_scale: full }, ...(inNative.checked ? { engine: "native" } : {}) });
  });
  inTrip.addEventListener("click", () => change({ op: "latency" }));
  inRecord.addEventListener("click", () => change(playing() && state.recording ? { op: "keep" } : { op: "record" }));
  // The same signal again, stepping as chosen: a new asking.
  over.addEventListener("change", () => {
    if (!playing() || !state.asked) return;
    const { over: _, ...asked } = state.asked;
    change({ op: "start", ...asked, ...(over.value === "" ? {} : { over: Number(over.value) }) });
  });

  // Says what the blocks take, twice a second, and shows what the
  // backend makes of it.
  async function hear() {
    if (!playing() || loaded !== state.serial) return;
    if (native()) {
      // What the backend's process said last, in the backend's words.
      try {
        const answer = await request(`/api/live${query()}`);
        if (answer.live?.serial === state.serial) {
          state = answer.live;
          told = answer.told ?? "";
          ends = answer.ends ?? null;
        }
      } catch {
        // Asked again in half a second.
      }
      return show();
    }
    const stats = engine()?.liveStats();
    const [, , doing] = word();
    if (!stats || (stats.mean === undefined && stats.before === undefined && !stats.failed)) return show();
    // The two meters, over all the time since they were last told of.
    const peaks = engine().livePeaks();
    try {
      const answer = await request("/api/live/heard", {
        serial: state.serial,
        state: doing,
        engine: "wasm",
        rate: stats.rate,
        block: stats.block ?? 128,
        mean: stats.mean ?? 0,
        worst: stats.worst ?? 0,
        overruns: stats.overruns ?? 0,
        ...(stats.made ? { ahead: stats.ahead ?? null, gaps: stats.gaps ?? 0, round: stats.round ?? null } : {}),
        clipped: stats.clipped ?? 0,
        ...(Number.isFinite(stats.before) ? { before: stats.before } : {}),
        ...(stats.over > 0 ? { over: stats.over } : {}),
        ...(Number.isFinite(stats.solver) && stats.solver !== null ? { solver: stats.solver, most: stats.most ?? 0, held: stats.held ?? 0 } : {}),
        ...(stats.clock === "milliseconds" ? { coarse: true } : {}),
        ...(stats.failed ? { said: stats.failed } : {}),
        // The two ends, as the engine's meters have them.
        ...(stats.delay > 0 ? { delay: stats.delay } : {}),
        ...(Number.isFinite(peaks.outPeak) ? { out_peak: peaks.outPeak } : {}),
        ...(state.asked?.input && stats.input
          ? {
              input: stats.input,
              ...(Number.isFinite(peaks.inPeak) ? { in_peak: peaks.inPeak } : {}),
              in_clipped: stats.inClipped ?? 0,
              claimed: Object.fromEntries(Object.entries(stats.claimed ?? {}).filter(([, seconds]) => seconds !== null)),
            }
          : {}),
        ...(trip ? { trip } : {}),
        ...(Number.isFinite(stats.recorded) && stats.recorded !== null ? { recorded: stats.recorded } : {}),
      });
      told = answer.told ?? "";
      ends = answer.ends ?? null;
    } catch {
      // Said again in half a second.
    }
    show();
  }
  setInterval(hear, 500);

  // What is going out, drawn: the last stretch on the scope from a
  // rising crossing, and its spectrum.
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  let before = 0;
  function draw(now) {
    requestAnimationFrame(draw);
    if (now - before < (still.matches ? 500 : 100)) return;
    before = now;
    const block = playing() ? engine()?.liveBlock() : null;
    if (!block) {
      const outside = playing() && native() ? "The native engine plays it outside this pane: nothing of it is drawn here." : "";
      if (!last && figures.textContent !== outside) figures.textContent = outside;
      if (last) {
        last.spectrum.free();
        last = null;
        plots.scope.set([]);
        plots.spectrum.set([]);
        figures.textContent = outside;
      }
      return;
    }
    const volts = Float64Array.from(block.samples, (sample) => sample * block.scale);
    const found = dsp.level_of(volts);
    const mean = found[0];
    const shown = Math.min(volts.length >> 1, Math.round(SHOWN * block.rate));
    // From where it first rises through its middle, so that it stands.
    let from = 0;
    for (let n = 1; n < volts.length - shown; n += 1) {
      if (volts[n - 1] < mean && volts[n] >= mean) {
        from = n;
        break;
      }
    }
    const time = Float64Array.from({ length: shown }, (_, n) => n / block.rate);
    plots.scope.set([{ name: "out, live", unit: "V", x: time, y: volts.subarray(from, from + shown), colour: traceColour(1) }]);
    const spectrum = dsp.spectrum(volts, block.rate, "hann", 0);
    const x = spectrum.frequencies().subarray(1);
    const y = spectrum.levels("dBV").subarray(1);
    plots.spectrum.set([{ name: "out, live", unit: "dBV", x, y, colour: traceColour(1) }]);
    last?.spectrum.free();
    last = { spectrum, x, y };
    drawn += 1;
    figures.textContent = `out: ${dsp.eng(found[4], "V")} rms, ${dsp.eng(found[5], "V")} peak`;
  }
  requestAnimationFrame(draw);

  show();
  return {
    refresh,
    turned,
    show,
    playing,
    // Starts it. Gives the reason no live model can be made of the
    // circuit, where none can: nothing plays then, and it is stopped.
    start: async (asked) => {
      unmade = null;
      await change({ op: "start", ...asked });
      return unmade;
    },
    stop: () => change({ op: "stop" }),
    word: () => lamp.textContent,
    lampKind: () => lamp.dataset.lamp,
    state: () => ({ live: state, made, held, state: lamp.dataset.doing, told }),
    // What is said beside what plays of a circuit the check found
    // outside the limit at every stepping; nothing where it is not.
    outsideSaid: () => outside.textContent,
    // How far the model that plays is from ngspice, in a line: what the
    // check found, or that none has run.
    heldSaid: () =>
      held === null
        ? "it has not been held to ngspice"
        : held === "going"
          ? "it is being held to ngspice now, and has not been before"
          : held.failed
            ? `it was not held to ngspice (${plain(held.failed)})`
            : plain(held.said),
    // What whoever plays in this pane last said of its blocks.
    stats: () => (native() ? null : (engine()?.liveStats() ?? null)),
    // The level of what is going out at a frequency, in dBV: for looking
    // in from outside.
    levelAt: (frequency) => (last ? dsp.at(last.x, last.y, frequency) : null),
    // How many times that was measured anew: a level read twice from
    // one picture says nothing of whether it stands still.
    drawn: () => drawn,
  };
}
