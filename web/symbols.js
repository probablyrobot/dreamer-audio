// The review page: every symbol in every rotation, on the grid, with its
// pins marked and named and its labels where they would go.
import { hasToken, request } from "./lib/bench.js";
import { labels, outline, svg } from "./lib/symbols.js";

const sheet = document.querySelector("[data-sheet]");
const state = document.querySelector("[data-state]");
const UNIT = 13; // pixels per grid step on this page

function cell(library, symbol, rot) {
  // Room for the largest side in any rotation, and for the labels.
  const reach = Math.ceil(Math.max(...symbol.bounds.map(Math.abs))) + 3;
  const dots = [];
  for (let x = -reach; x <= reach; x += 1) {
    for (let y = -reach; y <= reach; y += 1) {
      dots.push(svg("circle", { class: "dot", cx: x, cy: y, r: 0.06 }));
    }
  }
  const drawing = outline(library, symbol, { rot });
  for (const pin of symbol.pins) {
    drawing.append(svg("circle", { class: "pin", cx: pin.x, cy: pin.y, r: 0.22, stroke: "none" }));
  }
  // Pin names are upright, just off the pin, away from the middle.
  const names = symbol.pins.map((pin) => {
    const turned = { 0: [pin.x, pin.y], 90: [pin.y, -pin.x], 180: [-pin.x, -pin.y], 270: [-pin.y, pin.x] }[rot];
    const name = svg("text", {
      class: "pin-name",
      x: turned[0] + 0.3,
      y: turned[1] - 0.35,
      "font-size": 0.7,
    });
    name.textContent = pin.name;
    return name;
  });
  const sample = symbol.pins.length > 1 ? { reference: "R12", value: "4.7k" } : { reference: "", value: "" };
  const size = 2 * reach * UNIT;
  const picture = svg(
    "svg",
    { viewBox: `${-reach} ${-reach} ${2 * reach} ${2 * reach}`, width: size, height: size },
    [...dots, drawing, ...names, labels(library, symbol, { rot, ...sample })],
  );
  const figure = document.createElement("figure");
  figure.dataset.symbol = symbol.id;
  figure.dataset.rot = rot;
  const caption = document.createElement("figcaption");
  caption.textContent = `${rot}°`;
  figure.append(picture, caption);
  return figure;
}

async function draw() {
  const library = await request("/api/symbols");
  sheet.replaceChildren(
    ...library.symbols.map((symbol) => {
      const section = document.createElement("section");
      const title = document.createElement("h2");
      title.textContent = symbol.name;
      const id = document.createElement("code");
      id.textContent = symbol.id;
      title.append(" ", id);
      const row = document.createElement("div");
      row.className = "rotations";
      row.append(...library.rotations.map((rot) => cell(library, symbol, rot)));
      section.append(title, row);
      return section;
    }),
  );
  state.textContent = `${library.symbols.length} symbols, each at ${library.rotations.join("°, ")}°. Dots are the grid; marked points are pins.`;
}

if (!hasToken()) state.textContent = "Opened without a token. Run `daudio up`.";
else draw().catch((error) => (state.textContent = error.message));
