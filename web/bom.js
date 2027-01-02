// The bill of materials pane: the list the backend derives, as a table
// to sort, filter and pick lines from. It works nothing out: every
// number it shows is text the backend gave. A line picked here is picked
// out on the canvas, and a component picked there picks its line here.

import { able } from "./lib/able.js";
import { RequestError, again, events, hasToken, request, run as runAtBench } from "./lib/bench.js";

const root = document.getElementById("page");
const part = (name) => root.querySelector(`[data-${name}]`);
const title = part("project");
const sum = part("sum");
const state = part("state");
const body = part("lines");
const detail = part("line");
const notes = part("notes");
const filter = part("filter");
const marked = part("marked");
const run = part("run");
const region = part("region");
const prefer = part("prefer");
const builds = part("builds");
const seller = part("seller");
const buyingSum = part("buying");
const sellers = part("sellers");

// What a mark is called in a row, and how much it matters: `bad` is a
// part that will not do, `warn` one to look at, `open` something not
// done yet.
const MARKS = {
  under_rated: ["under-rated", "bad"],
  reversed: ["reversed", "bad"],
  wrong_kind: ["wrong kind", "bad"],
  not_made: ["not made", "bad"],
  little_margin: ["little margin", "warn"],
  no_rating: ["no rating", "warn"],
  unknown_part: ["unknown part", "warn"],
  parts_differ: ["parts differ", "warn"],
  other_model: ["other model", "warn"],
  not_chosen: ["no part", "open"],
  no_price: ["no price", "open"],
};

let project = null;
// The answer of `/api/buying`: where the parts are bought for and the
// plan the backend makes of the offers it keeps, or null. The pane
// looks nothing up: offers are found with `daudio bom source`.
let buying = null;
// The answer of `/api/bom`: `{project, bom, stale}`, or null.
let answer = null;
// The rows as they are shown: lines and extras alike.
let rows = [];
// The id of the picked row, or null.
let picked = null;
let sort = { by: null, down: false };
let onlyMarked = false;
// Counts loads, so that a slow answer does not replace a newer one.
let asked = 0;
// What the list last said of itself in the status line: that there is
// none, or no line to show; nothing, when there is nothing to say.
let ofList = "";

function element(name, properties = {}, children = []) {
  const node = document.createElement(name);
  for (const [key, value] of Object.entries(properties)) {
    if (key === "class") node.className = value;
    else if (key === "text") node.textContent = value;
    else node.setAttribute(key, value);
  }
  node.append(...children);
  return node;
}

// A link only to the web: an address in the catalogue was written by
// whoever added the part.
function link(address, text) {
  if (!/^https?:\/\//i.test(address)) return document.createTextNode(text);
  return element("a", { href: address, target: "_blank", rel: "noreferrer noopener", text });
}

// The rows of an answer: what a line and an extra have in common.
function rowsOf(bom) {
  const lines = bom.lines.map((line, order) => ({
    id: `line:${line.refs.join(",")}`,
    order,
    refs: line.refs,
    quantity: line.quantity,
    what: line.description,
    fit: line.fit,
    live: line.live ?? "",
    note: line.note ?? "",
    needs: line.needs ?? [],
    marks: line.marks ?? [],
    price: line.price ?? null,
    cost: line.cost ?? null,
    datasheet: line.datasheet ?? "",
    candidates: line.candidates ?? [],
    kind: line.kind.replaceAll("_", " "),
    value: line.value,
    part: line.part,
    extra: false,
  }));
  const extras = bom.extras.map((line, order) => ({
    id: `extra:${line.id}`,
    order: lines.length + order,
    refs: [line.id],
    quantity: line.quantity,
    what: line.description,
    fit: true,
    note: line.note ?? "",
    needs: [],
    marks: line.marks ?? [],
    price: line.price ?? null,
    cost: line.cost ?? null,
    datasheet: "",
    candidates: [],
    kind: "extra",
    value: "",
    part: "",
    extra: true,
  }));
  return [...lines, ...extras];
}

// How near a row is to what it is rated for: the backend's own numbers,
// compared and not changed. A row with no rating sorts after those with.
function strain(row) {
  let worst = -1;
  for (const need of row.needs) {
    if (need.rating > 0) worst = Math.max(worst, need.seen / need.rating);
  }
  return worst;
}

const KEYS = {
  quantity: (row) => row.quantity,
  refs: (row) => row.order,
  what: (row) => row.what.toLowerCase(),
  need: (row) => strain(row),
  each: (row) => (row.price ? Number(row.price.each) : -1),
};

function matches(row, words) {
  if (onlyMarked && !row.marks.some((mark) => MARKS[mark.kind]?.[1] !== "open")) return false;
  if (words.length === 0) return true;
  const text = [
    row.refs.join(" "),
    row.what,
    row.kind,
    row.value,
    row.part,
    row.note,
    row.fit ? "" : "not fitted",
    ...row.marks.map((mark) => MARKS[mark.kind]?.[0] ?? mark.kind),
  ]
    .join(" ")
    .toLowerCase();
  return words.every((word) => text.includes(word));
}

function visible() {
  const words = filter.value.toLowerCase().split(/\s+/).filter(Boolean);
  const shown = rows.filter((row) => matches(row, words));
  if (sort.by) {
    const key = KEYS[sort.by];
    shown.sort((a, b) => {
      const [x, y] = [key(a), key(b)];
      const order = x < y ? -1 : x > y ? 1 : a.order - b.order;
      return sort.down ? -order : order;
    });
  }
  return shown;
}

function badge(mark) {
  const [name, weight] = MARKS[mark.kind] ?? [mark.kind.replaceAll("_", " "), "warn"];
  return element("span", { class: `mark ${weight}`, title: mark.message, text: name });
}

function needCell(row) {
  const cell = element("td", { class: "need" });
  for (const need of row.needs) {
    const text = need.rating_text ? `${need.seen_text} / ${need.rating_text}` : need.seen_text;
    cell.append(element("span", { title: `${need.what} at ${need.at}`, text }));
  }
  return cell;
}

function draw() {
  const shown = visible();
  // A row that is as it was is kept, not made again: the list is drawn
  // whenever the backend says something changed, and a row made anew
  // between a press and its release would lose the click.
  const had = new Map([...body.children].map((line) => [line.dataset.id, line]));
  const kept = (line) => {
    const was = had.get(line.dataset.id);
    return was && was.outerHTML === line.outerHTML ? was : line;
  };
  const made = shown.map((row) => {
      const what = element("td", { class: "what" }, [
        element("span", { class: "text", text: row.what }),
        ...(row.fit ? [] : [element("span", { class: "mark open", text: "not fitted" })]),
        ...row.marks.map(badge),
      ]);
      const line = element(
        "tr",
        {
          "data-id": row.id,
          tabindex: "0",
          "aria-selected": String(row.id === picked),
          class: [row.fit ? "" : "unfitted", row.extra ? "extra" : ""].join(" ").trim(),
        },
        [
          element("td", { class: "qty", text: String(row.quantity) }),
          element("td", { class: "refs", text: row.refs.join(", ") }),
          what,
          needCell(row),
          element("td", {
            class: "each",
            text: row.price ? `${row.price.each} ${row.price.currency}` : "",
          }),
          buyCell(row),
          element("td", { class: "sheet" }, row.datasheet ? [link(row.datasheet, "PDF")] : []),
        ],
      );
      return kept(line);
  });
  // Nothing is taken out and put back when the rows are the same ones
  // in the same order.
  if (made.length !== body.children.length || made.some((line, at) => body.children[at] !== line)) {
    body.replaceChildren(...made);
  }
  for (const button of root.querySelectorAll("[data-sort]")) {
    const mine = button.dataset.sort === sort.by;
    button.parentElement.setAttribute(
      "aria-sort",
      mine ? (sort.down ? "descending" : "ascending") : "none",
    );
  }
  describe();
  if (!answer) return;
  listSays(
    rows.length === 0
      ? "The circuit has no parts yet."
      : shown.length === 0
        ? "No line matches."
        : "",
  );
}

// The list says something of itself in the status line, or no longer
// does. The list is loaded and drawn whenever the backend says
// something changed, by this pane or not, so only what is new of the
// list is written, and only the list's own words are taken away: what
// the line says of something that was done (a file saved, a refusal, a
// run that goes on) stays said.
function listSays(message) {
  if (message === ofList) return;
  if (message !== "" || state.textContent === ofList) state.textContent = message;
  ofList = message;
}

// Everything about the picked row, for the columns that gave way.
// The line of the plan a row is, if the plan has it.
function bought(row) {
  if (!buying?.buying || row.extra) return null;
  return buying.buying.lines.find((line) => line.refs.join(",") === row.refs.join(",")) ?? null;
}

// Where a row is bought: the backend's own few words, and the page.
function buyCell(row) {
  const line = bought(row);
  if (!line) return element("td", { class: "buy" });
  const offer = line.chosen === undefined ? null : line.offers[line.chosen];
  const cell = element("td", { class: `buy ${offer ? "" : "open"}`.trim(), title: line.said }, [
    offer ? link(offer.address, line.brief) : document.createTextNode(line.brief),
  ]);
  return cell;
}

// One offer in words, all of them the backend's.
function offerText(offer) {
  return [offer.said, ...(offer.notes ?? [])].join("; ");
}

function describe() {
  const row = rows.find((candidate) => candidate.id === picked);
  if (!row) {
    detail.hidden = true;
    detail.replaceChildren();
    return;
  }
  const pairs = [
    [row.refs.join(", "), row.extra ? "extra" : row.kind],
    ["buy", `${row.quantity} x ${row.what}`],
    ["value", row.value],
    ["part", row.part],
    ...row.needs.map((need) => [
      `${need.what} at rest`,
      `${need.seen_text} at ${need.at}; wants ${need.wanted_text}` +
        (need.rating_text ? `; rated ${need.rating_text}` : "") +
        (need.margin_text ? `, ${need.margin_text} what it sees` : ""),
    ]),
    ...row.marks.map((mark) => [MARKS[mark.kind]?.[0] ?? mark.kind, mark.message]),
    ["would do", row.candidates.join(", ")],
    ["fitted", row.fit ? "" : "no"],
    ["plays live as", row.live],
    ["note", row.note],
    [
      "price",
      row.price
        ? `${row.price.each} ${row.price.currency} each, ${row.price.source}, ${row.price.date}` +
          (row.cost && row.quantity > 1 ? `; ${row.cost} for ${row.quantity}` : "")
        : "",
    ],
  ].filter(([, value]) => value);
  const kept = pairs.flatMap(([name, value]) => [
    element("dt", { text: name }),
    element("dd", { text: value }),
  ]);
  if (row.datasheet) {
    kept.push(element("dt", { text: "datasheet" }), element("dd", {}, [link(row.datasheet, row.datasheet)]));
  }
  const line = bought(row);
  if (line) {
    if (!line.resolved) {
      kept.push(
        element("dt", { text: "still a need" }),
        element("dd", { text: `it lacks ${line.missing.join(", ")}` }),
      );
    }
    line.offers.forEach((offer, at) => {
      kept.push(
        element("dt", { text: at === line.chosen ? `buy at ${offer.name}` : offer.name }),
        element("dd", { "data-offer": offer.seller }, [link(offer.address, offerText(offer))]),
      );
    });
    if (line.offers.length === 0) {
      kept.push(element("dt", { text: "buy" }), element("dd", { text: line.said }));
    }
    for (const search of line.searches ?? []) {
      kept.push(
        element("dt", { text: `search ${search.name}` }),
        element("dd", {}, [link(search.address, search.address)]),
      );
    }
    if (line.alternates?.length) {
      kept.push(
        element("dt", { text: "stand in" }),
        element("dd", { text: line.alternates.join(", ") }),
      );
    }
  }
  detail.replaceChildren(...kept);
  detail.hidden = false;
}

function summary(bom) {
  const said = [`${bom.count} to buy`];
  for (const total of bom.totals) said.push(`${total.amount} ${total.currency}`);
  if (bom.unpriced > 0) said.push(`${bom.unpriced} unpriced`);
  if (bom.needs > 0) said.push(`${bom.needs} only ${bom.needs === 1 ? "a need" : "needs"}`);
  return said.join(" · ");
}

function option(value, text) {
  return element("option", { value, text });
}

// What the plan is asked for: the pane's own choices, for this look.
function wanted() {
  const query = new URLSearchParams({ project, prefer: prefer.value || "lowest" });
  if (builds.value) query.set("builds", builds.value);
  if (seller.value) query.set("sellers", seller.value);
  return query;
}

// Shows where the parts are bought: the region, the choices, what each
// seller comes to, with a file to give it.
function drawBuying() {
  const plan = buying?.buying ?? null;
  if (document.activeElement !== region) region.value = buying?.place?.region ?? "";
  region.title =
    buying?.place?.from === "repository"
      ? "As the repository says; type a country to say it for this project"
      : "The country this project is bought for";
  const count = builds.value || "1";
  builds.replaceChildren(
    ...(buying?.builds ?? [1]).map((number) => option(String(number), `${number} built`)),
  );
  builds.value = [...builds.options].some((item) => item.value === count) ? count : "1";
  const only = seller.value;
  seller.replaceChildren(
    option("", "all sellers"),
    ...(plan?.serving ?? []).map((item) => option(item.seller, item.name)),
  );
  seller.value = [...seller.options].some((item) => item.value === only) ? only : "";
  buyingSum.textContent = plan ? plan.brief : (buying?.why ?? "");
  // A seller's line that is as it was is kept, as a row of the list
  // is: this is drawn whenever the backend says something changed, and
  // a Basket made anew between a press and its release would lose the
  // click.
  const had = new Map([...sellers.children].map((line) => [line.dataset.of, line]));
  const made = (plan?.sellers ?? []).map((item) => {
    const record = buying.sellers.find((candidate) => candidate.id === item.seller);
    const basket = element("button", {
      type: "button",
      "data-basket": item.seller,
      title: "Save what is bought from it as a file to give to it; nothing is ordered",
      text: "Basket",
    });
    const line = element("li", { "data-of": item.seller }, [
      element("span", { class: "fig", text: item.said }),
      basket,
      ...(record?.order ? [link(record.order, "Order page")] : []),
    ]);
    const was = had.get(item.seller);
    return was && was.outerHTML === line.outerHTML ? was : line;
  });
  if (made.length !== sellers.children.length || made.some((line, at) => sellers.children[at] !== line)) {
    sellers.replaceChildren(...made);
  }
}

async function loadBuying() {
  if (project === null) {
    buying = null;
    drawBuying();
    return;
  }
  const mine = asked;
  try {
    const next = await request(`/api/buying?${wanted()}`);
    if (mine !== asked) return;
    buying = next;
  } catch {
    if (mine !== asked) return;
    buying = null;
  }
  drawBuying();
  // The rows are the same and only their `Buy` cells are new: what the
  // status line says (a refusal, a file saved) stays said.
  const said = state.textContent;
  draw();
  state.textContent = said;
}

region.addEventListener("change", async () => {
  if (project === null) return;
  const code = region.value.trim().toUpperCase();
  try {
    await request("/api/bom/edit", { project, ops: [{ op: "region", region: code }] });
    state.textContent = "";
    delete state.dataset.lamp;
  } catch (error) {
    state.textContent = error instanceof RequestError ? error.message : "The region was not kept.";
    state.dataset.lamp = "bad";
  }
  loadBuying();
});
for (const choice of [prefer, builds, seller]) choice.addEventListener("change", loadBuying);

sellers.addEventListener("click", async (event) => {
  const button = event.target.closest("[data-basket]");
  if (!button || project === null) return;
  const query = wanted();
  query.set("seller", button.dataset.basket);
  try {
    const basket = await request(`/api/buying/basket?${query}`);
    save(basket.name, basket.text, "text/plain");
    state.textContent = `Saved ${basket.name}. Nothing is ordered.`;
    state.dataset.lamp = "ok";
  } catch (error) {
    state.textContent = error instanceof RequestError ? error.message : "The basket was not made.";
    state.dataset.lamp = "bad";
  }
});

function clear(message) {
  answer = null;
  buying = null;
  drawBuying();
  rows = [];
  picked = null;
  sum.textContent = "";
  notes.replaceChildren();
  run.hidden = true;
  draw();
  listSays(message);
}

async function load() {
  const mine = ++asked;
  if (project === null) {
    title.textContent = "";
    clear("No project selected.");
    return;
  }
  title.textContent = project;
  try {
    const next = await request(`/api/bom?project=${encodeURIComponent(project)}`);
    if (mine !== asked) return;
    answer = next;
  } catch (error) {
    if (mine !== asked) return;
    clear(error instanceof RequestError ? error.message : "The backend did not answer.");
    again(error, () => mine === asked, load);
    return;
  }
  rows = rowsOf(answer.bom);
  if (!rows.some((row) => row.id === picked)) picked = null;
  sum.textContent = summary(answer.bom);
  notes.replaceChildren(
    ...answer.bom.notes.map((note) => element("li", { class: "note", text: note })),
  );
  // Nothing to measure in a circuit without parts.
  run.hidden = rows.every((row) => row.extra);
  run.textContent = answer.bom.measured ? "Measure again" : "Measure";
  root.classList.toggle("unmeasured", !answer.bom.measured);
  draw();
  loadBuying();
}

// Picks a row, or none, and tells the other panes unless they told us.
function pick(id, tell) {
  picked = id;
  for (const line of body.children) {
    line.setAttribute("aria-selected", String(line.dataset.id === picked));
  }
  describe();
  if (!tell || project === null) return;
  const row = rows.find((candidate) => candidate.id === picked);
  request("/api/circuit/highlight", {
    project,
    refs: row && !row.extra ? row.refs : [],
    from: "bom",
  }).catch(() => {});
}

body.addEventListener("click", (event) => {
  if (event.target.closest("a")) return;
  const line = event.target.closest("tr[data-id]");
  if (line) pick(line.dataset.id === picked ? null : line.dataset.id, true);
});

body.addEventListener("keydown", (event) => {
  const line = event.target.closest("tr[data-id]");
  if (!line) return;
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    pick(line.dataset.id === picked ? null : line.dataset.id, true);
  } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    const next = event.key === "ArrowDown" ? line.nextElementSibling : line.previousElementSibling;
    next?.focus();
  }
});

for (const button of root.querySelectorAll("[data-sort]")) {
  button.addEventListener("click", () => {
    const by = button.dataset.sort;
    // A third press goes back to the list's own order.
    if (sort.by !== by) sort = { by, down: by === "need" || by === "each" };
    else if (sort.down === (by === "need" || by === "each")) sort = { by, down: !sort.down };
    else sort = { by: null, down: false };
    draw();
  });
}

filter.addEventListener("input", draw);
marked.addEventListener("click", () => {
  onlyMarked = !onlyMarked;
  marked.setAttribute("aria-pressed", String(onlyMarked));
  draw();
});

document.addEventListener("keydown", (event) => {
  if (event.key === "/" && document.activeElement !== filter) {
    event.preventDefault();
    filter.focus();
  } else if (event.key === "Escape") {
    if (document.activeElement === filter && filter.value !== "") {
      filter.value = "";
      draw();
    } else if (picked !== null) {
      pick(null, true);
    }
  }
});

// The run's button, from what the pane is doing: the one place it is
// made usable or not, with the reason.
let running = false;
const RUN_SAYS = run.title;
function drawRun() {
  able(
    run,
    project === null ? "No project is selected." : running ? "The circuit is being run at rest." : "",
    RUN_SAYS,
  );
}
drawRun();

run.addEventListener("click", async () => {
  if (project === null || running) return;
  const of = project;
  running = true;
  drawRun();
  state.textContent = "Running the circuit at rest…";
  state.dataset.lamp = "run";
  try {
    // The answer comes as `results.changed`, which loads the list again.
    await runAtBench({ project: of, name: "op" });
    if (project === of) state.textContent = "";
  } catch (error) {
    if (project === of) {
      state.textContent = error instanceof RequestError ? error.message : "The run failed.";
      state.dataset.lamp = "bad";
    }
  } finally {
    running = false;
    drawRun();
  }
});

function save(name, text, type) {
  const address = URL.createObjectURL(new Blob([text], { type }));
  const anchor = element("a", { href: address, download: name });
  document.body.append(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(address), 1000);
}

for (const button of root.querySelectorAll("[data-export]")) {
  button.addEventListener("click", async () => {
    if (project === null) return;
    const format = button.dataset.export;
    try {
      const exported = await request(
        `/api/bom/export?project=${encodeURIComponent(project)}&format=${format}`,
      );
      if (format === "csv") {
        save(exported.name, exported.text, "text/csv");
        state.textContent = `Saved ${exported.name}.`;
        state.dataset.lamp = "ok";
        return;
      }
      // A table is for pasting into the notes; where the clipboard is
      // not to be had, it is saved as a file.
      try {
        await navigator.clipboard.writeText(exported.text);
        state.textContent = "Copied the table.";
        state.dataset.lamp = "ok";
      } catch {
        save(exported.name, exported.text, "text/markdown");
        state.textContent = `Saved ${exported.name}.`;
        state.dataset.lamp = "ok";
      }
    } catch (error) {
      state.textContent = error instanceof RequestError ? error.message : "The export failed.";
      state.dataset.lamp = "bad";
    }
  });
}

if (!hasToken()) {
  state.textContent = "Opened without a token. Run `daudio up`.";
} else {
  events(
    (event) => {
      const mine = event.data?.project === project;
      if (event.type === "hello" || event.type === "project.selected") {
        const next = event.data.project ?? null;
        if (next !== project || event.type === "hello") {
          // What the status line said of another project is not of
          // this one.
          if (next !== project) {
            state.textContent = "";
            ofList = "";
          }
          project = next;
          picked = null;
          drawRun();
          load();
        }
      } else if (
        (["circuit.changed", "results.changed", "bom.changed"].includes(event.type) && mine) ||
        event.type === "parts.changed"
      ) {
        load();
      } else if (event.type === "circuit.highlight" && mine && event.data.from !== "bom") {
        const row = rows.find(
          (candidate) =>
            !candidate.extra && candidate.refs.some((ref) => event.data.devices.includes(ref)),
        );
        pick(row?.id ?? null, false);
        body.querySelector('tr[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
      }
    },
    (connected) => {
      // Taken away again by the list that loads when it is back.
      if (!connected) listSays("Waiting for the backend…");
    },
  );
}
