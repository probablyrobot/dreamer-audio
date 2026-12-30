// The enclosure as a shaded solid, turned with the pointer.
//
// It draws the triangles the backend makes (`/api/enclosure/solid`) and
// nothing of its own: where a wall is, how thick, where a hole goes
// through is all in them. What is here is the eye: where it is, what is
// nearer, and light. A look is the same thing a command asks for and a
// picture file is drawn with: degrees round the box and up over it, the
// lid lifted off, a cut, the walls seen through.
//
// It draws when something changed and not otherwise: nothing moves
// unless it is moved.

const VERTEX = `
attribute vec3 place;
attribute vec3 facing;
attribute vec3 colour;
uniform mat4 eye;
uniform mat3 turn;
varying vec3 normal;
varying vec3 tint;
varying vec3 where;
void main() {
  normal = turn * facing;
  tint = colour;
  where = place;
  gl_Position = eye * vec4(place, 1.0);
}`;

const FRAGMENT = `
precision mediump float;
varying vec3 normal;
varying vec3 tint;
varying vec3 where;
uniform vec4 cut;
uniform float cutting;
uniform float solidity;
uniform float plain;
uniform float shine;
void main() {
  if (cutting > 0.5 && dot(where, cut.xyz) > cut.w) discard;
  vec3 n = normalize(normal);
  float lit = 1.0;
  float sheen = 0.0;
  if (plain < 0.5) {
    if (gl_FrontFacing) {
      vec3 light = normalize(vec3(-0.45, 0.65, 0.62));
      float direct = max(dot(n, light), 0.0);
      lit = 0.42 + 0.14 * (n.y + 1.0) / 2.0 + 0.5 * direct;
      // As the backend's picture has it: most where the face lies half
      // way between the light and the eye.
      float toward = max(dot(n, normalize(light + vec3(0.0, 0.0, 1.0))), 0.0);
      sheen = shine * pow(toward, 16.0);
    } else {
      lit = 0.3;
    }
  }
  gl_FragColor = vec4(tint * lit + vec3(sheen), solidity);
}`;

// The artwork: a picture laid on a panel, clear where nothing is drawn.
const ART_VERTEX = `
attribute vec3 place;
attribute vec2 across;
uniform mat4 eye;
varying vec2 at;
varying vec3 where;
void main() {
  at = across;
  where = place;
  gl_Position = eye * vec4(place, 1.0);
}`;
const ART_FRAGMENT = `
precision mediump float;
varying vec2 at;
varying vec3 where;
uniform sampler2D picture;
uniform vec4 cut;
uniform float cutting;
void main() {
  if (cutting > 0.5 && dot(where, cut.xyz) > cut.w) discard;
  gl_FragColor = texture2D(picture, at);
}`;

// The shadow under the box: soft at its edges, and only a darkening.
const SHADOW_VERTEX = `
attribute vec2 corner;
uniform mat4 eye;
uniform vec4 ground;
varying vec2 at;
void main() {
  at = corner;
  vec2 p = ground.xy * corner * 1.6;
  gl_Position = eye * vec4(p.x, ground.z, p.y, 1.0);
}`;
const SHADOW_FRAGMENT = `
precision mediump float;
varying vec2 at;
void main() {
  vec2 d = max(abs(at) * 1.6 - vec2(1.0), 0.0);
  float far = length(d) / 0.6;
  gl_FragColor = vec4(0.0, 0.0, 0.0, 0.32 * (1.0 - smoothstep(0.0, 1.0, far)));
}`;

export const DEFAULT_LOOK = { orbit: [-35, 35], apart: 0, section: null, ghost: false };

// Whether a page here can draw it at all.
export function available() {
  try {
    const probe = document.createElement("canvas");
    return Boolean(probe.getContext("webgl2") || probe.getContext("webgl"));
  } catch {
    return false;
  }
}

function program(gl, vertex, fragment) {
  const made = gl.createProgram();
  for (const [kind, source] of [
    [gl.VERTEX_SHADER, vertex],
    [gl.FRAGMENT_SHADER, fragment],
  ]) {
    const shader = gl.createShader(kind);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      throw new Error(gl.getShaderInfoLog(shader));
    }
    gl.attachShader(made, shader);
  }
  gl.linkProgram(made);
  if (!gl.getProgramParameter(made, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(made));
  return made;
}

// A place in the box (across, from the back, down from the face, in
// millimetres) as the world has it: the face up, the front towards the
// eye, from the box's middle.
function world(size, x, y, z) {
  return [x - size[0] / 2, -(z - size[2] / 2), y - size[1] / 2];
}

export function mount(canvas, { picked = () => {}, moved = () => {} } = {}) {
  const gl =
    canvas.getContext("webgl2", { antialias: true, alpha: false }) ||
    canvas.getContext("webgl", { antialias: true, alpha: false });
  if (!gl) return null;
  const shading = program(gl, VERTEX, FRAGMENT);
  const shadow = program(gl, SHADOW_VERTEX, SHADOW_FRAGMENT);
  const printing = program(gl, ART_VERTEX, ART_FRAGMENT);
  // The artwork: for each panel that has any, where it lies and its
  // picture, once the picture is made.
  let art = [];
  let made = 0;
  const corners = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, corners);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, 1, 1, -1, -1, 1, 1, -1, 1]), gl.STATIC_DRAW);

  let model = null;
  // What is drawn: for each solid its faces and its edges, in buffers.
  let drawn = [];
  let look = structuredClone(DEFAULT_LOOK);
  // The eye beyond the look: how near, and moved aside, in millimetres.
  let zoom = 1;
  let pan = [0, 0];
  let chosen = new Set();
  // The colour the walls are tinted with, where the heat is shown.
  let glow = null;
  let ground = [0.086, 0.094, 0.106];
  let mark = [0.36, 0.78, 1];
  let asked = false;
  let frames = 0;

  function colours() {
    const style = getComputedStyle(canvas);
    const read = (name, otherwise) => {
      const text = style.getPropertyValue(name).trim();
      const found = /^#([0-9a-f]{6})$/i.exec(text);
      if (!found) return otherwise;
      const number = parseInt(found[1], 16);
      return [(number >> 16) / 255, ((number >> 8) & 255) / 255, (number & 255) / 255];
    };
    ground = read("--well", ground);
    mark = read("--mark", mark);
  }

  function buffer(data) {
    const made = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, made);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
    return made;
  }

  function build() {
    for (const one of drawn) {
      gl.deleteBuffer(one.faces);
      gl.deleteBuffer(one.lines);
    }
    drawn = [];
    for (const one of art) {
      gl.deleteBuffer(one.quad);
      if (one.picture) gl.deleteTexture(one.picture);
    }
    art = [];
    made += 1;
    if (!model) return;
    const { size } = model;
    const mine = made;
    for (const patch of model.art ?? []) {
      // Two triangles, clockwise as the panel is seen from outside.
      const [a, b, c, d] = patch.corners.map((corner) => world(size, ...corner));
      const one = {
        panel: patch.panel,
        quad: buffer(
          new Float32Array([...a, 0, 0, ...d, 0, 1, ...c, 1, 1, ...a, 0, 0, ...c, 1, 1, ...b, 1, 0]),
        ),
        picture: null,
      };
      art.push(one);
      // The picture is drawn from its SVG, sixteen points to a
      // millimetre, and laid on when it is ready.
      const image = new Image();
      const address = URL.createObjectURL(new Blob([patch.svg], { type: "image/svg+xml" }));
      image.onload = () => {
        URL.revokeObjectURL(address);
        if (mine !== made) return;
        const limit = Math.min(gl.getParameter(gl.MAX_TEXTURE_SIZE), 4096);
        const fine = Math.min(16, limit / patch.size[0], limit / patch.size[1]);
        const sheet = document.createElement("canvas");
        sheet.width = Math.max(1, Math.round(patch.size[0] * fine));
        sheet.height = Math.max(1, Math.round(patch.size[1] * fine));
        sheet.getContext("2d").drawImage(image, 0, 0, sheet.width, sheet.height);
        one.picture = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, one.picture);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, sheet);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        ask();
      };
      image.onerror = () => URL.revokeObjectURL(address);
      image.src = address;
    }
    for (const solid of model.solids) {
      const at = (index) =>
        world(size, solid.points[index * 3], solid.points[index * 3 + 1], solid.points[index * 3 + 2]);
      const picked = solid.what !== null && chosen.has(solid.what);
      const walls = solid.role === "wall" || solid.role === "lid";
      const own = solid.colour.map((part) => part / 255);
      // The heat is a wash over the box's own finish, and not a coat of
      // paint: the walls at the sides take most of its colour, and the
      // face that looks up, where the artwork is, a little, so that the
      // box is still the box it was.
      const washed = (much) => (glow && walls ? own.map((part, index) => part * (1 - much) + glow[index] * much) : own);
      const chosenAs = (base) => (picked ? base.map((part, index) => part * 0.35 + mark[index] * 0.65) : base);
      const tint = chosenAs(washed(0.6));
      const above = chosenAs(washed(0.22));
      const count = solid.triangles.length / 3;
      // Place, facing and colour for every corner of every face: each
      // face is flat, and lit as one.
      const faces = new Float32Array(count * 27);
      const places = [];
      for (let face = 0; face < count; face += 1) {
        const [a, b, c] = [0, 1, 2].map((corner) => at(solid.triangles[face * 3 + corner]));
        const u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        const v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        const n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        const long = Math.hypot(...n) || 1;
        const paint = n[1] / long > 0.7 ? above : tint;
        [a, b, c].forEach((corner, index) => {
          faces.set([...corner, n[0] / long, n[1] / long, n[2] / long, ...paint], face * 27 + index * 9);
        });
        places.push(a, b, c);
      }
      const dark = tint.map((part) => part * 0.35);
      const lines = new Float32Array(solid.edges.length * 9);
      solid.edges.forEach((index, order) => {
        lines.set([...at(index), 0, 1, 0, ...dark], order * 9);
      });
      drawn.push({
        solid,
        places,
        wall: solid.role === "wall" || solid.role === "lid",
        shine: solid.shine ?? 0,
        faces: buffer(faces),
        corners: count * 3,
        lines: buffer(lines),
        ends: solid.edges.length,
      });
    }
  }

  // How far the eye must stand back to see all of it.
  function reach() {
    if (!model) return 100;
    const [x, y, z] = model.size;
    // The lid's lift is in micrometres, as the look has it.
    return Math.hypot(x, y, z + (2 * (look.apart ?? 0)) / 1000 + 40) / 2;
  }

  // The turn the look gives, as rows: to the right, up, and towards the
  // eye.
  function axes() {
    const round = (look.orbit[0] * Math.PI) / 180;
    const up = (look.orbit[1] * Math.PI) / 180;
    return [
      [Math.cos(round), 0, -Math.sin(round)],
      [-Math.sin(round) * Math.sin(up), Math.cos(up), -Math.cos(round) * Math.sin(up)],
      [Math.sin(round) * Math.cos(up), Math.sin(up), Math.cos(round) * Math.cos(up)],
    ];
  }

  // Millimetres to the canvas's own space, in which its shorter side is
  // two long.
  function scale() {
    const [w, h] = [canvas.width || 1, canvas.height || 1];
    const fit = (0.92 * zoom) / reach();
    return w > h ? [(fit * h) / w, fit] : [fit, (fit * w) / h];
  }

  function draw() {
    asked = false;
    frames += 1;
    const ratio = window.devicePixelRatio || 1;
    const [w, h] = [Math.round(canvas.clientWidth * ratio), Math.round(canvas.clientHeight * ratio)];
    if (w === 0 || h === 0) return;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
    gl.clearColor(...ground, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    if (!model) return;
    const [right, upward, toward] = axes();
    const [sx, sy] = scale();
    const deep = 1 / (reach() * 4);
    // Columns of the matrix that takes the world to the canvas.
    const eye = new Float32Array([
      right[0] * sx, upward[0] * sy, -toward[0] * deep, 0,
      right[1] * sx, upward[1] * sy, -toward[1] * deep, 0,
      right[2] * sx, upward[2] * sy, -toward[2] * deep, 0,
      pan[0] * sx, pan[1] * sy, 0, 1,
    ]);
    const turned = new Float32Array([
      right[0], upward[0], toward[0],
      right[1], upward[1], toward[1],
      right[2], upward[2], toward[2],
    ]);
    const section = look.section;
    // The cut as a direction in the world and how far along it.
    let cut = [0, 0, 0, 0];
    if (section) {
      const { size } = model;
      if (section.axis === "x") cut = [1, 0, 0, section.at / 1000 - size[0] / 2];
      else if (section.axis === "y") cut = [0, 0, 1, section.at / 1000 - size[1] / 2];
      else cut = [0, -1, 0, section.at / 1000 - size[2] / 2];
    }

    gl.enable(gl.DEPTH_TEST);
    gl.depthFunc(gl.LEQUAL);
    // The ground's shadow first, under everything, seen from above only.
    if (look.orbit[1] > 4 && !section) {
      gl.useProgram(shadow);
      gl.uniformMatrix4fv(gl.getUniformLocation(shadow, "eye"), false, eye);
      const { size } = model;
      gl.uniform4f(
        gl.getUniformLocation(shadow, "ground"),
        size[0] / 2,
        size[1] / 2,
        -(size[2] / 2 + (look.apart ?? 0) / 1000 + 2),
        0,
      );
      gl.bindBuffer(gl.ARRAY_BUFFER, corners);
      const corner = gl.getAttribLocation(shadow, "corner");
      gl.enableVertexAttribArray(corner);
      gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      gl.drawArrays(gl.TRIANGLES, 0, 6);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
      gl.disableVertexAttribArray(corner);
    }

    gl.useProgram(shading);
    gl.uniformMatrix4fv(gl.getUniformLocation(shading, "eye"), false, eye);
    gl.uniformMatrix3fv(gl.getUniformLocation(shading, "turn"), false, turned);
    gl.uniform4f(gl.getUniformLocation(shading, "cut"), ...cut);
    gl.uniform1f(gl.getUniformLocation(shading, "cutting"), section ? 1 : 0);
    const solidity = gl.getUniformLocation(shading, "solidity");
    const plain = gl.getUniformLocation(shading, "plain");
    const attributes = ["place", "facing", "colour"].map((name) => gl.getAttribLocation(shading, name));
    for (const attribute of attributes) gl.enableVertexAttribArray(attribute);
    const bind = (data) => {
      gl.bindBuffer(gl.ARRAY_BUFFER, data);
      attributes.forEach((attribute, index) => {
        gl.vertexAttribPointer(attribute, 3, gl.FLOAT, false, 36, index * 12);
      });
    };
    // The back of a face shows only where the box is cut open.
    if (section) gl.disable(gl.CULL_FACE);
    else {
      gl.enable(gl.CULL_FACE);
      gl.cullFace(gl.BACK);
    }
    const shine = gl.getUniformLocation(shading, "shine");
    const faces = (one) => {
      bind(one.faces);
      gl.uniform1f(plain, 0);
      gl.uniform1f(shine, one.shine);
      gl.enable(gl.POLYGON_OFFSET_FILL);
      gl.polygonOffset(1, 1);
      gl.drawArrays(gl.TRIANGLES, 0, one.corners);
      gl.disable(gl.POLYGON_OFFSET_FILL);
    };
    const edges = (one) => {
      bind(one.lines);
      gl.uniform1f(plain, 1);
      gl.drawArrays(gl.LINES, 0, one.ends);
    };
    gl.uniform1f(solidity, 1);
    for (const one of drawn) {
      if (look.ghost && one.wall) continue;
      faces(one);
      edges(one);
    }
    // The artwork on its panels, over them and under what stands on them.
    const pictures = art.filter((one) => one.picture);
    if (pictures.length > 0) {
      for (const attribute of attributes) gl.disableVertexAttribArray(attribute);
      gl.useProgram(printing);
      gl.uniformMatrix4fv(gl.getUniformLocation(printing, "eye"), false, eye);
      gl.uniform4f(gl.getUniformLocation(printing, "cut"), ...cut);
      gl.uniform1f(gl.getUniformLocation(printing, "cutting"), section ? 1 : 0);
      gl.uniform1i(gl.getUniformLocation(printing, "picture"), 0);
      const place = gl.getAttribLocation(printing, "place");
      const across = gl.getAttribLocation(printing, "across");
      gl.enableVertexAttribArray(place);
      gl.enableVertexAttribArray(across);
      gl.enable(gl.CULL_FACE);
      gl.cullFace(gl.BACK);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      gl.activeTexture(gl.TEXTURE0);
      for (const one of pictures) {
        gl.bindBuffer(gl.ARRAY_BUFFER, one.quad);
        gl.vertexAttribPointer(place, 3, gl.FLOAT, false, 20, 0);
        gl.vertexAttribPointer(across, 2, gl.FLOAT, false, 20, 12);
        gl.bindTexture(gl.TEXTURE_2D, one.picture);
        gl.drawArrays(gl.TRIANGLES, 0, 6);
      }
      gl.depthMask(true);
      gl.disable(gl.BLEND);
      gl.disableVertexAttribArray(place);
      gl.disableVertexAttribArray(across);
      gl.useProgram(shading);
      for (const attribute of attributes) gl.enableVertexAttribArray(attribute);
      if (section) gl.disable(gl.CULL_FACE);
    }
    if (look.ghost) {
      // The walls as a wash over what is inside them.
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      gl.uniform1f(solidity, 0.2);
      for (const one of drawn) if (one.wall) faces(one);
      gl.uniform1f(solidity, 0.55);
      for (const one of drawn) if (one.wall) edges(one);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
    }
    for (const attribute of attributes) gl.disableVertexAttribArray(attribute);
  }

  function ask() {
    if (asked) return;
    asked = true;
    requestAnimationFrame(draw);
  }

  // The solid under a place on the canvas: the nearest one a line from
  // the eye through that place meets.
  function under(clientX, clientY) {
    if (!model) return null;
    const box = canvas.getBoundingClientRect();
    const [sx, sy] = scale();
    const px = (((clientX - box.left) / box.width) * 2 - 1) / sx - pan[0];
    const py = (1 - ((clientY - box.top) / box.height) * 2) / sy - pan[1];
    const [right, upward, toward] = axes();
    const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let best = null;
    for (const one of drawn) {
      if (look.ghost && one.wall) continue;
      for (let face = 0; face < one.places.length; face += 3) {
        const corner = [0, 1, 2].map((index) => {
          const p = one.places[face + index];
          return [dot(p, right), dot(p, upward), dot(p, toward)];
        });
        const [a, b, c] = corner;
        const area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if (area <= 1e-9) continue;
        const wa = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
        const wb = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
        const wc = 1 - wa - wb;
        if (wa < 0 || wb < 0 || wc < 0) continue;
        const near = wa * a[2] + wb * b[2] + wc * c[2];
        if (!best || near > best.near) best = { near, solid: one.solid };
      }
    }
    return best?.solid ?? null;
  }

  function changed() {
    moved(structuredClone(look), zoom);
    ask();
  }

  let drag = null;
  canvas.addEventListener("pointerdown", (event) => {
    canvas.setPointerCapture(event.pointerId);
    drag = {
      x: event.clientX,
      y: event.clientY,
      travelled: 0,
      // A second button, or a modifier, moves it aside and does not
      // turn it.
      aside: event.button !== 0 || event.shiftKey,
    };
  });
  canvas.addEventListener("pointermove", (event) => {
    if (!drag) return;
    const [dx, dy] = [event.clientX - drag.x, event.clientY - drag.y];
    drag.x = event.clientX;
    drag.y = event.clientY;
    drag.travelled += Math.abs(dx) + Math.abs(dy);
    if (drag.aside) {
      const box = canvas.getBoundingClientRect();
      const [sx, sy] = scale();
      pan = [pan[0] + (dx / box.width) * 2 / sx, pan[1] - (dy / box.height) * 2 / sy];
    } else {
      const round = look.orbit[0] - dx * 0.4;
      look.orbit = [
        ((((round + 180) % 360) + 360) % 360) - 180,
        Math.max(-90, Math.min(90, look.orbit[1] + dy * 0.4)),
      ];
    }
    changed();
  });
  const release = (event) => {
    if (!drag) return;
    const still = drag.travelled < 4 && !drag.aside;
    drag = null;
    look.orbit = look.orbit.map(Math.round);
    if (still) picked(under(event.clientX, event.clientY));
    else changed();
  };
  canvas.addEventListener("pointerup", release);
  canvas.addEventListener("pointercancel", () => (drag = null));
  canvas.addEventListener("contextmenu", (event) => event.preventDefault());
  canvas.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      zoom = Math.max(0.3, Math.min(12, zoom * Math.exp(-event.deltaY * (event.ctrlKey ? 0.01 : 0.0015))));
      changed();
    },
    { passive: false },
  );
  new ResizeObserver(ask).observe(canvas);

  colours();
  return {
    // A model to draw, or none.
    show(next) {
      model = next;
      colours();
      build();
      ask();
    },
    // How it is looked at; the eye is put back where it sees all of it.
    setLook(next, reset = true) {
      look = { ...structuredClone(DEFAULT_LOOK), ...structuredClone(next) };
      if (reset) {
        zoom = 1;
        pan = [0, 0];
      }
      ask();
    },
    look: () => structuredClone(look),
    zoom: () => zoom,
    setZoom(next) {
      zoom = Math.max(0.3, Math.min(12, next));
      changed();
    },
    turn(round, up) {
      look.orbit = [
        ((((look.orbit[0] + round + 180) % 360) + 360) % 360) - 180,
        Math.max(-90, Math.min(90, look.orbit[1] + up)),
      ];
      changed();
    },
    // What is picked out: the names of the things, as the solids have
    // them.
    pick(names) {
      const next = new Set(names);
      if (next.size === chosen.size && [...next].every((name) => chosen.has(name))) return;
      chosen = next;
      build();
      ask();
    },
    // The walls in a colour of the heat's scale (`#rrggbb`), or as they
    // are with none.
    warm(colour) {
      const found = /^#([0-9a-f]{6})$/i.exec(colour ?? "");
      const next = found
        ? [0, 2, 4].map((at) => parseInt(found[1].slice(at, at + 2), 16) / 255)
        : null;
      if (String(next) === String(glow)) return;
      glow = next;
      build();
      ask();
    },
    under,
    // For a test and the console: what is drawn, and how.
    state: () => ({
      solids: drawn.length,
      corners: drawn.reduce((sum, one) => sum + one.corners, 0),
      look: structuredClone(look),
      zoom,
      pan: [...pan],
      frames,
      api: typeof WebGL2RenderingContext !== "undefined" && gl instanceof WebGL2RenderingContext ? "webgl2" : "webgl",
      picked: [...chosen],
      // The colour the walls are tinted with, as it was given.
      warm: glow ? `#${glow.map((part) => Math.round(part * 255).toString(16).padStart(2, "0")).join("")}` : null,
      // The panels whose artwork is laid on.
      art: art.filter((one) => one.picture).map((one) => one.panel),
    }),
    // The colour drawn at a place of the canvas, for a test.
    colourAt(clientX, clientY) {
      draw();
      const box = canvas.getBoundingClientRect();
      const x = Math.round(((clientX - box.left) / box.width) * canvas.width);
      const y = Math.round((1 - (clientY - box.top) / box.height) * canvas.height);
      const found = new Uint8Array(4);
      gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, found);
      return [...found.slice(0, 3)];
    },
    // How smoothly it turns where it is shown: the box turned a little
    // each frame for a number of frames, and the time each took.
    measure(count = 180) {
      return new Promise((done) => {
        const times = [];
        const was = structuredClone(look);
        const step = (now) => {
          times.push(now);
          if (times.length > count) {
            look = was;
            draw();
            const gaps = times.slice(1).map((time, index) => time - times[index]);
            gaps.sort((a, b) => a - b);
            const median = gaps[gaps.length >> 1];
            done({
              frames: gaps.length,
              fps: Math.round(1000 / median),
              median_ms: Math.round(median * 10) / 10,
              worst_ms: Math.round(gaps[gaps.length - 1] * 10) / 10,
              corners: drawn.reduce((sum, one) => sum + one.corners, 0),
            });
            return;
          }
          look.orbit = [((look.orbit[0] + 2 + 180) % 360) - 180, look.orbit[1]];
          draw();
          gl.finish();
          requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      });
    },
  };
}
