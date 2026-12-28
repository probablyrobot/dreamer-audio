import { app, ui, dreamer } from "dreamer";

// The way into the workbench. This pane works nothing out about a
// circuit: it runs `daudio`, the workbench's own command, and shows what
// it says. Three questions (is it installed, is its backend running,
// which projects are there) and one action (open the workbench), each a
// run of that command beside this pane. It asks again only when asked
// to, because each question opens a pane for a moment.
//
// It holds no address and no token: `daudio status` prints neither with
// its token, and `daudio up` gives the pages to Dreamer itself.

// What load() returns. fixtures/load.json holds the same shape.
interface Data {
  // Whether `daudio` ran at all; undefined before anything was asked.
  found?: boolean;
  // `daudio --version`, as printed.
  version?: string;
  // Whether `daudio status` said the backend is running.
  running?: boolean;
  // `daudio status`, as printed.
  status: string[];
  // Whether `daudio projects list` had a list to give.
  listed?: boolean;
  // `daudio projects list`, as printed: the selected project has `*`.
  projects: string[];
  // Why nothing could be asked.
  error?: string;
}

interface State {
  // What the last press came to.
  said: string;
  busy: boolean;
}

interface Ran {
  // The program started.
  started: boolean;
  // It ended with status 0.
  ok: boolean;
  lines: string[];
}

const PROGRAM = "daudio";
const REPOSITORY = "https://github.com/probablyrobot/dreamer-audio";
const KEYS = "o open workbench · r ask again · q quit";
// Without `daudio` there is nothing to open.
const ASKING = "r ask again · q quit";

// How to get `daudio`, for a machine without it.
const INSTALL = [
  `\`${PROGRAM}\` was not found on the \`PATH\` Dreamer runs programs with.`,
  "",
  "It is built from the workbench's repository with Rust:",
  "",
  "```sh",
  `git clone ${REPOSITORY}`,
  "cd dreamer-audio",
  "tools/build-web.sh",
  "cargo install --locked --path crates/cli",
  "daudio doctor",
  "```",
  "",
  "`tools/build-web.sh` builds the analysis code for the pages and says what it needs. `daudio doctor` then says what else is missing on this machine (ngspice, a harness, a projects repository), each with the command that fixes it.",
  "",
  "If `daudio` is installed and still not found, its directory (usually `~/.cargo/bin`) is not on the `PATH` of Dreamer's daemon: add it in your shell's profile, run `dream restart`, and press `r` here.",
].join("\n");

// This pane, which a run is split from. The app's grant covers it and
// the panes it makes, and no other.
async function here(): Promise<number> {
  const grant = await dreamer.grants.current({});
  const pane = grant.panes[0];
  if (pane === undefined) throw new Error("Dreamer did not say which pane this is");
  return pane;
}

// One run of the program, waited for, with what it printed.
async function run(pane: number, args: string[], wait: number): Promise<Ran> {
  const result = await dreamer.terminal.run({
    argv: [PROGRAM, ...args],
    split: pane,
    timeout_ms: wait,
    lines: 400,
  });
  const job = result.job;
  const lines = result.output.map((line) => line.trimEnd()).filter((line) => line !== "");
  // A program that is not there is a job that never ran: the shell's
  // status for it is 127, and tmux says so in the pane.
  const missing = !job || job.exit_code === 127 || job.state === "lost";
  return { started: !missing, ok: !!job && job.state === "succeeded", lines };
}

// Open the workbench: `daudio up`, which starts the backend if it is not
// running and opens the window, or selects it when it is open. What it
// says last is what the status line says.
async function opened(ctx: Dreamer.Ctx<State, Data>): Promise<Partial<State>> {
  if (ctx.state.busy) return {};
  ctx.set({ busy: true, said: "Opening the workbench…" });
  try {
    const ran = await run(await here(), ["up"], 120000);
    ctx.reload();
    const words = ran.lines[ran.lines.length - 1] ?? "";
    if (!ran.started) return { busy: false, said: "Not opened: daudio was not found" };
    return {
      busy: false,
      said: ran.ok ? words || "The workbench is open" : `daudio up failed: ${words || "it said nothing"}`,
    };
  } catch (e) {
    return { busy: false, said: `Not opened: ${e instanceof Error ? e.message : String(e)}` };
  }
}

// A line of `daudio status` is longer than a narrow pane and a text is
// not wrapped, so it is broken where its parts begin: its words are not
// changed.
function folded(line: string): string {
  return line.replace(" for /", "\nfor /").replace(" (process ", "\n(process ").replace(" but port ", "\nbut port ");
}

// The last answers that were read, kept while a later asking fails.
let last: Data = { status: [], projects: [] };

app({
  state: { said: "", busy: false } as State,
  async load(): Promise<Data> {
    try {
      const pane = await here();
      const version = await run(pane, ["--version"], 20000);
      if (!version.started) {
        last = { found: false, status: [], projects: [] };
        return last;
      }
      const status = await run(pane, ["status"], 20000);
      const projects = await run(pane, ["projects", "list"], 20000);
      last = {
        found: true,
        version: version.lines[0] ?? "",
        running: status.ok,
        status: status.lines,
        listed: projects.ok,
        projects: projects.lines,
      };
      return last;
    } catch (e) {
      return { ...last, error: e instanceof Error ? e.message : String(e) };
    }
  },
  view(s: State, data: Data, ctx) {
    const open = () => opened(ctx);

    // One word for each state, with a tone to support it.
    const state: Dreamer.StatusItem[] =
      data.found === undefined
        ? [{ text: data.error ? "not asked" : "asking daudio", tone: data.error ? "warning" : "neutral" }]
        : !data.found
          ? [{ text: "daudio not installed", tone: "warning" }]
          : [
              { text: data.version || "daudio" },
              data.running
                ? { text: "backend running", tone: "success" }
                : { text: "backend not running", tone: "neutral" },
            ];
    if (data.error) state.push({ text: data.error, tone: "warning" });

    const children: Dreamer.Child[] = [ui.status({ key: "state", items: state })];
    if (data.found === undefined) {
      children.push(
        ui.text({
          key: "empty",
          text: data.error
            ? "Nothing has been asked of daudio yet. Check that Dreamer's daemon is running (dream status), then press r."
            : "Asking daudio for its version, its backend and its projects…",
        }),
      );
    } else if (!data.found) {
      children.push(ui.markdown({ key: "install", title: "Install", text: INSTALL }));
    } else {
      children.push(
        ui.text({
          key: "backend",
          title: "Backend",
          text: data.status.length > 0 ? data.status.map(folded).join("\n") : "daudio status said nothing.",
        }),
        ui.log({
          key: "projects",
          title: data.listed ? "Projects (* is selected)" : "Projects",
          lines: data.projects.length > 0 ? data.projects : ["No projects yet. Make one with: daudio projects new NAME"],
        }),
        ui.button({ key: "open", label: s.busy ? "Opening…" : "Open Workbench", onPress: open }),
      );
    }
    return ui.screen(ui.column({ key: "main", children }), {
      status: [s.said, data.found ? KEYS : ASKING].filter((part) => part !== "").join(" · "),
    });
  },
  async onKey(key, ctx) {
    if (key === "r") {
      ctx.reload();
      return { said: "Asked again" };
    }
    if (key === "o" && ctx.data.found) return opened(ctx);
    return {};
  },
});
