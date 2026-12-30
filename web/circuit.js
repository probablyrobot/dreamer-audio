// The circuit canvas: the selected project's circuit, drawn from the
// pieces the backend makes of it. Read only. A change replaces only the
// pieces that differ. What the last run at rest found lies over it, in
// pieces the backend makes too.
//
// The pane shows one view of the project at a time: its schematic, its
// board or its enclosure. A view is an entry of `VIEWS`: how it is asked
// for and what can be laid over it. What is picked is kept as what it is
// (a component, a net, a port) and not as a piece, so that it stays
// picked from one view to the next, through a view that has no piece of
// it too. An overlay is an entry of `OVERLAYS`: the backend makes its
// pieces and its style for the view that asks, and the pane only says
// whether it is shown.
import { able } from "./lib/able.js";
import { again, events, hasToken, request } from "./lib/bench.js";
import { piece as pieceOf } from "./lib/piece.js";
import { DEFAULT_LOOK, available as shadedAvailable, mount as mountSolid } from "./lib/solid.js";
import { fit, pan, pointAt, zoom } from "./lib/view.js";

const root = document.getElementById("page");
const canvas = root.querySelector("[data-canvas]");
const sceneGroup = root.querySelector("[data-scene]");
const overlayGroup = root.querySelector("[data-overlay]");
const resultsLine = root.querySelector("[data-results]");
const voltages = root.querySelector("[data-voltages]");
const heatButton = root.querySelector("[data-heat]");
const heatOver = root.querySelector("[data-heat-over]");
const heatLegend = root.querySelector("[data-heat-legend]");
// Whether the legend is open, and not folded to its scale.
let legendOpen = false;
const classesButton = root.querySelector("[data-classes]");
const classesStyle = document.querySelector("[data-classes-style]");
const boxStyle = document.querySelector("[data-box-style]");
const boxTools = root.querySelector("[data-box-tools]");
const solidButton = root.querySelector("[data-solid]");
const solidCanvas = root.querySelector("[data-solid-canvas]");
const shadedTools = root.querySelector("[data-shaded-tools]");
const shadedButton = root.querySelector("[data-shaded]");
const lookName = root.querySelector("[data-look-name]");
const apartButton = root.querySelector("[data-apart]");
const ghostButton = root.querySelector("[data-ghost]");
const cutButton = root.querySelector("[data-cut]");
const resetLook = root.querySelector("[data-reset-look]");
// What each control of the box says when it can be used: its title as
// the page has it, kept for when a reason takes its place.
const SAYS = new Map(
  [solidButton, lookName, apartButton, ghostButton, cutButton, resetLook, ...boxTools.querySelectorAll("[data-turn]")].map(
    (control) => [control, control.title],
  ),
);
const resultsStyle = document.querySelector("[data-results-style]");
const projectName = root.querySelector("[data-project]");
const problems = root.querySelector("[data-problems]");
const state = root.querySelector("[data-state]");
const info = root.querySelector("[data-info]");
const listOfHeat = root.querySelector("[data-heat-list]");
const sceneStyle = document.querySelector("[data-scene-style]");
const sheetArea = root.querySelector("[data-sheet-area]");
const sheet = root.querySelector("[data-sheet]");
const pointerAt = root.querySelector("[data-at]");
const zoomLevel = root.querySelector("[data-zoom]");
const counts = root.querySelector("[data-count]");
const viewButtons = root.querySelector("[data-views]");
const boardTools = root.querySelector("[data-board-tools]");
const boardStyle = document.querySelector("[data-board-style]");
const flip = root.querySelector("[data-flip]");
const layerButtons = root.querySelector("[data-layers]");
const fitButton = root.querySelector("[data-fit]");
const singleButton = root.querySelector("[data-single]");
// At `/sheet` the page is the single sheet alone: the schematic in that
// arrangement and no other view, to stand beside the staged drawing.
const ONLY_SHEET = location.pathname.replace(/\/+$/, "") === "/sheet";
// Which pane this is to the others, so that it does not act on its own
// pick coming back.
const PANE = ONLY_SHEET ? "sheet" : "circuit";
if (ONLY_SHEET) document.title = "Single sheet";

let project = null;
let circuit = null;
let scene = null;
// Which view is shown, and the board as the backend last gave it.
let viewName = "schematic";
// Whether the schematic is shown as one sheet, and not by stage.
let single = ONLY_SHEET;
let board = null;
// The board seen from the back, and what of it is not shown: copper
// layers by name, `silk`, `air`.
let flipped = false;
const hidden = new Set();
// The enclosure as a box and not as its panels, and how far it is
// turned, in degrees.
let solid = false;
let turn = 30;
// The enclosure as a shaded solid that the pointer turns, where the
// page can draw one; what draws it; and the size of the box it has.
// Opened with `&no3d` after its token, the pane keeps to the drawing:
// for a computer whose 3D is there and slow, and for a test of this.
const canShade =
  !new URLSearchParams(location.hash.slice(1)).has("no3d") && shadedAvailable();
let shaded = canShade;
// Whether the solid is what is seen: in the enclosure view and wanted.
// The heat does not take it away: the solid's walls are tinted, and
// the verdict and the list are beside it.
function inThree() {
  return viewName === "enclosure" && boxed && shaded;
}
let viewer = null;
let solidSize = null;
// Which box the solid was last fitted to: the project and its size.
let solidOf = null;
// Whether what is shown is an enclosure the selected project has. Until
// one was read for it there is no solid to see: the one the canvas last
// drew is another project's, or this one's before it was changed.
let boxed = false;
// How far the lid is lifted when it is lifted off.
const APART = 30000;
// The overlays that are on, by name, whichever view is shown.
const overlays = new Set();
// What was pinned in the view that was left, to pin in the one that is
// coming; and what is pinned still, though this view has no piece of it.
let carried = null;
let unseen = null;
// What each project was last looked at as, kept between runs.
const REMEMBERED = "/api/ui/circuit-pane";
let remembered = {};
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
// bill of materials. And what that pane said, whichever view is shown.
let picked = [];
let pickedAs = { devices: [], keys: [], net: null };
let asked = 0;

// Where the canvas is in the page and how large. Asked for with every
// event of a move, so it is read once and kept until the pane changes
// size: reading it afresh makes the browser lay the page out each time.
let box = null;
function place() {
  box ??= canvas.getBoundingClientRect();
  return box;
}

function pane() {
  const { width, height } = place();
  return { width, height };
}

// Where the pointer is, said at most once a frame.
let pointer = null;
let saying = false;
function sayPointer(at) {
  pointer = at;
  if (saying) return;
  saying = true;
  requestAnimationFrame(() => {
    saying = false;
    const unit = viewName === "schematic" ? "" : " mm";
    // The board's own X, whichever side it is seen from.
    const x = pointer && viewName === "board" && flipped ? -pointer.x : pointer?.x;
    pointerAt.textContent = pointer ? `x ${x.toFixed(1)}  y ${pointer.y.toFixed(1)}${unit}` : "";
  });
}

// How a change of view reaches the screen. `frame`: at most once a
// frame, whatever number of events asked; a trackpad sends several a
// frame, and each used to lay out and paint the whole drawing. `each`:
// at once, each time asked, which is how it was and is kept only to
// measure against.
//
// Moving the picture already drawn as a layer while the hand moves, and
// drawing it sharply at rest, was measured too (issue 89): in a Dreamer
// pane it held the same 60 frames a second as `frame` on the power
// amplifier, and it shows soft lines and empty edges meanwhile, so it
// is not done.
let mode = "frame";
let pending = false;
let resting = null;
const REST = 140;

function show(next) {
  view = next;
  if (mode === "each") {
    drawView();
    return;
  }
  if (pending) return;
  pending = true;
  requestAnimationFrame(() => {
    pending = false;
    drawView();
  });
}

function drawView() {
  canvas.setAttribute("viewBox", `${view.x} ${view.y} ${view.w} ${view.h}`);
  rule();
}

// The view is being moved by hand: from now until it has rested a
// moment, nothing glows.
function moving() {
  canvas.classList.add("moving");
  clearTimeout(resting);
  resting = setTimeout(rest, REST);
}

function rest() {
  clearTimeout(resting);
  canvas.classList.remove("moving");
}

// The grid behind the drawing: a dot at every step, or at every fifth or
// tenth when steps are too small to tell apart, so that it thins out as
// the view widens. It is the sheet's background, which costs nothing to
// move. And how large a step is, for the status line; below a few pixels
// to a step no text can be read, and none is drawn.
function rule() {
  const pixels = pane().width / view.w;
  const every = pixels >= 9 ? 1 : pixels >= 2.5 ? 5 : 10;
  const pitch = every * pixels;
  sheetArea.style.backgroundSize = `${pitch}px ${pitch}px`;
  // A dot is in the middle of its tile: put a tile's middle on a step.
  sheetArea.style.backgroundPosition = `${-view.x * pixels - pitch / 2}px ${-view.y * pixels - pitch / 2}px`;
  canvas.classList.toggle("far", pixels < 4);
  const unit = viewName === "schematic" ? "step" : "mm";
  const said = Number.isFinite(pixels) ? `${pixels.toFixed(1)} px/${unit}` : "";
  if (zoomLevel.textContent !== said) zoomLevel.textContent = said;
  zoomLevel.dataset.grid = String(every);
  zoomLevel.dataset.pitch = String(pitch);
}

// The two ways the view moves under the hand: by a distance in pane
// pixels, and closer or further about a point of the drawing.
function moveBy(dx, dy) {
  moving();
  show(pan(view, dx, dy, pane()));
}

function zoomBy(factor, at) {
  moving();
  show(zoom(view, factor, at, limits()));
}

// How smoothly the view moves, measured where the page is shown: some
// frames of a drag round a circle and of a pinch in and out, four events
// to a frame as a trackpad sends them, in each way of showing a change
// of view. Frames a second, the longest frame, and the pixels to a CSS
// pixel. A page that is not shown gets no frames, so this waits until
// it is.
async function measure(frames = 180) {
  const run = (step) =>
    new Promise((done) => {
      const times = [];
      const tick = (now) => {
        times.push(now);
        if (times.length > frames) return done(times);
        for (let n = 0; n < 4; n += 1) step(times.length);
        requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    });
  const said = (times) => {
    let worst = 0;
    for (let n = 1; n < times.length; n += 1) worst = Math.max(worst, times[n] - times[n - 1]);
    return {
      fps: Math.round((10000 * (times.length - 1)) / (times[times.length - 1] - times[0])) / 10,
      worst: Math.round(worst * 10) / 10,
    };
  };
  const settled = () => new Promise((done) => setTimeout(done, REST * 2));
  const usual = mode;
  const found = {};
  for (const way of ["each", "frame"]) {
    mode = way;
    rest();
    fitAll();
    await settled();
    const drag = said(await run((frame) => moveBy(Math.cos(frame / 15) * 5, Math.sin(frame / 15) * 5)));
    await settled();
    fitAll();
    await settled();
    const centre = { x: view.x + view.w / 2, y: view.y + view.h / 2 };
    const pinch = said(await run((frame) => zoomBy(frame % 60 < 30 ? 1.01 : 1 / 1.01, centre)));
    await settled();
    found[way] = { drag, pinch };
  }
  mode = usual;
  rest();
  fitAll();
  const { width, height } = pane();
  return {
    ...found,
    ratio: window.devicePixelRatio,
    pane: [Math.round(width), Math.round(height)],
    parts: viewName === "board" ? (board?.board.parts.length ?? 0) : (circuit?.components.length ?? 0),
    view: viewName,
  };
}
// For looking in from outside: a test, or the console.
window.daudioCanvas = {
  measure,
  view: () => viewName,
  // How the schematic is arranged: `staged` or `single`.
  sheet: () => (single ? "single" : "staged"),
  overlays: () => [...overlays].sort(),
  // What is pinned, as the thing it is: `{ ref: "RV1" }`.
  pinned: () => subjectOf(pinned) ?? unseen,
  look: () => ({ solid, turn }),
  // The shaded solid: whether it is shown, and what it draws and how.
  shaded: () => (inThree() ? (viewer?.state() ?? null) : null),
  solid: () => viewer,
  // Whether this page can draw the solid at all.
  can3d: () => canShade,
};

function limits() {
  const [left, top, right, bottom] = scene?.bounds ?? [0, 0, 100, 100];
  return {
    min: viewName === "schematic" ? 8 : 4,
    max: 4 * Math.max(right - left, bottom - top, 20),
  };
}

// The drawing fitted to the pane. With the heat on, the legend lies
// along the top of the pane and the drawing is fitted under it, so that
// nothing is behind it. Asked for (the Fit button, F), the fit also
// takes in the heat's marks, which in a box stand beside the panels,
// and goes on doing so while the heat is on; until it is asked for, the
// drawing alone is fitted, so that marks which come with a run change
// nothing.
let fittedWithMarks = false;
function fitAll(asked = fittedWithMarks) {
  if (!scene) return;
  moved = false;
  fittedWithMarks = asked === true;
  let [left, top, right, bottom] = scene.bounds;
  const size = pane();
  const heat = overlays.has("heat") && VIEWS[viewName].overlays.includes("heat");
  if (heat && fittedWithMarks) {
    for (const item of results?.items ?? []) {
      if (!item.key.startsWith("heat:")) continue;
      // What the list beside the drawing says is not drawn.
      if (laid.get(item.key)?.node.classList.contains("listed")) continue;
      // A little off the pane's edge, as the drawing's own bounds are.
      left = Math.min(left, item.bounds[0] - 1);
      top = Math.min(top, item.bounds[1] - 1);
      right = Math.max(right, item.bounds[2] + 1);
      bottom = Math.max(bottom, item.bounds[3] + 1);
    }
  }
  // Room over the drawing for the legend: as much of the drawing's own
  // measure as the legend takes of the pane, and a little more.
  let strip = heat && !heatLegend.hidden ? heatLegend.getBoundingClientRect().height + 6 : 0;
  if (strip >= size.height * 0.6) strip = 0;
  // The drawing with so many pixels of the pane kept free of it over
  // it, under it and at its sides.
  // The list of an enclosure's heat is at the pane's right, and the
  // drawing has the room beside it.
  const aside = listOfHeat.hidden ? 0 : listOfHeat.getBoundingClientRect().width + 8;
  const kept = (over, under, before, after) => {
    const down = (bottom - top) / Math.max(size.height - over - under, 1);
    const beside = after + aside;
    const across = (right - left) / Math.max(size.width - before - beside, 1);
    return fit([left - before * across, top - over * down, right + beside * across, bottom + under * down], size);
  };
  let next = kept(strip, 0, 0, 0);
  // The title block and the panel of what is picked are in the pane's
  // lower corners, over the drawing. A tag of the heat is not left
  // behind either: where one would be, room is kept for it under the
  // drawing or beside it, whichever leaves the drawing largest.
  const corners = [sheet, info].filter((node) => !node.hidden).map((node) => node.getBoundingClientRect());
  const tags = heat && corners.length > 0 ? shownTags() : [];
  if (tags.length > 0) {
    const at = place();
    const behind = (view) => {
      const unit = view.w / Math.max(size.width, 1);
      return corners.some((corner) => {
        const x = view.x + (corner.left - at.left - 4) * unit;
        const y = view.y + (corner.top - at.top - 4) * unit;
        const wide = (corner.width + 8) * unit;
        const tall = (corner.height + 8) * unit;
        return tags.some(
          (tag) => tag.x < x + wide && tag.x + tag.width > x && tag.y < y + tall && tag.y + tag.height > y,
        );
      });
    };
    if (behind(next)) {
      // Each corner is left as it is, or has room under the drawing, or
      // room at its side of it.
      let ways = [[0, 0, 0]];
      for (const corner of corners) {
        const under = at.bottom - corner.top + 8;
        const atLeft = corner.left + corner.width / 2 < at.left + size.width / 2;
        const side = atLeft ? corner.right - at.left + 8 : at.right - corner.left + 8;
        ways = ways.flatMap(([low, before, after]) => [
          [low, before, after],
          [Math.max(low, under), before, after],
          atLeft ? [low, Math.max(before, side), after] : [low, before, Math.max(after, side)],
        ]);
      }
      const clear = ways
        .map(([low, before, after]) => kept(strip, low, before, after))
        .filter((view) => !behind(view))
        .sort((a, b) => a.w - b.w);
      const lowest = Math.max(...corners.map((corner) => at.bottom - corner.top + 8));
      next = clear[0] ?? kept(strip, lowest, 0, 0);
    }
  }
  show(next);
}

// The heat's tags that are shown, each as its box in the drawing's own
// measure.
function shownTags() {
  return [...overlayGroup.querySelectorAll(".heat .tag")]
    .filter((tag) => getComputedStyle(tag).display !== "none")
    .map((tag) => tag.querySelector(".plate")?.getBBox())
    .filter((found) => found && found.width > 0);
}

// The legend comes, goes, folds and wraps: a view that was fitted is
// fitted again under it as it now is. A view the user has moved is
// theirs and stays.
let legendHeight = 0;
new ResizeObserver(() => {
  const now = heatLegend.hidden ? 0 : Math.round(heatLegend.getBoundingClientRect().height);
  if (now === legendHeight) return;
  legendHeight = now;
  room();
  if (scene && !moved) fitAll();
}).observe(heatLegend);

// The list beside an enclosure comes and goes the same way.
let listWidth = 0;
new ResizeObserver(() => {
  const now = listOfHeat.hidden ? 0 : Math.round(listOfHeat.getBoundingClientRect().width);
  if (now === listWidth) return;
  listWidth = now;
  room();
  if (scene && !moved) fitAll();
}).observe(listOfHeat);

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
      const node = pieceOf(item.svg);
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
  markPicked();
  overlayGroup.classList.toggle("stale", results?.stale === true);
  showOverlays();
  // The heat of the parts comes with the run. The button says how many
  // are over, in a place it always has, so that nothing beside it moves
  // when a run comes; the legend says the rest.
  const marked = results?.marks?.parts ?? [];
  const over = marked.filter((part) => part.state === "over").length;
  heatOver.textContent = over === 0 ? "" : `▲${over}`;
  // Of a circuit that has changed since, the count is what it was.
  const old = results?.marks?.stale === true;
  heatOver.classList.toggle("stale", old);
  heatOver.title =
    over === 0
      ? ""
      : `${over} ${old ? (over === 1 ? "was" : "were") : over === 1 ? "is" : "are"} over what ${over === 1 ? "it" : "they"} may take${old ? ", before the circuit changed" : ""}`;
  heatButton.title = [
    "Show what each part dissipates, how much of what it may take that is, and how warm it gets (H)",
    ...(results?.heat?.assumptions ?? []),
    // On the board and in the box, as the backend says it.
    ...(results?.thermal_said ? ["", results.thermal_said.trimEnd()] : []),
  ].join("\n");
  legend();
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

// A piece of the legend: an element with a class and words.
function piece(tag, name, words = "") {
  const node = document.createElement(tag);
  if (name) node.className = name;
  node.textContent = words;
  return node;
}

// The legend of the heat, along the top of the pane. Folded, which it is
// until it is opened, it is one line: the scale, its signs and how many
// parts are over, near and without a rating. Open, it also says what
// the figures are for and what takes the heat away. With no run, or
// with a stale one, that is said first, folded or not. Which it is, is
// kept with how the project was looked at.
function legend() {
  const marks = results?.marks ?? null;
  const first = [];
  const more = [];
  if (results === null) {
    first.push(
      piece(
        "p",
        "none",
        "No dissipation has been worked out: nothing has run at rest. Run the operating point (op) and the heat comes with it.",
      ),
    );
  } else if (marks === null) {
    first.push(
      piece("p", "none", "The heat could not be worked out: the parts catalogue or heat.json could not be read."),
    );
  } else {
    if (marks.stale) {
      first.push(
        piece(
          "p",
          "stale",
          `Stale: the circuit has changed since the run ${results.name} of ${when(results.at)}. Every figure is what it was then. Run it again.`,
        ),
      );
    }
    // The verdict first, in words: what is over or near, or that all
    // is cool, and the figures that matter.
    const verdict = piece("p", `verdict ${marks.verdict.state}`);
    verdict.dataset.verdict = marks.verdict.state;
    verdict.append(piece("b", "", marks.verdict.lead));
    for (const figure of marks.verdict.figures) verdict.append(piece("span", "", figure));
    first.push(verdict);
    const scale = piece("ol", "scale");
    scale.title = `The colour of a mark is ${marks.scale}.`;
    for (const step of marks.steps) {
      const item = piece("li", "", step.said);
      item.style.setProperty("--step", step.colour);
      scale.append(item);
    }
    first.push(scale);
    // The signs in a line, each with how many parts have it: what each
    // means in full is its title.
    const signs = piece("p", "signs");
    for (const sign of marks.signs) {
      const count = marks.parts.filter((part) => part.state === sign.state).length;
      const one = piece("span", sign.state, `${sign.sign} ${sign.word}`);
      one.append(piece("i", "", ` ${count}`));
      one.title = sign.said;
      signs.append(one);
    }
    first.push(signs);
    // What is left unmarked is said, folded or not, so that no part is
    // silently absent.
    const unmarked = marks.quiet_said ?? (marks.parts.length === 0 ? "no part dissipates anything on record" : null);
    if (unmarked) first.push(piece("p", "unmarked", unmarked));
    // What the figures are for, and what takes the heat away: each a
    // word and what is said of it, kept together.
    const pair = (state, word, words) => {
      const one = piece("p", "pair");
      one.append(piece("b", state, word), " ", words);
      return one;
    };
    more.push(
      piece(
        "p",
        "of",
        `The colour is ${marks.scale}. Beside a part: its watts and that share. A part that is near, over or without a rating has its whole tag; point at any other, or pick it, for its own. Under 25 %, a part has its outline alone where the drawing has no room for more.`,
      ),
    );
    const held = results.with.length === 0 ? "" : ` with ${results.with.join(", ")}`;
    more.push(pair("", "for", [`run ${results.name}${held}, ${when(results.at)}`, ...marks.conditions].join(" · ")));
    for (const away of marks.away) {
      const one = pair(away.state, away.what, `${away.name} · ${away.short}`);
      one.title = away.text;
      if (away.estimate) one.append(" ", piece("span", "estimate", "estimate"));
      more.push(one);
    }
  }
  const head = piece("h2", "", "Heat");
  const nodes = [head, ...first];
  if (more.length > 0) {
    const fold = piece("button", "fold", legendOpen ? "Less" : "More");
    fold.type = "button";
    fold.setAttribute("aria-expanded", String(legendOpen));
    fold.title = legendOpen
      ? "Fold the legend to its scale"
      : "What the figures are for, and what takes the heat away";
    fold.addEventListener("click", () => {
      legendOpen = !legendOpen;
      legend();
      remember();
    });
    nodes.push(fold);
    if (legendOpen) nodes.push(...more);
  }
  heatLegend.replaceChildren(...nodes);
  heatLegend.classList.toggle("stale", marks?.stale === true);
  heatLegend.classList.toggle("open", legendOpen && more.length > 0);
  heatList();
  warmSolid();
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

// Takes the drawing away, and with it what was said of it. What is
// pinned and picked is kept by `clear`'s caller or let go of there.
function wipe() {
  for (const piece of drawn.values()) piece.node.remove();
  drawn.clear();
  lay(null);
  scene = null;
  board = null;
  // Nothing of a box or a board is kept past what it was drawn for: the
  // solid's triangles, the board's layers, a lamp's words.
  boxed = false;
  viewer?.show(null);
  layerButtons.replaceChildren();
  problems.textContent = "";
  problems.title = "";
  delete problems.dataset.lamp;
  showControls();
}

function clear(message) {
  wipe();
  circuit = null;
  pinned = null;
  unseen = null;
  picked = [];
  pickedAs = { devices: [], keys: [], net: null };
  describe(null);
  titleBlock(null);
  counts.textContent = "";
  problems.textContent = "";
  state.textContent = message;
}

// What a piece is, whichever view it is a piece of: a component by its
// reference, a net or a port by its name.
function subjectOf(key) {
  if (!key) return null;
  if (viewName !== "schematic") {
    if (key.startsWith("part:")) {
      const reference = Object.keys(scene?.of ?? {}).find((one) => scene.of[one] === key);
      return reference ? { ref: reference } : null;
    }
    if (key.startsWith("port:")) return { port: key.slice(5) };
    const net = drawn.get(key)?.node.dataset.net;
    return net ? { net } : null;
  }
  if (key.startsWith("component:")) return { ref: key.slice("component:".length) };
  if (key.startsWith("warning:")) return { ref: key.slice("warning:".length) };
  if (key.startsWith("net:")) return { net: key.slice(4) };
  if (key.startsWith("reading:net:")) return { net: key.slice("reading:net:".length) };
  if (key.startsWith("port:")) return { port: key.slice(5) };
  return null;
}

// The pieces of the view that is shown which a net is in.
function keysOfNet(net) {
  if (viewName === "schematic") return drawn.has(`net:${net}`) ? [`net:${net}`] : [];
  const keys = new Set();
  for (const node of sceneGroup.querySelectorAll("[data-net]")) {
    if (node.dataset.net === net) keys.add(node.closest("[data-key]").dataset.key);
  }
  return [...keys];
}

// The piece of the view that is shown which is that thing, if it has one.
function keyFor(subject) {
  if (!subject) return null;
  let key = null;
  if (subject.ref !== undefined) {
    key = viewName === "schematic" ? `component:${subject.ref}` : scene?.of?.[subject.ref];
  } else if (subject.port !== undefined) {
    key = `port:${subject.port}`;
  } else if (viewName !== "schematic") {
    // A net is many pieces of a board: what is still to connect of it,
    // or its copper, or the first thing it has a pad on.
    const keys = keysOfNet(subject.net);
    key = keys.find((one) => one.startsWith("air:")) ?? keys.find((one) => one.startsWith("copper:")) ?? keys[0];
  } else {
    key = `net:${subject.net}`;
  }
  return key && drawn.has(key) ? key : null;
}

const VIEWS = {
  schematic: {
    name: "Schematic",
    letter: "s",
    title: "The schematic (S)",
    load: loadSchematic,
    overlays: ["voltages", "heat", "classes"],
  },
  board: {
    name: "Board",
    letter: "b",
    title: "The board (B)",
    load: loadBoard,
    overlays: ["voltages", "heat", "classes"],
  },
  // A box has no nets: only its heat is laid over it.
  enclosure: {
    name: "Enclosure",
    letter: "e",
    title: "The enclosure (E)",
    load: loadEnclosure,
    overlays: ["heat"],
  },
};

// What can be laid over a view: its button, its key, and whether there
// is anything of it to show now. The pieces and the styles are the
// backend's; here it is only shown or not.
const OVERLAYS = {
  voltages: { button: voltages, letter: "v", has: () => results !== null },
  heat: {
    button: heatButton,
    letter: "h",
    // Always: with nothing worked out, that is what it says.
    has: () => true,
  },
  classes: { button: classesButton, letter: "c", has: () => scene !== null },
};

// Shows the overlays that are on and that this view has, and the
// buttons of the ones it could show.
function showOverlays() {
  const offered = VIEWS[viewName].overlays;
  for (const [name, overlay] of Object.entries(OVERLAYS)) {
    const here = offered.includes(name) && overlay.has();
    overlay.button.hidden = !here;
    overlay.button.setAttribute("aria-pressed", String(overlays.has(name)));
  }
  const on = (name) => overlays.has(name) && offered.includes(name);
  overlayGroup.classList.toggle("all", on("voltages"));
  overlayGroup.classList.toggle("heat", on("heat"));
  heatLegend.hidden = !on("heat");
  sceneGroup.classList.toggle("classes", on("classes"));
}

// Whether the heat is shown in this view.
function heatOn() {
  return overlays.has("heat") && VIEWS[viewName].overlays.includes("heat");
}

// The solid's walls in the colour of the box's outside, where the heat
// is shown and has one; grey as what is stale is.
function warmSolid() {
  if (!viewer) return;
  const marks = results?.marks ?? null;
  const step = marks?.steps[marks.verdict.outside];
  viewer.warm(heatOn() && step ? (marks.stale ? "#8b97a5" : step.colour) : null);
}

// The heat of an enclosure in a list beside it, at the pane's own text
// size: the parts inside by their share of what they may take, the
// most first, each with a bar of that share in its step's colour; then
// what takes the heat away. The drawing and the solid have the room
// beside it.
const LISTED = 8;
function heatList() {
  const marks = results?.marks ?? null;
  const shown = heatOn() && viewName === "enclosure" && marks !== null;
  listOfHeat.hidden = !shown;
  listOfHeat.classList.toggle("stale", marks?.stale === true);
  if (!shown) {
    listOfHeat.replaceChildren();
    room();
    return;
  }
  const boxed = marks.away.some((away) => away.what === "box");
  const parts = [...marks.parts].sort((a, b) => (b.share ?? -1) - (a.share ?? -1));
  const nodes = [piece("h2", "", boxed ? "Inside the box" : "The parts")];
  const rows = piece("ol", "parts");
  for (const mark of parts.slice(0, LISTED)) {
    const row = piece("li", `${mark.state} ${mark.band === undefined || mark.band === null ? "" : `b${mark.band}`}`);
    row.dataset.ref = mark.ref;
    row.title = mark.text;
    const bar = piece("span", "bar");
    const fill = piece("i", "");
    fill.style.width = `${Math.round(Math.min(mark.share ?? 0, 1) * 100)}%`;
    bar.append(fill);
    row.append(piece("b", "", mark.ref), bar, piece("span", "said", mark.lines[0]));
    rows.append(row);
  }
  if (parts.length > 0) nodes.push(rows);
  const rest = [];
  if (parts.length > LISTED) rest.push(`${parts.length - LISTED} more that take less`);
  if (marks.quiet_said) rest.push(marks.quiet_said.replace(" not marked", " not listed"));
  if (parts.length === 0 && !marks.quiet_said) rest.push("no part dissipates anything on record");
  if (rest.length > 0) nodes.push(piece("p", "rest", rest.join("; ")));
  if (marks.away.length > 0) {
    nodes.push(piece("h2", "", "What takes the heat away"));
    for (const away of marks.away) {
      const one = piece("p", `away ${away.state}`);
      one.title = away.text;
      one.dataset.away = away.what;
      one.append(piece("b", "", `${away.what} ${away.name}`));
      for (const said of away.short.split(" · ")) one.append(piece("span", "", said));
      if (away.estimate) one.append(piece("span", "estimate", "estimate"));
      nodes.push(one);
    }
  }
  listOfHeat.replaceChildren(...nodes);
  room();
}

// The room the legend and the list take of the pane, for the solid,
// which is drawn in what is left.
function room() {
  const area = heatLegend.parentElement;
  const tall = heatLegend.hidden ? 0 : heatLegend.getBoundingClientRect().height;
  const wide = listOfHeat.hidden ? 0 : listOfHeat.getBoundingClientRect().width;
  area.style.setProperty("--legend-tall", `${Math.round(tall)}px`);
  area.style.setProperty("--list-wide", `${Math.round(wide)}px`);
}

function setOverlay(name, now) {
  if (!OVERLAYS[name] || overlays.has(name) === now) return;
  if (now) overlays.add(name);
  else overlays.delete(name);
  if (name === "heat" && !now) fittedWithMarks = false;
  showOverlays();
  remember();
  heatList();
  warmSolid();
}

for (const [name, view] of Object.entries(VIEWS)) {
  const button = document.createElement("button");
  button.type = "button";
  button.dataset.view = name;
  button.textContent = view.name;
  button.title = view.title;
  button.setAttribute("aria-pressed", String(name === viewName));
  button.addEventListener("click", () => setView(name));
  viewButtons.append(button);
}

// Shows what the pane's controls say of the view and the board's tools.
function showControls() {
  for (const button of viewButtons.children) {
    button.setAttribute("aria-pressed", String(button.dataset.view === viewName));
  }
  canvas.setAttribute("aria-label", VIEWS[viewName].name);
  canvas.dataset.view = viewName;
  canvas.dataset.arranged = single ? "single" : "staged";
  viewButtons.hidden = ONLY_SHEET;
  singleButton.hidden = ONLY_SHEET || viewName !== "schematic";
  singleButton.setAttribute("aria-pressed", String(single));
  boardTools.hidden = viewName !== "board";
  boxTools.hidden = viewName !== "enclosure";
  solidButton.setAttribute("aria-pressed", String(solid));
  const three = inThree();
  // Each control of the box from what is shown: usable or not in this
  // one place, with the reason.
  able(solidButton, three ? "The shaded solid is the box itself already: turn Shaded off for the drawing." : "", SAYS.get(solidButton));
  for (const button of boxTools.querySelectorAll("[data-turn]")) {
    able(
      button,
      three ? "The shaded solid is turned by dragging it." : solid ? "" : "The panels lie side by side: choose Solid to turn the box.",
      SAYS.get(button),
    );
  }
  shadedTools.hidden = viewName !== "enclosure" || !canShade;
  shadedButton.setAttribute("aria-pressed", String(shaded));
  solidCanvas.hidden = !three;
  canvas.style.visibility = three ? "hidden" : "";
  const look = viewer?.look() ?? DEFAULT_LOOK;
  apartButton.setAttribute("aria-pressed", String(look.apart > 0));
  ghostButton.setAttribute("aria-pressed", String(look.ghost === true));
  cutButton.setAttribute("aria-pressed", String(Boolean(look.section)));
  for (const control of [lookName, apartButton, ghostButton, cutButton, resetLook]) {
    able(control, three ? "" : "This is for the shaded solid: choose Shaded.", SAYS.get(control));
  }
  flip.setAttribute("aria-pressed", String(flipped));
  for (const button of layerButtons.children) {
    button.setAttribute("aria-pressed", String(!hidden.has(button.dataset.layer)));
  }
  for (const name of [...sceneGroup.classList].filter((one) => one.startsWith("hide-"))) {
    sceneGroup.classList.remove(name);
  }
  if (viewName === "board") for (const name of hidden) sceneGroup.classList.add(`hide-${name}`);
  showOverlays();
}

// What the board has that can be shown or not: its copper layers, what
// is printed on it, and the connections still to make.
function layerControls(layers) {
  const wanted = [
    ...layers.map((layer) => [layer, layer, `The copper on ${layer}`]),
    ["silk", "print", "What is printed on the board: outlines and names"],
    ["air", "unrouted", "The connections still to make"],
  ];
  if (wanted.map(([layer]) => layer).join() === [...layerButtons.children].map((b) => b.dataset.layer).join()) {
    return;
  }
  layerButtons.replaceChildren(
    ...wanted.map(([layer, word, title]) => {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.layer = layer;
      button.textContent = word;
      button.title = title;
      button.addEventListener("click", () => {
        if (!hidden.delete(layer)) hidden.add(layer);
        showControls();
        remember();
      });
      return button;
    }),
  );
}

// Keeps how this project is looked at, for the next time.
function remember() {
  // The single sheet's own page is always that: it has nothing to keep,
  // and does not change how the circuit's pane was left.
  if (project === null || ONLY_SHEET) return;
  remembered[project] = {
    view: viewName,
    single,
    flipped,
    hidden: [...hidden],
    overlays: [...overlays].sort(),
    solid,
    turn,
    shaded,
    legend: legendOpen,
  };
  const names = Object.keys(remembered);
  // The oldest go first: an object keeps the order things were put in.
  for (const name of names.slice(0, Math.max(0, names.length - 200))) delete remembered[name];
  request(REMEMBERED, remembered).catch(() => {});
}

// Looks at a project as it was last looked at.
function recall() {
  const kept = project === null ? null : remembered[project];
  viewName = !ONLY_SHEET && kept && VIEWS[kept.view] ? kept.view : "schematic";
  single = ONLY_SHEET || kept?.single === true;
  flipped = kept?.flipped === true;
  hidden.clear();
  for (const name of Array.isArray(kept?.hidden) ? kept.hidden : []) {
    if (typeof name === "string" && /^[a-z0-9]+$/.test(name)) hidden.add(name);
  }
  overlays.clear();
  for (const name of Array.isArray(kept?.overlays) ? kept.overlays : []) {
    if (Object.hasOwn(OVERLAYS, name)) overlays.add(name);
  }
  solid = kept?.solid === true;
  turn = Number.isInteger(kept?.turn) ? ((kept.turn % 360) + 360) % 360 : 30;
  shaded = canShade && kept?.shaded !== false;
  legendOpen = kept?.legend === true;
  legend();
  showControls();
}

// The enclosure as a shaded solid, or as the drawing it was.
function setShaded(now) {
  if (viewName !== "enclosure" || !canShade || now === shaded) return;
  shaded = now;
  showControls();
  remember();
  load(false);
}

// What is picked, in the solid too: by the names its things have.
function shadePicked() {
  if (!viewer) return;
  const names = new Set(pickedAs.devices);
  const subject = subjectOf(pinned) ?? unseen;
  if (subject?.ref) names.add(subject.ref);
  if (subject?.port) names.add(subject.port);
  if (pinned?.startsWith("part:")) names.add(pinned.slice(5));
  viewer.pick([...names]);
}

// How the solid is looked at, said in the status line.
function sayLook() {
  if (!viewer || !inThree()) return;
  const look = viewer.look();
  const named = [...lookName.options].find((option) => option.value === look.orbit.join(","));
  lookName.value = named ? named.value : "";
  counts.textContent =
    `turned ${look.orbit[0]}° round, raised ${look.orbit[1]}°` +
    (look.apart > 0 ? ", the lid off" : "") +
    (look.section ? `, cut at ${look.section.axis} = ${look.section.at / 1000} mm` : "") +
    (look.ghost ? ", seen through" : "");
  zoomLevel.textContent = `${Math.round(viewer.zoom() * 100)} %`;
}

// Asks for the solid and shows it. With `take` the look is the one a
// command last asked for; otherwise it stays as it is turned.
async function loadSolid(take) {
  const mine = asked;
  if (!viewer) {
    viewer = mountSolid(solidCanvas, {
      picked(found) {
        const key = found?.what ? `part:${found.what}` : null;
        unseen = null;
        describe((pinned = key && scene?.about?.[key] ? key : null));
        tellPinned();
        shadePicked();
      },
      moved() {
        showControls();
        sayLook();
      },
    });
    if (!viewer) return;
  }
  const apart = take ? "" : `&apart=${viewer.look().apart}`;
  let answer;
  try {
    answer = await request(`/api/enclosure/solid?project=${encodeURIComponent(project)}${apart}`);
  } catch {
    return;
  }
  if (mine !== asked || viewName !== "enclosure" || !answer.exists) return;
  if (lookName.options.length === 0) {
    lookName.append(new Option("as turned", ""));
    for (const { name, orbit } of answer.looks) lookName.append(new Option(name, orbit.join(",")));
  }
  // Another project's box, or this one's at another size, is looked at
  // afresh; the same box come back to stays as it was turned.
  const which = `${project} ${answer.model.size.join()}`;
  const first = solidOf !== which;
  solidOf = which;
  solidSize = answer.model.size;
  if (take || first) viewer.setLook(take ? answer.look : { ...viewer.look() }, take || first);
  viewer.show(answer.model);
  warmSolid();
  shadePicked();
  showControls();
  sayLook();
  // Opened with `&measure` after its token, it says how smoothly it
  // turns in its status line, where a pane's text can be read.
  if (first && new URLSearchParams(location.hash.slice(1)).has("measure")) {
    const out = root.querySelector("[data-measure]");
    out.textContent = "measuring…";
    const found = await viewer.measure();
    out.textContent =
      `3D: ${found.fps} fps turning (a frame ${found.median_ms} ms, longest ${found.worst_ms} ms), ` +
      `${found.corners / 3} triangles`;
  }
}

// A change to the look from a button or a key.
function changeLook(change) {
  if (!viewer || !inThree()) return;
  const was = viewer.look();
  const next = { ...was, ...change };
  viewer.setLook(next, change.orbit !== undefined);
  showControls();
  sayLook();
  // The lid is in another place: the solid is asked for again.
  if (next.apart !== was.apart) loadSolid(false);
}

// Changes the view, with what is pinned still pinned where the new view
// has it.
function setView(name) {
  if (ONLY_SHEET || !VIEWS[name] || name === viewName) return undefined;
  carried = subjectOf(pinned) ?? unseen;
  wipe();
  pinned = null;
  describe(null);
  viewName = name;
  moved = false;
  showControls();
  remember();
  return load(false);
}

// The schematic as one sheet or by stage: another drawing of the same
// circuit, asked of the backend, with what is pinned still pinned.
function setSingle(now) {
  if (ONLY_SHEET || now === single) return undefined;
  carried = subjectOf(pinned) ?? unseen;
  single = now;
  moved = false;
  showControls();
  remember();
  return viewName === "schematic" ? load(false) : undefined;
}

function setFlipped(now) {
  if (viewName !== "board" || now === flipped) return;
  carried = subjectOf(pinned) ?? unseen;
  flipped = now;
  moved = false;
  showControls();
  remember();
  load(false);
}

// The enclosure as a box or as its panels, and the box turned: another
// drawing of the same things, asked of the backend.
function setLook(nowSolid, nowTurn) {
  if (viewName !== "enclosure") return;
  nowTurn = ((nowTurn % 360) + 360) % 360;
  if (nowSolid === solid && nowTurn === turn) return;
  carried = subjectOf(pinned) ?? unseen;
  // A box turned stays where it is looked at; another look is fitted.
  if (nowSolid !== solid) moved = false;
  solid = nowSolid;
  turn = nowTurn;
  showControls();
  remember();
  load(false);
}

// After a view has been drawn: what was pinned in the last one, and
// what another pane picked out, in this one's pieces.
function settle() {
  if (carried) {
    pinned = keyFor(carried);
    // This view may have no piece of it: it is pinned all the same, and
    // shows again in the next view that has.
    unseen = pinned ? null : carried;
    carried = null;
  }
  if (pinned && !drawn.has(pinned) && !laid.has(pinned)) pinned = null;
  describe(pinned);
  showPicked(false);
  shadePicked();
}

function load(announce) {
  return VIEWS[viewName].load(announce);
}

async function loadBoard(announce) {
  const mine = ++asked;
  if (project === null) {
    projectName.textContent = "";
    clear("No project selected.");
    return;
  }
  let answer;
  try {
    const side = flipped ? "&side=back" : "";
    answer = await request(`/api/board?project=${encodeURIComponent(project)}${side}`);
  } catch (error) {
    if (mine === asked) {
      clear(error.message);
      again(error, () => mine === asked, () => load(false));
    }
    return;
  }
  if (mine !== asked || viewName !== "board") return;
  projectName.textContent = project;
  titleBlock(null);
  if (!answer.exists) {
    wipe();
    describe((pinned = null));
    counts.textContent = "";
    problems.textContent = "";
    state.textContent = "This project has no board yet. `daudio board new` starts one from the circuit.";
    return;
  }
  const first = scene === null;
  board = answer;
  scene = answer.scene;
  if (boardStyle.textContent !== answer.style) boardStyle.textContent = answer.style;
  if (classesStyle.textContent !== answer.classes_style) classesStyle.textContent = answer.classes_style;
  layerControls(scene.layers);
  draw(scene.items, announce && !first);
  lay(answer.results);
  showControls();
  state.textContent = answer.board.parts.length === 0 ? "Nothing on this board yet." : "";
  // What is wrong with the file comes first; otherwise what is left.
  const wrong = answer.problems.length;
  const left = answer.left.length;
  if (wrong > 0) {
    problems.textContent = `${wrong} problem${wrong === 1 ? "" : "s"}`;
    problems.dataset.lamp = "bad";
    problems.title = answer.problems.map((problem) => `${problem.at}: ${problem.message}`).join("\n");
  } else if (left > 0) {
    problems.textContent = `${left} left to do`;
    problems.dataset.lamp = "warn";
    problems.title = answer.left.map((one) => one.text).join("\n");
  } else {
    problems.textContent = "";
    problems.title = "";
  }
  const things = answer.board.parts.length;
  const wires = answer.airwires.length;
  counts.textContent =
    `${things} thing${things === 1 ? "" : "s"}, ${wires} connection${wires === 1 ? "" : "s"} to make` +
    (flipped ? ", from the back" : "");
  if (first || !moved) fitAll();
  settle();
}

async function loadEnclosure(announce) {
  const mine = ++asked;
  if (project === null) {
    projectName.textContent = "";
    clear("No project selected.");
    return;
  }
  let answer;
  try {
    const look = solid ? `&look=solid&turn=${turn}` : "";
    answer = await request(`/api/enclosure?project=${encodeURIComponent(project)}${look}`);
  } catch (error) {
    if (mine === asked) {
      clear(error.message);
      again(error, () => mine === asked, () => load(false));
    }
    return;
  }
  if (mine !== asked || viewName !== "enclosure") return;
  projectName.textContent = project;
  titleBlock(null);
  if (!answer.exists) {
    wipe();
    describe((pinned = null));
    counts.textContent = "";
    problems.textContent = "";
    state.textContent =
      "This project has no enclosure yet. `daudio enclosure box 125B` gives it a box.";
    return;
  }
  const first = scene === null;
  scene = answer.scene;
  boxed = true;
  if (boxStyle.textContent !== answer.style) boxStyle.textContent = answer.style;
  classesStyle.textContent = "";
  draw(scene.items, announce && !first);
  lay(answer.results);
  showControls();
  state.textContent = "";
  // What cannot stay as it is comes first; otherwise what is left.
  const wrong = answer.check.faults.length;
  const left = answer.check.left.length;
  if (wrong > 0) {
    problems.textContent = `${wrong} fault${wrong === 1 ? "" : "s"}`;
    problems.dataset.lamp = "bad";
    problems.title = answer.check.faults.join("\n");
  } else if (left > 0) {
    problems.textContent = `${left} left to do`;
    problems.dataset.lamp = "warn";
    problems.title = answer.check.left.join("\n");
  } else {
    problems.textContent = "";
    problems.title = "";
  }
  const through = answer.enclosure.items?.length ?? 0;
  counts.textContent =
    `${through} thing${through === 1 ? "" : "s"} through its panels` +
    (solid ? `, turned ${turn}°` : "");
  if (first || !moved) fitAll();
  settle();
  if (inThree()) await loadSolid(false);
}

async function loadSchematic(announce) {
  const mine = ++asked;
  if (project === null) {
    projectName.textContent = "";
    clear("No project selected.");
    return;
  }
  let answer;
  try {
    const sheet = single ? "&sheet=single" : "";
    answer = await request(`/api/circuit?project=${encodeURIComponent(project)}${sheet}`);
  } catch (error) {
    if (mine === asked) {
      clear(error.message);
      again(error, () => mine === asked, () => load(false));
    }
    return;
  }
  if (mine !== asked || viewName !== "schematic") return;
  // The arrangement was changed while this was on its way.
  if ((answer.arrangement === "single") !== single) return;
  projectName.textContent = project;
  if (answer.error) {
    clear(`The circuit cannot be read: ${answer.error}`);
    return;
  }
  const first = scene === null;
  circuit = answer.circuit;
  scene = answer.scene;
  if (sceneStyle.textContent !== answer.style) sceneStyle.textContent = answer.style;
  if (classesStyle.textContent !== answer.classes_style) classesStyle.textContent = answer.classes_style;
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
  // Opened with `&measure` after its token, the page measures itself
  // once and says what it found in its status line, where a pane's text
  // can be read.
  if (first && new URLSearchParams(location.hash.slice(1)).has("measure")) {
    const out = root.querySelector("[data-measure]");
    out.textContent = "measuring…";
    setTimeout(async () => {
      const found = await measure();
      out.textContent =
        ["each", "frame"]
          .map(
            (way) =>
              `${way}: drag ${found[way].drag.fps} fps (longest ${found[way].drag.worst} ms), ` +
              `pinch ${found[way].pinch.fps} fps (longest ${found[way].pinch.worst} ms)`,
          )
          .join("; ") + `; pixel ratio ${found.ratio}; pane ${found.pane.join("x")}; ${found.parts} parts`;
    }, 1500);
  }
  // A piece drawn again has lost its mark.
  settle();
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

// The heat's mark of the part that is pointed at or picked shows its
// whole tag: `RV1a` and `part:RV1` are both RV1's.
function markPicked() {
  for (const node of overlayGroup.querySelectorAll(".heat.picked")) node.classList.remove("picked");
  const found = /^(?:component|part|warning|heat):(.+)$/.exec(shown ?? "");
  if (!found) return;
  const marks = results?.marks?.parts ?? [];
  const mark =
    marks.find((one) => one.ref === found[1]) ?? marks.find((one) => one.ref === found[1].replace(/[a-z]$/, ""));
  if (mark) laid.get(`heat:${mark.ref}`)?.node.classList.add("picked");
}

// What is known about a component or, where a run measured it, a net, for
// the panel.
function describe(key) {
  shown = key ?? null;
  shadePicked();
  markPicked();
  for (const node of sceneGroup.querySelectorAll(".selected")) node.classList.remove("selected");
  for (const node of sceneGroup.querySelectorAll(".on-net")) node.classList.remove("on-net");
  if (viewName !== "schematic") {
    // What the backend says of the piece, lengths and all.
    const said = key ? scene?.about?.[key] : null;
    if (!said) {
      info.hidden = true;
      info.replaceChildren();
      return;
    }
    drawn.get(key)?.node.classList.add("selected");
    const net = drawn.get(key)?.node.dataset.net;
    if (net) {
      for (const node of sceneGroup.querySelectorAll("[data-net]")) {
        if (node.dataset.net === net) node.classList.add("on-net");
      }
    }
    rows(said.map(([word, value]) => [word, value]));
    return;
  }
  const old = results?.stale ? " (stale)" : "";
  if (key?.startsWith("reading:net:") || key?.startsWith("net:")) {
    const net = key.startsWith("net:") ? key.slice(4) : key.slice("reading:net:".length);
    drawn.get(`net:${net}`)?.node.classList.add("selected");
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
  // A control is its own component's, or its device's where that has
  // sections (`RV1a` and `RV1b` are `RV1`): never RV10's because RV1
  // begins the same.
  const device = component.ref.replace(/[a-z]$/, "");
  const control = circuit.controls.find((candidate) => candidate.ref === component.ref || candidate.ref === device);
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
  // Of a net on a board, its pads and copper rather than whole parts.
  if (viewName !== "schematic" && pickedAs.net !== null) {
    for (const node of sceneGroup.querySelectorAll("[data-net]")) {
      if (node.dataset.net === pickedAs.net) node.classList.add("picked");
    }
  }
  const boxes = [];
  for (const key of picked) {
    if (!(viewName !== "schematic" && pickedAs.net !== null)) drawn.get(key)?.node.classList.add("picked");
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

// What another pane picked out, in the pieces of the view that is shown.
function showPicked(bring) {
  const keys =
    pickedAs.net !== null
      ? keysOfNet(pickedAs.net)
      : viewName === "schematic"
        ? pickedAs.keys
        : pickedAs.devices.map((device) => `part:${device}`);
  pickOut(keys.filter((key) => drawn.has(key)), bring);
}

// Tells the other panes which component or net is pinned here, or that
// none is.
function tellPinned() {
  if (project === null) return;
  const subject = subjectOf(pinned);
  // What was picked out elsewhere is let go of: this is the pick now.
  pickedAs = { devices: [], keys: [], net: null };
  pickOut([], false);
  request("/api/circuit/highlight", {
    project,
    refs: subject?.ref === undefined ? [] : [subject.ref],
    ...(subject?.net === undefined ? {} : { net: subject.net }),
    from: PANE,
  }).catch(() => {});
}

// Brings one piece into view and marks it for a moment. It is named as
// the schematic names it; on the board it is the piece that is the same
// thing.
function pointAtPiece(key) {
  if (viewName !== "schematic") {
    const subject = key.startsWith("component:")
      ? { ref: key.slice("component:".length) }
      : key.startsWith("net:")
        ? { net: key.slice(4) }
        : key.startsWith("port:")
          ? { port: key.slice(5) }
          : null;
    key = keyFor(subject);
    if (!key) {
      // This view has no piece of it: it is pinned all the same, and
      // shows in the next view that has.
      if (subject?.ref !== undefined) {
        unseen = subject;
        describe((pinned = null));
      }
      return;
    }
  }
  const item = scene?.items.find((candidate) => candidate.key === key);
  if (!item) return;
  moved = true;
  const [left, top, right, bottom] = item.bounds;
  // With enough around it to see where it is.
  const margin = Math.max(8, (right - left) * 0.3, (bottom - top) * 0.3);
  show(fit(item.bounds, pane(), margin));
  const piece = drawn.get(key);
  if (piece) flash(piece.node);
  if (key.startsWith("component:") || key.startsWith("part:")) {
    pinned = key;
    unseen = null;
    describe(key);
  }
}

function keyOf(target) {
  return target.closest?.("[data-key]")?.dataset.key ?? null;
}

// What the panel can say something of.
function described(key) {
  if (viewName !== "schematic") return key && scene?.about?.[key] ? key : null;
  return key && /^(component|warning|reading|net):/.test(key) ? key : null;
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
canvas.addEventListener("pointerleave", () => sayPointer(null));
canvas.addEventListener("pointermove", (event) => {
  const box = place();
  sayPointer(pointAt(view, event.clientX - box.left, event.clientY - box.top, pane()));
  if (!drag) return;
  const dx = event.clientX - drag.x;
  const dy = event.clientY - drag.y;
  drag.travelled += Math.abs(dx) + Math.abs(dy);
  drag.x = event.clientX;
  drag.y = event.clientY;
  if (drag.travelled > 3) {
    moved = true;
    moveBy(-dx, -dy);
  }
});
canvas.addEventListener("pointerup", (event) => {
  if (canvas.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId);
  // A press without a drag is a click: it pins a component's details, or
  // lets go of them.
  if (drag && drag.travelled <= 3) {
    const key = described(drag.key);
    const before = pinned;
    pinned = key?.startsWith("warning:") ? `component:${key.slice("warning:".length)}` : key;
    unseen = null;
    describe(pinned);
    if (pinned !== before) tellPinned();
  }
  drag = null;
});
// A press the browser takes away (a touch that becomes a scroll, a
// dialog, the pointer's capture lost) ends the drag and is no click:
// without this the view went on following a pointer nobody held.
for (const gone of ["pointercancel", "lostpointercapture"]) {
  canvas.addEventListener(gone, () => {
    drag = null;
  });
}

canvas.addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    moved = true;
    const box = place();
    if (event.ctrlKey || event.metaKey) {
      // A pinch, or the wheel with a modifier: zoom about the pointer.
      const at = pointAt(view, event.clientX - box.left, event.clientY - box.top, pane());
      zoomBy(Math.exp(-event.deltaY / 200), at);
    } else {
      moveBy(event.deltaX, event.deltaY);
    }
  },
  { passive: false },
);

document.addEventListener("keydown", (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  if (event.target instanceof HTMLSelectElement) return;
  if (viewName === "enclosure" && canShade) {
    // The solid's own keys, and the arrows turn it.
    const turns = { ArrowLeft: [15, 0], ArrowRight: [-15, 0], ArrowUp: [0, 15], ArrowDown: [0, -15] };
    const look = viewer?.look() ?? DEFAULT_LOOK;
    let took = true;
    if (event.key === "3") setShaded(!shaded);
    else if (!inThree() || !viewer) took = false;
    else if (turns[event.key]) viewer.turn(...turns[event.key]);
    else if (event.key === "l") changeLook({ apart: look.apart > 0 ? 0 : APART });
    else if (event.key === "g") changeLook({ ghost: !look.ghost });
    else if (event.key === "k") changeLook({ section: look.section ? null : middleCut() });
    else if (event.key === "r" || event.key === "f" || event.key === "0") changeLook({ orbit: DEFAULT_LOOK.orbit });
    else if (event.key === "+" || event.key === "=") viewer.setZoom(viewer.zoom() * 1.25);
    else if (event.key === "-") viewer.setZoom(viewer.zoom() * 0.8);
    else took = false;
    if (took) {
      event.preventDefault();
      return;
    }
  }
  const centre = { x: view.x + view.w / 2, y: view.y + view.h / 2 };
  const step = 60;
  const moves = {
    ArrowLeft: [-step, 0],
    ArrowRight: [step, 0],
    ArrowUp: [0, -step],
    ArrowDown: [0, step],
  };
  if (event.key === "f" || event.key === "0") fitAll(true);
  else if (event.key === "+" || event.key === "=") show(zoom(view, 1.25, centre, limits()));
  else if (event.key === "-") show(zoom(view, 0.8, centre, limits()));
  else if (Object.values(OVERLAYS).some((overlay) => overlay.letter === event.key)) {
    const name = Object.keys(OVERLAYS).find((one) => OVERLAYS[one].letter === event.key);
    if (!OVERLAYS[name].button.hidden) setOverlay(name, !overlays.has(name));
  } else if (Object.values(VIEWS).some((view) => view.letter === event.key)) {
    setView(Object.keys(VIEWS).find((name) => VIEWS[name].letter === event.key));
  } else if (event.key === "1" && viewName === "schematic") setSingle(!single);
  else if (event.key === "x" && viewName === "board") setFlipped(!flipped);
  else if (event.key === "o" && viewName === "enclosure") setLook(!solid, turn);
  else if ((event.key === "[" || event.key === "]") && viewName === "enclosure" && solid) {
    setLook(solid, turn + (event.key === "[" ? -30 : 30));
  } else if (event.key === "Escape") {
    const had = pinned !== null || picked.length > 0 || unseen !== null;
    unseen = null;
    describe((pinned = null));
    if (had) tellPinned();
  }
  else if (moves[event.key]) show(pan(view, ...moves[event.key], pane()));
  else return;
  if (["+", "=", "-"].includes(event.key) || moves[event.key]) moved = true;
  event.preventDefault();
});

fitButton.addEventListener("click", () => fitAll(true));
singleButton.addEventListener("click", () => setSingle(!single));
flip.addEventListener("click", () => setFlipped(!flipped));
for (const [name, overlay] of Object.entries(OVERLAYS)) {
  overlay.button.addEventListener("click", () => setOverlay(name, !overlays.has(name)));
}
solidButton.addEventListener("click", () => setLook(!solid, turn));
// A cut down the middle of the box, from side to side.
function middleCut() {
  return { axis: "x", at: Math.round(((solidSize?.[0] ?? 60) * 1000) / 2) };
}
shadedButton.addEventListener("click", () => setShaded(!shaded));
lookName.addEventListener("change", () => {
  if (lookName.value) changeLook({ orbit: lookName.value.split(",").map(Number) });
});
apartButton.addEventListener("click", () => changeLook({ apart: viewer?.look().apart > 0 ? 0 : APART }));
ghostButton.addEventListener("click", () => changeLook({ ghost: !viewer?.look().ghost }));
cutButton.addEventListener("click", () => changeLook({ section: viewer?.look().section ? null : middleCut() }));
resetLook.addEventListener("click", () => changeLook({ orbit: DEFAULT_LOOK.orbit }));
fitButton.addEventListener("click", () => changeLook({ orbit: viewer?.look().orbit ?? DEFAULT_LOOK.orbit }));
for (const button of boxTools.querySelectorAll("[data-turn]")) {
  button.addEventListener("click", () => setLook(solid, turn + Number(button.dataset.turn)));
}
new ResizeObserver(() => {
  box = null;
  if (!scene) return;
  // A pane of no size shows nothing: the view waits for it as it is.
  const { width, height } = pane();
  if (!(width > 0 && height > 0)) return;
  if (moved) show(fit([view.x, view.y, view.x + view.w, view.y + view.h], pane()));
  else fitAll();
}).observe(canvas);

showControls();
if (!hasToken()) {
  state.textContent = "Opened without a token. Run `daudio up`.";
} else {
  // How each project was last looked at; the pane does without it.
  const recalled = request(REMEMBERED)
    .then((answer) => {
      if (answer?.value && typeof answer.value === "object" && !Array.isArray(answer.value)) {
        remembered = answer.value;
      }
    })
    .catch(() => {});
  events(
    async (event) => {
      if (event.type === "hello" || event.type === "project.selected") await recalled;
      handle(event);
    },
    (connected) => {
      if (!connected) state.textContent = "Waiting for the backend…";
    },
  );
}

function handle(event) {
  if (event.type === "hello" || event.type === "project.selected") {
    const next = event.data.project ?? null;
    if (event.type === "hello" && next === project && scene !== null) {
      // The connection came back to the project that is shown: what is
      // drawn is asked for again and stays where it was moved to.
      load(false);
      loadReading();
    } else if (next !== project || event.type === "hello") {
      project = next;
      reading = {};
      clear("");
      recall();
      load(false);
      loadReading();
    }
  } else if (event.type === "circuit.changed" && event.data.project === project) {
    // A board is drawn from its circuit too.
    load(true);
    loadReading();
  } else if (event.type === "board.changed" && event.data.project === project) {
    if (viewName === "board") load(true);
    // The board is in the box too.
    if (inThree()) load(false);
  } else if (event.type === "enclosure.changed" && event.data.project === project) {
    if (viewName === "enclosure") load(true);
  } else if (event.type === "enclosure.look" && event.data.project === project) {
    // A command said how to look at it: as a solid, that way.
    if (canShade) {
      shaded = true;
      Promise.resolve(viewName === "enclosure" ? showControls() : setView("enclosure")).then(() =>
        loadSolid(true),
      );
    }
  } else if (event.type === "parts.changed" || event.type === "refs.changed") {
    loadReading();
  } else if (event.type === "results.changed" && event.data.project === project) {
    load(false);
  } else if (
    event.type === "circuit.highlight" &&
    event.data.project === project &&
    event.data.from !== PANE
  ) {
    // The other pane's pick takes the place of what was pinned here.
    unseen = null;
    describe((pinned = null));
    pickedAs = {
      devices: event.data.devices ?? [],
      keys: event.data.keys ?? [],
      net: event.data.net ?? null,
    };
    showPicked(true);
    shadePicked();
  } else if (event.type === "circuit.show") {
    // To the view that is asked for, then to the piece in it.
    const { key, view, sheet } = event.data;
    // An arrangement is the schematic's: asked for alone, it is shown there.
    Promise.resolve(setView(view ?? (sheet ? "schematic" : viewName)))
      .then(() => (sheet ? setSingle(sheet === "single") : undefined))
      .then(() => {
        if (key) pointAtPiece(key);
      });
  }
}
