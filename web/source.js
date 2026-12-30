// The source bar: what goes into the circuit, and one button that plays
// it through the circuit.
//
// Through the circuit is through its live model, as it plays, wherever
// one can be made of the circuit: nothing is waited for, and a knob
// turned is heard. ngspice's render of the same is the second key: the
// reference, which takes as long as ngspice takes. Where no live model
// can be made the first key says so and plays the render. What plays is
// always said to be the one or the other, and of the live model how far
// it is from ngspice, where that was checked.
//
// The bar starts nothing of its own. Live play is what the backend is
// asked (`/api/live`, as `daudio live start` asks it); a render is a
// `render` asked of the backend, as `daudio sim run` asks it, and then
// the playback the backend is asked for, as `daudio play start` asks
// it: so what an agent starts shows here, and what is started here an
// agent can stop. The level it shows is the DSP crate's, of the samples
// that are sounding.
import { able } from "./lib/able.js";
import { cancel as cancelRuns, request, run as runIt } from "./lib/bench.js";

const REMEMBERED = "/api/ui/source";
const KINDS = ["generator", "sound", "clip"];
// How far down the meter goes, in decibels under full scale.
const FLOOR = -60;

// `root` is the bar. `project()` gives the selected project; `dsp` is
// the DSP crate, or null when it is not built; `panels` are the
// sections under the bar, by kind; `sound()` gives the player,
// `generator()` and `library()` the two panels once they are there.
export async function source(root, { project, dsp, panels, sound, generator, library, live = () => null }) {
  const find = (name) => root.querySelector(`[data-${name}]`);
  const [says, through, alone, stop, cancel, matched, loopShown, loopAll, lamp, readout] = [
    "source-says",
    "play-through",
    "play-alone",
    "source-stop",
    "source-cancel",
    "source-matched",
    "source-loop-shown",
    "source-loop-all",
    "source-state",
    "source-readout",
  ].map(find);
  const time = find("source-time");
  const liveKey = find("play-live");
  const kinds = [...root.querySelectorAll("[data-kind]")];
  const sides = [...root.querySelectorAll("[data-source-hear]")];
  const [meter, meterRms, meterPeak, meterSays] = ["meter", "meter-rms", "meter-peak", "meter-says"].map(find);
  const clipList = panels.clip.querySelector("[data-clip-list]");
  const clipPreview = panels.clip.querySelector("[data-clip-preview]");
  const clipSays = panels.clip.querySelector("[data-clip-says]");
  const clipLamp = panels.clip.querySelector("[data-clips-state]");

  let kind = "generator";
  let clips = [];
  // A render that is going: when it began, and its clock.
  let rendering = null;
  let failed = null;
  // Why the render plays where the live model was asked for, and how
  // long the last render here took, in seconds.
  let instead = null;
  let took = null;

  // The project's clips, as the backend lists them.
  async function readClips(choose) {
    const was = choose ?? clipList.value;
    try {
      clips = project() === null ? [] : (await request(`/api/audio?project=${encodeURIComponent(project())}`)).clips;
    } catch {
      clips = [];
    }
    clipList.replaceChildren(...clips.map((clip) => new Option(clip.line, clip.file)));
    clipList.value = clips.some((clip) => clip.file === was) ? was : (clips[0]?.file ?? "");
    clipLamp.dataset.lamp = "ok";
    clipLamp.textContent = clips.length === 1 ? "1 clip" : `${clips.length} clips`;
    clipSays.textContent =
      clips.length === 0
        ? "This project has no clips yet. Choose Sound and press Copy to the project's clips, or keep a file in the project's audio/ folder."
        : "";
    show();
  }
  const clip = () => clips.find((one) => one.file === clipList.value) ?? null;

  // What would go in, as an analysis writes it, and what to call it;
  // null with the reason when there is nothing to play yet.
  function chosen() {
    if (project() === null) return { why: "No project is selected." };
    if (kind === "generator") {
      const panel = generator();
      if (!panel || panel.said() === "") return { why: "The generator's settings make no signal yet." };
      const settings = { signal: panel.signal() };
      if (panel.time() !== "") settings.time = panel.time();
      return { settings, said: panel.said(), needsRender: true };
    }
    if (kind === "sound") {
      const record = library()?.chosen();
      if (!record) return { why: "No sound is chosen: pick one in the list below." };
      if (!record.present) return { why: `The file of ${record.name} is not here.` };
      const { name: _, kind: __, ...settings } = library().settings("render");
      return { settings, said: `${record.name}, ${record.instrument}, ${record.capture}`, alone: `sound:${record.name}` };
    }
    const one = clip();
    if (!one) return { why: "This project has no clip to play." };
    if (!one.plays) return { why: one.line };
    return { settings: { signal: { kind: "clip", file: one.file } }, said: one.line, alone: `clip:${one.file}` };
  }

  function show() {
    for (const button of kinds) button.setAttribute("aria-pressed", String(button.dataset.kind === kind));
    for (const name of KINDS) panels[name].hidden = name !== kind || (name !== "clip" && panels[name].dataset.ready !== "yes");
    const what = chosen();
    says.textContent = what.said ?? what.why;
    says.classList.toggle("none", what.said === undefined);
    const player = sound();
    const { playback } = player?.state() ?? {};
    const playing = playback?.playing === true;
    const busy = rendering !== null;
    // What can be pressed, each with its reason where it cannot: said
    // here from the state, and nowhere else.
    const unbuilt = player ? "" : "There is no sound: the analysis code is not built. Run tools/build-web.sh and reload.";
    const cannot = unbuilt || (busy ? "A render is going: wait for it, or press Cancel." : (what.why ?? ""));
    able(
      through,
      cannot,
      `ngspice runs the circuit with the source, and what came out is played with what went in: the reference the live model is held to, which takes as long as ngspice takes.${took === null ? "" : ` The last render here took ${took} s.`}`,
    );
    able(
      alone,
      cannot,
      what.needsRender ? "The generator's signal is made by the same run: it is rendered first, and then heard as it went in." : "",
    );
    const isLive = live()?.playing() === true;
    able(
      liveKey,
      unbuilt || (live() ? cannot : "Live play is not there yet."),
      "The source goes through the circuit's live model as it plays, round and round: turn a knob and hear it. Nothing is rendered. Where no live model can be made of the circuit, ngspice's render is played, and that is said.",
    );
    liveKey.setAttribute("aria-pressed", String(isLive));
    able(stop, unbuilt || (playing || isLive ? "" : "Nothing is playing."));
    cancel.hidden = !busy;
    const both = Boolean(playback?.b);
    const one = unbuilt || (both ? "" : "There is one sound only: Render with ngspice gives what went in and what came out.");
    for (const button of sides) {
      able(button, one);
      button.setAttribute("aria-pressed", String(both && button.dataset.sourceHear === playback.hear));
    }
    able(matched, one);
    matched.checked = playback?.matched === true;
    able(loopShown, unbuilt || (player.loopShownWhy() ?? ""));
    able(loopAll, unbuilt || (playback?.loop ? "" : "No stretch is gone round: the whole sound plays."));
    if (busy) {
      lamp.dataset.lamp = "run";
      lamp.textContent = `rendering, ${Math.round((performance.now() - rendering.began) / 1000)} s`;
    } else if (failed) {
      lamp.dataset.lamp = "bad";
      lamp.textContent = failed;
    } else if (isLive) {
      lamp.dataset.lamp = live().lampKind() ?? "run";
      lamp.textContent = live().word();
    } else if (player) {
      lamp.dataset.lamp = player.lampKind() ?? "ok";
      lamp.textContent = player.word();
    } else {
      lamp.dataset.lamp = "warn";
      lamp.textContent = "no sound: the analysis code is not built";
    }
    lamp.dataset.doing = busy ? "rendering" : failed ? "failed" : (player?.state().state ?? "");
    able(clipPreview, unbuilt || (clip()?.plays ? "" : (clip()?.line ?? "This project has no clip to play.")));
    // Its room is kept (style.css): what does not fit there is whole
    // in its title.
    // Which it is that plays: the live model, with how far it is from
    // ngspice, or ngspice's render.
    const rendered = playing && playback.b ? ["ngspice's render"] : [];
    readout.textContent = isLive
      ? `the circuit's live model: ${live().heldSaid()}`
      : [instead, ...(playing ? [...rendered, ...(playback.says ?? []).slice(1)] : [])].filter(Boolean).join(" · ");
    readout.title = readout.textContent;
  }

  // Renders what is chosen, if that has not been rendered, and says the
  // sounds it gave: what came out and what went in.
  async function rendered(what) {
    const began = performance.now();
    rendering = { began, clock: setInterval(show, 1000) };
    failed = null;
    show();
    try {
      await runIt({
        project: project(),
        settings: {
          name: "play",
          kind: "render",
          ...what.settings,
          ...(time.value.trim() === "" ? {} : { time: time.value.trim() }),
        },
      });
      const listed = (await request(`/api/play?project=${encodeURIComponent(project())}`)).sounds;
      const out = listed.find((one) => one.id.endsWith(":out"));
      if (!out) throw new Error("the render gave no sound");
      const run = out.id.split(":")[0];
      took = Math.max(1, Math.round((performance.now() - began) / 1000));
      return { out: out.id, into: `${run}:in` };
    } finally {
      clearInterval(rendering.clock);
      rendering = null;
      show();
    }
  }

  async function play(side) {
    // Inside the click, so that the browser lets the sound out.
    sound()?.engine.unlock();
    const what = chosen();
    if (!what.settings || rendering !== null) return;
    try {
      if (side === "alone" && what.alone) {
        await sound().change({ op: "start", a: what.alone });
      } else {
        const made = await rendered(what);
        await sound().change({
          op: "start",
          a: made.out,
          b: made.into,
          hear: side === "alone" ? "b" : "a",
          matched: matched.checked,
        });
      }
    } catch (error) {
      failed = error.code === "cancelled" ? "cancelled" : `did not render: ${error.message}`;
    }
    show();
  }

  through.addEventListener("click", () => {
    instead = null;
    play("through");
  });
  alone.addEventListener("click", () => {
    instead = null;
    play("alone");
  });
  stop.addEventListener("click", () => (live()?.playing() ? live().stop() : sound().change({ op: "stop" })));
  liveKey.addEventListener("click", async () => {
    // Inside the click, so that the browser lets the sound out.
    sound()?.engine.unlock();
    const what = chosen();
    if (!what.settings?.signal || !live()) return;
    failed = null;
    instead = null;
    // Live, wherever a live model can be made of the circuit as it
    // stands. Where none can, that is said with the reason, and
    // ngspice's render of the same is played.
    const why = await live().start({
      signal: what.settings.signal,
      ...(time.value.trim() === "" ? {} : { time: time.value.trim() }),
    });
    if (why === null) return;
    // The backend marks a name with backticks, for a terminal.
    instead = `No live model can be made of this circuit (${why.replaceAll("`", "")}): ngspice's render is played instead`;
    await play("through");
  });
  cancel.addEventListener("click", () => cancelRuns(project()));
  for (const button of sides) {
    button.addEventListener("click", () => sound().change({ op: "hear", side: button.dataset.sourceHear }));
  }
  matched.addEventListener("change", () => {
    if (sound()?.state().playback?.b) sound().change({ op: "match", matched: matched.checked });
  });
  loopShown.addEventListener("click", () => sound().loopShown());
  loopAll.addEventListener("click", () => sound().loop(null));
  for (const button of kinds) {
    button.addEventListener("click", () => {
      kind = button.dataset.kind;
      failed = null;
      instead = null;
      request(REMEMBERED, { kind, time: time.value.trim() }).catch(() => {});
      show();
    });
  }
  time.addEventListener("change", () => request(REMEMBERED, { kind, time: time.value.trim() }).catch(() => {}));
  clipList.addEventListener("change", show);
  clipPreview.addEventListener("click", () => {
    sound()?.engine.unlock();
    if (clip()) preview(`clip:${clip().file}`);
  });

  // Hears a sound as it is, through nothing.
  function preview(id) {
    sound()?.engine.unlock();
    failed = null;
    return sound()?.change({ op: "start", a: id });
  }

  // The level of what is sounding: the highest sample and the root mean
  // square of the block that is going out, against full scale.
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  let last = 0;
  function measure(now) {
    requestAnimationFrame(measure);
    // Ten times a second is enough to read, and all there is when
    // motion is to be spared.
    if (now - last < (still.matches ? 250 : 50)) return;
    last = now;
    const block = dsp ? sound()?.engine.block() : null;
    if (!block) {
      meterRms.style.width = "0";
      meterPeak.style.left = "0";
      meterPeak.hidden = true;
      meterSays.textContent = "";
      meter.removeAttribute("aria-valuenow");
      delete meter.dataset.over;
      return;
    }
    const found = dsp.level_of(Float64Array.from(block));
    const [rms, peak] = [dsp.decibels(found[3]), dsp.decibels(found[5])];
    const along = (level) => `${Math.max(0, Math.min(1, (level - FLOOR) / -FLOOR)) * 100}%`;
    meterRms.style.width = along(rms);
    meterPeak.style.left = along(peak);
    meterPeak.hidden = false;
    meter.setAttribute("aria-valuenow", Number.isFinite(rms) ? rms.toFixed(1) : String(FLOOR));
    meter.dataset.rms = String(found[3]);
    meter.dataset.over = String(found[5] >= 1);
    const figure = (level) => (Number.isFinite(level) ? level.toFixed(1) : "−∞");
    meterSays.textContent = `${figure(rms)} dBFS rms, peak ${figure(peak)}${found[5] >= 1 ? " · at full scale" : ""}`;
  }
  requestAnimationFrame(measure);

  const remembered = await request(REMEMBERED).catch(() => null);
  if (KINDS.includes(remembered?.value?.kind)) kind = remembered.value.kind;
  if (typeof remembered?.value?.time === "string") time.value = remembered.value.time;
  root.hidden = false;
  await readClips();

  return {
    show,
    preview,
    readClips,
    choose: (next) => {
      kind = next;
      show();
    },
    kind: () => kind,
    projectChanged: () => readClips(),
  };
}
