// The chassis pane: the box as a solid that turns, its panels side by
// side, the pictures an image model made for it as candidates, and a
// list of what is on them and of the artwork's marks. Everything shown
// is the backend's: the pieces of the drawing, the solid's triangles, each
// thing's place and finish in words. A change made here is an
// enclosure operation, the same a command gives; the pane asks again
// and draws what comes back.

import { able } from "./lib/able.js";
import { again, events, hasToken, request, requestBytes } from "./lib/bench.js";
import { piece as pieceOf } from "./lib/piece.js";
import { DEFAULT_LOOK, available as shadedAvailable, mount as mountSolid } from "./lib/solid.js";

const root = document.querySelector("#page");
const part = (name) => root.querySelector(`[data-${name}]`);
const title = part("project");
const lamp = part("lamp");
const state = part("state");
const boxName = part("box");
const material = part("material");
const finish = part("finish");
const boxColour = part("box-colour");
const boxUsual = part("box-usual");
const boxGloss = part("box-gloss");
const placeAll = part("place-all");
const canvas = part("solid");
const solidState = part("solid-state");
const faces = part("faces");
const things = part("things");
const thingName = part("thing-name");
const kind = part("kind");
const panel = part("panel");
const fromLeft = part("x");
const fromTop = part("y");
const colour = part("colour");
const usual = part("usual");
const madeOf = part("made-of");
const gloss = part("gloss");
const knob = part("knob");
const shaft = part("shaft");
const remove = part("remove");
const newName = part("new-name");
const newKind = part("new-kind");
const newPanel = part("new-panel");
const add = part("add");
const checkTitle = part("check-title");
const marks = part("marks");
const marksTable = part("marks-table");
const candidates = part("candidates");
const candidatesTitle = part("candidates-title");
const sceneStyle = document.querySelector("[data-scene-style]");

// What each control says when it can be used.
const SAYS = new Map([
  [boxName, "The standard box it is built in"],
  [material, "What the box is made of: a material of the catalogue"],
  [finish, "How the box is finished"],
  [boxColour, "The colour of the box"],
  [boxUsual, "The colour its finish usually has"],
  [boxGloss, "How much the box shines"],
  [placeAll, "Place everything of the circuit that is not placed yet"],
  [kind, "What kind of thing it is"],
  [panel, "The panel it comes through; it is put in the middle of another"],
  [fromLeft, "Its middle from the panel's left, seen from outside"],
  [fromTop, "Its middle from the panel's top, seen from outside"],
  [colour, "The colour of what stands out of the panel"],
  [usual, "The colour its kind usually has"],
  [madeOf, "What stands out of the panel is made of, for the look of it"],
  [gloss, "How much it shines"],
  [knob, "The knob on its shaft; one that does not go on the shaft is refused"],
  [shaft, "The shaft the control has, as its maker's sheet names them"],
  [remove, "Take it off its panel"],
  [newName, "A name of its own: footswitch, vent, or a control or a port of the circuit"],
  [newKind, "What kind of thing it is"],
  [newPanel, "The panel it comes through"],
  [add, "Put it in the middle of the panel; drag it from there"],
]);

// The state everything is drawn from.
let project = null;
let answer = null; // what /api/chassis last said
let failed = ""; // why it could not be asked
let picked = null; // the name of the thing that is picked
let said = ""; // what the last change did, or why it was refused
let refused = false;
let asked = 0;
let viewer = null;
let solidOf = null; // the project the solid was last fitted for
const canShade = shadedAvailable();

function element(name, attributes = {}, text = "") {
  const made = document.createElement(name);
  for (const [key, value] of Object.entries(attributes)) made.setAttribute(key, value);
  if (text) made.textContent = text;
  return made;
}

// A choice's options, made again only when they are other ones.
function options(select, list, chosen) {
  const wanted = JSON.stringify(list);
  if (select.dataset.options !== wanted) {
    select.replaceChildren(...list.map(([value, text]) => new Option(text, value)));
    select.dataset.options = wanted;
  }
  if (document.activeElement !== select || select.value !== chosen) select.value = chosen;
}

// A field shows what is stored unless it is being typed in.
function field(input, text) {
  if (document.activeElement !== input && input.value !== text) input.value = text;
}

const thing = () => answer?.chassis?.things.find((one) => one.what === picked) ?? null;
const mm = (length) => String(length / 1000);

// The pieces of the flat drawing, kept by their keys: one whose text is
// as it was stays as it is.
const drawn = new Map();

function drawFaces() {
  const scene = answer?.exists ? answer.scene : null;
  if (!scene) {
    drawn.clear();
    faces.replaceChildren();
    faces.removeAttribute("viewBox");
    return;
  }
  if (sceneStyle.textContent !== answer.style) sceneStyle.textContent = answer.style;
  const [left, top, right, bottom] = scene.bounds;
  const box = `${left} ${top} ${right - left} ${bottom - top}`;
  if (faces.getAttribute("viewBox") !== box) faces.setAttribute("viewBox", box);
  const keys = new Set(scene.items.map((item) => item.key));
  for (const [key, one] of drawn) {
    if (!keys.has(key)) {
      one.node.remove();
      drawn.delete(key);
    }
  }
  let before = null;
  for (const item of scene.items) {
    let one = drawn.get(item.key);
    if (!one || one.svg !== item.svg) {
      const node = pieceOf(item.svg);
      if (one) one.node.replaceWith(node);
      one = { svg: item.svg, node };
      drawn.set(item.key, one);
    }
    // In the drawing's order: what goes through a panel lies over it.
    const next = before ? before.nextSibling : faces.firstChild;
    if (one.node !== next) faces.insertBefore(one.node, next);
    before = one.node;
  }
  const key = thing()?.key ?? null;
  for (const [name, one] of drawn) one.node.classList.toggle("picked", name === key);
}

function drawThings() {
  const list = answer?.chassis?.things ?? [];
  const rows = list.map((one) => {
    const row = element("tr", { "data-what": one.what, "aria-selected": String(one.what === picked) });
    row.append(
      element("td", { class: "fig" }, one.what),
      element("td", {}, one.kind),
      element("td", {}, one.panel),
      element("td", { class: "fig" }, one.place),
      element("td", { class: "fig" }, one.finish ?? ""),
    );
    return row;
  });
  // A row that is as it was is kept, so that a press on it is not lost
  // to a draw between its down and its up.
  const had = new Map([...things.children].map((row) => [row.dataset.what, row]));
  things.replaceChildren(
    ...rows.map((row) => {
      const was = had.get(row.dataset.what);
      if (was && was.innerHTML === row.innerHTML) {
        was.setAttribute("aria-selected", row.getAttribute("aria-selected"));
        return was;
      }
      return row;
    }),
  );
}

// The artwork's marks, each with whether it is a picture that may be
// cut: one meant to run off its panel or to lie partly under what is on
// it. A row is kept while its mark is, so that a press on its box is
// not lost to a draw.
const marked = new Map();
const CUT =
  "It may be cut: it runs off the panel or lies partly under a knob or a nut, is cut at the panel's edge, and the check says what is cut off or hidden";

function drawMarks() {
  const list = answer?.exists ? (answer.chassis?.marks ?? []) : [];
  marksTable.hidden = list.length === 0;
  const ids = new Set(list.map((one) => one.id));
  for (const [id, row] of marked) {
    if (ids.has(id)) continue;
    row.node.remove();
    marked.delete(id);
  }
  let before = null;
  for (const one of list) {
    let row = marked.get(one.id);
    if (!row) {
      const node = element("tr", { "data-mark": one.id });
      const cells = [element("td", { class: "fig" }, one.id), element("td"), element("td"), element("td")];
      const box = element("input", { type: "checkbox", "data-cut": one.id, "aria-label": `${one.id} may be cut` });
      cells[3].append(box);
      node.append(...cells);
      row = { node, kind: cells[1], panel: cells[2], box };
      marked.set(one.id, row);
    }
    if (row.kind.textContent !== one.kind) row.kind.textContent = one.kind;
    if (row.panel.textContent !== one.panel) row.panel.textContent = one.panel;
    row.box.checked = one.may_be_cut;
    able(
      row.box,
      one.can_be_cut
        ? ""
        : `This is a ${one.kind}, to be seen whole: a graphic may be cut, and a rectangle or a circle that is filled.`,
      CUT,
    );
    const next = before ? before.nextSibling : marks.firstChild;
    if (row.node !== next) marks.insertBefore(row.node, next);
    before = row.node;
  }
}

// The candidates for the artwork, side by side: each on the box as it
// would stand, with who made it. A tile is kept while its candidate is,
// so that a press on it is not lost to a draw; its picture is asked for
// again only when the box is another.
const tiles = new Map();
const CHOOSE = "Make this the picture of its panel";
const BACK = "Take it off the box again; it stays a candidate";
const DISCARD = "Forget this candidate; one that is on the box stays on it";

function drawCandidates() {
  const list = answer?.exists ? (answer.candidates ?? []) : [];
  candidatesTitle.textContent = list.length > 0 ? "Pictures made for it" : "";
  const ids = new Set(list.map((one) => one.id));
  for (const [id, tile] of tiles) {
    if (ids.has(id)) continue;
    if (tile.address) URL.revokeObjectURL(tile.address);
    tile.node.remove();
    tiles.delete(id);
  }
  let before = null;
  for (const one of list) {
    let tile = tiles.get(one.id);
    if (!tile) {
      const node = element("figure", { "data-candidate": one.id });
      const picture = element("img", { alt: "" });
      const words = element("figcaption");
      const choose = element("button", { type: "button", "data-choose": one.id });
      const discard = element("button", { type: "button", "data-discard": one.id }, "Discard");
      node.append(picture, words, choose, discard);
      tile = { node, picture, words, choose, discard, look: null, address: null };
      tiles.set(one.id, tile);
    }
    const text = `${one.id}: ${one.said}${one.chosen ? ". On the box" : ""}`;
    if (tile.words.textContent !== text) tile.words.textContent = text;
    tile.picture.alt = `The box with the candidate ${one.id} on it`;
    tile.node.dataset.chosen = String(one.chosen);
    const press = one.chosen ? "Take off" : "Choose";
    if (tile.choose.textContent !== press) tile.choose.textContent = press;
    able(tile.choose, "", one.chosen ? BACK : CHOOSE);
    able(tile.discard, "", DISCARD);
    const next = before ? before.nextSibling : candidates.firstChild;
    if (tile.node !== next) candidates.insertBefore(tile.node, next);
    before = tile.node;
  }
  look();
}

// The pictures, one after another: each is the backend's shading of the
// box with that candidate on it.
let looking = false;
async function look() {
  if (looking) return;
  looking = true;
  try {
    for (;;) {
      const of = project;
      const wanted = (answer?.exists ? (answer.candidates ?? []) : []).find(
        (one) => tiles.get(one.id) && tiles.get(one.id).look !== one.look,
      );
      if (!wanted || of === null) break;
      const tile = tiles.get(wanted.id);
      tile.look = wanted.look;
      const ground = /^#([0-9a-f]{6})$/i.exec(getComputedStyle(candidates).getPropertyValue("--well").trim());
      let bytes = null;
      try {
        bytes = await requestBytes(
          `/api/enclosure/candidate?project=${encodeURIComponent(of)}&id=${encodeURIComponent(wanted.id)}&size=360${ground ? `&ground=${ground[1]}` : ""}`,
        );
      } catch {
        // Its picture is asked for again when the box is next another.
      }
      if (!tiles.has(wanted.id) || tiles.get(wanted.id) !== tile) continue;
      if (tile.address) URL.revokeObjectURL(tile.address);
      tile.address = bytes ? URL.createObjectURL(new Blob([bytes], { type: "image/png" })) : null;
      if (tile.address) tile.picture.src = tile.address;
      else tile.picture.removeAttribute("src");
    }
  } finally {
    looking = false;
  }
}

function drawCheck() {
  const check = answer?.check ?? null;
  const fill = (name, lines) => {
    part(name).replaceChildren(...lines.map((line) => element("li", {}, line)));
  };
  fill("faults", check?.faults ?? []);
  fill("left", check?.left ?? []);
  fill("notes", check?.notes ?? []);
  if (!check) checkTitle.textContent = "";
  else if (check.faults.length > 0) checkTitle.textContent = "What cannot stay as it is";
  else if (check.left.length > 0) checkTitle.textContent = "What is left to do";
  else checkTitle.textContent = "Nothing is wrong with the box, and nothing is left to do";
}

// Everything, from the state: the one place a control is made usable or
// not, with the reason.
function draw() {
  title.textContent = project ?? "Chassis";
  const there = answer !== null;
  const exists = answer?.exists === true;
  const chassis = exists ? answer.chassis : null;
  const choices = answer?.choices ?? null;
  const one = thing();

  if (project === null) {
    lamp.dataset.lamp = "off";
    lamp.textContent = "";
  } else if (failed) {
    lamp.dataset.lamp = "bad";
    lamp.textContent = "not read";
  } else if (!there) {
    lamp.dataset.lamp = "run";
    lamp.textContent = "reading";
  } else if (!exists) {
    lamp.dataset.lamp = "warn";
    lamp.textContent = "no box yet";
  } else if (answer.check.faults.length > 0) {
    lamp.dataset.lamp = "bad";
    lamp.textContent = `${answer.check.faults.length} wrong`;
  } else if (answer.check.left.length > 0) {
    lamp.dataset.lamp = "warn";
    lamp.textContent = `${answer.check.left.length} left to do`;
  } else {
    lamp.dataset.lamp = "ok";
    lamp.textContent = "as it should be";
  }
  if (project === null) state.textContent = "No project is selected.";
  else if (failed) state.textContent = failed;
  else if (said) state.textContent = said;
  else if (there && !exists) state.textContent = "This project has no box yet: choose one.";
  else state.textContent = "";
  state.dataset.lamp = refused || failed ? "bad" : "";

  const none = project === null ? "No project is selected." : !there ? "The chassis is being read." : "";
  const noBox = none || (exists ? "" : "There is no box yet: choose one first.");
  const noPick = noBox || (one ? "" : "Pick a thing on a panel, on the solid or in the list.");
  const noPiece =
    noPick || (one.piece ? "" : `Nothing of a ${one.kind} stands out of its panel to finish.`);

  // The box.
  options(
    boxName,
    [["", chassis && !chassis.box.name ? chassis.box.shape : "no box yet"], ...(choices?.boxes ?? []).map((name) => [name, name])],
    chassis?.box.name ?? "",
  );
  able(boxName, none, SAYS.get(boxName));
  options(
    material,
    [["", "none yet"], ...(answer?.materials ?? []).map((id) => [id, id])],
    chassis?.box.material ?? "",
  );
  able(material, noBox, SAYS.get(material));
  options(
    finish,
    [["", "none said"], ...(choices?.finishes ?? []).map((name) => [name, name])],
    chassis?.box.finish ?? "",
  );
  able(finish, noBox, SAYS.get(finish));
  if (chassis && document.activeElement !== boxColour) boxColour.value = chassis.box.colour;
  able(boxColour, noBox, SAYS.get(boxColour));
  able(
    boxUsual,
    noBox || (chassis.box.colour_said ? "" : "The box has its finish's usual colour."),
    SAYS.get(boxUsual),
  );
  options(
    boxGloss,
    (choices?.glosses ?? []).map((name) => [
      name,
      chassis && !chassis.box.gloss_said && chassis.box.gloss === name ? `${name} (usual)` : name,
    ]),
    chassis?.box.gloss ?? "",
  );
  able(boxGloss, noBox, SAYS.get(boxGloss));
  able(placeAll, noBox, SAYS.get(placeAll));

  // The thing that is picked.
  thingName.textContent = one ? `${one.what}, a ${one.kind} on the ${one.panel}` : "Nothing is picked";
  const kinds = (choices?.kinds ?? []).map(([name]) => [name, name]);
  const panels = (chassis?.panels ?? []).map((face) => [face.name, `${face.name}, ${face.said}`]);
  options(kind, kinds, one?.kind ?? "");
  able(kind, noPick, SAYS.get(kind));
  options(panel, panels, one?.panel ?? "");
  able(panel, noPick, SAYS.get(panel));
  field(fromLeft, one ? mm(one.at[0]) : "");
  able(fromLeft, noPick, SAYS.get(fromLeft));
  field(fromTop, one ? mm(one.at[1]) : "");
  able(fromTop, noPick, SAYS.get(fromTop));
  if (one?.colour && document.activeElement !== colour) colour.value = one.colour;
  able(colour, noPiece, SAYS.get(colour));
  able(usual, noPiece || (one.colour_said ? "" : "It has its kind's usual colour."), SAYS.get(usual));
  const usualOf = (name, saidSo, now) => (!saidSo && now === name ? `${name} (usual)` : name);
  options(
    madeOf,
    [
      ...(one && !one.made_of ? [["", "as its kind is"]] : []),
      ...(choices?.made_of ?? []).map((name) => [name, usualOf(name, one?.made_of_said, one?.made_of)]),
    ],
    one?.made_of ?? "",
  );
  able(madeOf, noPiece, SAYS.get(madeOf));
  options(
    gloss,
    (choices?.glosses ?? []).map((name) => [name, usualOf(name, one?.gloss_said, one?.gloss)]),
    one?.gloss ?? "",
  );
  able(gloss, noPiece, SAYS.get(gloss));
  // A knob and a shaft are a control's.
  const noShaft = noPick || (one.knob ? "" : `A ${one.kind} has no shaft for a knob.`);
  options(
    knob,
    (choices?.knobs ?? []).map(([name, about]) => [name, `${usualOf(name, one?.knob_said, one?.knob)}: ${about}`]),
    one?.knob ?? "",
  );
  able(knob, noShaft, SAYS.get(knob));
  options(
    shaft,
    (choices?.shafts ?? []).map(([name, about]) => [name, `${usualOf(name, one?.shaft_said, one?.shaft)}: ${about}`]),
    one?.shaft ?? "",
  );
  able(shaft, noShaft, SAYS.get(shaft));
  able(remove, noPick, SAYS.get(remove));

  // Something more.
  able(newName, noBox, SAYS.get(newName));
  options(newKind, kinds, newKind.value || (kinds[0]?.[0] ?? ""));
  able(newKind, noBox, SAYS.get(newKind));
  options(newPanel, panels, newPanel.value || (panels[0]?.[0] ?? ""));
  able(newPanel, noBox, SAYS.get(newPanel));
  const name = newName.value.trim();
  const taken = chassis?.things.some((known) => known.what === name);
  able(
    add,
    noBox || (name === "" ? "Give it a name first." : taken ? `${name} is on the box already: pick it to move it.` : ""),
    SAYS.get(add),
  );

  drawFaces();
  drawThings();
  drawMarks();
  drawCandidates();
  drawCheck();
  root.dataset.doing = !there && project !== null && !failed ? "reading" : "shown";
}

// The solid, asked for with the rest and fitted when it is another box.
async function loadSolid(mine) {
  if (!canShade) {
    solidState.textContent = "This pane cannot shade a solid: the panels below are the box.";
    canvas.hidden = true;
    return;
  }
  if (!answer?.exists) {
    viewer?.show(null);
    return;
  }
  if (!viewer) {
    viewer = mountSolid(canvas, {
      picked(found) {
        pick(found?.what ?? null, true);
      },
    });
    if (!viewer) return;
  }
  let solid;
  try {
    solid = await request(`/api/enclosure/solid?project=${encodeURIComponent(project)}&apart=0`);
  } catch {
    return;
  }
  if (mine !== asked || !solid.exists) return;
  const size = `${project} ${solid.model.size.join()}`;
  if (solidOf !== size) viewer.setLook(structuredClone(DEFAULT_LOOK), true);
  solidOf = size;
  // What is picked is marked on its panel and in the list, and not on
  // the solid: there it keeps the colour it is finished in.
  viewer.show(solid.model);
}

// The chassis is read again. Whoever waits for this waits for the newest
// reading there is, not for the one they started: a change that is back
// and the backend's word of it each ask, in either order, and the one
// asked first is dropped. It ending must not look like the chassis read.
let newest = Promise.resolve();
function load() {
  const mine = ++asked;
  newest = read(mine);
  return newest;
}

async function read(mine) {
  if (project === null) {
    answer = null;
    failed = "";
    draw();
    return;
  }
  try {
    const next = await request(`/api/chassis?project=${encodeURIComponent(project)}`);
    if (mine !== asked) return newest;
    answer = next;
    failed = "";
  } catch (error) {
    if (mine !== asked) return newest;
    failed = `The chassis cannot be read: ${error.message}`;
    again(error, () => mine === asked, load);
  }
  if (picked !== null && !thing()) picked = null;
  draw();
  await loadSolid(mine);
}

// Picks a thing, or none, and tells the other panes unless they told us.
function pick(what, tell) {
  if (what !== null && !answer?.chassis?.things.some((one) => one.what === what)) what = null;
  if (what === picked) return;
  picked = what;
  draw();
  if (!tell || project === null) return;
  const one = thing();
  request("/api/circuit/highlight", {
    project,
    refs: one?.key.startsWith("part:") ? [one.what] : [],
    from: "chassis",
  }).catch(() => {});
}

// Changes go to the backend one after another, each said when it is
// back; nothing is off while one is on its way. A change that depends on
// how the box is (one figure of a place, of two) is given as a function:
// it is asked for its operations when its turn comes, with the changes
// before it made and read, and makes none by giving nothing.
let last = Promise.resolve();
function change(wanted) {
  if (project === null) return last;
  const of = project;
  last = last.then(async () => {
    if (project !== of) return;
    const ops = typeof wanted === "function" ? wanted() : wanted;
    if (!ops) return;
    try {
      const made = await request("/api/enclosure/edit", { project: of, ops });
      if (project !== of) return;
      said = made.result.join("; ");
      refused = false;
    } catch (error) {
      if (project !== of) return;
      said = error.message;
      refused = true;
    }
    await load();
  });
  return last;
}

// A length typed in millimetres, in the file's micrometres; none for
// what is no length.
function length(text) {
  const given = Number(text.trim().replace(",", "."));
  return text.trim() !== "" && Number.isFinite(given) ? Math.round(given * 1000) : null;
}

function refuse(why) {
  said = why;
  refused = true;
  draw();
}

const middle = (name) => {
  const face = answer?.chassis?.panels.find((one) => one.name === name);
  return face ? [Math.round(face.size[0] / 2), Math.round(face.size[1] / 2)] : null;
};

boxName.addEventListener("change", () => {
  if (boxName.value !== "") change([{ op: "box", name: boxName.value }]);
  else draw();
});
material.addEventListener("change", () => {
  // With no material, the finish goes with it: said again if there is one.
  const kept = answer?.chassis?.box.finish ?? null;
  if (material.value !== "") change([{ op: "material", id: material.value }]);
  else change(kept ? [{ op: "material" }, { op: "material", finish: kept }] : [{ op: "material" }]);
});
finish.addEventListener("change", () => {
  const kept = answer?.chassis?.box.material ?? null;
  if (finish.value !== "") change([{ op: "material", finish: finish.value }]);
  else change(kept ? [{ op: "material" }, { op: "material", id: kept }] : [{ op: "material" }]);
});
boxColour.addEventListener("change", () => change([{ op: "finish", colour: boxColour.value }]));
boxUsual.addEventListener("click", () => change([{ op: "finish", colour: "none" }]));
boxGloss.addEventListener("change", () => change([{ op: "finish", gloss: boxGloss.value }]));
placeAll.addEventListener("click", () => change([{ op: "place_all" }]));

kind.addEventListener("change", () => {
  const one = thing();
  if (one) change([{ op: "place", what: one.what, panel: one.panel, at: one.at, kind: kind.value }]);
});
panel.addEventListener("change", () => {
  const one = thing();
  const at = middle(panel.value);
  if (one && at) change([{ op: "place", what: one.what, panel: panel.value, at }]);
});
// A figure typed into one of the two fields of a place moves the thing
// along that one way. The other figure is the thing's own when the
// change's turn comes, not the other field's text: that text is the
// pane's, written again at every draw, and a draw of the box as it was
// before a change still on its way would give that change's figure back.
function moved(axis, input) {
  const what = picked;
  if (!thing()) return;
  const typed = length(input.value);
  if (typed === null) {
    refuse("A place is millimetres from the panel's left and from its top: 12.5");
    return;
  }
  change(() => {
    const one = answer?.chassis?.things.find((known) => known.what === what);
    if (!one || one.at[axis] === typed) return null;
    const at = [...one.at];
    at[axis] = typed;
    return [{ op: "place", what, panel: one.panel, at }];
  });
}
fromLeft.addEventListener("change", () => moved(0, fromLeft));
fromTop.addEventListener("change", () => moved(1, fromTop));
const finishOf = (what) => (how) => change([{ op: "finish", what, ...how }]);
colour.addEventListener("change", () => thing() && finishOf(picked)({ colour: colour.value }));
usual.addEventListener("click", () => thing() && finishOf(picked)({ colour: "none" }));
madeOf.addEventListener("change", () => thing() && finishOf(picked)({ made_of: madeOf.value || "none" }));
gloss.addEventListener("change", () => thing() && finishOf(picked)({ gloss: gloss.value }));
knob.addEventListener("change", () => thing() && change([{ op: "knob", what: picked, knob: knob.value }]));
shaft.addEventListener("change", () => thing() && change([{ op: "knob", what: picked, shaft: shaft.value }]));
remove.addEventListener("click", () => thing() && change([{ op: "remove", what: picked }]));
marks.addEventListener("change", (event) => {
  const box = event.target.closest("input[data-cut]");
  if (box) change([{ op: "art_cut", ids: [box.dataset.cut], may: box.checked }]);
});

newName.addEventListener("input", draw);
add.addEventListener("click", () => {
  const what = newName.value.trim();
  const at = middle(newPanel.value);
  if (what === "" || !at) return;
  change([{ op: "place", what, panel: newPanel.value, at, kind: newKind.value }]).then(() => {
    if (answer?.chassis?.things.some((one) => one.what === what)) {
      newName.value = "";
      pick(what, true);
      draw();
    }
  });
});

things.addEventListener("click", (event) => {
  const row = event.target.closest("tr[data-what]");
  if (row) pick(row.dataset.what === picked ? null : row.dataset.what, true);
});

// A thing on a panel is picked by a press and moved by a drag: where it
// is let go is its place, to the half millimetre.
const SNAP = 500;
let drag = null;
const whatOf = (node) => {
  const piece = node.closest?.(".item[data-key]");
  if (!piece) return null;
  const one = answer?.chassis?.things.find((known) => known.key === piece.dataset.key);
  return one ? { one, piece } : null;
};
// A place of the pane in a node's own millimetres.
const within = (node, event) => {
  const matrix = node.getScreenCTM();
  return matrix ? new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse()) : null;
};
faces.addEventListener("pointerdown", (event) => {
  const found = whatOf(event.target);
  if (!found || event.button !== 0) return;
  const inner = found.piece.querySelector("g[transform]");
  const from = inner && within(inner, event);
  const on = within(faces, event);
  if (!from || !on) return;
  drag = { ...found, inner, from, on, far: false, id: event.pointerId };
  faces.setPointerCapture?.(event.pointerId);
});
faces.addEventListener("pointermove", (event) => {
  if (!drag || event.pointerId !== drag.id) return;
  const on = within(faces, event);
  if (!on) return;
  const [dx, dy] = [on.x - drag.on.x, on.y - drag.on.y];
  if (Math.hypot(dx, dy) > 0.6) drag.far = true;
  if (drag.far) drag.piece.setAttribute("transform", `translate(${dx} ${dy})`);
});
function drop(event, cancelled) {
  if (!drag || event.pointerId !== drag.id) return;
  const { one, piece, inner, from, far } = drag;
  drag = null;
  piece.removeAttribute("transform");
  if (cancelled) return;
  if (!far) {
    pick(one.what === picked ? null : one.what, true);
    return;
  }
  const to = within(inner, event);
  if (!to) return;
  const snap = (value) => Math.round(value / SNAP) * SNAP;
  const at = [snap(one.at[0] + (to.x - from.x) * 1000), snap(one.at[1] + (to.y - from.y) * 1000)];
  if (one.what !== picked) pick(one.what, true);
  change([{ op: "place", what: one.what, panel: one.panel, at }]);
}
faces.addEventListener("pointerup", (event) => drop(event, false));
faces.addEventListener("pointercancel", (event) => drop(event, true));

candidates.addEventListener("click", (event) => {
  const choose = event.target.closest("[data-choose]");
  const discard = event.target.closest("[data-discard]");
  if (choose && !choose.disabled) {
    const id = choose.dataset.choose;
    change(() => {
      const one = answer?.candidates?.find((known) => known.id === id);
      if (!one) return null;
      return [one.chosen ? { op: "art_choose", id, back: true } : { op: "art_choose", id }];
    });
  } else if (discard && !discard.disabled) {
    const id = discard.dataset.discard;
    change(() => (answer?.candidates?.some((known) => known.id === id) ? [{ op: "art_discard", ids: [id] }] : null));
  }
});

if (!hasToken()) {
  state.textContent = "This page has no token. Open it with the address `daudio url chassis` prints.";
} else {
  events(
    (event) => {
      const mine = event.data?.project === project;
      if (event.type === "hello" || event.type === "project.selected") {
        const next = event.data.project ?? null;
        if (next !== project || event.type === "hello") {
          if (next !== project) {
            picked = null;
            answer = null;
            said = "";
            refused = false;
            // The box of the project before is not shown under this
            // one's name while this one's is read.
            viewer?.show(null);
          }
          project = next;
          draw();
          load();
        }
      } else if (
        (["enclosure.changed", "circuit.changed", "board.changed"].includes(event.type) && mine) ||
        event.type === "parts.changed"
      ) {
        load();
      } else if (event.type === "circuit.highlight" && mine && event.data.from !== "chassis") {
        const names = [...(event.data.devices ?? []), ...(event.data.refs ?? [])];
        const found = answer?.chassis?.things.find((one) => names.includes(one.what));
        picked = found?.what ?? null;
        draw();
      }
    },
    () => {},
  );
  // For a test and the console.
  window.daudioChassis = {
    settled: () => asked > 0 && root.dataset.doing === "shown",
    picked: () => picked,
    viewer: () => viewer,
    answer: () => answer,
    looked: () => !looking && [...tiles.values()].every((tile) => tile.look !== null),
  };
}
draw();
