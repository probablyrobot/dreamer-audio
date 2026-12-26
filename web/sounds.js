// The sound library's panel: find a sound, see it, and play it through
// the circuit, as the input of a transient run or of a render.
//
// What a sound is, its picture and its levels come from the backend.
// The level and the source its record gives are shown and can be set
// another way for a run; the record is not changed by that. A file
// dropped on the panel is added to the library, once what it is and its
// licence have been said.
import { request, send } from "./lib/bench.js";
import { Plot, traceColour } from "./lib/plot.js";

const REMEMBERED = "/api/ui/sounds";

// `root` is the panel's element; `project()` gives the project a run is
// made on.
export async function sounds(root, project) {
  const find = (name) => root.querySelector(`[data-${name}]`);
  const [lamp, search, instrument, list, fullScale, kind, resistance, inductance, capacitance, scope, render, says, licence] =
    [
      "sounds-state",
      "sound-search",
      "sound-instrument",
      "sound-list",
      "sound-full-scale",
      "source-kind",
      "source-resistance",
      "source-inductance",
      "source-capacitance",
      "sound-scope",
      "sound-render",
      "sound-says",
      "sound-licence",
    ].map(find);
  const [drop, dropName, dropInstrument, dropCapture, dropLicence, dropBy, dropAdd, dropCancel] = [
    "drop",
    "drop-name",
    "drop-instrument",
    "drop-capture",
    "drop-licence",
    "drop-by",
    "drop-add",
    "drop-cancel",
  ].map(find);
  const plot = new Plot(find("sound-picture"), { x: { unit: "s" }, y: { unit: "V" } });

  let listing = { sounds: [], instruments: [], captures: [], licences: [] };
  let chosen = null;
  let dropped = null;

  const state = (lampKind, word) => {
    lamp.dataset.lamp = lampKind;
    lamp.textContent = word;
  };
  const option = (value, text = value) => new Option(text, value);
  const count = () => (listing.sounds.length === 1 ? "1 sound" : `${listing.sounds.length} sounds`);
  const record = () => listing.sounds.find((sound) => sound.name === list.value) ?? null;

  // The sounds that answer what is typed and the instrument chosen.
  async function refresh() {
    const query = new URLSearchParams({ text: search.value.trim() });
    if (instrument.value !== "") query.set("instrument", instrument.value);
    listing = await request(`/api/sounds?${query}`);
    if (instrument.options.length === 0) {
      instrument.append(option("", "every instrument"), ...listing.instruments.map((entry) => option(entry.name)));
      dropInstrument.append(...listing.instruments.map((entry) => option(entry.name)));
      dropCapture.append(...listing.captures.map((entry) => option(entry.name)));
      dropLicence.append(
        option("", "licence…"),
        ...listing.licences.filter((entry) => entry.id !== "made").map((entry) => option(entry.id, `${entry.id}: ${entry.name}`)),
      );
      kind.append(option("", "the circuit's own"), option("pickup"), option("line"), option("ideal"));
    }
    const was = chosen ?? list.value;
    list.replaceChildren(
      ...listing.sounds.map((sound) =>
        option(sound.name, `${sound.name}  ${sound.instrument}, ${sound.capture}${sound.present ? "" : " (file not here)"}`),
      ),
    );
    list.value = listing.sounds.some((sound) => sound.name === was) ? was : (listing.sounds[0]?.name ?? "");
    await look();
  }

  let asked = 0;
  // Shows the chosen sound: its picture, its levels, its record's level
  // and source, and its licence.
  async function look() {
    const mine = ++asked;
    const sound = record();
    says.classList.remove("bad");
    if (!sound) {
      plot.set([]);
      says.textContent = listing.sounds.length === 0 ? "No sound answers that." : "";
      licence.textContent = "";
      scope.disabled = render.disabled = true;
      return state("ok", count());
    }
    if (chosen !== sound.name) {
      // Another sound: its own level and source, until they are changed.
      chosen = sound.name;
      fullScale.value = sound.full_scale;
      kind.value = sound.source?.kind ?? "";
      resistance.value = sound.source?.resistance ?? "";
      inductance.value = sound.source?.inductance ?? "";
      capacitance.value = sound.source?.capacitance ?? "";
      request(REMEMBERED, { name: sound.name }).catch(() => {});
    }
    licence.textContent = `${sound.licence}${sound.by ? `, by ${sound.by}` : ""} · from ${sound.from}`;
    scope.disabled = render.disabled = project() === null || !sound.present;
    try {
      const picture = await request(`/api/sounds/picture?name=${encodeURIComponent(sound.name)}&columns=600`);
      if (mine !== asked) return;
      // The lowest and the highest of each stretch, one after the other.
      const stretches = picture.time.length;
      const [x, y] = [new Float64Array(stretches * 2), new Float64Array(stretches * 2)];
      for (let n = 0; n < stretches; n += 1) {
        x[2 * n] = x[2 * n + 1] = picture.time[n];
        y[2 * n] = picture.low[n];
        y[2 * n + 1] = picture.high[n];
      }
      plot.set([{ name: sound.name, unit: "V", x, y, colour: traceColour(0) }]);
      says.textContent = `${sound.line.split("  ").slice(1).join("  ")} · ${picture.text}`;
      state("ok", count());
    } catch (error) {
      if (mine !== asked) return;
      plot.set([]);
      says.textContent = error.message;
      says.classList.add("bad");
      state("warn", error.code === "missing" ? "its file is not here" : "cannot be shown");
    }
  }

  // The signal and the source a run is given: the record's, or what the
  // inputs say instead.
  function settings(runKind) {
    const sound = record();
    const signal = { kind: "sound", name: sound.name };
    if (fullScale.value.trim() !== "" && fullScale.value.trim() !== sound.full_scale) {
      signal.full_scale = fullScale.value.trim();
    }
    const made = { name: `sound-${runKind}`, kind: runKind, signal };
    if (kind.value !== "") {
      made.driver = { kind: kind.value };
      for (const [name, input] of [
        ["resistance", resistance],
        ["inductance", inductance],
        ["capacitance", capacitance],
      ]) {
        if (input.value.trim() !== "") made.driver[name] = input.value.trim();
      }
    }
    return made;
  }

  async function run(runKind) {
    scope.disabled = render.disabled = true;
    state("run", runKind === "render" ? "rendering" : "running");
    try {
      await request("/api/sim/run", { project: project(), settings: settings(runKind) });
      says.classList.remove("bad");
      state("ok", runKind === "render" ? "rendered" : "ran");
    } catch (error) {
      says.textContent = error.message;
      says.classList.add("bad");
      state("bad", "did not run");
    }
    scope.disabled = render.disabled = project() === null || !record()?.present;
  }
  scope.addEventListener("click", () => run("tran"));
  render.addEventListener("click", () => run("render"));

  let waiting = 0;
  search.addEventListener("input", () => {
    clearTimeout(waiting);
    waiting = setTimeout(refresh, 150);
  });
  instrument.addEventListener("change", refresh);
  list.addEventListener("change", look);

  // A file dropped on the panel: what it is and its licence are asked,
  // and it is added only with them.
  root.addEventListener("dragover", (event) => {
    if ([...(event.dataTransfer?.types ?? [])].includes("Files")) event.preventDefault();
  });
  root.addEventListener("drop", (event) => {
    const file = event.dataTransfer?.files?.[0];
    if (!file) return;
    event.preventDefault();
    offer(file);
  });
  function offer(file) {
    dropped = file;
    dropName.value = file.name
      .replace(/\.[^.]*$/, "")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "");
    find("drop-file").textContent = file.name;
    drop.hidden = false;
    dropLicence.focus();
  }
  dropCancel.addEventListener("click", () => {
    dropped = null;
    drop.hidden = true;
  });
  dropAdd.addEventListener("click", async () => {
    if (!dropped) return;
    const query = new URLSearchParams({
      file: dropped.name,
      name: dropName.value.trim(),
      instrument: dropInstrument.value,
      capture: dropCapture.value,
      licence: dropLicence.value,
      by: dropBy.value.trim(),
    });
    state("run", "adding");
    try {
      const added = await send(`/api/sounds/drop?${query}`, dropped);
      dropped = null;
      drop.hidden = true;
      chosen = null;
      search.value = "";
      instrument.value = "";
      await refresh();
      list.value = added.sound.name;
      await look();
      says.textContent = [`added ${added.sound.name}`, ...added.notes].join(" · ");
    } catch (error) {
      says.textContent = error.message;
      says.classList.add("bad");
      state("bad", "not added");
    }
  });

  const remembered = await request(REMEMBERED).catch(() => null);
  chosen = typeof remembered?.value?.name === "string" ? remembered.value.name : null;
  const first = chosen;
  chosen = null;
  root.hidden = false;
  await refresh();
  if (first && listing.sounds.some((sound) => sound.name === first)) {
    list.value = first;
    await look();
  }
  return {
    refresh,
    look,
    plot,
    offer,
    settings,
    chosen: () => record(),
    projectChanged: () => (scope.disabled = render.disabled = project() === null || !record()?.present),
  };
}
