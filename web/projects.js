// The projects pane, for now: the tree of folders and projects.
// Clicking a project selects it for every pane.
import { RequestError, events, hasToken, request } from "./lib/bench.js";

const root = document.getElementById("page");
const list = root.querySelector("[data-list]");
const current = root.querySelector("[data-project]");
const state = root.querySelector("[data-state]");
let selected = null;

function mark() {
  current.textContent = selected ?? "No project selected";
  current.classList.toggle("none", selected === null);
  for (const button of list.querySelectorAll("button")) {
    button.setAttribute("aria-current", String(button.dataset.name === selected));
  }
}

// One row per folder and project, indented by depth.
function rows(nodes, depth = 0) {
  return nodes.flatMap((node) => {
    const item = document.createElement("li");
    item.style.paddingLeft = `${depth * 0.9}rem`;
    if (node.kind === "project") {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.name = node.path;
      button.textContent = node.name;
      button.addEventListener("click", () => select(node.path));
      item.append(button);
    } else {
      item.className = "folder";
      item.textContent = node.name;
    }
    return [item, ...rows(node.children ?? [], depth + 1)];
  });
}

async function refresh() {
  const { tree } = await request("/api/projects");
  list.replaceChildren(...rows(tree));
  state.textContent = tree.length === 0 ? "No projects yet." : "";
  mark();
}

async function select(name) {
  try {
    await request("/api/project/select", { project: name });
  } catch (error) {
    state.textContent = error instanceof RequestError ? error.message : String(error);
  }
}

if (!hasToken()) {
  state.textContent = "Opened without a token. Run `daudio up`.";
} else {
  const reload = () =>
    refresh().catch((error) => {
      state.textContent = error.message;
    });
  events(
    (event) => {
      if (event.type === "hello" || event.type === "project.selected") {
        selected = event.data.project ?? null;
        mark();
      } else if (event.type === "projects.changed") {
        reload();
      }
    },
    (connected) => {
      if (connected) reload();
      else state.textContent = "Waiting for the backend…";
    },
  );
}
