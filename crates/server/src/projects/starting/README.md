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
| `projects/…/<project>/audio/` | Input clips to play through the circuit. |
| `projects/…/<project>/refs/` | Datasheets, models and schematics fetched for the project. |
| `bench.sqlite` | The parts catalogue, references and where they came from, the search index, and the measurement history. `git diff` shows it as text. |
| `.cache/` | Rendered audio and waveforms. Not versioned: it is made again when needed. |
| `.trash/` | Deleted projects, each with the time it was deleted. Not versioned. Nothing empties it but you. |
| `daudio.toml` | Marks this directory as a projects repository. |

## Versions

This is an ordinary git repository. Nothing is committed or pushed unless you ask: `daudio projects commit` and `daudio projects sync`, or git itself.
