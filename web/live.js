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
import { request, requestBytes } from "./lib/bench.js";
import { Plot, traceColour } from "./lib/plot.js";

// Samples a second asked for where the source has no rate of its own.
const RATE = 48000;
// How much of what is going out the scope shows, in seconds.
const SHOWN = 0.01;

const bytesOf = (hex) => Uint8Array.from(hex.match(/../g) ?? [], (pair) => parseInt(pair, 16));

// `root` is the section. `project()` gives the selected project, `dsp`
// the DSP crate, `sound()` the pane's player panel (whose `engine` is
// the one thing that touches the browser's audio).
export function live(root, { project, dsp, sound, onChange = () => {} }) {
  const find = (name) => root.querySelector(`[data-live-${name}]`);
  const [lamp, says, taken, heldSays, heldRows, check, figures, over, advice] = [
    "state",
    "says",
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
  let applying = 0;
  // What was last said of the blocks, in the backend's words.
  let told = "";
  // The check against ngspice: null, "going", or what it found.
  let held = null;
  let heldOf = null;
  let last = null;

  const query = () => `?project=${encodeURIComponent(project())}`;
  const playing = () => state?.playing === true;
  // Played by a process of the backend's, and not in this pane.
  const native = () => state?.asked?.engine === "native";
  const engine = () => sound()?.engine ?? null;

  function word() {
    if (failed) return ["bad", `cannot play live: ${failed}`, "failed"];
    if (!playing()) return ["ok", "stopped", "stopped"];
    if (native()) {
      const heard = state.heard;
      if (!heard) return ["run", "the native engine is starting", "loading"];
      if (heard.state === "failed") return ["bad", `cannot play live: ${heard.said ?? "the native engine stopped"}`, "failed"];
      if (heard.overruns > 0) {
        return ["warn", `playing live by the native engine, ${heard.overruns} ${heard.overruns === 1 ? "block" : "blocks"} late`, "playing"];
      }
      return ["run", "playing live by the native engine", "playing"];
    }
    if (loaded !== state.serial) return ["run", "loading", "loading"];
    const now = engine()?.state;
    if (now === "waiting") {
      return ["warn", "waiting for a click in this pane: a page may not make sound before one", "waiting for a click"];
    }
    const stats = engine()?.liveStats();
    if (stats?.failed) return ["bad", `cannot play live: ${stats.failed}`, "failed"];
    if (stats?.overruns > 0) {
      return ["warn", `playing live, ${stats.overruns} ${stats.overruns === 1 ? "block" : "blocks"} late`, "playing"];
    }
    return ["run", "playing live", "playing"];
  }

  function show() {
    root.hidden = state === null && made === null;
    const [kind, text, doing] = word();
    lamp.dataset.lamp = kind;
    lamp.textContent = text;
    lamp.dataset.doing = doing;
    says.textContent = playing() ? [made?.said, told].filter(Boolean).join(" · ") : "";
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
      heldSays.textContent = `Not held to ngspice: ${held.failed}`;
      heldSays.dataset.lamp = "warn";
      heldRows.replaceChildren();
    } else {
      heldSays.textContent = held.said;
      const meets = held.held.every((one) => one.meets) && (held.bent ?? []).every((one) => one.meets);
      heldSays.dataset.lamp = meets ? "ok" : "warn";
      heldSays.dataset.meets = String(meets);
      const levels = (all) => all.map((level) => (level === null ? "none" : level.toFixed(1))).join(" ");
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
          row.textContent = `${where}: fundamental ${one.fundamental.toFixed(3)} dB, harmonics ${one.harmonics.toFixed(3)} dB${one.meets ? "" : ", over the limit"}; distortion ${(100 * one.thd_live).toFixed(3)} % and ngspice's ${(100 * one.thd_ngspice).toFixed(3)} %; harmonics from the second, dB from the fundamental: ${levels(one.live)} and ngspice's ${levels(one.ngspice)}`;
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
    const player = engine();
    if (!player) return show();
    if (!playing()) {
      if (player.isLive) player.set({ playing: false });
      loaded = null;
      told = "";
      return show();
    }
    if (loaded === state.serial) return show();
    failed = null;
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
        rate: next.rate,
        module: () =>
          requestBytes(new URL("./pkg/daudio_live.wasm", import.meta.url).pathname).catch(() => {
            throw new Error("the live engine is not built: run tools/build-web.sh in the source tree, then reload");
          }),
      });
      if (mine !== applying) return;
      made = next;
      loaded = state.serial;
    } catch (error) {
      if (mine !== applying) return;
      failed = error.message;
    }
    show();
    // Each circuit is held to ngspice once, by itself, while it plays.
    if (made && heldOf !== made.shape) holdToNgspice();
  }

  async function refresh() {
    if (project() === null) {
      state = null;
      made = null;
      held = null;
      heldOf = null;
      return apply();
    }
    try {
      state = (await request(`/api/live${query()}`)).live;
    } catch {
      // No answer this once: what was asked is still so.
    }
    await apply();
  }

  async function change(op) {
    try {
      state = (await request("/api/live", { project: project(), ...op })).live;
      failed = null;
    } catch (error) {
      failed = error.message;
      state = state ? { ...state, playing: false } : null;
    }
    await apply();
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
      held = await request(`/api/live/check${query()}&rate=${made?.rate ?? RATE}${stepping}`, undefined, { limit: 300000 });
    } catch (error) {
      held = { failed: error.message };
    }
    heldOf = of;
    show();
  }
  check.addEventListener("click", holdToNgspice);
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
        }
      } catch {
        // Asked again in half a second.
      }
      return show();
    }
    const stats = engine()?.liveStats();
    const [, , doing] = word();
    if (!stats || (stats.mean === undefined && stats.before === undefined && !stats.failed)) return show();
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
        clipped: stats.clipped ?? 0,
        ...(Number.isFinite(stats.before) ? { before: stats.before } : {}),
        ...(stats.over > 0 ? { over: stats.over } : {}),
        ...(Number.isFinite(stats.solver) && stats.solver !== null ? { solver: stats.solver, most: stats.most ?? 0, held: stats.held ?? 0 } : {}),
        ...(stats.clock === "milliseconds" ? { coarse: true } : {}),
        ...(stats.failed ? { said: stats.failed } : {}),
      });
      told = answer.told ?? "";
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
    figures.textContent = `out: ${dsp.eng(found[4], "V")} rms, ${dsp.eng(found[5], "V")} peak`;
  }
  requestAnimationFrame(draw);

  show();
  return {
    refresh,
    turned,
    show,
    playing,
    start: (asked) => change({ op: "start", ...asked }),
    stop: () => change({ op: "stop" }),
    word: () => lamp.textContent,
    lampKind: () => lamp.dataset.lamp,
    state: () => ({ live: state, made, held, state: lamp.dataset.doing, told }),
    // The level of what is going out at a frequency, in dBV: for looking
    // in from outside.
    levelAt: (frequency) => (last ? dsp.at(last.x, last.y, frequency) : null),
  };
}
