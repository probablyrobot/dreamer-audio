// The part of a drawing that is in view, as plain numbers: `{x, y, w, h}`
// in drawing units. No page in here.

// The view that shows `bounds` (`[left, top, right, bottom]`) whole and
// centred in a pane of this size, with a margin.
export function fit(bounds, pane, margin = 0) {
  const [left, top, right, bottom] = bounds;
  let w = Math.max(right - left + 2 * margin, 1);
  let h = Math.max(bottom - top + 2 * margin, 1);
  // A pane of no size (hidden, or not laid out yet) is taken as one
  // pixel each way, so that what comes out is always numbers.
  const shape = Math.max(pane.width, 1) / Math.max(pane.height, 1);
  if (w / h < shape) w = h * shape;
  else h = w / shape;
  return { x: (left + right - w) / 2, y: (top + bottom - h) / 2, w, h };
}

// Zooms by `factor` (above 1 is closer) keeping the point `at` where it is
// on the screen. `limits` are the smallest and largest width allowed.
export function zoom(view, factor, at, limits) {
  const w = Math.min(Math.max(view.w / factor, limits.min), limits.max);
  const scale = w / view.w;
  return {
    x: at.x - (at.x - view.x) * scale,
    y: at.y - (at.y - view.y) * scale,
    w,
    h: view.h * scale,
  };
}

// Moves the view by a distance given in pane pixels.
export function pan(view, dx, dy, pane) {
  const scale = view.w / Math.max(pane.width, 1);
  return { ...view, x: view.x + dx * scale, y: view.y + dy * scale };
}

// The drawing point under a pane pixel.
export function pointAt(view, px, py, pane) {
  return {
    x: view.x + (px / Math.max(pane.width, 1)) * view.w,
    y: view.y + (py / Math.max(pane.height, 1)) * view.h,
  };
}
