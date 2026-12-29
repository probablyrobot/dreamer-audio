---
name: chassis-design
description: Design how the box of a circuit looks in this dreamer-audio projects repository with the daudio tools, as shapes you draw or as pictures an image model makes (OpenAI or FLUX) that are kept as candidates, looked at on the box and chosen with the user. Use whenever the user asks for artwork, a picture, a painting or a look for a pedal, an amplifier or any other box, or to generate, compare or choose pictures for it.
---

<!-- Written by `daudio projects update-instructions`, which replaces this file. -->

# Designing how a box looks

The box is the project's `enclosure.json`, which you never edit. You read it with `enclosure_show` and change it with `enclosure_edit` and the `enclosure_art_*` tools. The user watches it in the chassis pane while you work. How the box is chosen, drilled and checked is in the skill `circuit-design`, under "The box": do that first. A picture goes on a box whose controls, jacks, switch and lamp are where they will stay.

## Before you make a picture

1. Read `enclosure_show`: the panels and their sizes, what comes through each and where, the box's colour and finish. Everything you draw or ask for is composed round these.
2. Keep what the user asked for, in their words: `{"op": "art_brief", "said": "...", "subject": "...", "mood": "...", "dominant": "blue"}` in `enclosure_edit`. `dominant` is a family of colour: red, orange, yellow, green, cyan, blue, purple, pink, black, white, grey. The check holds the artwork to it afterwards.
3. Before changing artwork the user liked, keep it: `{"op": "art_keep", "name": "before"}`.

## Shapes you draw, or a picture a model makes

Both end as a layer under the knobs and the words. They are different things:

| | Shapes you draw (`enclosure_art_painting`) | A picture a model makes (`enclosure_art_generate`) |
| --- | --- | --- |
| What it is | flat shapes with their own colours, in parts with names | pixels, one whole picture |
| Good for | a graphic, a figure in few colours, a pattern, anything that must be exact: a line that meets a knob, a shape that frames the lamp | a photograph, a painting with light and texture, a style ("a linocut", "an oil painting"), something you cannot draw well in a few dozen shapes |
| Correcting it | by part: move, recolour, draw one again | not at all: ask again with other words |
| Where things land | where you put them | about where the prompt says; never exactly |
| Printing | any size, and it can be etched or screened in one colour | UV print or a decal only, and only as fine as its pixels |
| Cost | nothing | the provider charges the user's account for each picture |
| Needs | nothing | a provider's key in the user's environment, and the network |

Draw it yourself when the user wants a graphic, a pattern or a design with few colours, when something must line up with the hardware, when it is to be etched or screened, or when no provider has a key (then `enclosure_art_generate` is not among your tools: say so, and draw). The steps are in `circuit-design` under "The box": a painting.

Ask a model when the user asks for one, or wants something painterly or photographic that shapes would only caricature. If you are not sure which they want, ask them: one costs them money and the other does not.

The two go together: a model's picture as the ground, and over it the names, the scales round the controls and the title as marks you place, which stay exact and sharp.

## Asking a model

Only when the user has asked for a picture. Nothing goes to a provider otherwise.

1. **Say what goes where, before the first request of a project.** Call `enclosure_art_generate` without `send`: nothing is sent, and the answer is what would be, the prompt whole, the model, the size and the provider. Tell the user plainly: the prompt (and the reference picture, if they named one) goes to OpenAI or to Black Forest Labs, with their own key, and the provider charges them for each picture. Nothing else of the project goes with it. Go on when they agree.
2. **Write the words, not the whole prompt.** `prompt` is what the picture is of; without it the kept brief's words are used. The tool puts the box round your words itself: that it is flat artwork for print and not a photograph of a device, the face and its size, the box's colour and finish, each thing that stands on the face with how wide it is and where (in parts of the face), and that it is to hold no letters. Read the prompt the dry call answers with, and write your words to fit it:
   - Say the subject, the style and the medium, the colours, and the mood: "a grey heron standing in reeds at dusk, as a two-colour linocut print, deep blue and cream, quiet".
   - Compose round the hardware in words the model can follow: "the heron on the right third, open sky across the top where the three knobs are". A model follows a side and a third; it does not follow millimetres.
   - Leave the names and the title out. Models misspell words, and a word in pixels cannot be moved; they go over the picture afterwards as `text` marks.
   - Never ask for a real person's likeness, or for somebody's logo or trademark.
   - `exact` sends your prompt as it is, with nothing of the box round it. Use it only when the user gives you a whole prompt of their own.
3. **A panel, or the whole box.** `panel` is one face, at its proportions. `wrap` is one picture for the box unfolded about its top, cut into a picture for each panel it covers; ask for it when the picture is to run over the edges, and expect the folds to cut through things.
4. **Ask both providers when both have a key and the user has not chosen**: `"by": "both"`. They draw differently, and the user chooses better between two hands than between two tries of one. `count` asks for several of each (4 at most); one or two of each is enough to start. A provider with no key is said to be absent and is not asked.
5. **The size is worked out for you**: 300 pixels to an inch of the face, or as many as the model makes, said in the answer. `ppi` asks for less, for a quick try that costs less; under 150 the check will call a chosen picture too coarse to print.
6. **A reference picture** (`like`) goes beside the prompt only when the user names a file of theirs for it. It is sent to the provider with the prompt: say so.

A provider that refuses says why in its own words: a prompt its moderation blocked (change the words; the same words fail again), a key it does not accept, no credit, a limit (wait, then ask again), no answer in time. Tell the user what it said. Nothing of the project is changed by a failure. Do not ask again unchanged in a loop: each request that reaches a provider may be charged.

## Looking, and choosing with the user

What comes back is kept as candidates (`g1`, `g2`, ...), each with who made it, the model, the prompt and when. A candidate is on no panel until it is chosen.

1. Look at each: the answer to `enclosure_art_generate` shows them on their panel with what is on the panel drawn over, and `enclosure_art_candidates` with an `id` shows one again, or with `shaded` the box as it would stand with its knobs on. Look as you would at a print on the bench: is the subject there, is anything that matters under a knob, a jack's nut or the lamp, did the model draw knobs or a box of its own into it, did it write words, does it read at the size of the box.
2. Show the user. They see the candidates side by side in the chassis pane (`daudio url chassis`), each on the box with who made it, and can choose there with a press. Say what you see in each, and which you would take and why; the choice is theirs.
3. `enclosure_art_choose` makes the one they chose the picture of its panel (the mark `generated-top`), in place of the one chosen before. The others stay candidates. `back` takes it off again, and the box is as it was.
4. If none will do, say what is wrong with them and ask again with words that address it. `enclosure_art_discard` forgets the ones nobody wants; at most 24 are kept.

## After one is chosen

1. Read `enclosure_show`. A chosen picture is held to the checks like any other: under 150 pixels to an inch at full size is wrong and under 300 is noted; a word that cannot be read against it is wrong; a brief that is not met (the dominant colour) is said.
2. Put the names, the scales and the title over it as marks, in an ink that reads on the picture (`art_colours` for the ink, or a mark's own `colour`), and read `enclosure_show` again. `enclosure_art_look` shows the panel and measures its colours.
3. Look at `enclosure_picture` with the `shaded` look, from the `top` and `three-quarter`, and show the user.
4. `enclosure_art` with `suits` says what each way of putting it on the box cannot make of it: a picture of pixels is printed (UV or a decal), not etched or screened. The figures are round ones of ours: tell the user to ask whoever prints it.

## What not to do

- Do not ask a model for a picture the user did not ask for, and do not ask again and again to improve one without saying that each costs.
- Do not put a provider's key anywhere: not in a file, a command or an answer. It is the user's, in their environment; if it is missing, say which variable (`OPENAI_API_KEY`, `BFL_API_KEY`) and stop there.
- Do not say a picture is the user's to sell or free of anybody's rights: what a provider's terms allow is for them to read.
- Do not choose for the user, and do not discard candidates they have not seen.
- Do not fetch a picture from the web to put on a box: a picture comes from the user (`enclosure_art_image`) or from a model they asked for.
