# Answers of the image providers

What the stand-in servers in the tests answer with, in place of OpenAI and Black Forest Labs. No test asks a real provider.

These were written by hand in the form each provider's documentation gives for its answers (`docs/enclosures.md` names the pages and the day they were read). They were not captured from the services. `PICTURE` stands for `picture.png` in base64 and `BASE` for the stand-in's own address: a test puts them in.

| File | Answer to |
| --- | --- |
| `picture.png` | the picture every stand-in makes: bands of colour, 440 by 320 pixels, made by a few lines of code and by no model |
| `openai-made.json` | `POST /v1/images/generations` and `POST /v1/images/edits` |
| `openai-blocked.json` | the same, for a prompt its moderation blocks (400) |
| `openai-key.json` | the same, for a key it does not accept (401) |
| `openai-limit.json` | the same, at a limit (429) |
| `bfl-submitted.json` | `POST /v1/flux-3.1-image` and `POST /v1/flux-3-image` |
| `bfl-pending.json` | `GET` of the task's `polling_url`, before the picture is made |
| `bfl-ready.json` | the same, when it is made |
| `bfl-moderated.json` | the same, for a prompt its moderation rejects |
| `bfl-invalid.json` | a request it does not take (422) |
| `bfl-credit.json` | an account without credit (402) |
