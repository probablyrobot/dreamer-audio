// What every page shares: the token, requests, and the one event stream.
// Plain ES modules, served as they are.

// `daudio up` puts the token in the fragment of the pane's address. It
// stays there, so a pane Dreamer reloads still has it.
const token = new URLSearchParams(location.hash.slice(1)).get("token") ?? "";

export class RequestError extends Error {
  constructor(status, code, message) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

// GET without a body, POST with one. Returns the parsed answer.
export async function request(path, body) {
  const response = await fetch(path, {
    method: body === undefined ? "GET" : "POST",
    headers: {
      Authorization: `Bearer ${token}`,
      ...(body === undefined ? {} : { "Content-Type": "application/json" }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const answer = await response.json().catch(() => ({}));
  if (!response.ok) {
    const error = answer.error ?? {};
    throw new RequestError(
      response.status,
      error.code ?? "failed",
      error.message ?? `the request failed (${response.status})`,
    );
  }
  return answer;
}

// POST of bytes (a file, a blob) as they are. Returns the parsed answer.
export async function send(path, bytes) {
  const response = await fetch(path, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/octet-stream" },
    body: bytes,
  });
  const answer = await response.json().catch(() => ({}));
  if (!response.ok) {
    const error = answer.error ?? {};
    throw new RequestError(
      response.status,
      error.code ?? "failed",
      error.message ?? `the request failed (${response.status})`,
    );
  }
  return answer;
}

// GET of something that is not JSON: its bytes.
export async function requestBytes(path) {
  const response = await fetch(path, { headers: { Authorization: `Bearer ${token}` } });
  if (!response.ok) {
    const answer = await response.json().catch(() => ({}));
    const error = answer.error ?? {};
    throw new RequestError(
      response.status,
      error.code ?? "failed",
      error.message ?? `the request failed (${response.status})`,
    );
  }
  return new Uint8Array(await response.arrayBuffer());
}

// Calls `handler(event)` for every event, starting with `hello`, and
// `status(connected)` when the connection comes or goes. Reconnects by
// itself; each new connection starts from `hello` again.
export function events(handler, status = () => {}) {
  let delay = 250;
  const connect = () => {
    const socket = new WebSocket(
      `ws://${location.host}/ws?token=${encodeURIComponent(token)}`,
    );
    socket.onopen = () => {
      delay = 250;
      status(true);
    };
    socket.onmessage = (message) => handler(JSON.parse(message.data));
    socket.onclose = () => {
      status(false);
      setTimeout(connect, delay);
      delay = Math.min(delay * 2, 5000);
    };
  };
  connect();
}

// Calls `handler(project)` with the selected project's name, or null, now
// and whenever it changes.
export function selectedProject(handler, status) {
  events((event) => {
    if (event.type === "hello" || event.type === "project.selected") {
      handler(event.data.project ?? null);
    }
  }, status);
}

export function hasToken() {
  return token !== "";
}
