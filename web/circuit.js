// The circuit canvas: the selected project's circuit, drawn from the
// pieces the backend makes of it. Read only. A change replaces only the
// pieces that differ. What the last run at rest found lies over it, in
// pieces the backend makes too.
import { events, hasToken, request } from "./lib/bench.js";
import { fit, pan, pointAt, zoom } from "./lib/view.js";

const root = document.getElementById("page");
const canvas = root.querySelector("[data-canvas]");
const sceneGroup = root.querySelector("[data-scene]");
const overlayGroup = root.querySelector("[data-overlay]");
const resultsLine = root.querySelector("[data-results]");
const voltages = root.querySelector("[data-voltages]");
const resultsStyle = document.querySelector("[data-results-style]");
const projectName = root.querySelector("[data-project]");
const problems = root.querySelector("[data-problems]");
const state = root.querySelector("[data-state]");
const info = root.querySelector("[data-info]");
const sceneStyle = document.querySelector("[data-scene-style]");
const grid = root.querySelector("[data-grid]");
const gridPattern = root.querySelector("[data-grid-pattern]");
const gridDot = root.querySelector("[data-grid-dot]");
const sheet = root.querySelector("[data-sheet]");
const pointerAt = root.querySelector("[data-at]");
const zoomLevel = root.querySelector("[data-zoom]");
const counts = root.querySelector("[data-count]");

let project = null;
let circuit = null;
let scene = null;
// key -> { svg, node }: what is drawn now, and what lies over it.
const drawn = new Map();
const laid = new Map();
// What the last run at rest found, or null.
let results = null;
// What there is to read about each component's part: its datasheet and
// its references, by component.
let reading = {};
// The key the panel describes, if it describes one.
let shown = null;
let view = { x: 0, y: 0, w: 100, h: 100 };
// Whether the user has moved the view since it was last fitted.
let moved = false;
let pinned = null;
// The keys of the components another pane picked out: a line of the
// bill of materials.
let picked = [];
let asked = 0;

function pane() {
  const box = canvas.getBoundingClientRect();
  return { width: box.width, height: box.height };
}

function show(next) {
  view = next;
  canvas.setAttribute("viewBox", `${view.x} ${view.y} ${view.w} ${view.h}`);
  rule();
}

// The grid behind the drawing: a dot at every step, or at every fifth or
// tenth when steps are too small to tell apart, so that it thins out as
// the view widens. And how large a step is, for the status line.
function rule() {
  const pixels = pane().width / view.w;
  const every = pixels >= 9 ? 1 : pixels >= 2.5 ? 5 : 10;
  for (const name of ["width", "height"]) gridPattern.setAttribute(name, every);
  for (const name of ["x", "y"]) gridPattern.setAttribute(name, -every / 2);
  for (const name of ["cx", "cy"]) gridDot.setAttribute(name, every / 2);
  // A dot is about a pixel, whatever the zoom.
  gridDot.setAttribute("r", Math.min(0.7 / pixels, every / 4));
  grid.setAttribute("x", view.x);
  grid.setAttribute("y", view.y);
  grid.setAttribute("width", view.w);
  grid.setAttribute("height", view.h);
  zoomLevel.textContent = Number.isFinite(pixels) ? `${pixels.toFixed(1)} px/step` : "";
  zoomLevel.dataset.grid = String(every);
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

// Draws pieces into a group, touching only the ones whose markup differs
// from what is there. `announce` highlights them for a moment.
function draw(items, announce, group = sceneGroup, pieces = drawn) {
  const keys = new Set(items.map((item) => item.key));
  for (const [key, piece] of pieces) {
    if (!keys.has(key)) {
      piece.node.remove();
      pieces.delete(key);
    }
  }
  let before = null;
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const item = items[index];
    let piece = pieces.get(item.key);
    if (!piece || piece.svg !== item.svg) {
      const node = parse(item.svg);
      if (piece) piece.node.replaceWith(node);
      piece = { svg: item.svg, node };
      pieces.set(item.key, piece);
      if (announce) flash(node);
    }
    // In the scene's order; a node already in place is not moved.
    if (piece.node.parentNode !== group || piece.node.nextSibling !== before) {
      group.insertBefore(piece.node, before);
    }
    before = piece.node;
  }
}

// When a run was, as the time of day, or the day when it was not today.
function when(at) {
  const date = new Date(at);
  const today = new Date().toDateString() === date.toDateString();
  return today
    ? date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    : date.toLocaleDateString([], { month: "short", day: "numeric" });
}

// Lays what the last run at rest found over the drawing, and says which
// run it was. Stale ones stay, dimmed: they are of a circuit that has
// changed since.
function lay(found) {
  results = found ?? null;
  draw(results?.items ?? [], false, overlayGroup, laid);
  overlayGroup.classList.toggle("stale", results?.stale === true);
  voltages.hidden = results === null;
  if (results === null) {
    resultsLine.textContent = "";
    resultsLine.title = "";
    delete resultsLine.dataset.lamp;
    return;
  }
  resultsLine.dataset.lamp = results.stale || results.warnings.length > 0 ? "warn" : "ok";
  const held = results.with.length === 0 ? "" : ` with ${results.with.join(", ")}`;
  const count = results.warnings.length;
  const warned = count === 0 ? "" : ` · ${count} warning${count === 1 ? "" : "s"}`;
  resultsLine.textContent = results.stale
    ? `from ${results.name}${held}, ${when(results.at)} · stale: the circuit has changed since${warned}`
    : `from ${results.name}${held}, ${when(results.at)}${warned}`;
  resultsLine.classList.toggle("stale", results.stale);
  resultsLine.title = results.warnings.map((warning) => warning.message).join("\n");
}

// The sheet's corner: what a picture file of this circuit says in its
// title block, word for word.
function titleBlock(block) {
  if (!block) {
    sheet.hidden = true;
    sheet.replaceChildren();
    return;
  }
  const title = document.createElement("dt");
  title.className = "title";
  title.textContent = block.title;
  sheet.replaceChildren(
    title,
    ...block.lines.flatMap(([name, value]) => {
      const dt = document.createElement("dt");
      dt.textContent = name;
      const dd = document.createElement("dd");
      dd.textContent = value;
      return [dt, dd];
    }),
  );
  sheet.hidden = false;
}

function clear(message) {
  for (const piece of drawn.values()) piece.node.remove();
  drawn.clear();
  lay(null);
  scene = null;
  circuit = null;
  pinned = null;
  picked = [];
  describe(null);
  titleBlock(null);
  counts.textContent = "";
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
  if (resultsStyle.textContent !== answer.results_style) {
    resultsStyle.textContent = answer.results_style;
  }
  lay(answer.results);
  state.textContent = circuit.components.length === 0 ? "Nothing in this circuit yet." : "";
  const count = answer.problems.length;
  problems.textContent = count === 0 ? "" : `${count} problem${count === 1 ? "" : "s"}`;
  problems.dataset.lamp = "bad";
  titleBlock(answer.sheet);
  const parts = circuit.components.length;
  counts.textContent = `${parts} part${parts === 1 ? "" : "s"}, ${circuit.nets.length} net${circuit.nets.length === 1 ? "" : "s"}`;
  problems.title = answer.problems.map((problem) => `${problem.at}: ${problem.message}`).join("\n");
  if (first || !moved) fitAll();
  if (pinned && !drawn.has(pinned) && !laid.has(pinned)) pinned = null;
  describe(pinned);
  // A piece drawn again has lost its mark.
  pickOut(picked.filter((key) => drawn.has(key)), false);
}

// Asks what there is to read about the parts of the project's circuit.
async function loadReading() {
  const of = project;
  let answer = null;
  if (of !== null) {
    try {
      answer = await request(`/api/refs?project=${encodeURIComponent(of)}`);
    } catch {
      // The panel only goes without its links.
    }
  }
  if (of !== project) return;
  reading = answer?.components ?? {};
  // Whatever the panel shows, pinned or only pointed at, is shown again.
  describe(shown);
}

// The rows of a component's part: its datasheet, and whatever else is
// recorded for it.
function readingRows(reference) {
  const of = reading[reference];
  if (!of) return [];
  const host = (address) => {
    try {
      return new URL(address).host;
    } catch {
      return address;
    }
  };
  const others = of.references.filter((one) => one.address !== of.datasheet);
  return [
    ["datasheet", of.datasheet ? { href: of.datasheet, text: host(of.datasheet) } : undefined],
    ...others.map((one) => [one.what, { href: one.address, text: one.title }]),
  ];
}

// A number as an engineer writes it: 4.50 V, 1.20 mW.
function eng(value, unit) {
  if (!Number.isFinite(value)) return undefined;
  if (Math.abs(value) < 5e-15) return `0 ${unit}`;
  const prefixes = [[1e9, "G"], [1e6, "M"], [1e3, "k"], [1, ""], [1e-3, "m"], [1e-6, "µ"], [1e-9, "n"], [1e-12, "p"]];
  const [scale, prefix] =
    prefixes.find(([size]) => Math.abs(value) >= size * 0.9995) ?? prefixes.at(-1);
  const scaled = value / scale;
  const digits = Math.abs(scaled) < 9.995 ? 2 : Math.abs(scaled) < 99.95 ? 1 : 0;
  return `${scaled.toFixed(digits)} ${prefix}${unit}`;
}

function rows(pairs) {
  const kept = pairs.filter(([term, value]) => term && value !== undefined && value !== null);
  info.replaceChildren(
    ...kept.flatMap(([term, value]) => {
      const dt = document.createElement("dt");
      dt.textContent = term;
      const dd = document.createElement("dd");
      // A value with an address is a link to it. Only the web's: the
      // backend takes no other, and neither does the page.
      if (typeof value === "object" && /^https?:\/\//.test(value.href)) {
        const link = document.createElement("a");
        link.href = value.href;
        link.textContent = value.text;
        link.title = value.href;
        link.target = "_blank";
        link.rel = "noreferrer noopener";
        dd.append(link);
      } else {
        dd.textContent = typeof value === "object" ? value.text : value;
      }
      return [dt, dd];
    }),
  );
  info.hidden = kept.length === 0;
}

// What is known about a component or, where a run measured it, a net, for
// the panel.
function describe(key) {
  shown = key ?? null;
  for (const node of sceneGroup.querySelectorAll(".selected")) node.classList.remove("selected");
  const old = results?.stale ? " (stale)" : "";
  if (key?.startsWith("reading:net:")) {
    const net = key.slice("reading:net:".length);
    const known = circuit?.nets.find((candidate) => candidate.name === net);
    rows([
      [net, known?.class ?? "signal"],
      [`at rest${old}`, eng(results?.nets[net], "V")],
    ]);
    return;
  }
  const reference = key?.startsWith("component:")
    ? key.slice("component:".length)
    : key?.startsWith("warning:")
      ? key.slice("warning:".length)
      : null;
  const component = circuit?.components.find((candidate) => candidate.ref === reference);
  if (!component) {
    info.hidden = true;
    info.replaceChildren();
    return;
  }
  key = `component:${reference}`;
  const reading = results?.components[reference];
  const warned = (results?.warnings ?? []).filter((warning) => warning.ref === reference);
  drawn.get(key)?.node.classList.add("selected");
  const stage = circuit.stages.find((candidate) => candidate.id === component.stage);
  const control = circuit.controls.find((candidate) => component.ref.startsWith(candidate.ref));
  rows([
    [component.ref, component.kind.replaceAll("_", " ")],
    ["value", component.value],
    ["model", component.model],
    ["part", component.part],
    ...readingRows(reference),
    ["stage", stage?.name],
    [control?.name, control === undefined ? undefined : String(control.setting)],
    ...Object.entries(component.pins).map(([pin, net]) => {
      const volts = eng(results?.nets[net], "V");
      return [`pin ${pin}`, net === null ? "not connected" : volts ? `${net}, ${volts}` : net];
    }),
    [`carries${old}`, eng(reading?.current, "A")],
    [`dissipates${old}`, eng(reading?.power, "W")],
    ...warned.map((warning) => [`warning${old}`, warning.message]),
  ]);
}

// Marks the components another pane picked out, and brings them into
// view if one of them is outside it.
function pickOut(keys, bring) {
  picked = keys;
  for (const node of sceneGroup.querySelectorAll(".picked")) node.classList.remove("picked");
  const boxes = [];
  for (const key of picked) {
    drawn.get(key)?.node.classList.add("picked");
    const item = scene?.items.find((candidate) => candidate.key === key);
    if (item) boxes.push(item.bounds);
  }
  if (!bring || boxes.length === 0) return;
  const outside = boxes.some(
    ([left, top, right, bottom]) =>
      left < view.x || top < view.y || right > view.x + view.w || bottom > view.y + view.h,
  );
  if (!outside) return;
  const all = [
    Math.min(...boxes.map((box) => box[0])),
    Math.min(...boxes.map((box) => box[1])),
    Math.max(...boxes.map((box) => box[2])),
    Math.max(...boxes.map((box) => box[3])),
  ];
  moved = true;
  show(fit(all, pane(), Math.max(12, (all[2] - all[0]) * 0.2, (all[3] - all[1]) * 0.2)));
}

// Tells the other panes which component is pinned here, or that none is.
function tellPinned() {
  if (project === null) return;
  const reference = pinned?.startsWith("component:") ? pinned.slice("component:".length) : null;
  // What was picked out elsewhere is let go of: this is the pick now.
  pickOut([], false);
  request("/api/circuit/highlight", {
    project,
    refs: reference === null ? [] : [reference],
    from: "circuit",
  }).catch(() => {});
}

function showVoltages(all) {
  overlayGroup.classList.toggle("all", all);
  voltages.setAttribute("aria-pressed", String(all));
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

// What the panel can say something of.
function described(key) {
  return key && /^(component|warning|reading):/.test(key) ? key : null;
}

canvas.addEventListener("pointerover", (event) => {
  if (pinned) return;
  describe(described(keyOf(event.target)));
});

let drag = null;
canvas.addEventListener("pointerdown", (event) => {
  drag = { x: event.clientX, y: event.clientY, travelled: 0, key: keyOf(event.target) };
  canvas.setPointerCapture(event.pointerId);
});
canvas.addEventListener("pointerleave", () => {
  pointerAt.textContent = "";
});
canvas.addEventListener("pointermove", (event) => {
  const box = canvas.getBoundingClientRect();
  const at = pointAt(view, event.clientX - box.left, event.clientY - box.top, pane());
  pointerAt.textContent = `x ${at.x.toFixed(1)}  y ${at.y.toFixed(1)}`;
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
    const key = described(drag.key);
    const before = pinned;
    pinned = key?.startsWith("warning:") ? `component:${key.slice("warning:".length)}` : key;
    describe(pinned);
    if (pinned !== before) tellPinned();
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
  else if (event.key === "v" && results) showVoltages(!overlayGroup.classList.contains("all"));
  else if (event.key === "Escape") {
    const had = pinned !== null || picked.length > 0;
    describe((pinned = null));
    if (had) tellPinned();
  }
  else if (moves[event.key]) show(pan(view, ...moves[event.key], pane()));
  else return;
  if (!["f", "0", "v", "Escape"].includes(event.key)) moved = true;
  event.preventDefault();
});

root.querySelector("[data-fit]").addEventListener("click", fitAll);
voltages.addEventListener("click", () =>
  showVoltages(!overlayGroup.classList.contains("all")),
);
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
          reading = {};
          clear("");
          load(false);
          loadReading();
        }
      } else if (event.type === "circuit.changed" && event.data.project === project) {
        load(true);
        loadReading();
      } else if (event.type === "parts.changed" || event.type === "refs.changed") {
        loadReading();
      } else if (event.type === "results.changed" && event.data.project === project) {
        load(false);
      } else if (
        event.type === "circuit.highlight" &&
        event.data.project === project &&
        event.data.from !== "circuit"
      ) {
        // The other pane's pick takes the place of what was pinned here.
        describe((pinned = null));
        pickOut(event.data.keys, true);
      } else if (event.type === "circuit.show") {
        pointAtPiece(event.data.key);
      }
    },
    (connected) => {
      if (!connected) state.textContent = "Waiting for the backend…";
    },
  );
}
