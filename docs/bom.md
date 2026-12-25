# The bill of materials

What to buy to build a circuit. It is derived each time it is asked for, from three things, and is never kept as a list:

- the circuit: its components, their values and the `part` each names;
- the parts catalogue (`docs/parts.md`): what is known of a named part;
- a run of the circuit at rest: what each part has to withstand.

A project keeps only what cannot be derived, in `bom.json` in its folder.

```sh
daudio bom                                   # the list, with the circuit run at rest
daudio bom show --no-run                     # without a run: ratings are not checked
daudio bom show --json                       # the same list, for a page or a script
daudio circuit set C2 part C-FILM-63V        # choosing a part is a change to the circuit
```

## Lines

A line is one thing to buy, with the components it is for and how many.

- The sections of a device are one device: `V1a` and `V1b` are one `V1`, bought once.
- Components that name the same part are one line.
- Components that name none are one line when they are the same kind and value (`4k7` and `4.7k` are the same) and the run asks the same of them. A 10k that has to take 2 W is a different thing to buy from a 10k that does not.
- A note, or not being fitted, sets a component apart from others like it.
- The sources of the simulation (`voltage_source`, `current_source`) are not parts.

Lines are in the order of the kinds, then by value, then by reference.

A component with no part chosen is described by what the circuit needs: `any 4.7k resistor, 1%, 0.25 W or more`, `any 22n capacitor, 400 V or more`, `any NPN transistor like QN_SMALL`. The rating asked for is the next one such parts are sold in above what the run found with its margin. Without a run no rating is claimed. Under it are up to four parts of the catalogue that would do.

## What a part must withstand

The circuit is run at rest (the analysis `op`), and each line gets the most any of its components sees:

| Kind | What | Held against | Margin |
| --- | --- | --- | --- |
| capacitor, polarized capacitor | the voltage across it | `voltage` | 1.25 |
| resistor, potentiometer, trimmer, zener | the power in it | `power` | 2 |
| npn, pnp | collector to emitter, and the power | `voltage`, `power` | 1.25, 2 |
| JFET, MOSFET | drain to source, and the power | `voltage`, `power` | 1.25, 2 |
| diode | the voltage it blocks | `voltage` | 1.25 |
| triode, pentode | the power at its plate | `power` | 1 |
| op-amp | its supply, rail to rail | `supply_max` | 1 |

A chosen part whose record states the rating is marked `under_rated` when it sees more than it is rated for, and `little_margin` when it holds but is rated for less than what it sees times the margin. A part whose record does not state the rating is not marked: nothing is claimed that no source gave.

These are the conditions at rest. A signal swings above them, a supply runs higher unloaded, and a rating is for a part that is new and cool; that is what the margins are for, and they are a rule of thumb, not a calculation. A part that matters is checked against its datasheet.

## Marks

| Mark | When |
| --- | --- |
| `not_chosen` | no part is named |
| `unknown_part` | the part named is not in the catalogue |
| `wrong_kind` | the part is another kind of component |
| `not_made` | the part is not made in this value |
| `parts_differ` | the sections of one device name different parts |
| `other_model` | the component is simulated with a model that is not the part's |
| `under_rated`, `little_margin` | see above |
| `reversed` | a polarized capacitor has its + below its - at rest |
| `no_price` | a line that is fitted has no price |

## What a project keeps

```sh
daudio bom note "film, not ceramic" C2       # a note on components; "" takes it away
daudio bom fit C3 SW1 --no                   # not fitted: listed, not counted, costs nothing
daudio bom fit C3                            # fitted again
daudio bom price C2 0.21 --currency EUR --source "a shop's page"   # --date if not today
daudio bom price C2                          # no price any more
daudio bom extra enclosure --description "1590B die-cast enclosure" \
    --price 7.90 --currency EUR --source "a shop's page"
daudio bom remove-extra enclosure
```

`bom.json`:

```json
{
  "format": 1,
  "devices": { "C2": { "note": "film, not ceramic" }, "C3": { "fit": false } },
  "prices": {
    "part:c-film-63v": { "each": "0.21", "currency": "EUR", "date": "2026-12-20", "source": "a shop's page" }
  },
  "extras": [
    { "id": "enclosure", "description": "1590B die-cast enclosure", "quantity": 1 }
  ]
}
```

- `devices` is by device (`V1`, not `V1a`). One of which nothing is kept is not written, and a project that keeps nothing has no file.
- `prices` is by a line's key: `part:` and the part's id for a chosen part, `any:`, the kind and the value for an unchosen one. So every 10k resistor with no part chosen has one price, and choosing a part for one gives it another line and another price.
- `extras` are lines for what is in no schematic: an enclosure, knobs, sockets, a battery clip.

A price is a snapshot: an amount as text with at most four places, a currency of three capital letters, the day it was read and where. The workbench looks no price up. Money is counted in whole ten-thousandths, never in floating point. The totals are by currency, over the fitted lines and the extras, each with the day of its oldest price and the number of lines that have none.

Something kept for a component the circuit no longer has is said in the list's notes and stays in the file until it is changed.

## In the code

`crates/core/src/bom.rs` derives the list (`derive`) and holds what is kept (`Kept`) and the changes to it (`BomOp`, applied all or none by `Kept::changed_by`); it reads and writes nothing. `crates/server/src/bom.rs` is the only writer of a `bom.json`, replaces it in one step, and writes nothing when nothing changed. The tools are `bom_show` and `bom_edit`.
