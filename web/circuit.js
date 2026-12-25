// The circuit canvas: the selected project's circuit, drawn from the
// pieces the backend makes of it. Read only. A change replaces only the
// pieces that differ.
import { events, hasToken, request } from "./lib/bench.js";
import { fit, pan, pointAt, zoom } from "./lib/view.js";

const root = document.getElementById("page");
const canvas = root.querySelector("[data-canvas]");
const sceneGroup = root.querySelector("[data-scene]");
const projectName = root.querySelector("[data-project]");
const problems = root.querySelector("[data-problems]");
const state = root.querySelector("[data-state]");
const info = root.querySelector("[data-info]");
const sceneStyle = document.querySelector("[data-scene-style]");

let project = null;
let circuit = null;
let scene = null;
// key -> { svg, node }: what is drawn now.
const drawn = new Map();
let view = { x: 0, y: 0, w: 100, h: 100 };
// Whether the user has moved the view since it was last fitted.
let moved = false;
let pinned = null;
let asked = 0;

function pane() {
  const box = canvas.getBoundingClientRect();
  return { width: box.width, height: box.height };
}

function show(next) {
  view = next;
  canvas.setAttribute("viewBox", `${view.x} ${view.y} ${view.w} ${view.h}`);
}

function limits() {
  const [left, top, right, bottom] = scene?.bounds ?? [0, 0, 100, 100];
  return { min: 8, max: 4 * Math.max(right - left, bottom - top, 20) };
}

function fitAll() {
  if (!scene) return;
  moved = false;
  show(fit(scene.bounds, pane()));
}

function parse(svg) {
  const parsed = new DOMParser().parseFromString(
    `<svg xmlns="http://www.w3.org/2000/svg">${svg}</svg>`,
    "image/svg+xml",
  );
  return document.importNode(parsed.documentElement.firstElementChild, true);
}

function flash(node) {
  node.classList.add("changed");
  setTimeout(() => node.classList.remove("changed"), 2500);
}

// Draws the scene, touching only the pieces whose markup differs from what
// is there. `announce` highlights them for a moment.
function draw(items, announce) {
  const keys = new Set(items.map((item) => item.key));
  for (const [key, piece] of drawn) {
    if (!keys.has(key)) {
      piece.node.remove();
      drawn.delete(key);
    }
  }
  let before = null;
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    let piece = drawn.get(item.key);
    if (!piece || piece.svg !== item.svg) {
      const node = parse(item.svg);
      if (piece) piece.node.replaceWith(node);
      piece = { svg: item.svg, node };
      drawn.set(item.key, piece);
      if (announce) flash(node);
    }
    // In the scene's order; a node already in place is not moved.
    if (piece.node.parentNode !== sceneGroup || piece.node.nextSibling !== before) {
      sceneGroup.insertBefore(piece.node, before);
    }
    before = piece.node;
  }
}

function clear(message) {
  for (const piece of drawn.values()) piece.node.remove();
  drawn.clear();
  scene = null;
  circuit = null;
  pinned = null;
  describe(null);
  problems.textContent = "";
  state.textContent = message;
}

async function load(announce) {
  const mine = ++asked;
  if (project === null) {
    projectName.textContent = "";
    clear("No project selected.");
    return;
  }
  let answer;
  try {
    answer = await request(`/api/circuit?project=${encodeURIComponent(project)}`);
  } catch (error) {
    if (mine === asked) clear(error.message);
    return;
  }
  if (mine !== asked) return;
  projectName.textContent = project;
  if (answer.error) {
    clear(`The circuit cannot be read: ${answer.error}`);
    return;
  }
  const first = scene === null;
  circuit = answer.circuit;
  scene = answer.scene;
  if (sceneStyle.textContent !== answer.style) sceneStyle.textContent = answer.style;
  draw(scene.items, announce && !first);
  state.textContent = circuit.components.length === 0 ? "Nothing in this circuit yet." : "";
  const count = answer.problems.length;
  problems.textContent = count === 0 ? "" : `${count} problem${count === 1 ? "" : "s"}`;
  problems.title = answer.problems.map((problem) => `${problem.at}: ${problem.message}`).join("\n");
  if (first || !moved) fitAll();
  if (pinned && !drawn.has(pinned)) pinned = null;
  describe(pinned);
}

// What is known about a component, for the panel.
function describe(key) {
  for (const node of sceneGroup.querySelectorAll(".selected")) node.classList.remove("selected");
  const reference = key?.startsWith("component:") ? key.slice("component:".length) : null;
  const component = circuit?.components.find((candidate) => candidate.ref === reference);
  if (!component) {
    info.hidden = true;
    info.replaceChildren();
    return;
  }
  drawn.get(key)?.node.classList.add("selected");
  const stage = circuit.stages.find((candidate) => candidate.id === component.stage);
  const control = circuit.controls.find((candidate) => component.ref.startsWith(candidate.ref));
  const rows = [
    [component.ref, component.kind.replaceAll("_", " ")],
    ["value", component.value],
    ["model", component.model],
    ["part", component.part],
    ["stage", stage?.name],
    [control?.name, control === undefined ? undefined : String(control.setting)],
    ...Object.entries(component.pins).map(([pin, net]) => [`pin ${pin}`, net ?? "not connected"]),
  ].filter(([term, value]) => term && value !== undefined && value !== null);
  info.replaceChildren(
    ...rows.flatMap(([term, value]) => {
      const dt = document.createElement("dt");
      dt.textContent = term;
      const dd = document.createElement("dd");
      dd.textContent = value;
      return [dt, dd];
    }),
  );
  info.hidden = false;
}

// Brings one piece into view and marks it for a moment.
function pointAtPiece(key) {
  const item = scene?.items.find((candidate) => candidate.key === key);
  if (!item) return;
  moved = true;
  const [left, top, right, bottom] = item.bounds;
  // With enough around it to see where it is.
  const margin = Math.max(8, (right - left) * 0.3, (bottom - top) * 0.3);
  show(fit(item.bounds, pane(), margin));
  const piece = drawn.get(key);
  if (piece) flash(piece.node);
  if (key.startsWith("component:")) {
    pinned = key;
    describe(key);
  }
}

function keyOf(target) {
  return target.closest?.("[data-key]")?.dataset.key ?? null;
}

canvas.addEventListener("pointerover", (event) => {
  if (pinned) return;
  const key = keyOf(event.target);
  describe(key?.startsWith("component:") ? key : null);
});

let drag = null;
canvas.addEventListener("pointerdown", (event) => {
  drag = { x: event.clientX, y: event.clientY, travelled: 0, key: keyOf(event.target) };
  canvas.setPointerCapture(event.pointerId);
});
canvas.addEventListener("pointermove", (event) => {
  if (!drag) return;
  const dx = event.clientX - drag.x;
  const dy = event.clientY - drag.y;
  drag.travelled += Math.abs(dx) + Math.abs(dy);
  drag.x = event.clientX;
  drag.y = event.clientY;
  if (drag.travelled > 3) {
    moved = true;
    show(pan(view, -dx, -dy, pane()));
  }
});
canvas.addEventListener("pointerup", (event) => {
  canvas.releasePointerCapture(event.pointerId);
  // A press without a drag is a click: it pins a component's details, or
  // lets go of them.
  if (drag && drag.travelled <= 3) {
    pinned = drag.key?.startsWith("component:") ? drag.key : null;
    describe(pinned);
  }
  drag = null;
});

canvas.addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    moved = true;
    const box = canvas.getBoundingClientRect();
    if (event.ctrlKey || event.metaKey) {
      // A pinch, or the wheel with a modifier: zoom about the pointer.
      const at = pointAt(view, event.clientX - box.left, event.clientY - box.top, pane());
      show(zoom(view, Math.exp(-event.deltaY / 200), at, limits()));
    } else {
      show(pan(view, event.deltaX, event.deltaY, pane()));
    }
  },
  { passive: false },
);

document.addEventListener("keydown", (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  const centre = { x: view.x + view.w / 2, y: view.y + view.h / 2 };
  const step = 60;
  const moves = {
    ArrowLeft: [-step, 0],
    ArrowRight: [step, 0],
    ArrowUp: [0, -step],
    ArrowDown: [0, step],
  };
  if (event.key === "f" || event.key === "0") fitAll();
  else if (event.key === "+" || event.key === "=") show(zoom(view, 1.25, centre, limits()));
  else if (event.key === "-") show(zoom(view, 0.8, centre, limits()));
  else if (event.key === "Escape") describe((pinned = null));
  else if (moves[event.key]) show(pan(view, ...moves[event.key], pane()));
  else return;
  if (event.key !== "f" && event.key !== "0" && event.key !== "Escape") moved = true;
  event.preventDefault();
});

root.querySelector("[data-fit]").addEventListener("click", fitAll);
new ResizeObserver(() => {
  if (!scene) return;
  if (moved) show(fit([view.x, view.y, view.x + view.w, view.y + view.h], pane()));
  else fitAll();
}).observe(canvas);

if (!hasToken()) {
  state.textContent = "Opened without a token. Run `daudio up`.";
} else {
  events(
    (event) => {
      if (event.type === "hello" || event.type === "project.selected") {
        const next = event.data.project ?? null;
        if (next !== project || event.type === "hello") {
          project = next;
          clear("");
          load(false);
        }
      } else if (event.type === "circuit.changed" && event.data.project === project) {
        load(true);
      } else if (event.type === "circuit.show") {
        pointAtPiece(event.data.key);
      }
    },
    (connected) => {
      if (!connected) state.textContent = "Waiting for the backend…";
    },
  );
}
