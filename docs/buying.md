# Where to buy

What to buy is the [bill of materials](bom.md). Where to buy it depends on where you are: a seller sends to some countries and not others, and prices in its own currency. The workbench keeps sellers as records, keeps what a seller's page said of a part as an offer, and works out from those what to buy from whom for a region.

It never places an order, signs in anywhere or handles a payment: what it gives is a list, links, and a file to give to a seller.

- A price or a stock figure is text from the web. It is kept only as a page stated it, with the page, the day and the page's own words, and is never estimated, converted to another currency or used without them.
- Shipping is not known: no page read says it. It is said as `not known` wherever a total is.
- No link is an affiliate link: an address is the page's own, as it was found.
- The backend and the pages fetch nothing. Looking up is done by `daudio bom source` in its own process, through the search provider ([search.md](search.md)), a few page reads for each part.

## A real part

A line of the bill is a real thing to order once its part's record has:

- a maker (not `any`) and the maker's part number,
- a datasheet,
- the page of the maker or of a seller its number was confirmed on, and the day: the parameters `confirmed` and `confirmed_on`.

Until then the line is still only a need ("any 10k resistor, 1%"). `daudio bom`, `daudio bom buy` and the pane each say how many lines are.

```sh
daudio parts add MF0207FTE52-10K --kind resistor --manufacturer Yageo --number MF0207FTE52-10K \
    --param power=0.6 --param tolerance=1% --datasheet https://…/mf0207.pdf
daudio parts confirm MF0207FTE52-10K https://…/the-page-that-names-it
daudio circuit set R1 part MF0207FTE52-10K
```

`daudio parts confirm` reads the page through the search provider and writes the confirmation only if the page names the maker's number as a word of its own. If the page does not name the maker as the record writes it, that is said, to be checked. Where the page says whether the part is still made, that goes into `lifecycle` (`active`, `nrnd`, `last_buy`, `obsolete`). Nothing is chosen silently: a part is chosen for a component by whoever sets it, the agent or a person.

A chosen part is held to the circuit by the bill's own marks (its kind, what it must withstand: [bom.md](bom.md)).

## The region

A region is a country as two capital letters: `DE`, `US`, `GB`.

```sh
daudio bom region DE                 # this project is bought for Germany, in euros
daudio bom region CH --currency EUR  # a currency that is not the country's
daudio bom region --all DE           # every project of the repository that says nothing of its own
daudio bom region                    # where that is now, and who says
daudio bom region --none             # the project follows the repository again
```

A project's region is in its `bom.json` (`region`, `currency`), changed by the `region` operation of the bill like its notes and prices. The repository's is a row of `bench.sqlite`. The currency follows from the country by a short table in `crates/core/src/buying.rs`, which is ours; a country that is not in it says its currency itself. `--region CC` on `bom buy`, `bom source` and `bom basket` is a region for that once.

In the pane, the field after `Buy in` is the project's region: type a country and it is kept.

## Sellers

A seller is a record of the catalogue, in `bench.sqlite`:

```json
{
  "id": "reichelt",
  "name": "reichelt elektronik",
  "kinds": ["general"],
  "fronts": [
    { "host": "www.reichelt.de", "countries": ["DE"], "currency": "EUR",
      "search": "https://www.reichelt.de/de/de/shop/suche?search={number}", "vat": "incl" }
  ],
  "notes": "Only its shop for Germany was read; it has shops for other countries.",
  "source": "https://www.reichelt.de/de/de/shop/service/-12_28",
  "read": "2026-12-26"
}
```

| Field | What it is |
| --- | --- |
| `id`, `name` | small letters, digits and `-`; and what it is called |
| `fronts` | its shops on the web. Each has a `host`, the `countries` it says it sends to (two letters each, `EU` for the Union's members, `*` for everywhere), the `currency` its pages price in, and where they were read a `search` address with `{number}` where a part's number goes and `vat` (`incl` or `excl`: whether the prices shown hold the tax) |
| `kinds` | what it is for: `general`, `pedal`, `tube` |
| `small` | whether it sells one of a thing with no minimum order: `yes`, `no`, or absent where its pages were not found to say |
| `paste` | how a line of its quick order is written, with `{number}` and `{quantity}` |
| `upload` | the file types its bill-of-materials upload takes, as it says |
| `order` | the page where an order is started there |
| `notes` | what else its pages said, and what was not found |
| `source`, `read` | the seller's own pages these were read from, and the day |

What a seller's pages do not state is left out, and nothing is filled in from memory. An offer is kept only on a page of one of the seller's hosts.

The sellers that come with the app are `crates/core/parts/sellers.json`, each read from the seller's own pages on the day in its record: Mouser, DigiKey, Farnell, Newark, reichelt, Bürklin, Musikding, Banzai Music, Tube Amp Doctor, Tayda, Love My Switches, Amplified Parts and Tube Depot. A new database is given them once; after that the rows are yours, and a later version's sellers reach a database only when asked for:

```sh
daudio bom sellers                   # all of them
daudio bom sellers --region US       # those that say they send there
daudio bom sellers --seed            # add the ones this version has and the catalogue lacks
daudio bom seller my-shop.json       # add one from a file of its record, or write over the one of its id
daudio bom seller --remove my-shop   # take one out, with what it offered
```

To add a seller, read its own pages for where it sends, what it prices in and how an order is given to it, write the record with those pages as `source` and today as `read`, and give it with `daudio bom seller FILE`.

Several of these sellers have an interface for programs of their own. None is used: it would be said on an issue first, with its terms.

## Offers

An offer is what one page of one seller said of one part on one day: its prices by quantity, how many it has, the fewest it sells and in what steps, the lead time, whether the part is still made, whether the tax is in, with the page's address, the day, who read it (`parallel`, `exa`, or `hand`) and the lines of the page the figures were read from. There is one for a part, a seller and a currency; reading the page again writes over it, and reading the same again writes nothing.

```sh
daudio bom source                    # look up every line that has a maker's number, for the project's region
daudio bom source --region US --line U1 --line R1
daudio bom offers                    # what is kept, with the pages' own words
daudio bom offers U1
daudio bom offer TL072CP --seller reichelt --page https://www.reichelt.de/… \
    --price 1=0.45 --price 10=0.41 --stock 120 --quote "ab 10 Stück 0,41 €"   # read by hand
daudio bom offer TL072CP --seller reichelt --forget
```

`daudio bom source` needs a search provider's key and the running backend, which is the one that writes. For each line whose part has a maker and the maker's number it makes two searches (the maker and the number; then the number with the hosts of the region's sellers), takes from what comes back the pages that are on a seller's host, one for a seller and at most four for a part (`--pages`), reads each, and keeps what the page states. A page that names the part and states neither a price nor how many there are is said and not kept. A seller with no page among what was found is given as a search to do yourself, where its search address is known. A line with no maker's number is not looked up, and said: choose a real part for it first.

What is taken from a page's text, in `read_page`:

- The page is read from where it first names the part's number as a word of its own. A page that does not name it gives nothing.
- No line that links to another page is read: a price there is some other thing's.
- Of the prices only the first list is taken, each step a quantity and what one costs then; a row with a unit price and an extended one is taken when the second is the first times the quantity. The list ends at the first line that holds money and is not a step. With no list, a price that stands labelled or alone is the price for one.
- A price is kept in the currency its page writes it in, by its sign or its code, which is not always the shop's; a `$` is the dollar the shop prices in, else the States'. A price with neither is the shop's currency. Prices in two currencies are never one list.
- Stock is a number beside words for it (`in stock`, `available`, `auf Lager`); the fewest sold and the step, the lead time and the status likewise.
- Each thing taken has the page's own line kept beside it (`quotes`), and what was looked for and not found is said.

An offer has an age. After 14 days it is called stale, shown as such, and still used: look it up again. The 14 is ours.

## What to buy where

```sh
daudio bom buy                       # each line where it costs least
daudio bom buy --prefer fewest       # from as few sellers as have it
daudio bom buy --builds 10           # for ten built: the price for the quantity bought
daudio bom buy --seller reichelt --seller musikding
daudio bom buy --region US
```

For each fitted line: the offers of the sellers that say they send to the region, how many are bought (the fewest it sells, in its steps), what one costs at that quantity and what the line comes to, the stock and the offer's age, and the one to take. Then what each seller comes to, with shipping not known, how many lines have no offer in the region, how many are still only needs, and the longest lead time said.

- A price in another currency than the one asked for is shown, never converted, and never chosen over one that can be compared.
- An offer that said it has none is passed over while another has some; one that has fewer than are bought is said.
- `fewest` takes the seller that has the most of the lines, then the one that has the most of the rest, and so on; `lowest` takes each line where it costs least.
- A line with no offer says so, with a search at each of the region's sellers that has one. A part's alternates in the catalogue are named beside it.

Nothing is looked up to make the plan: it is of the offers kept.

## A basket

```sh
daudio bom basket mouser --to mouser.txt
daudio bom basket reichelt
```

What is bought from one seller, as text to give to it: the lines of its quick order where its form is in its record (`paste`), else a CSV with the maker's part number, the maker, the quantity, the references and the page. The command names the seller's order page where the record has it. Nothing is ordered.

## The pane

The bill of materials pane has a row for buying: the region, `lowest cost` or `fewest sellers`, how many are built (1, 5, 10), one seller or all, and the whole in a line. The table's `Buy` column says for each line the seller and what the line comes to, as a link to the offer's page, or `a need`, or `no offer`. The picked line's panel has each offer in words, what the part lacks to be a real one, and searches to do. Under the table each seller of the plan has its total and `Basket`, which saves the file for it.

Every word and figure there is the backend's (`GET /api/buying`); the pane looks nothing up and works nothing out.

## Not done

- A chosen part is held to the circuit only by the bill's marks (kind and what it must withstand). Its package against the board's footprint, its height against the enclosure and its pinout against the symbol are not yet checked from here.
- Candidate real parts for a need are not proposed with their figures read from pages: the agent finds one with `web_search` and adds it.
- A maker's model does not follow the choice by itself: it is brought in with `daudio models import`.
- The sellers' own interfaces for programs are not used.
- TME and RS are not among the sellers: where TME sends was not found on its pages, and RS's site did not answer on the day. Mouser's shop for the States was not read.

## In the code

`crates/core/src/buying.rs` holds the types, the checks, the reader of a page (`read_page`), what makes a part a real one (`unresolved`), the plan (`plan`) and the basket, with no I/O. `crates/server/src/buying.rs` keeps sellers and offers through `crates/server/src/db/buying.rs` (migration `0007-buying.sql`) and does the looking up (`look_up`, `confirmed`) for the command, through `websearch.rs`. The commands are in `crates/cli/src/buying.rs` and `bom.rs`; the tools are `bom_buy`, `bom_sellers`, `bom_offers`, `bom_offer`, and where a provider has a key `bom_source` and `parts_confirm`. The backend's routes are `GET /api/buying`, `/api/buying/basket` and `/api/buying/shelf`, and `POST /api/buying/offer`, `/offer/remove`, `/seller`, `/seller/remove`, `/sellers/seed` and `/place`. The pages in `fixtures/buying/pages/` are ours, of shops that do not exist.
