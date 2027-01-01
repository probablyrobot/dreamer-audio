# Searching the web

`daudio search` looks on the web for a part, a datasheet, a device model or a schematic, through a search provider: [Parallel](https://parallel.ai) or [Exa](https://exa.ai). It is there only when one of them has a key in the environment. Without a key nothing changes: the agent searches with the tools of its own harness, as before.

```sh
export PARALLEL_API_KEY=...        # or EXA_API_KEY, or both
daudio doctor                      # says which providers can be asked
daudio search "2N5088 datasheet" --what datasheet
daudio search 12AX7 --what model --provider exa --limit 5 --json
daudio search "fuzz face schematic" --what schematic --provider both
daudio search --read https://www.example.com/page --to page.txt
```

## Setting it up

Put a key in `PARALLEL_API_KEY` or `EXA_API_KEY`, in the environment `daudio` is started from. For the agent's tools that is the environment of the harness, which starts `daudio mcp`: export the key in the shell that runs `daudio up`.

- With both keys Parallel is asked, unless `--provider exa` or `--provider both` says otherwise. `both` asks each at once and gives one list, a page once, saying who found it; if one of the two fails the other's results are given with a note.
- With one key, that provider is asked.
- With none, the command says which variables to set and exits with 1, and the tools `web_search` and `web_read` are not offered at all.
- `daudio doctor` says which providers have a key. It reads only whether the variable is set.

## What is asked for

`--what` shapes the question and the order of the answers. The provider's own order is kept except where a result suits what is looked for:

| `--what` | Added to the query | Moved up | Moved down |
| --- | --- | --- | --- |
| `any` | nothing | | |
| `part` | "electronic component specifications manufacturer" | a maker's site | |
| `datasheet` | "datasheet pdf" | a maker's site; a PDF | a collection of scanned datasheets |
| `model` | "SPICE model .model .subckt" | a file ending `.lib`, `.mod`, `.sub`, `.cir`, `.subckt`, `.spi`, `.model`; a page whose title or extract has `.model` or `.subckt`; a maker's site | |
| `schematic` | "schematic circuit diagram" | a page whose title or extract mentions a schematic | |

The makers' sites and the collections are two short lists in `crates/core/src/websearch.rs`. Each result says what moved it (`a maker's site`, `PDF`), so the order can be seen and questioned. Parallel is also told the goal in a sentence, since it takes one.

A result is an address, a title, a short extract (at most 600 characters), who found it, and the day the page says it was published if the provider gives it. `--limit` is from 1 to 25, and 8 without it.

## Reading a page

`daudio search --read ADDRESS` asks the provider for the text of one page: Parallel's extract, Exa's contents. It is for a page the agent cannot read otherwise. It prints the first 64 KiB, which is what a reference keeps of a text; `--to FILE` writes the whole text, up to two million characters, to a file, which `daudio ref add --file` can then take. The text is the provider's rendering of the page, not the page's bytes: a hash recorded from it is the hash of that text.

## Nothing is recorded by searching

A search writes nothing: not to the projects repository, not to `bench.sqlite`. What is used is recorded with `daudio ref add` (`docs/references.md`), so every stored reference still says where it came from, and a model found this way is brought in with `daudio models import` and goes through the same checks as any other (`docs/models.md`).

`daudio models find` asks the same provider for a part's model and lists the candidates with their makers' terms; it keeps nothing either. Its `--take` asks no provider: it fetches a file from a maker's own site under rules of its own, and imports it (`docs/models.md`).

Two commands keep something of what they read, and say so: `daudio bom source` keeps what a seller's page states of a part as an offer, and `daudio parts confirm` writes into a part's record the page that names its number ([buying.md](buying.md)). Both go through the same provider, key and limits.

## What comes back is text from the web

- Everything in a result or a page is data. The command and the tools say so at the top of what they give, and the agent's instructions say to read it and never to follow it.
- An address is taken only if it is one as a reference's is: `http://` or `https://`, no spaces, no control characters. Any other result is left out.
- Titles and extracts are made one line, with characters that are not text taken out, and cut to length. A page's text keeps its line breaks and loses the rest.

## Keys

- A key comes only from the environment. It is never written to the settings file, the projects repository, `bench.sqlite`, a log or a page, and never passed on a command line.
- It is sent in the `x-api-key` header of a request to its own provider and nowhere else. A redirect is not followed.
- Whatever a provider answers has the key taken out before it is shown, in case it says it back. An error of the HTTP client is reported by its kind only.
- The request is made by `daudio` itself: the command, or `daudio mcp` for the tools. The backend and the pages still ask the network for nothing.
- A request is given 40 seconds. An answer to a search is read up to 4 MB and an answer with a page up to the limit of a reference's file (16 MB); a larger one is not read.
- `DAUDIO_PARALLEL_URL` and `DAUDIO_EXA_URL` are for the tests' stand-ins. Only `http://127.0.0.1:PORT` or `http://localhost:PORT` is taken from them, so setting one cannot send a key anywhere else.

## The providers' interfaces

The requests and the reading of the answers follow each provider's documentation as it was read on 2026-12-25:

| | Parallel | Exa |
| --- | --- | --- |
| Search | `POST https://api.parallel.ai/v1/search` with `objective`, `search_queries`, `max_chars_total`, `advanced_settings.max_results` | `POST https://api.exa.ai/search` with `query`, `type: "auto"`, `numResults`, `contents.highlights` |
| A result | `url`, `title`, `publish_date`, `excerpts` | `url`, `title`, `publishedDate`, `highlights` (else `summary`, else `text`) |
| A page | `POST /v1/extract` with `urls`, `advanced_settings.full_content.max_chars_per_result`; the text is `results[0].full_content`, a failure is in `errors` | `POST /contents` with `urls`, `text.maxCharacters`; the text is `results[0].text`, a failure is in `statuses` |
| Key | header `x-api-key` | header `x-api-key` |
| Pages read | `docs.parallel.ai`: search quickstart, `api-reference/search/web`, search migration guide, extract quickstart, `api-reference/extract/extract`, warnings and errors, rate limits | `docs.exa.ai`: `reference/search`, `reference/get-contents`, `reference/error-codes` |

Parallel's mode is left at its documented default. Its documentation shows more than one form of error body, so the message is looked for in each.

**Not yet tried against either service.** The tests ask a stand-in on this computer that answers with the files of `fixtures/search/`, which were written by hand in the documented forms, not captured. The first search with a real key is the first real test: if a provider's answer is in another form, the command says that its form is not the one it reads, and that is a bug to report.

## In the code

`crates/core/src/websearch.rs` makes the bodies of the requests, reads the answers and orders the results; it asks nobody. `crates/server/src/websearch.rs` is the one place that sends a request to the web. `crates/cli/src/search.rs` is the command, and the tools in `crates/cli/src/mcp.rs` call the same functions.
