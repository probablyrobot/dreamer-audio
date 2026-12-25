// The projects tree as rows, and moving through them with the keyboard.
// No page in here: plain data in, plain data out.

// The folder a path is in, or null at the top. A name never holds a `/`.
export function parentOf(path) {
  const at = path.lastIndexOf("/");
  return at < 0 ? null : path.slice(0, at);
}

// Every folder above a path, outermost first.
export function ancestors(path) {
  const above = [];
  for (let parent = parentOf(path); parent !== null; parent = parentOf(parent)) {
    above.unshift(parent);
  }
  return above;
}

// The rows to draw: every node whose folders are all open. `closed` is a
// Set of folder paths.
export function visibleRows(tree, closed, depth = 0, rows = []) {
  for (const node of tree) {
    const folder = node.kind === "folder";
    const open = folder && !closed.has(node.path);
    rows.push({ path: node.path, name: node.name, kind: node.kind, depth, open });
    if (open) visibleRows(node.children ?? [], closed, depth + 1, rows);
  }
  return rows;
}

// Search results as rows: one line each, with the folder beside the name.
export function hitRows(hits) {
  return hits.map((hit) => ({
    path: hit.path,
    name: hit.path.slice(hit.path.lastIndexOf("/") + 1),
    where: parentOf(hit.path) ?? "",
    excerpt: hit.excerpt,
    kind: "project",
    depth: 0,
    open: false,
  }));
}

// Every folder path in the tree.
export function folderPaths(tree, paths = []) {
  for (const node of tree) {
    if (node.kind === "folder") {
      paths.push(node.path);
      folderPaths(node.children ?? [], paths);
    }
  }
  return paths;
}

// Which rows carry the mark for uncommitted changes: the changed projects,
// and every folder above one. `changes` is the status's list.
export function changedPaths(changes) {
  const marked = new Set();
  for (const group of changes) {
    if (group.project) {
      marked.add(group.project);
      for (const folder of ancestors(group.project)) marked.add(folder);
    }
  }
  return marked;
}

// What a key does with row `index` active. Returns the row to make active
// and, for a folder to open or close, `toggle` with its path.
export function step(rows, index, key) {
  const last = rows.length - 1;
  if (last < 0) return { index: -1 };
  const at = Math.min(Math.max(index, 0), last);
  const row = rows[at];
  switch (key) {
    case "ArrowDown":
      return { index: index < 0 ? 0 : Math.min(at + 1, last) };
    case "ArrowUp":
      return { index: index < 0 ? last : Math.max(at - 1, 0) };
    case "Home":
      return { index: 0 };
    case "End":
      return { index: last };
    case "ArrowRight":
      if (row.kind !== "folder") return { index: at };
      if (!row.open) return { index: at, toggle: row.path };
      // Into an open folder, if it has anything in it.
      return { index: at < last && rows[at + 1].depth > row.depth ? at + 1 : at };
    case "ArrowLeft": {
      if (row.kind === "folder" && row.open) return { index: at, toggle: row.path };
      const parent = rows.findIndex((other) => other.path === parentOf(row.path));
      return { index: parent < 0 ? at : parent };
    }
    default:
      return { index: at };
  }
}
