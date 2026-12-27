// The controls strip of the analysis pane: the circuit's knobs and
// switches, and what follows when one is turned.
//
// Turning one is a trial position, held by the backend. The runs the
// pane shows are then of other positions, and are made again: the
// quick ones (the figures at rest, the response) at once, a transient
// or a render when the knob has come to rest. A run is made again by
// its number, as it was made, so nothing here knows an analysis's
// settings. Until the new one arrives the old is shown, marked stale.
import { able } from "./lib/able.js";
import { cancel as cancelRuns, request, run as runIt } from "./lib/bench.js";
import { knobs } from "./lib/knobs.js";

const QUICK = ["op", "ac"];
const SLOW = ["tran", "render"];
// How long a knob is still before what is slow is run again.
const REST = 700;

// `root` is the strip. `project()` gives the project, `sound()` the
// player, and `held(ids)` is told the runs that are held as A, or null.
export function strip(root, { project, sound, held }) {
  const find = (name) => root.querySelector(`[data-${name}]`);
  const [lamp, keep, back, hold, release, follow, cancel, says] = [
    "controls-state",
    "controls-keep",
    "controls-back",
    "controls-hold",
    "controls-release",
    "controls-follow",
    "controls-cancel",
    "controls-says",
  ].map(find);
  // What is being run again, and whether a knob moved meanwhile.
  let going = null;
  let moved = false;
  let resting = 0;
  let failed = "";
  // The runs made here because a knob moved: while one is asked for,
  // and after that as the one that came next after the run it made
  // again, of its name and kind.
  let asking = 0;
  let remade = [];

  const made = knobs(find("knobs"), { project, onState: show });

  function show(answer = made.state()) {
    root.hidden = answer.controls.length === 0;
    const stored = answer.tried ? "" : "The knobs are where they are stored: turn one to try another position.";
    able(keep, stored);
    able(back, stored);
    // Whatever is being made here can be stopped: a quick run may be
    // waiting behind a long one.
    cancel.hidden = going === null;
    if (answer.error) failed = answer.error;
    if (going) {
      lamp.dataset.lamp = "run";
      lamp.textContent = going === "slow" ? "running again, the long ones" : "running again";
    } else if (answer.tried) {
      lamp.dataset.lamp = "warn";
      lamp.textContent = "trial positions: not stored";
    } else {
      lamp.dataset.lamp = "ok";
      lamp.textContent = "as stored";
    }
    root.dataset.doing = going ?? (answer.tried ? "tried" : "stored");
    says.textContent = failed;
    says.classList.toggle("bad", failed !== "");
  }

  const listed = async () =>
    (await request(`/api/sim/runs?project=${encodeURIComponent(project())}`)).runs.filter(
      (run) => run.again && !run.swept,
    );

  // Makes again the newest run of each of some kinds that is of other
  // positions than the ones that stand.
  async function again(kinds) {
    const runs = await listed();
    for (const kind of kinds) {
      const newest = runs.find((run) => run.kind === kind);
      if (!newest?.stale) continue;
      const playing = sound()?.state().playback;
      const wasHeard = playing?.playing && playing.a.id.split(/[.:]/)[0] === String(newest.id);
      asking += 1;
      try {
        await runIt({ project: project(), again: newest.id });
        remade = [...remade.slice(-11), { name: newest.name, kind: newest.kind, after: newest.id }];
      } finally {
        asking -= 1;
      }
      if (wasHeard) {
        // The sound that was playing was that render's: the new one's
        // takes its place, the same side heard and matched as it was.
        const now = (await request(`/api/play?project=${encodeURIComponent(project())}`)).sounds;
        const out = now.find((one) => one.id.endsWith(":out"));
        if (out) {
          // Asked for and not waited for: the sound is loaded in the
          // browser's own time (it may be waiting for a click before it
          // lets any sound out), and the strip is done when the run is.
          sound().change({
            op: "start",
            a: out.id,
            b: `${out.id.split(":")[0]}:in`,
            hear: playing.hear,
            matched: playing.matched,
            ...(playing.loop ? { loop: playing.loop } : {}),
          });
        }
      }
    }
  }

  async function run(which, kinds) {
    if (going) {
      moved = true;
      return;
    }
    going = which;
    failed = "";
    show();
    try {
      await again(kinds);
    } catch (error) {
      if (error.code !== "cancelled") failed = `Not run again: ${error.message}`;
    }
    going = null;
    show();
    if (moved) {
      moved = false;
      changed();
    }
  }

  // A knob moved, here or anywhere: what is shown is made again.
  function changed() {
    made.refresh();
    if (!follow.checked || project() === null) return;
    clearTimeout(resting);
    if (going === "slow") {
      // What is being made is of a position that is no longer: stop it.
      moved = true;
      cancelRuns(project());
      return;
    }
    run("quick", QUICK);
    resting = setTimeout(() => run("slow", SLOW), REST);
  }

  keep.addEventListener("click", () => made.keep());
  back.addEventListener("click", () => made.back());
  cancel.addEventListener("click", () => cancelRuns(project()));
  hold.addEventListener("click", async () => {
    // The newest run of each kind, as the knobs stand now, is A: what
    // is run after is laid over it.
    let runs;
    try {
      runs = (await request(`/api/sim/runs?project=${encodeURIComponent(project())}`)).runs;
    } catch (error) {
      failed = `Nothing is held: ${error.message}`;
      return show();
    }
    const ids = [...new Set([...QUICK, ...SLOW].map((kind) => runs.find((run) => run.kind === kind)?.id))].filter(
      (id) => id !== undefined,
    );
    if (ids.length === 0) {
      failed = "Nothing has run yet to hold: run the response first.";
      return show();
    }
    held(ids);
    hold.hidden = true;
    release.hidden = false;
    release.title = made
      .state()
      .controls.map((knob) => `${knob.name} ${knob.said}`)
      .join(" · ");
  });
  release.addEventListener("click", () => {
    held(null);
    hold.hidden = false;
    release.hidden = true;
  });
  find("knobs").addEventListener("sweep", async (event) => {
    // One thing at a time is made here: a sweep asked for while another
    // run of the strip is going waits for nothing and is not started,
    // and says so.
    if (going) {
      failed = "A run is going: press the sweep again when it has ended.";
      return show();
    }
    going = "slow";
    failed = "";
    show();
    try {
      await runIt({
        project: project(),
        settings: { name: `sweep-${event.detail.ref}`, kind: "ac", sweep: { control: event.detail.ref, steps: 5 } },
      });
    } catch (error) {
      if (error.code !== "cancelled") failed = `The sweep did not run: ${error.message}`;
    }
    going = null;
    show();
    // A knob that moved meanwhile is followed now.
    if (moved) {
      moved = false;
      changed();
    }
  });

  // Whether a run of a list is one that only follows a knob: the pane
  // leaves the view it shows for such a one.
  const follows = (run, list) =>
    asking > 0 ||
    remade.some(
      (was) =>
        run.name === was.name &&
        run.kind === was.kind &&
        run.id > was.after &&
        !list.some((other) => other.id > was.after && other.id < run.id && other.name === was.name && other.kind === was.kind),
    );

  return { refresh: made.refresh, changed, follows, knobs: made, state: () => ({ ...made.state(), doing: root.dataset.doing }) };
}
