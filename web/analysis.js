// The analysis pane: what the last run of the selected project said, and
// what its probes read. The plots are not built yet.
import { events, hasToken, request } from "./lib/bench.js";

const root = document.getElementById("page");
const projectName = root.querySelector("[data-project]");
const state = root.querySelector("[data-state]");
const run = root.querySelector("[data-run]");
const lines = root.querySelector("[data-report]");
const probes = root.querySelector("[data-probes]");

let project = null;
let asked = 0;

const PHRASES = {
  op: "operating point",
  ac: "frequency response",
  tran: "transient",
  dc: "DC sweep",
  transfer: "transfer curve",
  noise: "noise",
};

function eng(value, unit) {
  if (!Number.isFinite(value)) return "";
  if (Math.abs(value) < 5e-15) return `0 ${unit}`;
  const prefixes = [[1e9, "G"], [1e6, "M"], [1e3, "k"], [1, ""], [1e-3, "m"], [1e-6, "µ"], [1e-9, "n"], [1e-12, "p"]];
  const [scale, prefix] =
    prefixes.find(([size]) => Math.abs(value) >= size * 0.9995) ?? prefixes.at(-1);
  const scaled = value / scale;
  const digits = Math.abs(scaled) < 9.995 ? 2 : Math.abs(scaled) < 99.95 ? 1 : 0;
  return `${scaled.toFixed(digits)} ${prefix}${unit}`;
}

function line(text, kind) {
  const item = document.createElement("li");
  item.textContent = text;
  if (kind) item.className = kind;
  return item;
}

function show(report) {
  lines.replaceChildren();
  probes.replaceChildren();
  probes.hidden = true;
  if (!report) {
    run.textContent = "";
    state.textContent = project === null ? "" : "Nothing has run yet. Try `daudio sim run op`.";
    return;
  }
  state.textContent = "";
  run.textContent = `${report.name}: ${PHRASES[report.kind] ?? report.kind}${
    report.cached ? " (kept from an earlier run)" : ""
  }`;
  lines.replaceChildren(
    ...report.summary.map((text) => line(text)),
    ...(report.warnings ?? []).map((warning) => line(warning.message, "warning")),
    ...(report.notes ?? []).map((note) => line(note, "note")),
  );
  // What each probe read, where the run was one that reads them at rest.
  const table = report.tables.find((candidate) => candidate.name === "probes");
  if (!table) return;
  const caption = document.createElement("caption");
  caption.textContent = "Probes";
  probes.append(caption);
  table.rows.forEach((name, row) => {
    const tr = document.createElement("tr");
    tr.dataset.probe = name;
    const th = document.createElement("th");
    th.textContent = name;
    const td = document.createElement("td");
    td.textContent = table.columns
      .map((column) => eng(column.values[row], column.unit))
      .filter((text) => text !== "")
      .join(", ");
    tr.append(th, td);
    probes.append(tr);
  });
  probes.hidden = false;
}

async function load() {
  const mine = ++asked;
  projectName.textContent = project ?? "No project selected";
  projectName.classList.toggle("none", project === null);
  if (project === null) {
    show(null);
    return;
  }
  try {
    const answer = await request(`/api/sim/last?project=${encodeURIComponent(project)}`);
    if (mine === asked) show(answer.report);
  } catch (error) {
    if (mine === asked) {
      show(null);
      state.textContent = error.message;
    }
  }
}

if (!hasToken()) {
  state.textContent = "Opened without a token. Run `daudio up`.";
} else {
  events(
    (event) => {
      if (event.type === "hello" || event.type === "project.selected") {
        project = event.data.project ?? null;
        load();
      } else if (event.type === "results.changed" && event.data.project === project) {
        load();
      }
    },
    (connected) => {
      if (!connected) state.textContent = "Waiting for the backend…";
    },
  );
}
