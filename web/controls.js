// The face of the build: its knobs and switches, to turn while it is
// tried. Where the project has a box, each is where it is on the box's
// top; otherwise they are in a row. Turning one is a trial position,
// the same one the analysis pane's strip and `daudio circuit control
// --try` set: the backend holds it and every pane follows.
import { able } from "./lib/able.js";
import { events, hasToken, request } from "./lib/bench.js";
import { knobs } from "./lib/knobs.js";

const root = document.getElementById("page");
const find = (name) => root.querySelector(`[data-${name}]`);
const [title, lamp, state, face, row, keep, back, said] = [
  "project",
  "controls-state",
  "state",
  "face",
  "knobs",
  "controls-keep",
  "controls-back",
  "said",
].map(find);

let project = null;
// The top of the box, as the backend last said it, or null.
let top = null;

const made = knobs(row, { project: () => project, onState: show });

function mark(item) {
  const one = document.createElement("span");
  one.className = "on-face";
  one.dataset.kind = item.kind;
  one.dataset.item = item.what;
  // A footswitch and a lamp are drawn where they are. The circuit has
  // no bypass to switch, so the one is not pressed and the other is lit.
  one.title =
    item.kind === "lamp"
      ? "lamp: lit, the circuit is in"
      : item.kind === "footswitch"
        ? "footswitch: the circuit has no bypass for it to switch"
        : `${item.what}: ${item.kind}`;
  return one;
}

// Puts each knob that has a place on the box's top there, and leaves
// the others in the row.
function place() {
  const placed = new Set();
  face.hidden = top === null;
  if (top === null) return;
  const [across, down] = top.size;
  face.style.aspectRatio = `${across} / ${down}`;
  const at = (one, item) => {
    one.style.left = `${(100 * item.at[0]) / across}%`;
    one.style.top = `${(100 * item.at[1]) / down}%`;
  };
  for (const old of face.querySelectorAll(".on-face")) old.remove();
  for (const item of top.items) {
    const box = made.box(item.what);
    if (box) {
      at(box, item);
      if (box.parentElement !== face) face.append(box);
      placed.add(item.what);
    } else {
      const one = mark(item);
      at(one, item);
      face.append(one);
    }
  }
  for (const box of face.querySelectorAll(".knob")) {
    if (!placed.has(box.dataset.control)) box.remove();
  }
}

function show(answer) {
  place();
  const stored = answer.tried ? "" : "The controls are where they are stored: there is nothing tried.";
  able(keep, stored, "Store these positions in the circuit: one step, which can be undone");
  able(back, stored, "Put every control back where it is stored");
  lamp.dataset.lamp = answer.tried ? "warn" : "ok";
  lamp.textContent = answer.tried ? "trial positions: not stored" : "as stored";
  root.dataset.doing = answer.tried ? "tried" : "stored";
  said.textContent = answer.text ?? "";
  state.textContent =
    answer.error ?? (answer.controls.length === 0 && project !== null ? "This circuit has no controls." : "");
}

async function load() {
  title.textContent = project ?? "Controls";
  top = null;
  if (project === null) {
    state.textContent = "No project is selected.";
    return made.refresh();
  }
  try {
    top = (await request(`/api/controls?project=${encodeURIComponent(project)}`)).face ?? null;
  } catch {
    top = null;
  }
  // The knobs are made again for another box's face.
  delete row.dataset.shape;
  for (const box of face.querySelectorAll(".knob")) box.remove();
  await made.refresh();
}

keep.addEventListener("click", () => made.keep());
back.addEventListener("click", () => made.back());

if (!hasToken()) {
  state.textContent = "This page has no token. Open it with the address `daudio url controls` prints.";
} else {
  events(
    (event) => {
      if (event.type === "hello" || event.type === "project.selected") {
        project = event.data.project ?? null;
        load();
      } else if (event.data?.project !== project) {
        return;
      } else if (event.type === "controls.changed") {
        made.refresh();
      } else if (event.type === "circuit.changed") {
        load();
      }
    },
    (connected) => {
      if (!connected) state.textContent = "Waiting for the backend…";
    },
  );
}
