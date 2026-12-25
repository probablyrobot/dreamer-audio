# Answers of the search providers

What the stub server in the tests answers with, in place of Parallel and Exa. No test asks a real provider.

These were written by hand in the form each provider's documentation gives for its answers (`docs/search.md` names the pages and the day they were read). They were not captured from the services, and the pages they name are made up: only the makers' and the collections' site names are real, because the order of the results depends on them.

| File | Answer to |
| --- | --- |
| `parallel-search.json` | `POST /v1/search` |
| `parallel-read.json` | `POST /v1/extract` |
| `parallel-read-failed.json` | the same, for a page that could not be read |
| `exa-search.json` | `POST /search` |
| `exa-read.json` | `POST /contents` |
| `exa-read-failed.json` | the same, for a page that could not be read |
