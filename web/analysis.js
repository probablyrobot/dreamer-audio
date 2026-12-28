// The analysis pane: what the selected project's runs found, drawn.
//
// Each view shows the newest run that has what it draws: the scope, the
// spectrum and the spectrogram a transient's waveforms, the response a
// frequency sweep, distortion a sweep of level or frequency. A swept run
// draws every setting; an earlier run can be laid under the newest.
//
// Every number read out here is worked out by the DSP crate, built to
// WebAssembly (web/pkg/, from tools/build-web.sh): the same code the
// backend runs. Re-windowing, zooming and the cursors need no new run.
import { events, hasToken, request, requestBytes, words } from "./lib/bench.js";
import { Picture, Plot, between, traceColour } from "./lib/plot.js";
import { generator } from "./generator.js";
import { live } from "./live.js";
import { player } from "./player.js";
import { sounds } from "./sounds.js";
import { source } from "./source.js";
import { strip } from "./strip.js";

const root = document.getElementById("page");
const projectName = root.querySelector("[data-project]");
const state = root.querySelector("[data-state]");

// What the pane has to say of itself, in the two lines kept for it
// (style.css): it comes and goes with answers, and nothing under it
// moves when it does. What is longer is whole in its title; only why a
// thing failed is as long as it needs to be, and stays until the next
// thing happens.
function tell(words, failed = false) {
  state.textContent = words;
  state.title = words;
  state.toggleAttribute("data-failed", failed && words !== "");
}
const runLine = root.querySelector("[data-run]");
const lines = root.querySelector("[data-report]");
const probes = root.querySelector("[data-probes]");
const tabs = root.querySelector("[data-tabs]");

const PHRASES = {
  op: "operating point",
  ac: "frequency response",
  tran: "transient",
  dc: "DC sweep",
  transfer: "transfer curve",
  noise: "noise",
  dissipation: "dissipation under signal",
};

// The table each view draws.
const NEEDS = {
  scope: "waveforms",
  response: "response",
  spectrum: "waveforms",
  distortion: "distortion",
  spectrogram: "waveforms",
};
const TITLES = {
  scope: "Scope",
  response: "Response",
  spectrum: "Spectrum",
  distortion: "Distortion",
  spectrogram: "Spectrogram",
};

let dsp = null;
// What to say when it could not be loaded.
let unbuilt = "";
let project = null;
let runs = [];
// id -> what /api/sim/report gave.
const reports = new Map();
let asked = 0;
// The view the user chose, or null to follow the newest run.
let chosen = null;
// The sound panel, once the DSP crate is there to read sound with.
let sound = null;
// The sound library's panel.
let library = null;
// The source bar.
let bar = null;
// The live section: what is played through the circuit's live model.
let playedLive = null;
// The controls strip.
let controls = null;
// The runs held as A while the knobs are turned on, or null.
let heldRuns = null;
// The run the user asked to see, or null for the newest of each kind.
let pinned = null;
const shownRun = root.querySelector("[data-shown-run]");

const section = (view) => root.querySelector(`[data-view="${view}"]`);
const part = (view, name) => section(view).querySelector(`[data-${name}]`);

const plots = {
  scope: new Plot(part("scope", "plot"), { x: { unit: "s" }, y: { unit: "V" } }),
  response: new Plot(part("response", "plot"), {
    x: { log: true, unit: "Hz" },
    y: { unit: "dB", plain: true },
  }),
  phase: new Plot(section("response").querySelector('[data-plot="phase"]'), {
    x: { log: true, unit: "Hz" },
    y: { unit: "°", plain: true },
  }),
  spectrum: new Plot(part("spectrum", "plot"), {
    x: { log: true, unit: "Hz" },
    y: { unit: "dBV", plain: true, floor: 150 },
  }),
  distortion: new Plot(part("distortion", "plot"), {
    x: { log: true, unit: "V" },
    y: { unit: "%", plain: true },
  }),
  spectrogram: new Picture(part("spectrogram", "plot")),
};
// A view's legend, where it has one; the phase follows the gain's.
for (const view of ["scope", "response", "spectrum", "distortion"]) {
  plots[view].legend = part(view, "legend");
}
plots.phase.out = plots.response.out;
// What each view last drew, for its cursor to read.
const drawn = {};
// The circuit's probes by name, in their order: a probe's trace is drawn
// in the colour the probe has on the drawing.
let probeOrder = new Map();
const COLOURS = 6;
// A colour for each of some traces: a probe's own, and for the others
// the first that no trace beside them has.
function colours(names) {
  const taken = new Set(
    names.map((name) => probeOrder.get(name)).filter((order) => order !== undefined).map((order) => order % COLOURS),
  );
  let next = 0;
  return names.map((name) => {
    const own = probeOrder.get(name);
    if (own !== undefined) return traceColour(own);
    while (next < COLOURS && taken.has(next)) next += 1;
    taken.add(next % COLOURS);
    return traceColour(next);
  });
}

function when(at) {
  const date = new Date(at);
  const today = new Date().toDateString() === date.toDateString();
  return today
    ? date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    : date.toLocaleDateString([], { month: "short", day: "numeric" });
}

const numbers = (column) => Float64Array.from(column.values, (value) => value ?? NaN);

// The tables of a report that are `base`, or `base with SETTING` for each
// setting of a sweep: [{ at, table }].
function variants(report, base) {
  return report.tables
    .filter((table) => table.name === base || table.name.startsWith(`${base} with `))
    .map((table) => ({ at: table.name.slice(base.length + 6), table }));
}

const column = (table, name) => table.columns.find((candidate) => candidate.name === name);

// A percentage as it is said: 0.012 %, 2.31 %.
function percent(ratio) {
  const value = ratio * 100;
  return `${value < 0.1 ? value.toFixed(3) : value < 10 ? value.toFixed(2) : value.toFixed(1)} %`;
}

const signed = (value, unit) => `${value >= 0 ? "+" : ""}${value.toFixed(1)} ${unit}`;

function fromLine(view, kept, extra = "") {
  const from = part(view, "from");
  from.dataset.lamp = kept.stale ? "warn" : "ok";
  from.textContent = `from ${kept.report.name}, ${when(kept.at)}${extra}${
    kept.stale ? " · stale: the circuit or its controls have changed since" : ""
  }`;
  from.classList.toggle("stale", kept.stale);
  section(view).classList.toggle("stale", kept.stale);
}

// The earlier runs a view can lay under its newest.
function offer(view, source) {
  const select = part(view, "compare");
  if (!select) return null;
  const was = select.value;
  const others = runs.filter((run) => run.id !== source.id && feeds(run, view));
  select.replaceChildren(
    new Option("nothing", ""),
    ...others.map((run) => new Option(`${run.name}, ${when(run.at)}${run.stale ? " (stale)" : ""}`, String(run.id))),
  );
  // A run held as A is what a view is laid against, unless another is
  // chosen.
  const held = others.find((run) => heldRuns?.has(run.id));
  select.value = others.some((run) => String(run.id) === was) ? was : held ? String(held.id) : "";
  select.closest("label").hidden = others.length === 0;
  return select.value === "" ? null : Number(select.value);
}

async function reportOf(id) {
  if (!reports.has(id)) {
    const kept = await request(`/api/sim/report?project=${encodeURIComponent(project)}&id=${id}`);
    await heard(id, kept.report);
    reports.set(id, kept);
  }
  return reports.get(id);
}

// A render's sound as the waveforms the views draw: what went in and
// what came out, in volts, read from the files it wrote. One table for
// each setting of a sweep, as a transient has them.
async function heard(id, report) {
  const sounds = report.audio ?? [];
  if (sounds.length === 0 || !dsp) return;
  const from = `/api/play/sound?project=${encodeURIComponent(project)}&id=${id}`;
  const volts = async (which, fullScale) => {
    const sound = dsp.sound(await requestBytes(`${from}${which}`));
    const read = { rate: sound.rate, values: sound.volts(fullScale) };
    sound.free();
    return read;
  };
  const output = report.summary[0]?.match(/^`?([^`:]+)`?/)?.[1] ?? "out";
  for (const [n, sound] of sounds.entries()) {
    const setting = n === 0 ? "" : `.${n + 1}`;
    const [went, came] = await Promise.all([
      volts(`${setting}:in`, sound.full_scale),
      volts(`${setting}:out`, sound.output_full_scale),
    ]);
    report.tables.push({
      name: sound.at ? `waveforms with ${sound.at}` : "waveforms",
      rows: [],
      columns: [
        { name: "time", unit: "s", values: Float64Array.from(went.values, (_, k) => k / went.rate) },
        { name: "in", unit: "V", values: went.values },
        { name: sound.cabinet ? `${output}, cabinet` : output, unit: "V", values: came.values },
      ],
    });
  }
}

// The samples of a transient: their rate, and each trace by name.
function waves(table) {
  const time = numbers(table.columns[0]);
  const rate = (time.length - 1) / (time[time.length - 1] - time[0]);
  return {
    time,
    rate,
    traces: table.columns.slice(1).map((trace) => ({ name: trace.name, unit: trace.unit, values: numbers(trace) })),
  };
}

const VIEWS = {
  scope(kept, other) {
    const sets = variants(kept.report, "waveforms");
    const first = waves(sets[0].table);
    const tints = colours(first.traces.map((trace) => trace.name));
    const traces = first.traces.map((trace, n) => ({
      name: sets.length > 1 && n === 1 ? `${trace.name}, ${sets[0].at}` : trace.name,
      unit: trace.unit,
      x: first.time,
      y: trace.values,
      colour: tints[n],
    }));
    // The other settings of a sweep: the output at each.
    sets.slice(1).forEach((set, n) => {
      const more = waves(set.table);
      traces.push({
        name: `${more.traces[1].name}, ${set.at}`,
        unit: more.traces[1].unit,
        x: more.time,
        y: more.traces[1].values,
        colour: traceColour((first.traces.length + n)),
      });
    });
    if (other) {
      const earlier = waves(variants(other.report, "waveforms")[0].table);
      traces.push({
        name: `${earlier.traces[1].name}, ${other.report.name} ${when(other.at)}`,
        unit: earlier.traces[1].unit,
        x: earlier.time,
        y: earlier.traces[1].values,
        colour: tints[1],
        dashed: true,
      });
    }
    plots.scope.set(traces);
    drawn.scope = { traces, run: kept.id };
    sound?.scopeMoved();
    part("scope", "figures").textContent = traces
      .filter((trace) => !trace.dashed)
      .map((trace) => {
        const [, , , , acRms, peak, crest] = dsp.level_of(trace.y);
        return `${trace.name}: ${dsp.eng(acRms, trace.unit)} rms, ${dsp.eng(peak, trace.unit)} peak, crest ${crest.toFixed(2)}`;
      })
      .join(" · ");
  },

  response(kept, other) {
    const gain = [];
    const phase = [];
    const add = (set, label, n, dashed) => {
      const x = numbers(column(set.table, "frequency"));
      const colour = traceColour(n);
      const decibels = numbers(column(set.table, "gain"));
      gain.push({ name: label, x, y: decibels, colour, dashed });
      // The phase as one line, through its value where the gain is
      // largest: a sweep gives it wrapped at half a turn.
      const largest = decibels.indexOf(Math.max(...decibels));
      const turned = dsp.phase_as_a_line(numbers(column(set.table, "phase")), largest);
      phase.push({ name: label, x, y: turned, colour, dashed });
    };
    variants(kept.report, "response").forEach((set, n) => add(set, set.at || "gain", n, false));
    if (other) {
      add(variants(other.report, "response")[0], `${other.report.name} ${when(other.at)}`, 0, true);
    }
    plots.response.set(gain);
    plots.phase.set(phase);
    drawn.response = { gain, phase };
    part("response", "figures").textContent = gain
      .filter((trace) => !trace.dashed)
      .map((trace) => {
        const [peak, at, low, high] = dsp.band(trace.x, trace.y, 3);
        const corners = [low, high].filter(Number.isFinite).map((f) => dsp.eng(f, "Hz"));
        const within =
          corners.length === 0
            ? "no −3 dB point in the sweep"
            : `−3 dB at ${corners.join(" and ")}`;
        const name = trace.name === "gain" ? "" : `${trace.name}: `;
        return `${name}${signed(peak, "dB")} at ${dsp.eng(at, "Hz")}, ${within}`;
      })
      .join(" · ");
    // Against another run: how much more gain this one has than that,
    // where each is largest and at three frequencies across the band.
    const differs = part("response", "differs");
    differs.textContent = "";
    const [mine, theirs] = [gain[0], gain.find((trace) => trace.dashed)];
    if (mine && theirs) {
      const more = (frequency) =>
        dsp.between_marks(frequency, dsp.at(theirs.x, theirs.y, frequency), frequency, dsp.at(mine.x, mine.y, frequency))[1];
      const [peak] = dsp.band(mine.x, mine.y, 3);
      const [was] = dsp.band(theirs.x, theirs.y, 3);
      const [low, high] = [Math.max(mine.x[0], theirs.x[0]), Math.min(mine.x.at(-1), theirs.x.at(-1))];
      differs.textContent = [
        `against ${theirs.name}: largest gain ${signed(dsp.between_marks(0, was, 0, peak)[1], "dB")}`,
        ...[100, 1000, 10000]
          .filter((frequency) => frequency >= low && frequency <= high)
          .map((frequency) => `${signed(more(frequency), "dB")} at ${dsp.eng(frequency, "Hz")}`),
      ].join(" · ");
    }
  },

  spectrum(kept, other) {
    const window = part("spectrum", "window").value;
    const unit = part("spectrum", "unit").value;
    const of = (report) => {
      const set = variants(report, "waveforms")[0];
      const found = waves(set.table);
      const output = found.traces[1];
      const spectrum = dsp.spectrum(output.values, found.rate, window, 0);
      // Without the mean, which a logarithmic axis has no place for.
      return {
        found,
        output,
        at: set.at,
        spectrum,
        x: spectrum.frequencies().subarray(1),
        y: spectrum.levels(unit).subarray(1),
      };
    };
    const mine = of(kept.report);
    // The output in its probe's colour, or the second; an earlier run
    // under it in another.
    const [tint, under] = colours([mine.output.name, ""]);
    const traces = [{ name: mine.output.name, x: mine.x, y: mine.y, colour: tint }];
    if (other) {
      const theirs = of(other.report);
      traces.unshift({
        name: `${other.report.name} ${when(other.at)}`,
        x: theirs.x,
        y: theirs.y,
        colour: under,
        dashed: true,
      });
      theirs.spectrum.free();
    }
    plots.spectrum.axes.y.unit = unit;
    // The harmonics of the tone the run drove the circuit with, marked
    // and measured as the backend measures them.
    const marks = [];
    let figures = "";
    const tone = kept.sine ? dsp.measure(mine.output.values, mine.found.rate, kept.sine.frequency, 9) : null;
    if (tone) {
      const f = kept.sine.frequency;
      marks.push({ x: f, label: "1" });
      const levels = tone.levels();
      tone.harmonics.forEach((_, n) => marks.push({ x: f * (n + 2), label: String(n + 2) }));
      figures =
        `${dsp.eng(f, "Hz")}: ${dsp.eng(tone.fundamental, mine.output.unit)} peak, ` +
        `${signed(dsp.level_of_tone(tone.fundamental, unit), unit)} · ` +
        `THD ${percent(tone.thd)} · THD+N ${percent(tone.thd_and_noise)} · ` +
        `even ${percent(tone.even)} · odd ${percent(tone.odd)} · ` +
        Array.from(levels.slice(0, 4), (level, n) => `H${n + 2} ${signed(level, "dB")}`).join(", ");
      tone.free();
    } else {
      const [at, amplitude] = mine.spectrum.peak();
      figures = `largest at ${dsp.eng(at, "Hz")}: ${signed(dsp.level_of_tone(amplitude, unit), unit)}`;
    }
    drawn.spectrum?.spectrum.free();
    drawn.spectrum = { traces, unit, spectrum: mine.spectrum };
    plots.spectrum.set(traces, marks);
    part("spectrum", "figures").textContent = figures;
    return mine.at ? `, ${mine.at}` : "";
  },

  distortion(kept, other) {
    const of = (report) => {
      const table = variants(report, "distortion")[0].table;
      const frequency = numbers(column(table, "frequency"));
      // Against whichever was swept.
      const swept = frequency.some((value) => value !== frequency[0]) ? "frequency" : "input";
      return { table, swept, x: numbers(column(table, swept)) };
    };
    const mine = of(kept.report);
    const traces = [
      { name: "THD", key: "thd", colour: traceColour(0) },
      { name: "even", key: "even", colour: traceColour(1) },
      { name: "odd", key: "odd", colour: traceColour(2) },
    ].map((trace) => ({ ...trace, x: mine.x, y: numbers(column(mine.table, trace.key)) }));
    if (other) {
      const theirs = of(other.report);
      if (theirs.swept === mine.swept) {
        traces.push({
          name: `THD, ${other.report.name} ${when(other.at)}`,
          x: theirs.x,
          y: numbers(column(theirs.table, "thd")),
          colour: traceColour(0),
          dashed: true,
        });
      }
    }
    plots.distortion.axes.x.unit = mine.swept === "frequency" ? "Hz" : "V";
    plots.distortion.axes.x.label = mine.swept === "frequency" ? "Hz" : "V in, peak";
    plots.distortion.set(traces);
    drawn.distortion = { traces, table: mine.table, swept: mine.swept, x: mine.x };
    const thd = traces[0].y;
    const worst = thd.indexOf(Math.max(...thd));
    const unit = mine.swept === "frequency" ? "Hz" : "V";
    part("distortion", "figures").textContent =
      `most at ${dsp.eng(mine.x[worst], unit)}: ${percent(thd[worst] / 100)} · ` +
      `least ${percent(Math.min(...thd) / 100)}`;
    return `, against ${mine.swept === "frequency" ? "frequency" : "level"}`;
  },

  spectrogram(kept) {
    const set = variants(kept.report, "waveforms")[0];
    const found = waves(set.table);
    const output = found.traces[1];
    const block = Math.min(Number(part("spectrogram", "block").value), 2 ** Math.floor(Math.log2(output.values.length)));
    const gram = dsp.spectrogram(output.values, found.rate, block, Math.max(1, block / 4), "hann");
    const levels = gram.levels("dBV");
    let loudest = -Infinity;
    for (const level of levels) if (level > loudest) loudest = level;
    // Under the loudest by so much is black.
    const floor = 100;
    const under = Float64Array.from(levels, (level) => Math.min(0, level - loudest));
    drawn.spectrogram?.gram.free();
    drawn.spectrogram = { gram };
    plots.spectrogram.set({
      columns: gram.columns,
      bins: gram.bins,
      start: gram.start,
      step: gram.step,
      bin: gram.bin,
      levels: under,
      floor,
      top: Math.min(found.rate / 2, 20_000),
    });
    part("spectrogram", "figures").textContent =
      gram.columns === 0
        ? "the run is shorter than one block"
        : `${output.name}: ${gram.columns} blocks of ${block} samples, ${dsp.eng(gram.bin, "Hz")} a bin; loudest ${signed(loudest, "dBV")}, black ${floor} dB under it`;
    return set.at ? `, ${set.at}` : "";
  },
};

// What each cursor reads out.
function readouts() {
  plots.scope.onCursor = (cursor, marker) => {
    const out = part("scope", "readout");
    const from = part("scope", "delta");
    from.textContent = "";
    if (!cursor || !drawn.scope) return void (out.textContent = "");
    const traces = drawn.scope.traces.filter((trace) => !plots.scope.out.has(trace.name));
    out.textContent = [
      dsp.eng(cursor.x, "s"),
      ...traces.map((trace) => {
        const value = between(trace.x, trace.y, cursor.x);
        return value === null ? null : `${trace.name} ${dsp.eng(value, trace.unit)}`;
      }),
    ]
      .filter(Boolean)
      .join(" · ");
    if (!marker) return;
    // From the marker to the cursor: how long, the frequency of what
    // repeats once in that time, and how much each trace changed.
    const changes = traces.map((trace) => {
      const [was, is] = [between(trace.x, trace.y, marker.x), between(trace.x, trace.y, cursor.x)];
      if (was === null || is === null) return null;
      const [, change] = dsp.between_marks(marker.x, was, cursor.x, is);
      return `${trace.name} ${change >= 0 ? "+" : ""}${dsp.eng(change, trace.unit)}`;
    });
    const [across, , , rate] = dsp.between_marks(marker.x, 0, cursor.x, 0);
    from.textContent = [
      `Δ from marker at ${dsp.eng(marker.x, "s")}: ${dsp.eng(across, "s")}`,
      Number.isFinite(rate) ? `1/Δ ${dsp.eng(rate, "Hz")}` : null,
      ...changes,
    ]
      .filter(Boolean)
      .join(" · ");
  };
  const response = (cursor, marker) => {
    const out = part("response", "readout");
    const from = part("response", "delta");
    from.textContent = "";
    if (!cursor || !drawn.response) return void (out.textContent = "");
    const shown = drawn.response.gain
      .map((trace, n) => ({ trace, turn: drawn.response.phase[n] }))
      .filter(({ trace }) => !plots.response.out.has(trace.name));
    out.textContent = [
      dsp.eng(cursor.x, "Hz"),
      ...shown.map(({ trace, turn }) => {
        const gain = dsp.at(trace.x, trace.y, cursor.x);
        const phase = dsp.at(turn.x, turn.y, cursor.x);
        const delay = dsp.at(turn.x, dsp.group_delay(turn.x, turn.y), cursor.x);
        const name = trace.name === "gain" ? "" : `${trace.name}: `;
        return `${name}${signed(gain, "dB")}, ${phase.toFixed(1)}°, delay ${dsp.eng(delay, "s")}`;
      }),
    ].join(" · ");
    if (!marker) return;
    // From the marker to the cursor: how many octaves, and how much the
    // gain and the phase changed.
    const [, , octaves] = dsp.between_marks(marker.x, 0, cursor.x, 0);
    from.textContent = [
      `Δ from marker at ${dsp.eng(marker.x, "Hz")}: ${octaves >= 0 ? "+" : ""}${octaves.toFixed(2)} oct`,
      ...shown.map(({ trace, turn }) => {
        const of = (curve) =>
          dsp.between_marks(marker.x, dsp.at(curve.x, curve.y, marker.x), cursor.x, dsp.at(curve.x, curve.y, cursor.x))[1];
        const name = trace.name === "gain" ? "" : `${trace.name}: `;
        const turned = of(turn);
        return `${name}${signed(of(trace), "dB")}, ${turned >= 0 ? "+" : ""}${turned.toFixed(1)}°`;
      }),
    ].join(" · ");
  };
  // One cursor and one marker for the gain and the phase; a trace put
  // out of one is out of the other.
  const together = (one, other) => (cursor, marker) => {
    if (other.cursor?.x !== cursor?.x) other.setCursor(cursor?.x ?? null);
    if (other.marker?.x !== marker?.x) other.setMarker(marker?.x ?? null);
    if (one === plots.response) {
      other.draw();
      response(cursor, marker);
    }
  };
  plots.response.onCursor = together(plots.response, plots.phase);
  plots.phase.onCursor = together(plots.phase, plots.response);
  plots.response.onView = (view) => {
    plots.phase.view = view ? { x: view.x, y: plots.phase.fit(view.x) } : null;
    plots.phase.draw();
  };
  plots.spectrum.onCursor = (cursor) => {
    const out = part("spectrum", "readout");
    if (!cursor || !drawn.spectrum) return void (out.textContent = "");
    const { spectrum, unit } = drawn.spectrum;
    // The bin under the cursor, not a point between two.
    out.textContent = `${dsp.eng(spectrum.bin_at(cursor.x), "Hz")} · ${signed(
      dsp.level_of_tone(spectrum.at(cursor.x), unit),
      unit,
    )}`;
  };
  plots.distortion.onCursor = (cursor) => {
    const out = part("distortion", "readout");
    if (!cursor || !drawn.distortion) return void (out.textContent = "");
    const { table, swept, x } = drawn.distortion;
    // The step nearest the cursor, on the logarithmic axis.
    let row = 0;
    for (let n = 1; n < x.length; n += 1) {
      if (Math.abs(Math.log(x[n] / cursor.x)) < Math.abs(Math.log(x[row] / cursor.x))) row = n;
    }
    const of = (name) => column(table, name).values[row];
    out.textContent =
      `${dsp.eng(x[row], swept === "frequency" ? "Hz" : "V")} in: ` +
      `${dsp.eng(of("output"), column(table, "output").unit)} out · THD ${percent(of("thd") / 100)} · ` +
      `even ${percent(of("even") / 100)} · odd ${percent(of("odd") / 100)} · ` +
      `H2 ${signed(of("second"), "dB")}, H3 ${signed(of("third"), "dB")}`;
  };
  plots.spectrogram.onCursor = (cursor) => {
    const out = part("spectrogram", "readout");
    if (!cursor || !drawn.spectrogram) return void (out.textContent = "");
    const amplitude = drawn.spectrogram.gram.at(cursor.time, cursor.frequency);
    out.textContent = `${dsp.eng(cursor.time, "s")} · ${dsp.eng(cursor.frequency, "Hz")} · ${signed(
      dsp.level_of_tone(amplitude, "dBV"),
      "dBV",
    )}`;
  };
}

// Whether a run has what a view draws.
const feeds = (run, view) =>
  run.tables.some((name) => name === NEEDS[view] || name.startsWith(`${NEEDS[view]} with `)) ||
  // A render's sound is drawn as waveforms, read from its files.
  (NEEDS[view] === "waveforms" && run.audio > 0);

// The view a run is first looked at in: what it was run for.
const firstView = (run) =>
  ["distortion", "response", "scope"].find((view) => feeds(run, view)) ?? null;

// What a run holds, whatever it is called: two runs of one shape are
// looked at the same way.
const shape = (run) => [...new Set(run.tables.map((name) => name.split(" with ")[0]))].sort().join();

// The views that have a run to draw, each with the newest run that feeds
// it, in the order they always stand in.
function available() {
  const asked = runs.find((run) => run.id === pinned);
  return Object.keys(NEEDS)
    .map((view) => ({
      view,
      run: asked && feeds(asked, view) ? asked : asked ? undefined : runs.find((run) => feeds(run, view)),
    }))
    .filter((entry) => entry.run !== undefined);
}

// The runs there are to bring back, newest first.
function listRuns() {
  if (!runs.some((run) => run.id === pinned)) pinned = null;
  shownRun.replaceChildren(
    new Option("the newest of each kind", ""),
    ...runs.map(
      (run) => new Option(`${run.id}  ${run.name}: ${PHRASES[run.kind] ?? run.kind}, ${when(run.at)}${run.stale ? " (stale)" : ""}`, String(run.id)),
    ),
  );
  shownRun.value = pinned === null ? "" : String(pinned);
  shownRun.closest("label").hidden = runs.length < 2;
}

// How tall a view is at the least with its plot, its heading and its
// lines: what the pane must have for each before it shows them all.
const VIEW_ROOM = 250;
// How much less room there may be before views that stand under each
// other go back to tabs: what is above them grows and shrinks by a line
// as it says what is going on, and the pane must not change its whole
// arrangement for that.
const VIEW_GIVE = 80;
// The view that is shown where there are tabs.
let showing = null;

// Tabs when the pane is short, every view under the last when there is
// room for them under what is above the views. The room is the
// window's, less the source bar and the panels over the views: the
// pane's own height is as long as what is in it, and says nothing of
// what can be seen.
function layout(views) {
  const above = tabs.previousElementSibling;
  const start = above ? above.offsetTop + above.offsetHeight : 0;
  const give = root.classList.contains("stacked") ? VIEW_GIVE : 0;
  const stacked = views.length > 1 && window.innerHeight - start >= VIEW_ROOM * views.length - give;
  root.classList.toggle("stacked", stacked);
  const first = runs.find((run) => run.id === pinned) ?? runs[0];
  const newest = first ? firstView(first) : null;
  const active = [chosen, newest, views[0]?.view].find((view) =>
    views.some((entry) => entry.view === view),
  );
  showing = active ?? null;
  tabs.hidden = stacked || views.length < 2;
  // The same tabs are kept, and only which is down is said again: a
  // draw comes whenever a run ends or the pane is resized, and a tab
  // made anew between a press and its release would lose the click.
  const had = [...tabs.children].map((button) => button.dataset.tab);
  if (had.join() !== views.map(({ view }) => view).join()) {
    tabs.replaceChildren(
      ...views.map(({ view }) => {
        const button = document.createElement("button");
        button.type = "button";
        button.textContent = TITLES[view];
        button.dataset.tab = view;
        button.addEventListener("click", () => {
          chosen = view;
          draw();
        });
        return button;
      }),
    );
  }
  for (const button of tabs.children) {
    button.setAttribute("aria-pressed", String(button.dataset.tab === active));
  }
  for (const view of Object.keys(NEEDS)) {
    const shown = views.some((entry) => entry.view === view) && (stacked || view === active);
    section(view).hidden = !shown;
  }
  return views.filter(({ view }) => stacked || view === active);
}

// How many draws are under way: none when what is shown is what there
// is to show.
let drawing = 0;

async function draw() {
  drawing += 1;
  try {
    await drawViews();
  } catch (error) {
    // A run's report that could not be fetched: said, and drawn when
    // the next thing happens.
    tell(error.message, true);
  } finally {
    drawing -= 1;
  }
}

async function drawViews() {
  const mine = ++asked;
  const views = dsp ? available() : [];
  const shown = layout(views);
  for (const { view, run } of shown) {
    const kept = await reportOf(run.id);
    const against = offer(view, run);
    const other = against === null ? null : await reportOf(against);
    if (mine !== asked) return;
    // What the list says of staleness is newer than a report held.
    kept.stale = run.stale;
    try {
      const extra = VIEWS[view](kept, other) ?? "";
      fromLine(view, kept, extra);
    } catch (error) {
      // A view that cannot be drawn says why and leaves the others be.
      part(view, "figures").textContent = `This cannot be drawn: ${error.message}`;
      console.error(error);
    }
  }
  // What can be gone round depends on what the scope shows now.
  sound?.scopeMoved();
}

function line(text, kind) {
  const item = document.createElement("li");
  item.textContent = words(text);
  if (kind) item.className = kind;
  return item;
}

// What the newest run said, and what the probes read at rest.
function say(kept) {
  lines.replaceChildren();
  probes.replaceChildren();
  probes.hidden = true;
  const report = kept?.report;
  if (!report) {
    runLine.textContent = "";
    delete runLine.dataset.lamp;
    return;
  }
  runLine.dataset.lamp = (report.warnings ?? []).length > 0 ? "warn" : "ok";
  runLine.textContent = `${report.name}: ${PHRASES[report.kind] ?? report.kind}${
    report.cached ? " (kept from an earlier run)" : ""
  }`;
  // The header keeps its one line: what does not fit is in the title.
  runLine.title = runLine.textContent;
  lines.replaceChildren(
    ...report.summary.map((text) => line(text)),
    ...(report.warnings ?? []).map((warning) => line(warning.message, "warning")),
    ...(report.notes ?? []).map((note) => line(note, "note")),
  );
  const table = report.tables.find((candidate) => candidate.name === "probes");
  if (!table || !dsp) return;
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
      .filter((candidate) => Number.isFinite(candidate.values[row]))
      .map((candidate) => dsp.eng(candidate.values[row], candidate.unit))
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
  reports.clear();
  if (project === null) {
    runs = [];
    listRuns();
    say(null);
    layout([]);
    tell("");
    return;
  }
  try {
    const [answer, drawing] = await Promise.all([
      request(`/api/sim/runs?project=${encodeURIComponent(project)}`),
      request(`/api/circuit?project=${encodeURIComponent(project)}`).catch(() => null),
    ]);
    if (mine !== asked) return;
    probeOrder = new Map((drawing?.circuit?.probes ?? []).map((probe, n) => [probe.name, n]));
    // A run of another kind than the last takes the pane to its own
    // view; the same analysis run again leaves the view chosen. So
    // does a run that only follows a knob, as the strip makes them one
    // after the other: the view that is shown stays, and is not
    // changed under whoever is turning.
    const [newest, last] = [answer.runs[0], runs[0]];
    if (newest && last && newest.id !== last.id && shape(newest) !== shape(last)) {
      chosen = controls?.follows(newest, answer.runs) ? (chosen ?? showing) : null;
    }
    // A new run is what there is to look at, whatever was brought back.
    if (newest && last && newest.id !== last.id) pinned = null;
    runs = answer.runs;
    listRuns();
    tell(
      runs.length === 0
        ? "Nothing has run yet. Choose a source above and press Play through the circuit to hear it, or Run a transient under it to see it."
        : unbuilt,
    );
    const said = runs.find((run) => run.id === pinned) ?? runs[0];
    say(said ? await reportOf(said.id) : null);
    if (mine !== asked) return;
    await draw();
  } catch (error) {
    if (mine !== asked) return;
    runs = [];
    say(null);
    layout([]);
    tell(error.message, true);
  }
}

async function start() {
  if (!hasToken()) {
    tell("Opened without a token. Run `daudio up`.");
    return;
  }
  try {
    const module = await import("./pkg/daudio_dsp_wasm.js");
    await module.default();
    dsp = module;
  } catch {
    // What the runs said is still shown; nothing is drawn or measured.
    unbuilt = "The analysis code is not built, so nothing is drawn: run tools/build-web.sh in the source tree, then reload.";
    tell(unbuilt, true);
  }
  if (dsp) readouts();
  if (dsp) {
    sound = player(root.querySelector("[data-player]"), {
      project: () => project,
      dsp,
      shown: () => ({ run: drawn.scope?.run, range: plots.scope.view?.x ?? null }),
      onRegion: (region) => {
        plots.scope.setRegion(region);
        plots.spectrogram.setRegion(region);
      },
      onChange: () => bar?.show(),
    });
    playedLive = live(root.querySelector("[data-live]"), {
      bar: root.querySelector("[data-live-in]"),
      project: () => project,
      dsp,
      sound: () => sound,
      onChange: () => bar?.show(),
    });
    plots.scope.onView = () => sound.scopeMoved();
    // A stretch dragged out on the spectrogram is gone round.
    plots.spectrogram.onRegion = (region) => sound.loop(region);
  }
  // The generator needs none of that: its picture is the backend's.
  let panel = null;
  const panels = {
    generator: root.querySelector("[data-generator]"),
    sound: root.querySelector("[data-sounds]"),
    clip: root.querySelector("[data-clips]"),
  };
  generator(panels.generator, () => project, () => bar?.show())
    .then((made) => {
      panel = made;
      panels.generator.dataset.ready = "yes";
      window.daudioAnalysis.generator = made;
      bar?.show();
    })
    .catch((error) => console.error(error));
  sounds(panels.sound, () => project, {
    onChange: () => bar?.show(),
    preview: (id) => bar?.preview(id),
    generated: () => (panel && panel.said() !== "" ? { signal: panel.signal() } : null),
    copied: (file) => bar?.readClips(file),
  })
    .then((made) => {
      library = made;
      panels.sound.dataset.ready = "yes";
      window.daudioAnalysis.library = made;
      bar?.show();
    })
    .catch((error) => console.error(error));
  source(root.querySelector("[data-source]"), {
    project: () => project,
    dsp,
    panels,
    sound: () => sound,
    generator: () => panel,
    library: () => library,
    live: () => playedLive,
  })
    .then((made) => {
      bar = made;
      window.daudioAnalysis.source = made;
    })
    .catch((error) => console.error(error));
  controls = strip(root.querySelector("[data-controls]"), {
    project: () => project,
    sound: () => sound,
    held: (ids) => {
      heldRuns = ids === null ? null : new Set(ids);
      // Letting go lays the views against nothing again.
      if (ids === null) for (const select of root.querySelectorAll("[data-compare]")) select.value = "";
      draw();
    },
  });
  shownRun.addEventListener("change", () => {
    pinned = shownRun.value === "" ? null : Number(shownRun.value);
    chosen = null;
    load();
  });
  for (const view of Object.keys(NEEDS)) {
    for (const select of section(view).querySelectorAll("select")) {
      select.addEventListener("change", () => draw());
    }
  }
  // Taller or shorter may mean stacked or tabbed: other views to draw.
  let stacked = false;
  const fit = () => {
    layout(dsp ? available() : []);
    if (root.classList.contains("stacked") !== stacked) {
      stacked = !stacked;
      draw();
    }
  };
  // The pane grows with what is above the views, and the window is
  // made taller or shorter.
  // In the next frame: an arrangement changed while sizes are being
  // told is a loop the browser gives up on and reports.
  let fitting = 0;
  new ResizeObserver(() => {
    cancelAnimationFrame(fitting);
    fitting = requestAnimationFrame(fit);
  }).observe(root);
  window.addEventListener("resize", fit);
  // For looking in from outside: a test, or the console.
  window.daudioAnalysis = { plots, drawn, dsp, sound, controls, live: playedLive, settled: () => drawing === 0 };
  events(
    (event) => {
      if (event.type === "hello" || event.type === "project.selected") {
        const next = event.data.project ?? null;
        if (next !== project) chosen = null;
        project = next;
        panel?.projectChanged();
        library?.projectChanged();
        bar?.projectChanged();
        controls?.refresh();
        sound?.refresh();
        playedLive?.refresh();
        load();
      } else if (event.type === "live.changed") {
        if (event.data.project === project) playedLive?.refresh();
      } else if (event.type === "sounds.changed") {
        library?.refresh();
      } else if (event.type === "playback.changed") {
        if (event.data.project === project) sound?.refresh();
      } else if (event.type === "controls.changed" && event.data.project === project) {
        // A knob was turned, here or by a command: what is shown is of
        // other positions now, and is made again.
        sound?.refresh();
        playedLive?.turned();
        load();
        controls?.changed();
      } else if (
        (event.type === "results.changed" || event.type === "circuit.changed") &&
        event.data.project === project
      ) {
        if (event.type === "circuit.changed") {
          controls?.refresh();
          playedLive?.turned();
        }
        // A new run, or a change that makes the ones shown stale.
        sound?.refresh();
        load();
      }
    },
    (connected) => {
      if (!connected) tell("Waiting for the backend…");
    },
  );
}

start();
