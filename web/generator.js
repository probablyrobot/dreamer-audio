// The signal generator's panel: a waveform, its settings and its level,
// a picture of what they make, and a button that runs it through the
// circuit.
//
// The page works nothing out about the signal: what the generator can
// be set to, the samples of the picture and the sentence of its levels
// all come from the backend, which makes them with the DSP crate.
import { request } from "./lib/bench.js";
import { Plot, traceColour } from "./lib/plot.js";

const REMEMBERED = "/api/ui/generator";
// How a level's unit is written after its number.
const UNITS = ["mV", "V", "mVrms", "Vrms", "dBV", "dBu", "dBFS"];
// Settings that are numbers, a choice or a tick; the rest are
// quantities, written as on a schematic.
const NUMBERS = new Set(["duty", "cycles", "edge", "position", "phase", "seed"]);
const LABELS = {
  fade_in: "fade in",
  fade_out: "fade out",
  full_scale: "full scale",
};
const HINTS = {
  frequency: "1kHz",
  note: "A4",
  duty: "0.5",
  width: "1ms",
  seed: "1",
  tones: "100Hz, 1kHz, 5kHz -6",
  start: "20Hz",
  stop: "20kHz",
  cycles: "10",
  edge: "0",
  at: "1ms",
  rise: "0",
  position: "0.15",
  decay: "2s",
  apart: "30ms",
  offset: "0V",
  phase: "0",
  fade_in: "0",
  fade_out: "0",
  full_scale: "1V",
};

// `100Hz, 1kHz, 5kHz -6`: frequencies, each with its level in decibels
// against the others if it has one.
function tonesOf(text) {
  return text
    .split(",")
    .map((tone) => tone.trim().split(/\s+/))
    .filter(([frequency]) => frequency)
    .map(([frequency, level]) => (level === undefined ? { frequency } : { frequency, level: Number(level) }));
}

const tonesText = (tones) =>
  tones.map((tone) => (tone.level === undefined ? tone.frequency : `${tone.frequency} ${tone.level}`)).join(", ");

// `root` is the panel's element; `project()` gives the project a run is
// made on, and `onChange()` is told when the signal is another. Answers
// with `{ signal() }` for looking in from outside.
export async function generator(root, project, onChange = () => {}) {
  const find = (name) => root.querySelector(`[data-${name}]`);
  const [preset, wave, level, unit, fields, time, run, says, lamp] = [
    "preset",
    "wave",
    "level",
    "level-unit",
    "fields",
    "time",
    "run-signal",
    "signal-says",
    "signal-state",
  ].map(find);
  const plot = new Plot(find("picture"), { x: { unit: "s" }, y: { unit: "V" } });
  const listing = await request("/api/sim/generator");
  const kinds = new Map(listing.waves.map((kind) => [kind.wave, kind]));

  const option = (value, text = value) => {
    const element = document.createElement("option");
    element.value = value;
    element.textContent = text;
    return element;
  };
  preset.append(option("", "preset…"), ...listing.presets.map((entry) => option(entry.name)));
  wave.append(...listing.waves.map((kind) => option(kind.wave)));
  // A button for each waveform: the select beside them holds the choice.
  const waves = find("waves");
  waves.append(
    ...listing.waves.map((kind) => {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = kind.wave;
      button.title = kind.about ?? "";
      button.dataset.waveIs = kind.wave;
      button.addEventListener("click", () => {
        wave.value = kind.wave;
        wave.dispatchEvent(new Event("input", { bubbles: true }));
      });
      return button;
    }),
  );
  const makes = find("signal-makes");
  let said = "";
  unit.append(...UNITS.map((name) => option(name)));

  const state = (kind, word) => {
    lamp.dataset.lamp = kind;
    lamp.textContent = word;
  };

  // The inputs of the settings the chosen waveform has, filled from a
  // signal.
  function show(signal) {
    wave.value = signal.wave;
    wave.title = kinds.get(signal.wave)?.about ?? "";
    for (const button of waves.children) {
      button.setAttribute("aria-pressed", String(button.dataset.waveIs === signal.wave));
    }
    const written = /^([+-]?[\d.]+)\s*(mVrms|Vrms|mV|V|dBV|dBu|dBFS)?$/i.exec(signal.level ?? "100mV");
    level.value = written ? written[1] : signal.level;
    unit.value = UNITS.find((name) => name.toLowerCase() === (written?.[2] ?? "V").toLowerCase()) ?? "V";
    const names = [...(kinds.get(signal.wave)?.settings ?? []), ...listing.always.filter((name) => name !== "level")];
    fields.replaceChildren(
      ...names.map((name) => {
        const label = document.createElement("label");
        label.append(`${LABELS[name] ?? name} `);
        let input;
        if (name === "chord" || name === "set") {
          input = document.createElement("select");
          const choices = name === "chord" ? listing.chords : ["octaves", "thirds"];
          input.append(option("", "—"), ...choices.map((choice) => option(choice)));
          input.value = signal[name] ?? "";
        } else {
          input = document.createElement("input");
          if (name === "linear") {
            input.type = "checkbox";
            input.checked = signal.linear === true;
          } else {
            input.size = name === "tones" ? 22 : 6;
            input.spellcheck = false;
            input.placeholder = HINTS[name] ?? "";
            const value = signal[name];
            input.value = value === undefined ? "" : name === "tones" ? tonesText(value) : String(value);
          }
        }
        input.dataset.setting = name;
        label.append(input);
        return label;
      }),
    );
  }

  // The signal the inputs say: only what is filled in.
  function signal() {
    const made = { kind: "generator", wave: wave.value };
    if (level.value.trim() !== "") made.level = `${level.value.trim()}${unit.value}`;
    for (const input of fields.querySelectorAll("[data-setting]")) {
      const name = input.dataset.setting;
      if (input.type === "checkbox") {
        if (input.checked) made[name] = true;
        continue;
      }
      const value = input.value.trim();
      if (value === "") continue;
      if (name === "tones") made.tones = tonesOf(value);
      else if (NUMBERS.has(name)) made[name] = Number(value);
      else made[name] = value;
    }
    return made;
  }

  let asked = 0;
  // Asks the backend what the settings make, and draws it.
  async function look() {
    const mine = ++asked;
    const { kind, ...settings } = signal();
    try {
      const picture = await request("/api/sim/signal", settings);
      if (mine !== asked) return;
      const count = picture.volts.length;
      plot.set([
        {
          name: picture.said,
          unit: "V",
          x: Float64Array.from({ length: count }, (_, n) => n / picture.rate),
          y: Float64Array.from(picture.volts),
          colour: traceColour(0),
        },
      ]);
      says.textContent = picture.text;
      says.classList.remove("bad");
      said = picture.said;
      makes.textContent = `Run a transient makes the analysis \`generator\`: ${
        time.value.trim() === "" ? "this signal" : `${time.value.trim()} of this signal`
      } into the input, drawn in the scope, the spectrum and the spectrogram.`;
      state("ok", "ready");
      run.disabled = project() === null;
      onChange();
      request(REMEMBERED, { signal: { kind, ...settings }, time: time.value.trim() }).catch(() => {});
    } catch (error) {
      if (mine !== asked) return;
      plot.set([]);
      says.textContent = error.message;
      says.classList.add("bad");
      said = "";
      makes.textContent = "";
      state("bad", "not a signal");
      run.disabled = true;
      onChange();
    }
  }

  let waiting = 0;
  const soon = () => {
    clearTimeout(waiting);
    waiting = setTimeout(look, 150);
  };
  root.addEventListener("input", (event) => {
    if (event.target === preset) return;
    preset.value = "";
    if (event.target === wave) {
      // Another waveform keeps the level and starts its own settings.
      show({ wave: wave.value, level: `${level.value.trim()}${unit.value}` });
    }
    soon();
  });
  preset.addEventListener("change", () => {
    const entry = listing.presets.find((candidate) => candidate.name === preset.value);
    if (!entry) return;
    show(entry.signal);
    look();
  });
  run.addEventListener("click", async () => {
    const settings = { name: "generator", kind: "tran", signal: signal() };
    if (time.value.trim() !== "") settings.time = time.value.trim();
    run.disabled = true;
    state("run", "running");
    try {
      await request("/api/sim/run", { project: project(), settings });
      state("ok", "ran");
    } catch (error) {
      says.textContent = error.message;
      says.classList.add("bad");
      state("bad", "did not run");
    }
    run.disabled = project() === null;
  });

  const remembered = await request(REMEMBERED).catch(() => null);
  const kept = remembered?.value;
  show(kinds.has(kept?.signal?.wave) ? kept.signal : listing.presets[1].signal);
  time.value = typeof kept?.time === "string" ? kept.time : "";
  root.hidden = false;
  await look();
  return {
    signal,
    plot,
    look,
    // What the signal is, in the backend's words; nothing when the
    // settings make none.
    said: () => said,
    time: () => time.value.trim(),
    projectChanged: () => (run.disabled = project() === null || lamp.dataset.lamp === "bad"),
  };
}
