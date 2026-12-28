// The projects pane: the tree of folders and projects, and the search
// over it. Narrow by design: one line per row.
import { RequestError, events, hasToken, request } from "./lib/bench.js";
import {
  ancestors,
  changedPaths,
  folderPaths,
  hitRows,
  step,
  visibleRows,
} from "./lib/tree.js";

const root = document.getElementById("page");
const search = root.querySelector("[data-search]");
const list = root.querySelector("[data-list]");
const state = root.querySelector("[data-state]");
const versions = root.querySelector("[data-versions]");

// Where the closed folders are remembered: with the backend, so they
// outlast the page and the port it was served from.
const REMEMBERED = "/api/ui/projects-pane";

let tree = [];
let closed = new Set();
let selected = null;
let changed = new Set();
// The search results while there is a query, else null.
let hits = null;
let rows = [];
// The path of the row the keyboard is on.
let active = null;
let asked = 0;

function activeIndex() {
  return rows.findIndex((row) => row.path === active);
}

function draw() {
  rows = hits === null ? visibleRows(tree, closed) : hitRows(hits);
  if (activeIndex() < 0) {
    const first = hits === null ? rows.find((row) => row.path === selected) : undefined;
    active = (first ?? rows[0])?.path ?? null;
  }
  const made = rows.map((row, index) => {
    const item = document.createElement("li");
    item.id = `row-${index}`;
    item.setAttribute("role", "treeitem");
    item.setAttribute("aria-level", String(row.depth + 1));
    item.dataset.path = row.path;
    item.dataset.kind = row.kind;
    item.style.paddingLeft = `${0.35 + row.depth * 0.8}rem`;
    item.title = row.excerpt ? `${row.path}\n${row.excerpt}` : row.path;
    if (row.kind === "folder") item.setAttribute("aria-expanded", String(row.open));
    if (row.path === selected) item.setAttribute("aria-current", "true");
    if (row.path === active) item.classList.add("active");

    const twist = document.createElement("span");
    twist.className = "twist";
    twist.textContent = row.kind === "folder" ? (row.open ? "▾" : "▸") : "";
    const name = document.createElement("span");
    name.className = "name";
    name.textContent = row.name;
    // Search results are a flat list: nothing to open or close.
    if (hits === null) item.append(twist);
    item.append(name);
    if (row.where) {
      const where = document.createElement("span");
      where.className = "where";
      where.textContent = row.where;
      item.append(where);
    }
    if (changed.has(row.path)) {
      const dot = document.createElement("span");
      dot.className = "changed";
      dot.textContent = "●";
      dot.title = "Has changes that are not committed";
      dot.setAttribute("aria-label", "has changes that are not committed");
      item.append(dot);
    }
    return item;
  });
  // A row that is as it was stays the node it was. The list is drawn again
  // whenever anything changes anywhere, and a click that began on a row
  // must still end on it.
  made.forEach((item, index) => {
    const there = list.children[index];
    if (!there) list.append(item);
    else if (!there.isEqualNode(item)) there.replaceWith(item);
  });
  while (list.children.length > made.length) list.lastElementChild.remove();
  const at = activeIndex();
  if (at < 0) list.removeAttribute("aria-activedescendant");
  else list.setAttribute("aria-activedescendant", `row-${at}`);

  if (hits !== null && rows.length === 0) state.textContent = "Nothing found.";
  else if (hits === null && tree.length === 0) state.textContent = "No projects yet.";
  else state.textContent = "";
}

function activate(path) {
  active = path;
  draw();
  list.querySelector(".active")?.scrollIntoView({ block: "nearest" });
}

function toggle(path) {
  if (closed.has(path)) closed.delete(path);
  else closed.add(path);
  activate(path);
  // Folders that are gone are forgotten as they are saved.
  const there = new Set(folderPaths(tree));
  const kept = [...closed].filter((folder) => there.has(folder)).sort();
  request(REMEMBERED, { closed: kept }).catch(() => {});
}

function fail(error) {
  state.textContent = error instanceof RequestError ? error.message : String(error);
}

function choose(row) {
  if (row.kind === "folder") toggle(row.path);
  else request("/api/project/select", { project: row.path }).catch(fail);
}

// An answer is shown only if nothing was asked after it: two that
// overlap can come back in either order, and the older one would leave
// a tree on screen that is no longer the repository's.
let treeAsked = 0;
let versionsAsked = 0;
// The query the results on screen are of; none is the empty one.
let sought = "";

async function refresh() {
  const mine = ++treeAsked;
  const answer = await request("/api/projects");
  if (mine !== treeAsked) return;
  tree = answer.tree;
  draw();
  // A project that was renamed or deleted leaves the results as well.
  if (hits !== null) find(search.value);
}

// The branch and, when it is on a remote, how far ahead and behind it is;
// and which projects have changes that are not committed.
async function refreshVersions() {
  const mine = ++versionsAsked;
  const status = await request("/api/versions");
  if (mine !== versionsAsked) return;
  changed = changedPaths(status.changes);
  const parts = [status.branch];
  if (status.distance) parts.push(`↑${status.distance.ahead} ↓${status.distance.behind}`);
  else if (status.remote) parts.push("not pushed yet");
  if (status.changes.length > 0) parts.push(`${status.changes.length} changed`);
  versions.textContent = parts.join("  ");
  // Lit amber while something is not committed.
  versions.dataset.lamp = status.changes.length > 0 ? "warn" : "ok";
  versions.title = "Branch, commits ahead of and behind the remote, uncommitted changes";
  draw();
}

// Results replace the tree while there is a query.
async function find(query) {
  const mine = ++asked;
  if (query.trim() === "") {
    hits = null;
    sought = query;
    draw();
    return;
  }
  try {
    const found = await request(`/api/search?q=${encodeURIComponent(query)}`);
    // A slower answer to an earlier query is dropped.
    if (mine !== asked) return;
    // Other results start at their first; the same ones, come again for
    // a longer query, leave the keyboard's row where it was moved to.
    const same = hits !== null && hits.length === found.hits.length && hits.every((hit, index) => hit.path === found.hits[index].path);
    hits = found.hits;
    sought = query;
    if (!same) active = null;
    draw();
  } catch (error) {
    if (mine === asked) fail(error);
  }
}

function selectionChanged(project) {
  selected = project;
  // Shown where it is: the folders above it open. They are not saved as
  // open, so closing them again is remembered.
  if (project !== null) for (const folder of ancestors(project)) closed.delete(folder);
  if (hits === null && project !== null) activate(project);
  else draw();
}

let waiting;
search.addEventListener("input", () => {
  clearTimeout(waiting);
  waiting = setTimeout(() => find(search.value), 80);
});

list.addEventListener("click", (event) => {
  const item = event.target.closest("[role=treeitem]");
  if (!item) return;
  const row = rows.find((candidate) => candidate.path === item.dataset.path);
  if (!row) return;
  active = row.path;
  choose(row);
  draw();
});

document.addEventListener("keydown", (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  const typing = document.activeElement === search;
  if (event.key === "/" && !typing) {
    event.preventDefault();
    search.focus();
    search.select();
    return;
  }
  if (event.key === "Escape") {
    clearTimeout(waiting);
    search.value = "";
    find("");
    list.focus();
    return;
  }
  if (event.key === "Enter") {
    // Enter before the list has caught up with what was typed is for
    // what was typed: the search is made now, and its row is chosen.
    if (typing && search.value !== sought) {
      event.preventDefault();
      clearTimeout(waiting);
      const query = search.value;
      find(query).then(() => {
        if (search.value !== query || sought !== query) return;
        const row = rows[activeIndex()];
        if (row) choose(row);
      });
      return;
    }
    const row = rows[activeIndex()];
    if (row) {
      event.preventDefault();
      choose(row);
    }
    return;
  }
  // In the search field, left, right, Home and End belong to the text.
  const moves = typing
    ? ["ArrowDown", "ArrowUp"]
    : ["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight", "Home", "End"];
  if (!moves.includes(event.key)) return;
  event.preventDefault();
  const moved = step(rows, activeIndex(), event.key);
  if (moved.toggle !== undefined) toggle(moved.toggle);
  else if (moved.index >= 0) activate(rows[moved.index].path);
});

if (!hasToken()) {
  state.textContent = "Opened without a token. Run `daudio up`.";
} else {
  const reload = () => {
    refresh().catch(fail);
    refreshVersions().catch(() => {
      versions.textContent = "";
    });
  };
  const remembered = request(REMEMBERED)
    .then((answer) => {
      closed = new Set(answer.value?.closed ?? []);
    })
    .catch(() => {});
  events(
    (event) => {
      if (event.type === "hello" || event.type === "project.selected") {
        remembered.then(() => selectionChanged(event.data.project ?? null));
      } else if (event.type === "projects.changed" || event.type === "versions.changed") {
        reload();
      }
    },
    (connected) => {
      if (connected) remembered.then(reload);
      else state.textContent = "Waiting for the backend…";
    },
  );
}
