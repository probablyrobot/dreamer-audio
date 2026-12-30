# Audio projects

Circuits designed with [dreamer-audio](https://github.com/probablyrobot/dreamer-audio): guitar pedals, amplifiers and hi-fi. This repository holds the work; the program is elsewhere, and there is no code here.

Open the workbench with `daudio up`.

## What is where

| Path | What it is |
| --- | --- |
| `projects/` | One folder per project. Folders nest, to group projects. |
| `projects/…/<project>/circuit.json` | The circuit: parts, values, nets, positions. The source of truth. |
| `projects/…/<project>/notes.md` | Notes on the project. |
| `projects/…/<project>/analysis.json` | Which analyses to run, and their settings. |
| `projects/…/<project>/targets.json` | What the circuit should measure as: gain, distortion, dissipation. `daudio measure check` holds the circuit to them. |
| `projects/…/<project>/board.json` | The board for the circuit: each part's footprint and place, the outline, the copper. It holds only what the circuit does not; `daudio board left` says what it has yet to do. |
| `projects/…/<project>/art/` | The pictures the box's artwork places, a picture an image model made and that was chosen among them. `art/candidates/` holds the pictures made that are on no panel: it ignores itself, so they are not versioned until one is chosen. |
| `projects/…/<project>/audio/` | Input clips to play through the circuit. |
| `projects/…/<project>/refs/` | Datasheets, models and schematics fetched for the project. |
| `sounds/` | The sound library every project shares: guitar, piano and other sounds to play through a circuit. Their records are in `bench.sqlite`. Large ones can be kept out of git or in Git LFS; a sound whose file is absent is fetched again with `daudio sounds get`. |
| `bench.sqlite` | The parts catalogue, references and where they came from, the search index, and the measurement history. `git diff` shows it as text, once `daudio projects init` has been run in a clone. |
| `.cache/` | Rendered audio and waveforms. Not versioned: it is made again when needed. |
| `.trash/` | Deleted projects, each with the time it was deleted. Not versioned. Nothing empties it but you. |
| `daudio.toml` | Marks this directory as a projects repository. |
| `AGENTS.md`, `CLAUDE.md`, `.claude/skills/`, `.mcp.json` | How an agent works here, and the tools it has. `daudio projects update-instructions` keeps them current and keeps what you add. |

## Versions

This is an ordinary git repository. Nothing is committed or pushed unless you ask: `daudio projects commit` and `daudio projects sync`, or git itself.

## The database on two machines

`bench.sqlite` is one binary file. If it changed on two machines between syncs, `daudio projects sync` stops and changes nothing, and git cannot merge the two. Pick one side's file (`git checkout --ours bench.sqlite` or `--theirs` during the merge or rebase), finish with git, and sync again. The search index in it is rebuilt from the project files the next time the workbench starts, so nothing of it is lost by picking a side. Syncing before you start on another machine avoids this.
