# AGENTS.md

Instructions for any coding agent working in this repository.

## What this is

dreamer-audio is an analog electronics workbench that runs inside Dreamer: design a guitar pedal, a guitar amp or a hi-fi amplifier with an agent, simulate it with ngspice, look at what it does, and listen to it. The program is `daudio`; the Dreamer workspace is `audio`.

| Path | What it is |
| --- | --- |
| `crates/core` (`daudio-core`) | Types shared by everything. No I/O. |
| `crates/server` (`daudio-server`) | The backend every pane and the agent talk to. |
| `crates/cli` (`daudio-cli`) | The `daudio` program. |
| `crates/dsp` (`daudio-dsp`) | Analysis. Builds natively and for `wasm32-unknown-unknown`. |
| `crates/dsp-wasm` (`daudio-dsp-wasm`) | What the pages call of `daudio-dsp`. `tools/build-web.sh` builds it into `web/pkg/`. |
| `web/` | The pages: `projects`, `bom`, `circuit`, `analysis`, and what they share in `web/lib/`. Plain ES modules the backend serves as they are: no bundler, no build step, nothing fetched from the network. |

## Where the plan lives

- **Work items:** GitHub issues, grouped by milestones M0 to M6. Titles start with the ticket ID, for example `[M0-01]`. Work in milestone order and respect each issue's "Depends on" line.
- **Design:** issue #1. When a decision changes, change it there first.
- Where an issue says to ask the owner, ask; do not guess.

## Rules

- **Two repositories.** This one is the app. The user's circuits live in a separate projects repository (default `~/Devel/dreamer-audio-projects`). The app never writes into its own repository at run time, and the projects repository holds no code.
- **One set of operations.** A change to the projects tree is a `ProjectOp` (`crates/core/src/project.rs`), applied by `Store::apply`. The pages, the command line and the agent all send that; do not add a second way to do the same thing.
- **A change to a circuit is a `CircuitOp`** (`crates/core/src/circuit/op.rs`), applied all-or-none by `Circuit::changed_by` and written by `circuits::edit` (`crates/server/src/circuits.rs`), which replaces the file in one step. Nothing else writes a `circuit.json`. A new kind of change is a new operation with its `daudio circuit` command and its line in `crates/server/src/projects/starting/AGENTS.md`; an operation refuses only what cannot be carried out, and leaves what is merely unfinished to `Circuit::problems`.
- **The backend never commits or pushes.** Commits and syncs happen only when the user runs `daudio projects commit` or `sync` (`crates/server/src/projects/versions.rs`). Messages it writes carry no attribution. Sync never merges or forces.
- **One writer for `bench.sqlite`: the backend** (`crates/server/src/db/`). Everything else opens it read-only. It is versioned, so it must stay quiet: no timestamps of reads, no counters, nothing written when nothing changed, and rows a dump can order. A schema change is a new numbered file in `crates/server/src/db/migrations/`; a shipped one is never edited.
- **The circuit file is `docs/circuit-file.md`.** Its types, the one way it is written and its checks are `crates/core/src/circuit/`. A change to the format changes the code, `schema/circuit.schema.json`, the document and the fixtures together; a new check gets a file in `fixtures/circuits/broken/` with its message beside it.
- **Symbols are data** in `crates/core/src/symbol.rs` (`docs/symbols.md`): one grid, pins on grid points, one stroke weight. Pages draw from `/api/symbols`; no page has a drawing of its own. After changing one, look at `/symbols`.
- **A circuit is drawn in one place:** `crates/core/src/scene.rs` turns a circuit into keyed pieces of SVG. The canvas shows those pieces and replaces only the ones whose text changed; it draws nothing of its own. The pictures in `fixtures/circuits/pictures/` are what it gives for the fixtures; after a change to the drawing, store them again with `DAUDIO_UPDATE_PICTURES=1 cargo test -p daudio-core --test circuits` and look at them before committing.
- **What a run found is drawn in the same place.** `scene::overlay` makes the pieces that lie over the canvas from an operating point (`crates/core/src/results.rs`, which also decides what deserves a warning) and the drawing's own geometry; the page shows them and draws none. The backend keeps the last report and the last operating point of each project in memory only, and calls one stale when the circuit's netlist is no longer the one that was measured. A picture file shows no results.
- **A picture file is the same drawing.** `scene::picture` puts the scene's pieces, unchanged, on a sheet with its colours written out; `crates/server/src/render.rs` turns that into PNG and PDF. No picture is drawn any other way, and a page test holds the backend's picture to the canvas's pieces. Fonts come from the computer; none is added to the repository or the program.
- **A netlist is made in one place:** `crates/core/src/netlist.rs`, from a circuit and a model library, with no I/O. The same circuit gives the same bytes: no dates, no paths, no order that depends on a hash map, numbers to nine digits. `fixtures/circuits/netlists/` holds what it gives for the fixtures; after a change, store them again with `DAUDIO_UPDATE_NETLISTS=1 cargo test -p daudio-core --test circuits` and read the difference. Tests that run ngspice are skipped with a note where there is none, except under `DAUDIO_SIM_TESTS=required`; they give ngspice a home of its own.
- **A model's text is only a device's description.** It goes into the deck as it is and ngspice does what a deck says, so `Library::parse` refuses a model that holds a `.control`, an `.include`, a `.lib`, any dot command but `.model`, `.subckt`, `.ends`, `.param` and `.func`, a quoted text, or a name that is more than a name (`line_problem`, `name_problem` in `crates/core/src/models.rs`), and `Database::models_read` takes a row for a model only if it reads back as exactly that. Nothing puts text from outside into a deck without passing them; a new way in gets a test of each refused form.
- **Models are in one library.** The ones that come with the app are `crates/core/models/generic.lib`, each with a `*>` line saying what it is for and like; they are written for this repository, and no vendor's model is ever added to it, as a fixture either (`fixtures/models/` is ours, in their forms). Imported ones are rows of `bench.sqlite`, written only by the backend through `crates/server/src/models.rs`, which runs each in its kind's test circuit first. Whatever makes a netlist is given `models::library` or `library_of`, not `Library::generic()`. A new shipped model must pass `cargo test -p daudio-server --test models` with ngspice; a new kind of component that has a model gets its pins in `models::pins_of`, its test circuit and its row in `docs/models.md`.
- **Parts are rows, and the seed is given once.** The catalogue (`docs/parts.md`) is three tables of `bench.sqlite`, written only by the backend through `crates/server/src/parts.rs`; a record's checks and a search's question are `crates/core/src/parts.rs`. The parts that come with the app are `crates/core/parts/seed.json`, copied when a database gets the tables and never again: a change to the seed reaches no existing database, and nothing may write it into one later. A record holds only what its source gives; a parameter with a meaning gets its line in `PARAMS` and in `docs/parts.md`. Adding a part must stay a few lines of the dump, one for each thing said.
- **A bill of materials is derived, never kept.** `bom::derive` (`crates/core/src/bom.rs`, `docs/bom.md`) makes it from the circuit, the catalogue and the run at rest each time; nothing stores its lines. A project keeps only what cannot be derived (notes, what is not fitted, prices, extra lines), changed by a `BomOp` and written only by `crates/server/src/bom.rs`, which writes nothing when nothing changed. What a part must withstand comes from the run and its rating from the part's record: a rating no record states is not guessed, and a new need or mark gets its row in `docs/bom.md` and a test. Money is whole ten-thousandths, never floating point, and no price is looked up. The pane shows that list and formats no number of its own; what it exports is `Bom::csv` and `Bom::table`, the same the command gives. Panes tell each other what is picked through `/api/circuit/highlight`, and a pane does not act on its own pick coming back.
- **The workbench fetches nothing.** The backend does not crawl and no page asks the network for anything: the agent fetches with its own tools and records through `daudio ref add` (`docs/references.md`). Only `crates/server/src/refs.rs` writes a `refs.json` or a file of a `refs/`; a file's name there is the reference's id and a plain extension, never anything of the address or the given name. A reference read back, from the database or a project's file, is taken only if it passes `Reference::problems`: its address becomes a link and its file name a path. `fixtures/refs/` is ours: no maker's datasheet is added to the repository.
- **What the workbench reports is held to known answers** in `crates/server/tests/known_answers.rs`: each answer is worked out in the test from the circuit's values, and each tolerance is written with its reason. A tolerance is widened only with the reason for the difference found and written down; a fixture that differs from the published circuit is corrected, not allowed for. CI's `sim` job runs these and every other test that makes a simulation against the pinned ngspice, built by `tools/build-ngspice.sh`; changing `PINNED` changes that script's version and hash with it.
- **Only `crates/server/src/sim/runner.rs` runs ngspice**, one process for each run, in a directory of its own that is also its home, with the environment cleared. A test that needs ngspice asks `DAUDIO_SIM_TESTS` as the netlist tests do; a test of the runner's own behaviour gives it a stand-in script (`crates/server/tests/sim.rs`) and needs none. What ngspice prints is turned into sentences about the circuit's parts in `sim/ngspice.rs`; a new complaint gets its line there and in that file's test.
- **An analysis is made in one place:** `crates/server/src/sim/analyses.rs` turns a circuit and its settings (`crates/core/src/analysis.rs`, `docs/analyses.md`) into runs and a report; the command, the tool and the backend's route all call it. Every number it reports about a signal comes from `crates/dsp`. A new kind or setting changes the types, the analysis, `docs/analyses.md`, the help text in `crates/cli/src/sim.rs` and a test on a reference circuit together. Only `sim::analyses::write_settings` writes an `analysis.json`.
- **The agent's tools are the commands.** `crates/cli/src/mcp.rs` (`daudio mcp`) calls the same functions as the `daudio` command of the same name; a tool never does what no command does. A new capability gets its command, its tool, and its lines in `crates/server/src/projects/starting/AGENTS.md` and `SKILL.md` together. Those two files describe only what exists: no tool or command that is not built yet.
- **Tests never start a harness.** `crates/cli/tests/mcp.rs` speaks the protocol to `daudio mcp` itself. Never run `claude` from a test, and never with `ANTHROPIC_API_KEY` set.
- **Layout works on the drawing's geometry.** `crates/core/src/layout/` (the linter, `place`, the router, `tidy`) reads the boxes and pins `Scene::with_geometry` gives, so what is checked is what is drawn; it has no geometry of its own. `overdrive`, `tube-amp` and `power-amp` in `fixtures/circuits/` are exactly what `tidy` gives, and a test holds them to that: after changing the layout or a symbol, store them and their pictures again (`DAUDIO_UPDATE_PICTURES=1 cargo test -p daudio-core --test circuits`) and look at the pictures. All four fixtures must lint clean.
- **Nothing in a projects repository is unlinked.** Deleting moves to its `.trash/`.
- **Tests never touch the user's projects repository or their Dreamer.** A test that needs a projects repository makes one in a temporary directory; a test that starts the backend gives it private runtime and state directories. No test runs `dream` against the user's session, opens a window, or reads or writes `dreamer.yaml`.
- **The look is one set of tokens.** The colours, the two faces and the lamp are the custom properties at the head of `web/style.css`; a page takes its colours from them and writes none of its own, and `scene::DARK` holds the same colours for a picture file, which a test holds to the stylesheet. A colour says something (a supply net, the ground, a probe and its trace, a state) or is not used, and a state always has its word beside its lamp. A figure, a reference, a value, a net name and a status line are in `--mono`; prose and titles in `--sans`. Nothing moves unless asked to or while a run is going, and not at all under reduced motion.
- **A page works nothing out about a signal itself.** A number a page reads out comes from the report or from `daudio-dsp` through `crates/dsp-wasm`, which only passes things across and has no measure of its own; `web/lib/plot.js` draws and knows nothing of what it draws. `web/pkg/` is built, never committed: after a change to either crate run `tools/build-web.sh`, and the page test refuses a build older than the crates. The analysis pane's test holds each readout to what the crate gives natively for the same report.
- `daudio-core` does no I/O. `daudio-dsp` has no threads, files, clocks or dependencies, so it keeps building for WebAssembly, and its tests pass there: `cargo test -p daudio-dsp --target wasm32-unknown-unknown` runs them in Node (`crates/dsp/wasm-test.mjs`). A new measure goes in that crate (`docs/dsp.md`) with a test on a signal made to hold a known amount of what it measures.
- The backend listens on loopback only. Every request is checked for host and origin, and everything except the pages needs the token (`crates/server/src/guard.rs`). A new route goes behind the same guards.
- Only `crates/server/src/git.rs` runs git, and only on a projects repository. A test passes `Git::with_env` (or sets `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_NOSYSTEM=1` for a `daudio` it starts), so the user's git configuration is never read.
- A test that runs `daudio` gives it its own `HOME` and `DAUDIO_CONFIG_DIR`.
- Only `crates/cli/src/dream.rs` runs Dreamer's `dream`. Tests put a stand-in script in `DAUDIO_DREAM` (`crates/cli/tests/up.rs`) and never run the real one.
- **Page tests** (`crates/server/tests/pages.rs`) drive a headless Chrome with its own temporary profile through `crates/server/tests/common/browser.rs`; no window opens. Without a Chrome or Chromium they are skipped with a note, except under `DAUDIO_PAGE_TESTS=required`, which CI sets. `DAUDIO_PAGE_SHOTS=DIR` saves pictures of what a test saw.
- A test that starts the backend passes its own `runtime_dir` and `projects` in `Config`; see `crates/server/tests/serve.rs`.
- `unsafe` is forbidden workspace-wide. Lifting it for one crate needs a reason written in that crate.
- The Rust toolchain is pinned in `rust-toolchain.toml`. Builds use `--locked`; commit `Cargo.lock` with any dependency change.

## Verification

Before every push, the same commands the pull request's Linux job runs (`.github/workflows/ci.yml`):

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked --workspace
cargo build --locked -p daudio-dsp --target wasm32-unknown-unknown
cargo test --locked -p daudio-dsp --target wasm32-unknown-unknown
cargo test --locked --workspace
```

With ngspice installed, also `DAUDIO_SIM_TESTS=required cargo test --locked --workspace`: without it the tests that make a simulation are skipped, and CI's `sim` job is the first to run them.

A compile or a test run is not proof that a pane rendered or that audio played. Say which of those you actually saw.

## Git and pull requests

- Never commit to `main`. Confirm the branch with `git branch --show-current` before each commit.
- One branch and one pull request per issue. Name the branch after the ticket, for example `m0-01-workspace-scaffold`, and reference the issue in the pull request.
- Before pushing to an existing branch, check whether its pull request is already merged. If it is, branch from the latest `main` and open a new one.
- Write commit messages and pull request descriptions as a human author would. No AI attribution, co-author trailers, or "generated with" footers.
