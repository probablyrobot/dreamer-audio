# References

A reference says where something came from: a part's ratings, a model, a circuit. It is an address on the web with

| Field | What it is |
| --- | --- |
| `id` | Ten hexadecimal digits made from the address: the same address is the same reference. |
| `what` | `datasheet`, `model`, `schematic` or `article`. |
| `address` | Where it was fetched from: `http://` or `https://`. A file that came from this computer and has no address is `file:NAME`, which is never a link and only ever a project's: a netlist that was brought in ([import](import.md)). |
| `title` | What the page or the file calls itself. |
| `fetched` | The day it was fetched. |
| `hash` | SHA-256 of what was fetched, as `shasum -a 256` prints it. Empty if no file was given. |
| `size` | How many bytes that was. |
| `kept` | Where what was fetched is: `database`, `file` or `nowhere`. |
| `file` | Its name in `refs/`, when it is kept in a file. |
| `taken` | What was taken from it: "ratings and pinout", "the model's text". |
| `part` | The part it is about; a project's own has none. |

**The backend and the pages fetch nothing.** The backend does not crawl and no page asks the network for anything. The agent fetches a page or a file with its own tools, or finds and reads it with `daudio search` where a search provider has a key (`docs/search.md`), reads it, and records it with `daudio ref add` (or `ref_add`), giving the file it fetched so that its hash is kept. A link in a pane is only a link: it goes where the user sends it.

## Whose a reference is

- **A part's**, with `--part`: it belongs to the catalogue (`docs/parts.md`) and is found from every project whose circuit uses the part. It is a row of `bench.sqlite`, so recording and removing one needs the backend. A datasheet recorded for a part that has no datasheet's address gives the part that address. One address can be recorded for several parts (a sheet for a family); each is its own row.
- **A project's own**, without: the schematic or the article a circuit was drawn from. It is kept in the project's folder, in `refs.json`, so it goes where the project goes when it is renamed, moved or copied, and needs no backend.

## What is kept of what was fetched

| What was given | Where it goes |
| --- | --- |
| no file | nothing: only the address |
| for a part, text of at most 64 KiB (a model, a page of ratings) | the row itself, in the database |
| anything else of at most 16 MiB (a PDF) | a file: `refs/ID.EXT` at the root of the projects repository for a part's, `refs/ID.EXT` in the project's folder for a project's own |
| more than 16 MiB | nothing but its address, its size and its hash |

The file's name is the reference's id and what the given file's name ended in, if that is plain (`pdf`, `lib`, `txt`); nothing of the given name or the address is in a path.

The same address recorded again takes the place of the first. If both were hashed and the hashes differ, the answer says so: what is at the address is not what was fetched before, and what was taken from it then may no longer be what it says.

## Commands

```sh
# A part's datasheet, fetched to a file by whoever read it:
daudio ref add https://www.ti.com/lit/ds/symlink/tl072.pdf --what datasheet --part TL072 \
    --title "TL07xx Low-Noise FET-Input Operational Amplifiers" \
    --taken "supply range, slew rate, pinout" --file ~/Downloads/tl072.pdf

# Where a project's circuit came from:
daudio ref add https://www.example.org/boosters --what article --project pedals/booster \
    --title "One-transistor boosters" --taken "the circuit"

daudio ref list                    # the selected project's own, and those of the parts its circuit uses
daudio ref list --part TL072
daudio ref show 3f9a01c2d7         # the record, with its text or where its file is
daudio ref remove 3f9a01c2d7       # to .trash/refs, with its file if nothing else keeps it
```

`list` for a project names, after each part's reference, the components that use the part: `... of 2N5088, fetched 2027-01-02 (Q1)`. A component finds its part by the id in its `part` field, whatever its case; a `part` that is not an id of the catalogue finds nothing.

The tools `ref_add`, `ref_list`, `ref_show` and `ref_remove` call the same functions. A tool's `file` is a whole path or one from the projects repository.

## In the panes

The canvas asks `/api/refs` for the project and shows, for a selected component whose part the catalogue has, a link to its datasheet (the part's `datasheet`, or else its first datasheet among the references) and to whatever else is recorded for the part. It asks again on `parts.changed` and `refs.changed`. In Dreamer a link opens in the same pane; the pane's back key returns to the circuit.

## Read back with care

A database or a `refs.json` may be someone else's writing in a repository that was synced, and a reference's `file` is joined to a path and its `address` becomes a link. So a record is taken only if it passes the checks a new one does (`Reference::problems` in `crates/core/src/reference.rs`): an address that is the web's, a file name that is only a name. A row that does not is left out and said; a `refs.json` with one is refused whole.

## In the code

| | |
| --- | --- |
| `crates/core/src/reference.rs` | the record, its checks, the form of `refs.json`. No I/O. |
| `crates/server/src/refs.rs` | recording, finding, removing; the one writer of `refs.json` and of both `refs/`. |
| `crates/server/src/db/refs.rs`, `migrations/0004-references.sql` | the rows. |
| `crates/cli/src/refs.rs` | `daudio ref` and what the tools call. |
| `fixtures/refs/` | stand-ins for fetched files, written for this repository. |
