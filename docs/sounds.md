# The sound library

Sounds to play through any project's circuit: guitar, bass, piano and others. The library is shared by every project of a projects repository. A project's own clips (`audio/`, see [analyses.md](analyses.md#rendering-sound)) are still there; the library is what does not belong to one project.

```sh
daudio sounds                                   # every sound
daudio sounds list chords --instrument guitar   # those that answer
daudio sounds show bass-di
daudio sounds add ~/takes/strat.wav --name my-strat --instrument guitar --capture di \
    --licence own --full-scale 400mV
daudio sounds fetch https://sounds.example/upright.flac --instrument piano --capture line \
    --licence CC-BY-4.0 --by "A Player"
daudio sim run --settings '{"name": "riff", "kind": "render",
    "signal": {"kind": "sound", "name": "my-strat"}}'
```

## What a sound is

A file in the projects repository's `sounds/` (WAV, uncompressed, or FLAC; one channel or more, mixed to one when played; any rate, resampled when used) and a record, a row of `bench.sqlite`:

| Field | What it is |
| --- | --- |
| `name` | What it is called: small letters, digits, `-` and `_`. A `signal` names it. |
| `instrument` | `guitar`, `bass`, `piano`, `keys`, `drums`, `voice`, `synth`, `mix` or `test`. |
| `capture` | How it was taken: `di` (straight from the instrument, before any amplifier), `line` (a line output: a keyboard, a mixer, a finished recording), `microphone`, or `made` (synthesized). |
| `full_scale` | The voltage a full-scale sample stands for. `1V` if not said, and the answer to adding says that it was taken so. |
| `source` | The source to model behind it: a `pickup` with its `resistance`, `inductance` and `capacitance` (with the cable's), a `line` output with its `resistance`, or `ideal`. If not said, a `di` sound gets a pickup of 6 kΩ, 2.5 H and 500 pF and a `line` sound an output of 100 Ω, and the answer says so. |
| `seconds`, `rate`, `channels` | Read from the file. |
| `from` | The address it was fetched from, or the name of the file it was added from. Nothing of where on this computer that file was. |
| `licence`, `by` | The licence it is kept under and whoever made it. See below. |
| `added` | The day. |
| `hash`, `size` | SHA-256 of the file, as `shasum -a 256` prints it, and how many bytes. |
| `file` | Its name in `sounds/`: the sound's name and `.wav` or `.flac`, never anything of the address or the given file's name. |
| `note` | Anything else. |

**The level and the source are why this is not just a folder of files.** A guitar plugged straight in is some hundreds of millivolts behind several kilohms and henries, and loses treble into a low input impedance; a piano from a mixer is a volt or more behind a hundred ohms and loses nothing. The same samples through the same pedal are two different results, and the record is what tells them apart. When a sound is played, the samples times `full_scale` are the source's own voltage, before its impedance, and `source` is put behind it in place of what the circuit's input port says.

A run can say other than the record: `signal.full_scale` for the level, and the analysis's `driver` (and `volume`, a guitar's own control) for the source. The record is not changed by that.

## Licences

A sound is kept only under a licence that allows keeping a copy. The licence is asked for first: without one, a file is not read and an address is not asked.

| `--licence` | What it is | Needs `--by` |
| --- | --- | --- |
| `own` | Your own recording. | no |
| `made` | Made here, by the signal generator or by the app. Given by `daudio sounds make`, not by hand. | no |
| `PD` | In the public domain. | no |
| `CC0-1.0` | Creative Commons Zero. | no |
| `CC-BY-4.0`, `CC-BY-3.0` | Attribution. | yes |
| `CC-BY-SA-4.0`, `CC-BY-SA-3.0` | Attribution, share alike. | yes |
| `CC-BY-NC-4.0`, `CC-BY-NC-3.0`, `CC-BY-NC-SA-4.0` | Attribution, not for commercial use. | yes |
| `CC-BY-ND-4.0`, `CC-BY-NC-ND-4.0` | Attribution, no derivatives. Kept and played here; what is rendered from it is a derivative and is yours to keep to yourself. | yes |
| `permission` | Whoever holds the rights allowed it; `--by` says who. | yes |

`unknown`, nothing, `all rights reserved` and anything not in the table are refused, with the reason. The licence is the one the source states: it is not guessed from where a sound was found. It is shown wherever the sound is: in the list, in `show`, and under the sound in the analysis pane.

## Adding

- **From a file:** `daudio sounds add FILE`, or drop the file on the Sounds panel of the analysis pane, which asks for what it is and its licence before adding it.
- **From an address:** `daudio sounds fetch ADDRESS`. The command itself fetches the file, in its own process: over https only (plain http only from this computer), following at most five redirects that stay within that rule, for at most three minutes and 512 MB. Nothing goes with the request but the request: no key, no cookie, nothing about you or your projects. What comes back is kept only if it reads as WAV or FLAC. The record keeps the address, the day and the hash, so it serves as the sound's reference: where it came from, when, and exactly what. An agent finds sounds with its own tools or with `daudio search` ([search.md](search.md)) and gives the file's own address, with the licence the source states.
- **Made:** `daudio sounds make NAME SIGNAL` keeps what the signal generator makes ([analyses.md](analyses.md#the-signal-generator)) as a sound for every project.
- **Recorded here:** not built. Whether a pane can take sound from an input device is still open ([issue #5](https://github.com/probablyrobot/dreamer-audio/issues/5)); record with another program and add the file.

`daudio sounds copy NAME` copies a sound into a project's `audio/` as a clip of its own, for a project that should carry it. `daudio sounds rename NAME TO` calls a sound something else: its record's name and its file's, and nothing else of it; a sound that comes with the app keeps its name. `daudio sounds remove NAME` moves the record and the file to the repository's `.trash/sounds/`; nothing is unlinked.

In the analysis pane the library is the panel under the source bar when the source is **Sound**: search and the instrument, the sound's picture and licence, **Preview** (the sound as it is, `daudio play start sound:NAME`), **Add a file…** (or a file dropped on the panel: what it is and its licence are asked first), **Keep the generator's signal…**, **Rename…**, **Copy to the project's clips** and **Remove…**. **Fetch from an address…** says the command to run: a pane asks the network for nothing, and a sound is fetched by `daudio sounds fetch` in its own process.

Adding, fetching, making, renaming and removing need the backend running, since it is the one writer of `bench.sqlite`. Listing, showing, copying and `get` do not.

## The starter set

Twelve sounds come with the app. **They are synthesized, not recorded**: `crates/server/src/starter.rs` makes each from plucked and struck strings, tines and noise it works out, the same every time, and no recording is in the repository. They are there so that a circuit can be heard on the first day and so that the same sound is on every computer; they do not sound like a real instrument in a room, and they are not a substitute for your own guitar. Their licence is `made`, and they are in no file: `file` is empty, and they cannot be removed.

| Name | What | Source modelled | Peak |
| --- | --- | --- | --- |
| `guitar-single-chords` | Chords strummed, single coil | pickup 6 kΩ, 2.5 H, 500 pF | 200 mV |
| `guitar-single-notes` | Single notes, single coil | the same | 150 mV |
| `guitar-single-mutes` | Palm-muted eighths on the low strings, single coil | the same | 200 mV |
| `guitar-humbucker-chords` | Chords strummed, humbucker: darker and hotter | pickup 8 kΩ, 4.5 H, 500 pF | 450 mV |
| `guitar-humbucker-notes` | Single notes, humbucker | the same | 350 mV |
| `bass-di` | A bass line | pickup 10 kΩ, 3.5 H, 700 pF | 300 mV |
| `piano` | Struck strings: chords with a line over them | line, 100 Ω | 500 mV |
| `electric-piano` | Chords on tines | line, 100 Ω | 500 mV |
| `drums` | A bass drum, a snare and a cymbal's tick | line, 100 Ω | 700 mV |
| `mix` | A few bars of music, for a hi-fi amplifier | line, 100 Ω | 500 mV |
| `test-tone` | 1 kHz sine | none | 100 mV |
| `test-pink` | Pink noise | none | 100 mV rms |

Each sound's `note` (`daudio sounds show NAME`) says its own level. Real recordings are yours to add: the app ships none, because none has been found yet whose licence allows it and whose source was checked.

## Large files, and files that are not there

Sounds are ordinary files in `sounds/`, and the repository is under git, which keeps every version of every file for ever. Three ways to live with that:

- **Leave them in git.** Fine for a few short sounds. `.gitattributes` already marks audio as binary.
- **Git LFS.** `git lfs install`, then `git lfs track "sounds/*.wav" "sounds/*.flac"` and commit `.gitattributes`. The files then live in LFS and the repository holds pointers. dreamer-audio does not set this up and does not run `git lfs`; a pointer that has not been fetched (`git lfs pull`) reads as a missing file here, which is handled as below.
- **Keep them out of git.** Add `/sounds/` to the repository's `.gitignore`. The records are still versioned, being rows of `bench.sqlite`; the files are on whichever computer has them.

**The library works with files absent.** A record whose file is not there stays in the list, marked `its file is not here`, and playing it says how to get it. `daudio sounds get NAME` fetches it again from the address in its record, or takes it from `--file`, and keeps it only if its SHA-256 is the record's: a file that changed at its address is refused and nothing is written.

## Where the code is

| What | Where |
| --- | --- |
| The record, the licences, a search's question | `crates/core/src/sound.rs` |
| Reading, adding, removing, restoring; the one writer of `sounds/` | `crates/server/src/sounds.rs` |
| The rows | `crates/server/src/db/sounds.rs`, migration `0005-sounds.sql` |
| The starter set | `crates/server/src/starter.rs` |
| The one download | `crates/server/src/fetch.rs` |
| Playing one through a circuit | `Signal::Sound` in `crates/core/src/analysis.rs`, read in `crates/server/src/sim/analyses.rs` and `analyses/render.rs` |
| The command and the tools | `crates/cli/src/sounds.rs`, `crates/cli/src/mcp.rs` (`sounds_list`, `sounds_show`, `sounds_add`, `sounds_fetch`, `sounds_get`, `sounds_make`, `sounds_rename`, `sounds_copy`, `sounds_remove`) |
| The panel | `web/sounds.js` |
