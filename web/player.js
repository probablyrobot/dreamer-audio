// The sound panel: play what a render gave, or two sounds in time with
// each other to switch between, round a stretch, until stopped.
//
// The backend holds what is to be played, so that a command or an agent
// can start and stop it too; this panel does what the backend says and
// tells it what it is doing. What is said of a sound's level comes from
// the backend, and the samples are read by the DSP crate.
import { able } from "./lib/able.js";
import { request, requestBytes } from "./lib/bench.js";
import { Player } from "./lib/player.js";

// `root` is the panel's element. `project()` gives the selected project,
// `dsp` is the DSP crate, `shown()` gives `{ run, range }`: the kept run
// the scope draws and the stretch of it that is in view, and
// `onRegion(region)` is told the stretch that is gone round.
export function player(root, { project, dsp, shown, onRegion, onChange = () => {} }) {
  const find = (name) => root.querySelector(`[data-${name}]`);
  const [lamp, soundA, soundB, play, stop, matched, loopShown, loopAll, says] = [
    "play-state",
    "sound-a",
    "sound-b",
    "play",
    "stop",
    "matched",
    "loop-shown",
    "loop-all",
    "play-says",
  ].map(find);
  const sides = [...root.querySelectorAll("[data-hear]")];
  // `?engine=buffer` in the page's address asks for the other engine.
  const prefer = new URLSearchParams(location.search).get("engine") ?? "worklet";
  const engine = new Player({ prefer, onState: () => told() });

  let sounds = [];
  let playback = null;
  // What a start will ask for, until something is playing.
  const want = { hear: "a", matched: false, region: null };
  // id -> { rate, samples }, read once.
  const read = new Map();
  let loaded = null;
  let applying = 0;
  let failed = null;

  const query = () => `?project=${encodeURIComponent(project())}`;

  async function sound(id) {
    if (!read.has(id)) {
      const bytes = await requestBytes(`/api/play/sound${query()}&id=${encodeURIComponent(id)}`);
      const held = dsp.sound(bytes);
      read.set(id, { rate: held.rate, samples: held.samples });
      held.free();
    }
    return read.get(id);
  }

  const now = () => ({
    hear: playback?.hear ?? want.hear,
    matched: playback?.matched ?? want.matched,
    region: playback ? (playback.loop ?? null) : want.region,
  });

  function show() {
    root.hidden = sounds.length === 0;
    const state = now();
    const playing = playback?.playing === true;
    const fill = (select, chosen, first) => {
      const was = chosen ?? select.value;
      select.replaceChildren(
        ...first,
        ...sounds.map((one) => new Option(`${one.id}  ${one.name}, ${one.what}${one.stale ? " (stale)" : ""}`, one.id)),
      );
      select.value = [...select.options].some((option) => option.value === was) ? was : select.options[0]?.value ?? "";
    };
    fill(soundA, playback?.a.id, []);
    fill(soundB, playback ? (playback.b?.id ?? "") : undefined, [new Option("nothing", "")]);
    const noB = soundB.value === "" ? "Nothing is chosen as B: choose a second sound to hear it." : "";
    for (const button of sides) {
      button.setAttribute("aria-pressed", String(button.dataset.hear === state.hear));
      able(button, button.dataset.hear === "b" ? noB : "");
    }
    matched.checked = state.matched;
    able(matched, noB);
    able(stop, playing ? "" : "Nothing is playing.");
    able(loopAll, state.region === null ? "No stretch is gone round: the whole sound plays." : "");
    able(loopShown, loopShownWhy() ?? "");
    onRegion(state.region);
    told();
  }

  // The lamp and its word, and what is played in the backend's words.
  function told() {
    const playing = playback?.playing === true;
    const state = failed ? "failed" : playing ? engine.state : "stopped";
    const [kind, word] = {
      playing: ["run", `playing, ${engine.engineName}`],
      waiting: ["warn", "waiting for a click in this pane: a page may not make sound before one"],
      stopped: ["ok", "stopped"],
      failed: ["bad", `cannot play: ${failed ?? engine.said ?? ""}`],
    }[state];
    lamp.dataset.lamp = kind;
    lamp.textContent = word;
    lamp.dataset.state = state;
    onChange();
    const lines = playback?.says ?? [];
    const at = playing && state === "playing" ? ` · at ${dsp.eng(engine.position(), "s")}` : "";
    says.textContent = lines.length === 0 ? "" : `${lines.slice(1).join(" · ")}${at}`;
    return state;
  }

  // Does what the backend says is to be played.
  async function apply() {
    const mine = ++applying;
    failed = null;
    if (!playback || !playback.playing) {
      // What is played live is the live section's to stop.
      if (!engine.isLive) engine.set({ playing: false });
      return;
    }
    const settings = {
      side: playback.hear === "b" && playback.b ? 1 : 0,
      gains: playback.gains,
      region: playback.loop ?? null,
    };
    const key = [playback.started, playback.a.id, playback.b?.id ?? ""].join("|");
    try {
      // After live play the sounds are given again: its engine took
      // the place of theirs.
      if (key !== loaded || engine.isLive) {
        const held = await Promise.all([playback.a, playback.b].filter(Boolean).map((one) => sound(one.id)));
        if (mine !== applying) return;
        await engine.load(
          held.map((one) => one.samples),
          held[0].rate,
        );
        if (mine !== applying) return;
        loaded = key;
        engine.set({ ...settings, playing: true, restart: true });
      } else engine.set({ ...settings, playing: true });
    } catch (error) {
      failed = error.message;
    }
    told();
    hear();
  }

  // Tells the backend what this pane is doing with what it was asked.
  function hear() {
    if (!playback?.playing) return;
    const state = told();
    request("/api/play/heard", {
      serial: playback.serial,
      state,
      engine: engine.engineName,
      position: engine.position(),
      ...(failed ? { said: failed } : {}),
    }).catch(() => {});
  }
  setInterval(hear, 500);

  async function refresh() {
    if (project() === null) {
      sounds = [];
      playback = null;
      loaded = null;
      read.clear();
      if (!engine.isLive) engine.set({ playing: false });
      return show();
    }
    try {
      const answer = await request(`/api/play${query()}`);
      sounds = answer.sounds;
      playback = answer.playback;
    } catch {
      // No answer this once: what was listed and what was playing are
      // still so, and are asked about again with the next event.
    }
    // A sound that is no longer listed or played is no longer held.
    const played = [playback?.a.id, playback?.b?.id];
    for (const id of read.keys()) {
      if (!sounds.some((one) => one.id === id) && !played.includes(id)) read.delete(id);
    }
    show();
    await apply();
  }

  async function change(op) {
    try {
      playback = await request("/api/play", { project: project(), ...op });
      failed = null;
    } catch (error) {
      failed = error.message;
    }
    show();
    await apply();
  }

  const start = () =>
    change({
      op: "start",
      a: soundA.value,
      ...(soundB.value === "" ? {} : { b: soundB.value }),
      hear: soundB.value === "" ? "a" : now().hear,
      matched: now().matched && soundB.value !== "",
      ...(now().region ? { loop: now().region } : {}),
    });

  play.addEventListener("click", () => {
    // Inside the click, so that the browser lets the sound out.
    engine.unlock();
    start();
  });
  stop.addEventListener("click", () => change({ op: "stop" }));
  for (const select of [soundA, soundB]) {
    select.addEventListener("change", () => (playback?.playing ? start() : show()));
  }
  for (const button of sides) {
    button.addEventListener("click", () => {
      const side = button.dataset.hear;
      if (playback) return change({ op: "hear", side });
      want.hear = side;
      show();
    });
  }
  matched.addEventListener("change", () => {
    if (playback) return change({ op: "match", matched: matched.checked });
    want.matched = matched.checked;
    show();
  });

  // Goes round a stretch, or with null the whole sound.
  function loop(region) {
    if (playback) return change({ op: "loop", ...(region ? { region } : {}) });
    want.region = region;
    show();
  }
  loopShown.addEventListener("click", () => {
    const { range } = shown();
    if (range) loop([Math.max(0, range[0]), range[1]]);
  });
  loopAll.addEventListener("click", () => loop(null));

  // Whether the scope shows a stretch of the sound that is A: only then
  // is what it shows a stretch to go round.
  // Why it cannot be gone round, or null: worked out from what is
  // shown and what is A each time it is asked, and kept nowhere.
  function loopShownWhy() {
    const { run, range } = shown();
    const a = sounds.find((one) => one.id === soundA.value);
    if (!a) return "There is no sound yet: play something through the circuit.";
    if (!range || run === undefined) return "The scope shows nothing: open the scope's view of the sound.";
    if (a.id.split(/[.:]/)[0] !== String(run)) return "The scope shows another run than the sound that is A.";
    return null;
  }
  function scopeMoved() {
    able(loopShown, loopShownWhy() ?? "");
    onChange();
  }

  return {
    refresh,
    loop,
    scopeMoved,
    engine,
    // For the source bar: the same askings the panel's own buttons make.
    change,
    loopShownWhy,
    loopShown: () => {
      const { range } = shown();
      if (range && loopShownWhy() === null) loop([Math.max(0, range[0]), range[1]]);
    },
    word: () => lamp.textContent,
    lampKind: () => lamp.dataset.lamp,
    state: () => ({ playback, sounds, state: lamp.dataset.state }),
  };
}
