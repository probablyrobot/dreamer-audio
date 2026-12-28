// The production plan of the selected project, as the backend works it
// out: the gates of readiness, the orders, the steps of assembly with
// the board's pictures, the wires, the test sheet. The page shows the
// plan's words and pictures and works none out; when the project
// changes the plan is asked for again, so what is shown is never of an
// earlier state.
import { again, events, hasToken, request } from "./lib/bench.js";
import { unread } from "./lib/piece.js";

const root = document.getElementById("page");
const find = (name) => root.querySelector(`[data-${name}]`);
const [title, ready, of, state, parts] = ["project", "ready", "of", "state", "parts"].map(find);

let project = null;
let asked = 0;

function el(tag, props = {}, ...children) {
  const one = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (name === "text") one.textContent = value;
    else if (name === "class") one.className = value;
    else one.setAttribute(name, value);
  }
  one.append(...children.filter((child) => child !== null && child !== undefined));
  return one;
}

// A picture the backend made, put in as it is.
function picture(svg) {
  if (!svg) return null;
  const parsed = new DOMParser().parseFromString(svg, "image/svg+xml");
  const read = parsed.documentElement;
  if (read.nodeName !== "svg" || unread(parsed)) return null;
  read.removeAttribute("width");
  read.removeAttribute("height");
  return el("div", { class: "plan-picture" }, document.importNode(read, true));
}

const WORDS = { pass: "pass", fail: "fail", unknown: "not known" };
const LAMPS = { pass: "ok", fail: "bad", unknown: "warn" };

function list(target, lines, tag = "li") {
  target.replaceChildren(...lines.map((line) => el(tag, { text: line })));
}

function show(answer) {
  const { plan, pictures, units } = answer;
  ready.dataset.lamp = plan.ready ? "ok" : "bad";
  const open = plan.gates.filter((gate) => gate.state !== "pass").length;
  ready.textContent = plan.ready
    ? "ready: every gate passes"
    : `not ready: ${open} of ${plan.gates.length} gates do not pass`;
  of.textContent = `${plan.units} ${plan.units === 1 ? "unit" : "units"} · plan ${plan.of}`;
  of.title = "What this plan was made from: a plan written before with another name is out of date.";

  find("gates").replaceChildren(
    ...plan.gates.map((gate) =>
      el(
        "tr",
        { "data-gate": gate.name, "data-gate-state": gate.state },
        el("td", {}, el("span", { class: "lamp", "data-lamp": LAMPS[gate.state] ?? "warn", text: WORDS[gate.state] ?? gate.state })),
        el("th", { scope: "row", text: gate.name }),
        el("td", { text: gate.said }),
        el("td", {}, el("code", { text: gate.command })),
      ),
    ),
  );

  find("orders").replaceChildren(
    ...plan.orders.map((order) =>
      el(
        "li",
        { "data-order": order.from },
        el("h3", { text: order.name }),
        el("ul", { class: "plan-list" }, ...order.lines.map((line) => el("li", { text: line }))),
        order.amount ? el("p", { class: "figure", text: `comes to ${order.amount}` }) : null,
        el("p", { text: `lead time: ${order.lead}` }),
        el("p", {}, "what to give it: ", el("code", { text: order.command })),
      ),
    ),
  );
  list(find("costs"), plan.costs);

  find("steps").replaceChildren(
    ...plan.assembly.map((step, at) =>
      el(
        "li",
        { "data-step": String(at + 1) },
        el("h3", { text: step.title }),
        step.mind ? el("p", { class: "mind", text: step.mind }) : null,
        step.picture ? picture(pictures[`step-${at + 1}`]) : null,
        (step.parts ?? []).length > 0
          ? el(
              "table",
              { class: "plan-step-parts" },
              ...step.parts.map((part) =>
                el(
                  "tr",
                  { "data-ref": part.ref },
                  el("th", { scope: "row", text: part.ref }),
                  el("td", { text: part.what }),
                  el("td", { class: "figure", text: part.at ?? "" }),
                ),
              ),
            )
          : null,
        (step.lines ?? []).length > 0
          ? el("ul", { class: "plan-list" }, ...step.lines.map((line) => el("li", { text: line })))
          : null,
      ),
    ),
  );

  find("wiring-picture").replaceChildren(...[picture(pictures.wiring)].filter(Boolean));
  find("wires").replaceChildren(
    ...plan.wiring.map((wire) =>
      el(
        "li",
        {},
        `${wire.from} to ${wire.to}: ${wire.carries}`,
        el("span", { class: "figure", text: wire.length === undefined ? " · length not known" : ` · ${wire.length} mm` }),
      ),
    ),
  );
  if (plan.wiring.length === 0) {
    find("wires").replaceChildren(
      el("li", { text: "No wire is worked out: that takes a board with its wire pads and an enclosure with its jacks." }),
    );
  }

  const tests = plan.tests;
  const group = (heading, lines) =>
    lines.length === 0 ? [] : [el("h3", { text: heading }), el("ul", { class: "plan-list" }, ...lines.map((line) => el("li", { text: line })))];
  find("tests").replaceChildren(...[
    ...group("Before power", tests.before_power),
    el("h3", { text: "First power" }),
    tests.no_figures ? el("p", { class: "mind", text: `No figures: ${tests.no_figures}.` }) : null,
    el(
      "table",
      { class: "plan-readings" },
      ...tests.first_power.map((reading) =>
        el("tr", { "data-reading": reading.name }, el("th", { scope: "row", text: reading.name }), el("td", { class: "figure", text: reading.expect })),
      ),
    ),
    ...group("Signal", tests.signal),
    ...group("Trimmers", tests.trimmers),
    ...group("Listening", tests.listening),
    ...group("The unit's record", tests.record),
  ].filter(Boolean));

  list(find("safety"), plan.safety);
  find("batch").textContent = `${plan.units} ${plan.units === 1 ? "unit is" : "units are"} built. Serial numbers: ${plan.serial}.`;
  list(find("kit"), plan.kit);
  find("units").replaceChildren(
    ...(units.length === 0
      ? [el("tr", {}, el("td", { text: "No unit is logged: `daudio build unit SERIAL` logs one." }))]
      : units.map((unit) =>
          el(
            "tr",
            { "data-unit": unit.serial },
            el("th", { scope: "row", text: unit.serial }),
            el("td", { class: "figure", text: unit.built }),
            el("td", {}, el("span", { class: "lamp", "data-lamp": unit.result === "pass" ? "ok" : unit.result === "fail" ? "bad" : "warn", text: unit.result || "no result" })),
            el("td", { class: "figure", text: unit.of && unit.of !== plan.of ? `built to plan ${unit.of}, not this one` : "" }),
            el("td", { class: "figure", text: Object.entries(unit.readings ?? {}).map(([name, value]) => `${name} ${value}`).join(" · ") }),
            el("td", { text: unit.note ?? "" }),
          ),
        )),
  );
  list(find("notes"), plan.notes);

  for (const section of root.querySelectorAll("[data-part]")) section.hidden = false;
  parts.replaceChildren(
    ...[...root.querySelectorAll("[data-part]")].map((section) => {
      const button = el("button", { type: "button", text: section.dataset.part });
      button.addEventListener("click", () => section.scrollIntoView({ block: "start" }));
      return button;
    }),
  );
}

async function load() {
  const mine = ++asked;
  title.textContent = project ?? "No project selected";
  title.classList.toggle("none", project === null);
  if (project === null) {
    for (const section of root.querySelectorAll("[data-part]")) section.hidden = true;
    parts.replaceChildren();
    ready.textContent = "";
    of.textContent = "";
    state.textContent = "Select a project to see its plan.";
    return;
  }
  try {
    const answer = await request(`/api/build?project=${encodeURIComponent(project)}`);
    if (mine !== asked) return;
    show(answer);
    state.textContent = "";
  } catch (error) {
    if (mine !== asked) return;
    state.textContent = `The plan cannot be made: ${error.message}`;
    again(error, () => mine === asked, load);
  }
}

// What a plan is made from: when any of it changes, the plan is asked
// for again.
const CHANGES = [
  "circuit.changed",
  "board.changed",
  "enclosure.changed",
  "bom.changed",
  "build.changed",
  "parts.changed",
  "results.changed",
  "refs.changed",
];

if (!hasToken()) {
  state.textContent = "This page has no token. Open it with the address `daudio url plan` prints.";
} else {
  window.daudioPlan = { settled: () => asked };
  events(
    (event) => {
      if (event.type === "hello" || event.type === "project.selected") {
        const next = event.data.project ?? null;
        if (next !== project) {
          // Another project: nothing of the last one's plan stays while
          // this one's is made, or if it cannot be.
          for (const section of root.querySelectorAll("[data-part]")) section.hidden = true;
          parts.replaceChildren();
          ready.textContent = "";
          of.textContent = "";
        }
        project = next;
        load();
      } else if (CHANGES.includes(event.type) && (event.data?.project ?? project) === project) {
        load();
      }
    },
    (connected) => {
      if (!connected) state.textContent = "Waiting for the backend…";
    },
  );
}
