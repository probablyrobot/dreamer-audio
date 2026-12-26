// A plot on a canvas, drawn like an instrument's display: a graticule,
// traces over a linear or logarithmic axis, marks, a cursor that is read
// out, a marker to read differences from, a legend that puts traces out
// and back, zoom and pan. No library; nothing fetched. The colours and
// the face are the stylesheet's tokens.

const css = (name, fallback) =>
  getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;

// The colour of the first, second, third trace: the tokens' probe
// colours, so that a probe's trace is the colour of the probe on the
// drawing. An overlaid earlier run is drawn in the same colour, dashed
// and dimmer.
const PROBES = ["#56b4e9", "#cc79a7", "#f0e442", "#009e73", "#d55e00", "#e69f00"];
export const traceColour = (n) => css(`--probe-${n % PROBES.length}`, PROBES[n % PROBES.length]);

// The face figures are set in.
const figures = () => `11px ${css("--mono", "ui-monospace, monospace")}`;

function niceStep(span, most) {
  const rough = span / Math.max(1, most);
  const power = 10 ** Math.floor(Math.log10(rough));
  const part = rough / power;
  return (part <= 1 ? 1 : part <= 2 ? 2 : part <= 5 ? 5 : 10) * power;
}

// Ticks for a linear axis: about one every 70 pixels.
function linearTicks(low, high, pixels) {
  const step = niceStep(high - low, pixels / 70);
  const ticks = [];
  for (let value = Math.ceil(low / step) * step; value <= high + step * 1e-9; value += step) {
    ticks.push({ value: Math.abs(value) < step * 1e-9 ? 0 : value, major: true });
  }
  return ticks;
}

// Ticks for a logarithmic axis: each decade, and 2 to 9 within it.
function logTicks(low, high) {
  const ticks = [];
  for (let decade = Math.floor(Math.log10(low)); decade <= Math.ceil(Math.log10(high)); decade += 1) {
    for (let part = 1; part < 10; part += 1) {
      const value = part * 10 ** decade;
      if (value >= low * (1 - 1e-9) && value <= high * (1 + 1e-9)) {
        ticks.push({ value, major: part === 1, labelled: part === 1 || part === 2 || part === 5 });
      }
    }
  }
  return ticks;
}

// A tick's label: 100, 1k, 20k, 2.5m.
export function short(value, unit = "") {
  if (value === 0) return `0${unit ? ` ${unit}` : ""}`;
  const prefixes = [[1e9, "G"], [1e6, "M"], [1e3, "k"], [1, ""], [1e-3, "m"], [1e-6, "µ"], [1e-9, "n"], [1e-12, "p"]];
  const [scale, prefix] =
    prefixes.find(([size]) => Math.abs(value) >= size * 0.9995) ?? prefixes.at(-1);
  const scaled = Number((value / scale).toPrecision(4));
  return `${scaled}${unit || prefix ? " " : ""}${prefix}${unit}`.replace(" ", unit ? " " : "");
}

export class Plot {
  // `axes`: { x: { log, unit, label, plain }, y: { unit, label, plain } }.
  // `plain` labels are numbers with the unit after (dB, °, %), not
  // scaled with a prefix.
  constructor(canvas, axes) {
    this.canvas = canvas;
    this.axes = axes;
    this.traces = [];
    this.marks = [];
    this.view = null; // { x: [low, high], y: [low, high] } once zoomed
    this.cursor = null;
    // Where the marker was set: differences are read from it.
    this.marker = null;
    // A stretch of x picked out: [low, high], or null.
    this.region = null;
    // The names of the traces put out at the legend.
    this.out = new Set();
    // An element the legend is kept in, if the page gives one.
    this.legend = null;
    this.onCursor = () => {};
    this.onView = () => {};
    this.margin = { left: 56, right: 20, top: 8, bottom: 22 };
    new ResizeObserver(() => this.draw()).observe(canvas);
    canvas.addEventListener("pointermove", (event) => this.pointer(event));
    canvas.addEventListener("pointerleave", () => this.setCursor(null));
    canvas.addEventListener("pointerdown", (event) => this.press(event));
    canvas.addEventListener("pointerup", (event) => this.release(event));
    canvas.addEventListener("dblclick", () => this.zoomTo(null));
    canvas.addEventListener("wheel", (event) => this.wheel(event), { passive: false });
  }

  // `traces`: [{ name, x, y, colour, dashed }], x ascending.
  set(traces, marks = []) {
    this.traces = traces.filter((trace) => trace.x.length > 0);
    this.whole = null;
    this.marks = marks;
    this.key();
    this.draw();
  }

  // Picks out a stretch of x, drawn as a band behind the traces; null
  // takes it away.
  setRegion(region) {
    this.region = region;
    this.draw();
  }

  // The traces that are drawn: all but the ones put out at the legend.
  shown() {
    return this.traces.filter((trace) => !this.out.has(trace.name));
  }

  // The legend: one button a trace, with a line in its colour. Pressing
  // one puts its trace out, and back.
  key() {
    const legend = this.legend;
    if (!legend) return;
    legend.hidden = this.traces.length < 2;
    legend.replaceChildren(
      ...this.traces.map((trace) => {
        const button = document.createElement("button");
        button.type = "button";
        button.dataset.trace = trace.name;
        button.setAttribute("aria-pressed", String(!this.out.has(trace.name)));
        button.title = "Show or hide this trace";
        const line = document.createElement("span");
        line.className = trace.dashed ? "line dashed" : "line";
        line.style.color = trace.colour;
        button.append(line, trace.name);
        button.addEventListener("click", () => {
          if (!this.out.delete(trace.name)) this.out.add(trace.name);
          this.key();
          this.draw();
          this.onCursor(this.cursor, this.marker);
        });
        return button;
      }),
    );
  }

  // Sets the marker at a value of x; null takes it away.
  setMarker(x) {
    this.marker = x === null ? null : { x };
    this.draw();
    this.onCursor(this.cursor, this.marker);
  }

  // The range of everything drawn, with room above and below. Found
  // once for the traces set, not each time a point is placed.
  full() {
    this.whole ??= this.found();
    return this.whole;
  }

  found() {
    let [x0, x1, y0, y1] = [Infinity, -Infinity, Infinity, -Infinity];
    for (const trace of this.traces) {
      for (let n = 0; n < trace.x.length; n += 1) {
        const [x, y] = [trace.x[n], trace.y[n]];
        if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
        if (this.axes.x.log && x <= 0) continue;
        if (x < x0) x0 = x;
        if (x > x1) x1 = x;
        if (y < y0) y0 = y;
        if (y > y1) y1 = y;
      }
    }
    if (!Number.isFinite(x0)) return { x: [this.axes.x.log ? 1 : 0, 10], y: [0, 1] };
    if (x0 === x1) x1 = x0 + 1;
    const floor = this.axes.y.floor;
    if (floor !== undefined && y0 < y1 - floor) y0 = y1 - floor;
    const room = (y1 - y0 || Math.abs(y1) || 1) * 0.06;
    return { x: [x0, x1], y: [y0 - room, y1 + room] };
  }

  range() {
    const full = this.full();
    return { x: this.view?.x ?? full.x, y: this.view?.y ?? full.y };
  }

  box() {
    const { width, height } = this.canvas.getBoundingClientRect();
    const m = this.margin;
    return { left: m.left, top: m.top, width: Math.max(10, width - m.left - m.right), height: Math.max(10, height - m.top - m.bottom) };
  }

  // Where a value is, in pixels, and back.
  px(x) {
    const { x: [low, high] } = this.range();
    const box = this.box();
    const along = this.axes.x.log
      ? Math.log(x / low) / Math.log(high / low)
      : (x - low) / (high - low);
    return box.left + along * box.width;
  }

  py(y) {
    const { y: [low, high] } = this.range();
    const box = this.box();
    return box.top + (1 - (y - low) / (high - low)) * box.height;
  }

  xAt(pixel) {
    const { x: [low, high] } = this.range();
    const box = this.box();
    const along = (pixel - box.left) / box.width;
    return this.axes.x.log ? low * (high / low) ** along : low + along * (high - low);
  }

  yAt(pixel) {
    const { y: [low, high] } = this.range();
    const box = this.box();
    return low + (1 - (pixel - box.top) / box.height) * (high - low);
  }

  // Shows from `x[0]` to `x[1]`; null shows everything again.
  zoomTo(x) {
    this.view = x === null ? null : { x, y: null };
    if (this.view) this.view.y = this.fit(x);
    this.onView(this.view);
    this.draw();
  }

  // The vertical range of what lies between two values of x.
  fit([low, high]) {
    let [y0, y1] = [Infinity, -Infinity];
    for (const trace of this.traces) {
      for (let n = 0; n < trace.x.length; n += 1) {
        if (trace.x[n] < low || trace.x[n] > high || !Number.isFinite(trace.y[n])) continue;
        if (trace.y[n] < y0) y0 = trace.y[n];
        if (trace.y[n] > y1) y1 = trace.y[n];
      }
    }
    if (!Number.isFinite(y0)) return this.full().y;
    const floor = this.axes.y.floor;
    if (floor !== undefined && y0 < y1 - floor) y0 = y1 - floor;
    const room = (y1 - y0 || Math.abs(y1) || 1) * 0.06;
    return [y0 - room, y1 + room];
  }

  wheel(event) {
    event.preventDefault();
    const box = this.canvas.getBoundingClientRect();
    const at = this.xAt(event.clientX - box.left);
    const { x: [low, high] } = this.range();
    const full = this.full().x;
    const by = Math.exp(event.deltaY / 300);
    let next;
    if (this.axes.x.log) {
      next = [at * (low / at) ** by, at * (high / at) ** by];
    } else {
      next = [at + (low - at) * by, at + (high - at) * by];
    }
    next = [Math.max(next[0], full[0]), Math.min(next[1], full[1])];
    if (next[0] <= full[0] && next[1] >= full[1]) this.zoomTo(null);
    else if (next[1] > next[0]) this.zoomTo(next);
  }

  // A press that did not travel sets the marker there, or takes away
  // the one it is on.
  release(event) {
    this.dragging = null;
    const pressed = this.pressed;
    this.pressed = null;
    if (pressed === null || pressed === undefined || Math.abs(event.clientX - pressed) > 3) return;
    const box = this.canvas.getBoundingClientRect();
    const pixel = event.clientX - box.left;
    const plot = this.box();
    if (pixel < plot.left || pixel > plot.left + plot.width) return;
    if (this.marker && Math.abs(this.px(this.marker.x) - pixel) <= 5) this.setMarker(null);
    else this.setMarker(this.xAt(pixel));
  }

  press(event) {
    this.pressed = event.clientX;
    if (!this.view) return;
    this.dragging = { x: event.clientX, view: [...this.view.x] };
    this.canvas.setPointerCapture(event.pointerId);
  }

  pointer(event) {
    const box = this.canvas.getBoundingClientRect();
    const pixel = event.clientX - box.left;
    if (this.dragging && this.view) {
      const moved = event.clientX - this.dragging.x;
      const [low, high] = this.dragging.view;
      const width = this.box().width;
      const full = this.full().x;
      let next;
      if (this.axes.x.log) {
        const by = (high / low) ** (-moved / width);
        next = [low * by, high * by];
        if (next[0] < full[0]) next = [full[0], (full[0] * high) / low];
        if (next[1] > full[1]) next = [(full[1] * low) / high, full[1]];
      } else {
        const by = (-moved / width) * (high - low);
        next = [low + by, high + by];
        if (next[0] < full[0]) next = [full[0], full[0] + high - low];
        if (next[1] > full[1]) next = [full[1] - (high - low), full[1]];
      }
      this.zoomTo(next);
      return;
    }
    const plot = this.box();
    if (pixel < plot.left || pixel > plot.left + plot.width) this.setCursor(null);
    else this.setCursor(this.xAt(pixel), this.yAt(event.clientY - box.top));
  }

  // Puts the cursor at a value of x (and, for a picture, of y); null
  // takes it away. Tells whoever reads it out.
  setCursor(x, y = null) {
    this.cursor = x === null ? null : { x, y };
    this.draw();
    this.onCursor(this.cursor, this.marker);
  }

  label(axis, value) {
    if (axis.plain) return `${Number(value.toPrecision(6))}`;
    return short(value);
  }

  draw() {
    const canvas = this.canvas;
    const { width, height } = canvas.getBoundingClientRect();
    if (width === 0 || height === 0) return;
    const ratio = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(width * ratio) || canvas.height !== Math.round(height * ratio)) {
      canvas.width = Math.round(width * ratio);
      canvas.height = Math.round(height * ratio);
    }
    const g = canvas.getContext("2d");
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.clearRect(0, 0, width, height);
    const box = this.box();
    const range = this.range();
    // Where a value is, from the box and the range as they are now: a
    // long trace places every one of its points.
    const logX = this.axes.x.log;
    const [xLow, xSpan] = logX ? [range.x[0], Math.log(range.x[1] / range.x[0])] : [range.x[0], range.x[1] - range.x[0]];
    const px = (x) => box.left + ((logX ? Math.log(x / xLow) : x - xLow) / xSpan) * box.width;
    const py = (y) => box.top + (1 - (y - range.y[0]) / (range.y[1] - range.y[0])) * box.height;
    const [ink, faint, line] = [css("--ink", "#dde3e9"), css("--faint", "#8b97a5"), css("--line", "#303843")];
    g.font = figures();
    g.lineWidth = 1;
    // The display: darker than the panel it is set in.
    g.fillStyle = css("--well", "#11151a");
    g.fillRect(box.left, box.top, box.width, box.height);

    // The grid and its labels.
    const xTicks = this.axes.x.log
      ? logTicks(range.x[0], range.x[1])
      : linearTicks(range.x[0], range.x[1], box.width);
    // A label is 11 pixels high: one every 32 or so reads well.
    const yTicks = linearTicks(range.y[0], range.y[1], box.height * 2.2);
    g.textBaseline = "top";
    g.textAlign = "center";
    // A label that would run into the one before it is left out: in a
    // narrow plot the ticks are nearer than their figures are wide.
    let labelled = -Infinity;
    for (const tick of xTicks) {
      const x = Math.round(px(tick.value)) + 0.5;
      g.strokeStyle = line;
      g.globalAlpha = tick.major ? 1 : 0.45;
      g.beginPath();
      g.moveTo(x, box.top);
      g.lineTo(x, box.top + box.height);
      g.stroke();
      g.globalAlpha = 1;
      const few = xTicks.filter((other) => other.labelled ?? other.major).length;
      const shown = this.axes.x.log ? (few > 14 ? tick.major : tick.labelled) : tick.major;
      if (shown) {
        const text = this.label(this.axes.x, tick.value);
        const half = g.measureText(text).width / 2;
        if (x - half >= labelled + 5) {
          g.fillStyle = faint;
          g.fillText(text, x, box.top + box.height + 5);
          labelled = x + half;
        }
      }
    }
    g.textBaseline = "middle";
    g.textAlign = "right";
    for (const tick of yTicks) {
      const y = Math.round(py(tick.value)) + 0.5;
      g.strokeStyle = line;
      g.beginPath();
      g.moveTo(box.left, y);
      g.lineTo(box.left + box.width, y);
      g.stroke();
      g.fillStyle = faint;
      g.fillText(this.label(this.axes.y, tick.value), box.left - 6, y);
    }
    g.textAlign = "left";
    g.textBaseline = "top";
    g.fillStyle = faint;
    g.fillText(this.axes.y.label ?? this.axes.y.unit ?? "", 4, 0);
    // The other axis's unit in the corner where the two meet, in the
    // row of its figures and left of them: nothing of it is on the plot.
    g.fillText(this.axes.x.label ?? this.axes.x.unit ?? "", 4, box.top + box.height + 5);

    g.save();
    g.beginPath();
    g.rect(box.left, box.top, box.width, box.height);
    g.clip();

    // What is marked: a line up the plot with its name at the top.
    g.textAlign = "center";
    g.textBaseline = "top";
    for (const mark of this.marks) {
      if (mark.x < range.x[0] || mark.x > range.x[1]) continue;
      const x = Math.round(px(mark.x)) + 0.5;
      g.strokeStyle = faint;
      g.globalAlpha = 0.5;
      g.setLineDash([2, 3]);
      g.beginPath();
      g.moveTo(x, box.top + 12);
      g.lineTo(x, box.top + box.height);
      g.stroke();
      g.setLineDash([]);
      g.globalAlpha = 1;
      g.fillStyle = faint;
      g.fillText(mark.label, x, box.top);
    }

    if (this.region) {
      // The stretch picked out: a band between two lines.
      const low = Math.max(this.region[0], range.x[0]);
      const high = Math.min(this.region[1], range.x[1]);
      if (high > low) {
        const [x0, x1] = [Math.round(px(low)) + 0.5, Math.round(px(high)) + 0.5];
        g.fillStyle = g.strokeStyle = css("--mark", "#5cc8ff");
        g.globalAlpha = 0.1;
        g.fillRect(x0, box.top, x1 - x0, box.height);
        g.globalAlpha = 0.8;
        g.lineWidth = 1;
        g.beginPath();
        if (this.region[0] >= range.x[0]) {
          g.moveTo(x0, box.top);
          g.lineTo(x0, box.top + box.height);
        }
        if (this.region[1] <= range.x[1]) {
          g.moveTo(x1, box.top);
          g.lineTo(x1, box.top + box.height);
        }
        g.stroke();
        g.globalAlpha = 1;
      }
    }

    // The traces. One with more points than pixels is drawn as the
    // lowest and highest of each pixel, so that nothing narrow is lost.
    // The last named first, so that the first named lies over the
    // rest: a trace that follows another closely is not hidden by it.
    for (const trace of [...this.shown()].reverse()) {
      g.strokeStyle = trace.colour;
      g.globalAlpha = trace.dashed ? 0.6 : 1;
      g.setLineDash(trace.dashed ? [5, 4] : []);
      g.lineWidth = 1.3;
      g.beginPath();
      const count = trace.x.length;
      let started = false;
      const to = (x, y) => {
        if (started) g.lineTo(x, y);
        else g.moveTo(x, y);
        started = true;
      };
      if (count > box.width * 3) {
        let column = null;
        let [low, high, first, last] = [0, 0, 0, 0];
        const flush = () => {
          if (column === null) return;
          to(column, first);
          to(column, low);
          to(column, high);
          to(column, last);
        };
        for (let n = 0; n < count; n += 1) {
          const [vx, vy] = [trace.x[n], trace.y[n]];
          if (vx < range.x[0] || vx > range.x[1] || !Number.isFinite(vy)) continue;
          const x = Math.round(px(vx));
          const y = py(vy);
          if (x !== column) {
            flush();
            [column, low, high, first] = [x, y, y, y];
          }
          if (y > low) low = y;
          if (y < high) high = y;
          last = y;
        }
        flush();
      } else {
        for (let n = 0; n < count; n += 1) {
          const [vx, vy] = [trace.x[n], trace.y[n]];
          if (!Number.isFinite(vy) || (this.axes.x.log && vx <= 0)) {
            started = false;
            continue;
          }
          to(px(vx), py(vy));
        }
        if (count <= 40) {
          g.stroke();
          g.setLineDash([]);
          g.fillStyle = trace.colour;
          for (let n = 0; n < count; n += 1) {
            if (!Number.isFinite(trace.y[n])) continue;
            g.beginPath();
            g.arc(px(trace.x[n]), py(trace.y[n]), 2.5, 0, Math.PI * 2);
            g.fill();
          }
          g.beginPath();
        }
      }
      g.stroke();
    }
    g.setLineDash([]);
    g.globalAlpha = 1;
    if (this.marker && this.marker.x >= range.x[0] && this.marker.x <= range.x[1]) {
      // The marker: a line with a flag at its head, in the colour of
      // what is picked.
      const x = Math.round(px(this.marker.x)) + 0.5;
      g.strokeStyle = g.fillStyle = css("--mark", "#5cc8ff");
      g.lineWidth = 1;
      g.setLineDash([4, 3]);
      g.beginPath();
      g.moveTo(x, box.top);
      g.lineTo(x, box.top + box.height);
      g.stroke();
      g.setLineDash([]);
      g.beginPath();
      g.moveTo(x, box.top);
      g.lineTo(x + 7, box.top);
      g.lineTo(x, box.top + 7);
      g.fill();
    }
    if (this.cursor) {
      const x = Math.round(px(this.cursor.x)) + 0.5;
      g.strokeStyle = ink;
      g.globalAlpha = 0.7;
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(x, box.top);
      g.lineTo(x, box.top + box.height);
      g.stroke();
      g.globalAlpha = 1;
    }
    g.restore();
    g.strokeStyle = line;
    g.strokeRect(box.left + 0.5, box.top + 0.5, box.width, box.height);
  }
}

// A value between the points of a trace, along a straight line; null
// outside them.
export function between(xs, ys, x) {
  const count = xs.length;
  if (count === 0 || x < xs[0] || x > xs[count - 1]) return null;
  let [low, high] = [0, count - 1];
  while (high - low > 1) {
    const middle = (low + high) >> 1;
    if (xs[middle] <= x) low = middle;
    else high = middle;
  }
  if (xs[high] === xs[low]) return ys[low];
  return ys[low] + ((ys[high] - ys[low]) * (x - xs[low])) / (xs[high] - xs[low]);
}

// A picture of levels over time and frequency: columns of bins, each a
// level in decibels under the loudest, drawn dark to bright.
export class Picture {
  constructor(canvas) {
    this.canvas = canvas;
    this.data = null;
    this.cursor = null;
    this.onCursor = () => {};
    // A stretch of time picked out: [from, to], or null. Dragging across
    // the picture picks one and tells `onRegion`; a press that does not
    // travel tells it null.
    this.region = null;
    this.onRegion = () => {};
    this.margin = { left: 52, right: 10, top: 8, bottom: 22 };
    new ResizeObserver(() => this.draw()).observe(canvas);
    const under = (event) => {
      const box = canvas.getBoundingClientRect();
      return this.at(event.clientX - box.left, event.clientY - box.top);
    };
    canvas.addEventListener("pointermove", (event) => {
      const at = under(event);
      if (this.pressed && at) {
        const [from, to] = [Math.min(this.pressed.time, at.time), Math.max(this.pressed.time, at.time)];
        if (Math.abs(event.clientX - this.pressed.x) > 3) this.dragged = [from, to];
        if (this.dragged) this.region = this.dragged = [from, to];
      }
      this.setCursor(at);
    });
    canvas.addEventListener("pointerdown", (event) => {
      const at = under(event);
      if (!at) return;
      this.pressed = { x: event.clientX, time: at.time, was: this.region };
      this.dragged = null;
      canvas.setPointerCapture(event.pointerId);
    });
    canvas.addEventListener("pointerup", () => {
      if (!this.pressed) return;
      const dragged = this.dragged;
      this.pressed = this.dragged = null;
      if (dragged) {
        const span = this.span().time;
        this.onRegion([Math.max(dragged[0], span[0], 0), Math.min(dragged[1], span[1])]);
      } else this.onRegion(null);
    });
    canvas.addEventListener("pointerleave", () => this.setCursor(null));
  }

  // `data`: { columns, bins, start, step, bin, levels (Float64Array of
  // decibels, column after column), floor (decibels shown as black),
  // top (the highest frequency drawn) }.
  set(data) {
    this.data = data;
    this.image = null;
    this.draw();
  }

  box() {
    const { width, height } = this.canvas.getBoundingClientRect();
    const m = this.margin;
    return { left: m.left, top: m.top, width: Math.max(10, width - m.left - m.right), height: Math.max(10, height - m.top - m.bottom) };
  }

  span() {
    const d = this.data;
    return { time: [d.start - d.step / 2, d.start + d.step * (d.columns - 0.5)], frequency: [0, d.top] };
  }

  // The time and frequency under a pixel; null outside the picture.
  at(x, y) {
    if (!this.data) return null;
    const box = this.box();
    const [ax, ay] = [(x - box.left) / box.width, 1 - (y - box.top) / box.height];
    if (ax < 0 || ax > 1 || ay < 0 || ay > 1) return null;
    const span = this.span();
    return {
      time: span.time[0] + ax * (span.time[1] - span.time[0]),
      frequency: ay * span.frequency[1],
    };
  }

  setCursor(cursor) {
    this.cursor = cursor;
    this.draw();
    this.onCursor(cursor);
  }

  setRegion(region) {
    this.region = region;
    this.draw();
  }

  draw() {
    const canvas = this.canvas;
    const { width, height } = canvas.getBoundingClientRect();
    if (width === 0 || height === 0) return;
    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    const g = canvas.getContext("2d");
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.clearRect(0, 0, width, height);
    const d = this.data;
    if (!d || d.columns === 0) return;
    const box = this.box();
    const rows = Math.min(d.bins, Math.max(1, Math.round(d.top / d.bin) + 1));
    if (!this.image) {
      // One pixel a block and a bin; the canvas stretches it.
      const image = new ImageData(d.columns, rows);
      for (let column = 0; column < d.columns; column += 1) {
        for (let row = 0; row < rows; row += 1) {
          const level = d.levels[column * d.bins + row];
          const lit = Math.min(1, Math.max(0, 1 - level / -d.floor));
          const at = ((rows - 1 - row) * d.columns + column) * 4;
          // Black through blue and amber to near white.
          image.data[at] = 255 * Math.min(1, Math.max(0, lit * 2.2 - 0.9));
          image.data[at + 1] = 255 * Math.min(1, Math.max(0, lit * 1.6 - 0.45));
          image.data[at + 2] = 255 * Math.min(1, lit * 1.8) * (1 - 0.55 * Math.max(0, lit - 0.6) * 2.5) + 255 * Math.max(0, lit - 0.85) * 4;
          image.data[at + 3] = 255;
        }
      }
      const held = document.createElement("canvas");
      held.width = d.columns;
      held.height = rows;
      held.getContext("2d").putImageData(image, 0, 0);
      this.image = held;
    }
    g.imageSmoothingEnabled = false;
    g.drawImage(this.image, box.left, box.top, box.width, box.height);
    const [faint, line, ink] = [css("--faint", "#8b97a5"), css("--line", "#303843"), css("--ink", "#dde3e9")];
    g.font = figures();
    g.fillStyle = faint;
    const span = this.span();
    g.textBaseline = "middle";
    g.textAlign = "right";
    for (const tick of linearTicks(0, d.top, box.height * 1.6)) {
      g.fillText(short(tick.value), box.left - 6, box.top + (1 - tick.value / d.top) * box.height);
    }
    g.textBaseline = "top";
    g.textAlign = "center";
    for (const tick of linearTicks(span.time[0], span.time[1], box.width)) {
      const x = box.left + ((tick.value - span.time[0]) / (span.time[1] - span.time[0])) * box.width;
      g.fillText(short(tick.value), x, box.top + box.height + 5);
    }
    g.textAlign = "left";
    g.fillText("Hz", 4, 0);
    g.fillText("s", 4, box.top + box.height + 5);
    g.strokeStyle = line;
    g.strokeRect(box.left + 0.5, box.top + 0.5, box.width, box.height);
    if (this.region) {
      const where = (time) =>
        Math.round(box.left + ((time - span.time[0]) / (span.time[1] - span.time[0])) * box.width) + 0.5;
      const [x0, x1] = [Math.max(where(this.region[0]), box.left), Math.min(where(this.region[1]), box.left + box.width)];
      g.strokeStyle = g.fillStyle = css("--mark", "#5cc8ff");
      g.globalAlpha = 0.12;
      g.fillRect(x0, box.top, x1 - x0, box.height);
      g.globalAlpha = 0.9;
      g.beginPath();
      g.moveTo(x0, box.top);
      g.lineTo(x0, box.top + box.height);
      g.moveTo(x1, box.top);
      g.lineTo(x1, box.top + box.height);
      g.stroke();
      g.globalAlpha = 1;
    }
    if (this.cursor) {
      const x = box.left + ((this.cursor.time - span.time[0]) / (span.time[1] - span.time[0])) * box.width;
      const y = box.top + (1 - this.cursor.frequency / d.top) * box.height;
      g.strokeStyle = ink;
      g.globalAlpha = 0.7;
      g.beginPath();
      g.moveTo(Math.round(x) + 0.5, box.top);
      g.lineTo(Math.round(x) + 0.5, box.top + box.height);
      g.moveTo(box.left, Math.round(y) + 0.5);
      g.lineTo(box.left + box.width, Math.round(y) + 0.5);
      g.stroke();
      g.globalAlpha = 1;
    }
  }
}
