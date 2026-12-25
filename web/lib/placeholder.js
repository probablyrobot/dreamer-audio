// A page that is not built yet: its name and the selected project.
import { hasToken, selectedProject } from "./bench.js";

export function placeholder(root) {
  const project = root.querySelector("[data-project]");
  const state = root.querySelector("[data-state]");
  if (!hasToken()) {
    state.textContent = "Opened without a token. Run `daudio up`.";
    return;
  }
  selectedProject(
    (name) => {
      project.textContent = name ?? "No project selected";
      project.classList.toggle("none", name === null);
    },
    (connected) => {
      state.textContent = connected ? "" : "Waiting for the backend…";
    },
  );
}
