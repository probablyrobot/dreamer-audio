// Drawing symbols from the library the backend serves (`/api/symbols`).
// The library is data: pins on grid points, an outline of paths in grid
// units, and where the labels go in each rotation.

const SVG = "http://www.w3.org/2000/svg";

export function svg(name, attributes = {}, children = []) {
  const element = document.createElementNS(SVG, name);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  element.append(...children);
  return element;
}

// The outline of a symbol, turned counter-clockwise by `rot` degrees and
// mirrored left to right first if asked. In grid units, about its origin.
export function outline(library, symbol, { rot = 0, mirror = false } = {}) {
  const turn = `rotate(${-rot})${mirror ? " scale(-1 1)" : ""}`;
  return svg(
    "g",
    {
      class: "symbol",
      transform: turn,
      fill: "none",
      stroke: "currentColor",
      "stroke-width": library.stroke,
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
    },
    symbol.outline.map((stroke) =>
      svg("path", { d: stroke.d, ...(stroke.fill ? { fill: "currentColor" } : {}) }),
    ),
  );
}

// The reference and the value beside a symbol, upright in every rotation.
export function labels(library, symbol, { rot = 0, mirror = false, reference = "", value = "" }) {
  const placed = symbol.labels[library.rotations.indexOf(rot)];
  const flipped = { start: "end", end: "start", middle: "middle" };
  const text = (label, content, size, kind) => {
    const node = svg("text", {
      class: kind,
      x: mirror ? -label.x : label.x,
      y: label.y,
      "font-size": size,
      "text-anchor": mirror ? flipped[label.anchor] : label.anchor,
      "dominant-baseline": "central",
      fill: "currentColor",
    });
    node.textContent = content;
    return node;
  };
  return svg("g", { class: "labels" }, [
    text(placed.reference, reference, library.reference_text, "reference"),
    text(placed.value, value, library.value_text, "value"),
  ]);
}
