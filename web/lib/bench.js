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

// How long an answer is waited for, in milliseconds, and how long a
// run's: a wait has an end, and says so.
const ANSWER = 20_000;
const RUN = 600_000;

// A refusal in words for whoever pressed a button: the backend writes
// its refusals for someone typing JSON, with the fields' names in
// backticks and an example of the JSON beside them.
export function words(message) {
  return String(message ?? "")
    .replace(/\s*\(\[\{[^)]*\)/g, "")
    .replace(/`(?:signal|settings|driver|load)\.([a-z_.]+)`/g, "`$1`")
    .replace(/`([a-z]+)_([a-z]+)`/g, "$1 $2")
    .replace(/`/g, "");
}

// Fetches, with the token, and gives the response if it is a good one.
// What goes wrong is a `RequestError` whose message a person can act
// on: a refusal in the backend's words made plain, no answer in time,
// or no backend there.
async function ask(path, init, limit) {
  const stop = new AbortController();
  const clock = setTimeout(() => stop.abort(), limit);
  let response;
  try {
    response = await fetch(path, {
      ...init,
      headers: { Authorization: `Bearer ${token}`, ...init.headers },
      signal: stop.signal,
    });
  } catch {
    throw stop.signal.aborted
      ? new RequestError(0, "timeout", `The backend did not answer within ${Math.round(limit / 1000)} s. Try again.`)
      : new RequestError(0, "unreachable", "The backend is not answering; it may be restarting. Try again in a moment.");
  } finally {
    clearTimeout(clock);
  }
  if (!response.ok) {
    const answer = await response.json().catch(() => ({}));
    const error = answer.error ?? {};
    throw new RequestError(
      response.status,
      error.code ?? "failed",
      response.status === 401
        ? "The backend does not know this pane any more: it was started again. Run `daudio up` to open the panes anew."
        : words(error.message ?? `The request failed (${response.status}).`),
    );
  }
  return response;
}

// GET without a body, POST with one. Returns the parsed answer.
export async function request(path, body, { limit = ANSWER } = {}) {
  const response = await ask(
    path,
    body === undefined
      ? { method: "GET" }
      : { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) },
    limit,
  );
  return response.json().catch(() => ({}));
}

// POST of bytes (a file, a blob) as they are. Returns the parsed answer.
export async function send(path, bytes) {
  const response = await ask(
    path,
    { method: "POST", headers: { "Content-Type": "application/octet-stream" }, body: bytes },
    RUN,
  );
  return response.json().catch(() => ({}));
}

// GET of something that is not JSON: its bytes.
export async function requestBytes(path) {
  const response = await ask(path, { method: "GET" }, ANSWER);
  return new Uint8Array(await response.arrayBuffer());
}

// What a panel cannot start without is asked for until it is given: a
// backend that is slow to come up, or fails once, leaves no panel out.
export async function patiently(ask) {
  for (;;) {
    try {
      return await ask();
    } catch {
      await new Promise((done) => setTimeout(done, 1500));
    }
  }
}

// What a pane shows is asked for again by itself, a little later, when
// the asking failed because the backend did not answer or failed: a
// pane is not left empty until something else changes. A refusal is an
// answer, and stands. `still()` says whether what was asked is still
// what is wanted.
export function again(error, still, load) {
  if (error instanceof RequestError && error.status >= 400 && error.status < 500) return;
  setTimeout(() => {
    if (still()) load();
  }, 1500);
}

// Runs go out one at a time from a page. The backend makes them one
// after another anyway, and a request that waits there holds one of the
// few connections a browser gives a page: half a dozen runs asked for
// in a row, and nothing else the page asks is answered until they end.
// So the ones that wait, wait here.
let last = Promise.resolve();
const waiting = new Set();

// Asks for a run and waits for it. One that is not back in ten minutes
// is stopped, and said to have been.
export function run(body) {
  const mine = { stopped: false };
  waiting.add(mine);
  const made = last.then(async () => {
    if (mine.stopped) throw new RequestError(0, "cancelled", "The run was cancelled before it began.");
    try {
      return await request("/api/sim/run", body, { limit: RUN });
    } catch (error) {
      if (error.code === "timeout") {
        request("/api/sim/cancel", { project: body.project }).catch(() => {});
        throw new RequestError(0, "timeout", "The run took more than ten minutes and was stopped. Make it shorter and run it again.");
      }
      throw error;
    }
  });
  last = made.then(
    () => waiting.delete(mine),
    () => waiting.delete(mine),
  );
  return made;
}

// Stops what is running of a project, and what waits here to be run.
// It asks, and waits for nothing.
export function cancel(project) {
  for (const one of waiting) one.stopped = true;
  return request("/api/sim/cancel", { project }).catch(() => {});
}

// Calls `handler(event)` for every event, starting with `hello`, and
// `status(connected)` when the connection comes or goes. Reconnects by
// itself; each new connection starts from `hello` again.
export function events(handler, status = () => {}) {
  let delay = 250;
  const connect = () => {
    // The token goes as a subprotocol, the one header a browser lets a
    // WebSocket set: an address is written into logs, so it has none.
    const socket = new WebSocket(`ws://${location.host}/ws`, ["daudio", `token.${token}`]);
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
