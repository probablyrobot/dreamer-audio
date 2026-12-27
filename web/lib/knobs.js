// The circuit's controls as knobs and switches that can be turned.
//
// A knob turned here is a trial position: the backend holds it, uses it
// for every run and tells every pane, and the circuit's file is as it
// was until the positions are kept. This draws what the backend says of
// each control (its position, the resistance each side of the wiper,
// its taper) and works none of it out; what it sends is the same
// operation `daudio circuit control REF POSITION --try` sends.
import { again, request } from "./bench.js";

const NS = "http://www.w3.org/2000/svg";
// A knob's travel on its face: from seven o'clock round to five.
const SWEEP = 270;
// How far the pointer moves for the whole travel.
const DRAG = 180;

const el = (name, attributes = {}, ...children) => {
  const made = name === "svg" || name === "circle" || name === "line" || name === "path"
    ? document.createElementNS(NS, name)
    : document.createElement(name);
  for (const [key, value] of Object.entries(attributes)) {
    if (key === "text") made.textContent = value;
    else made.setAttribute(key, value);
  }
  made.append(...children);
  return made;
};

// `root` is where they go; `project()` gives the project. `onState(answer)`
// is told what the backend last said. Answers with `{ refresh, state }`.
export function knobs(root, { project, onState = () => {} }) {
  let answer = { controls: [], tried: false };
  // The knob that is being turned, by its control: what the backend
  // says of it waits until it is let go.
  let held = null;
  const drawn = new Map();

  // One asking at a time, and the last position wins: a knob dragged
  // quickly does not queue a request for every pixel.
  let sending = false;
  let waiting = null;
  async function send(op) {
    if (sending) {
      waiting = op;
      return;
    }
    sending = true;
    try {
      take(await request("/api/controls", { project: project(), ...op }));
      root.dataset.refused = "";
    } catch (error) {
      root.dataset.refused = error.message;
      onState({ ...answer, error: error.message });
    }
    sending = false;
    if (waiting) {
      const next = waiting;
      waiting = null;
      send(next);
    }
  }

  const set = (reference, setting) => send({ op: "set", ref: reference, setting });

  function turnOf(knob) {
    return typeof knob.now === "number" ? knob.now : 0;
  }

  function pot(knob) {
    const pointer = el("line", { class: "pointer", x1: 0, y1: -4, x2: 0, y2: -13 });
    const stored = el("line", { class: "stored", x1: 0, y1: -15.5, x2: 0, y2: -18 });
    const dial = el(
      "svg",
      {
        class: "dial",
        viewBox: "-20 -20 40 40",
        role: "slider",
        tabindex: "0",
        "aria-valuemin": "0",
        "aria-valuemax": "1",
        "aria-label": `${knob.name}, ${knob.ref}`,
      },
      el("path", { class: "travel", d: arc(17) }),
      el("circle", { class: "cap", r: 13.5 }),
      stored,
      pointer,
    );
    const name = el("span", { class: "name", text: knob.name });
    const figure = el("span", { class: "figure" });
    const type = el("input", { class: "typed", size: "5", spellcheck: "false", "aria-label": `Position of ${knob.name}, 0 to 1`, hidden: "" });
    const reset = el("button", { type: "button", class: "reset", text: "stored", title: "Back to the stored position" });
    const sweep = el("button", {
      type: "button",
      class: "sweep",
      text: "sweep",
      title: "Run the frequency response at five positions across its travel",
    });
    const box = el("div", { class: "knob", "data-control": knob.ref, "data-kind": knob.kind }, dial, name, figure, type, reset, sweep);

    let turn = turnOf(knob);
    const show = (now, from) => {
      turn = now;
      pointer.setAttribute("transform", `rotate(${(now - 0.5) * SWEEP})`);
      stored.setAttribute("transform", `rotate(${(from.stored - 0.5) * SWEEP})`);
      dial.setAttribute("aria-valuenow", now.toFixed(3));
      dial.setAttribute("aria-valuetext", from.said);
      figure.textContent = from.said;
      box.dataset.tried = String(from.tried);
      box.dataset.turn = now.toFixed(3);
      reset.hidden = !from.tried;
    };
    const move = (to) => {
      const next = Math.round(Math.max(0, Math.min(1, to)) * 1000) / 1000;
      if (next === turn) return;
      // Where the knob is follows the hand at once; what it reads
      // follows the backend.
      turn = next;
      pointer.setAttribute("transform", `rotate(${(next - 0.5) * SWEEP})`);
      dial.setAttribute("aria-valuenow", next.toFixed(3));
      box.dataset.turn = next.toFixed(3);
      set(knob.ref, next);
    };

    dial.addEventListener("pointerdown", (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      dial.focus();
      dial.setPointerCapture(event.pointerId);
      held = knob.ref;
      const [from, at] = [turn, event.clientY - event.clientX];
      const drag = (moved) => {
        // Up or to the right turns it up; with shift, a tenth as fast.
        const far = at - (moved.clientY - moved.clientX);
        move(from + (far / DRAG) * (moved.shiftKey ? 0.1 : 1));
      };
      const done = () => {
        dial.removeEventListener("pointermove", drag);
        held = null;
        refresh();
      };
      dial.addEventListener("pointermove", drag);
      dial.addEventListener("pointerup", done, { once: true });
      dial.addEventListener("pointercancel", done, { once: true });
    });
    dial.addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        move(turn + (event.deltaY < 0 ? 1 : -1) * (event.shiftKey ? 0.002 : 0.01));
      },
      { passive: false },
    );
    dial.addEventListener("keydown", (event) => {
      const step = event.shiftKey ? 0.002 : 0.01;
      const to = {
        ArrowUp: turn + step,
        ArrowRight: turn + step,
        ArrowDown: turn - step,
        ArrowLeft: turn - step,
        PageUp: turn + 0.1,
        PageDown: turn - 0.1,
        Home: 0,
        End: 1,
      }[event.key];
      if (to === undefined) return;
      event.preventDefault();
      move(to);
    });
    // A double click types the position.
    dial.addEventListener("dblclick", () => {
      type.value = turn.toFixed(2);
      type.hidden = false;
      type.focus();
      type.select();
    });
    const typed = (keep) => {
      if (type.hidden) return;
      type.hidden = true;
      const to = Number(type.value);
      if (keep && type.value.trim() !== "" && Number.isFinite(to)) move(to);
    };
    type.addEventListener("keydown", (event) => {
      if (event.key === "Enter") typed(true);
      if (event.key === "Escape") typed(false);
    });
    type.addEventListener("blur", () => typed(true));
    reset.addEventListener("click", () => send({ op: "back", ref: knob.ref }));
    sweep.addEventListener("click", () =>
      root.dispatchEvent(new CustomEvent("sweep", { detail: { ref: knob.ref, name: knob.name } })),
    );
    return { box, show: (from) => show(turnOf(from), from) };
  }

  function arc(radius) {
    const at = (turn) => {
      const angle = ((turn - 0.5) * SWEEP * Math.PI) / 180;
      return `${(radius * Math.sin(angle)).toFixed(2)} ${(-radius * Math.cos(angle)).toFixed(2)}`;
    };
    return `M ${at(0)} A ${radius} ${radius} 0 1 1 ${at(1)}`;
  }

  function toggle(knob) {
    const name = el("span", { class: "name", text: knob.name });
    const keys = el("span", { class: "positions", role: "group", "aria-label": `${knob.name}, ${knob.ref}` });
    const reset = el("button", { type: "button", class: "reset", text: "stored", title: "Back to the stored position" });
    const box = el("div", { class: "knob switch", "data-control": knob.ref, "data-kind": "switch" }, keys, name, reset);
    for (const position of knob.positions) {
      const key = el("button", { type: "button", text: position, "data-position": position });
      key.addEventListener("click", () => set(knob.ref, position));
      keys.append(key);
    }
    reset.addEventListener("click", () => send({ op: "back", ref: knob.ref }));
    return {
      box,
      show: (from) => {
        for (const key of keys.children) {
          key.setAttribute("aria-pressed", String(key.dataset.position === from.now));
          key.dataset.stored = String(key.dataset.position === from.stored);
        }
        box.dataset.tried = String(from.tried);
        box.dataset.position = String(from.now);
        reset.hidden = !from.tried;
      },
    };
  }

  function take(next) {
    answer = next;
    const shape = next.controls.map((knob) => `${knob.ref}:${knob.kind}:${knob.name}:${(knob.positions ?? []).join()}`).join("|");
    if (root.dataset.shape !== shape) {
      root.dataset.shape = shape;
      drawn.clear();
      const panel = el("div", { class: "group", "data-group": "panel" });
      const trimmers = el("div", { class: "group trimmers", "data-group": "trimmers" });
      for (const knob of next.controls) {
        const made = knob.kind === "switch" ? toggle(knob) : pot(knob);
        drawn.set(knob.ref, made);
        (knob.kind === "trimmer" ? trimmers : panel).append(made.box);
      }
      if (trimmers.children.length > 0) trimmers.prepend(el("span", { class: "label", text: "trimmers" }));
      root.replaceChildren(panel, ...(trimmers.children.length > 0 ? [trimmers] : []));
    }
    for (const knob of next.controls) {
      // The one in the hand is where the hand has it.
      if (knob.ref === held) {
        const made = drawn.get(knob.ref);
        made.box.dataset.tried = String(knob.tried);
        made.box.querySelector(".figure").textContent = knob.said;
        made.box.querySelector(".reset").hidden = !knob.tried;
        continue;
      }
      drawn.get(knob.ref)?.show(knob);
    }
    root.dataset.tried = String(next.tried);
    onState(next);
  }

  async function refresh() {
    const of = project();
    if (of === null) return take({ controls: [], tried: false });
    try {
      take(await request(`/api/controls?project=${encodeURIComponent(of)}`));
    } catch (error) {
      take({ controls: [], tried: false, error: error.message });
      // Knobs that could not be asked for are asked for again.
      again(error, () => project() === of && answer?.error !== undefined, refresh);
    }
  }

  return {
    refresh,
    keep: () => send({ op: "keep" }),
    back: () => send({ op: "back" }),
    set,
    state: () => answer,
    box: (reference) => drawn.get(reference)?.box ?? null,
  };
}
