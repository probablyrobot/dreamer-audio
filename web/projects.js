// The projects pane, for now: the folders of the projects repository.
// Clicking one selects it for every pane.
import { RequestError, hasToken, request, selectedProject } from "./lib/bench.js";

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

async function refresh() {
  const { projects } = await request("/api/projects");
  list.replaceChildren(
    ...projects.map(({ name }) => {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.name = name;
      button.textContent = name;
      button.addEventListener("click", () => select(name));
      item.append(button);
      return item;
    }),
  );
  if (projects.length === 0) {
    state.textContent = "No projects yet.";
  }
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
  selectedProject(
    (name) => {
      selected = name;
      mark();
    },
    (connected) => {
      state.textContent = connected ? "" : "Waiting for the backend…";
      if (connected) {
        refresh().catch((error) => {
          state.textContent = error.message;
        });
      }
    },
  );
}
