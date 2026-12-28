// A piece of a drawing the backend made, as a node of this page.
//
// What cannot be read as SVG is not put into the page. A browser answers
// an ill-formed piece with a document that holds its own message about
// the error (`parsererror`), in its own colours, and that is no part of
// a drawing: such a piece becomes an empty group, so that the rest of
// the drawing stands and the next piece of the same key takes its place.

const SVG = "http://www.w3.org/2000/svg";

// Whether a document a text was read into is what the text said.
export function unread(parsed) {
  return parsed.getElementsByTagName("parsererror").length > 0;
}

export function piece(svg) {
  const parsed = new DOMParser().parseFromString(
    `<svg xmlns="${SVG}">${svg}</svg>`,
    "image/svg+xml",
  );
  const first = parsed.documentElement.firstElementChild;
  if (!first || unread(parsed) || first.namespaceURI !== SVG) {
    const empty = document.createElementNS(SVG, "g");
    empty.setAttribute("class", "unread");
    return empty;
  }
  return document.importNode(first, true);
}
