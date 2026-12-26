//! What a seller's page is read as, and what is bought where
//! (`docs/buying.md`). The pages are `fixtures/buying/pages/`, ours.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use daudio_core::bom::{Kept, derive};
use daudio_core::buying::{Asked, Break, Front, Offer, Place, Seller, plan, read_page, unresolved};
use daudio_core::circuit::Circuit;
use daudio_core::parts::{self, Part};

fn fixture(path: &str) -> String {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(path);
    fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

fn steps(read: &[Break]) -> Vec<(u32, &str)> {
    read.iter()
        .map(|step| (step.quantity, step.each.as_str()))
        .collect()
}

#[test]
fn a_page_is_read_for_what_it_states_and_no_more() {
    // A list of quantities with a price under each, in euros with the
    // tax in. The list of the similar part below it is not this part's,
    // and neither the total nor the free shipping is a price.
    let page = fixture("buying/pages/teilehaus-tl072cp.txt");
    let read = read_page(&page, "TL072CP", "EUR").unwrap();
    assert_eq!(read.currency.as_deref(), Some("EUR"));
    assert_eq!(
        steps(&read.breaks),
        [(1, "0.7378"), (25, "0.6902"), (100, "0.6426")]
    );
    assert_eq!(read.stock, Some(207));
    assert_eq!(read.vat, "incl");
    assert_eq!((read.minimum, read.multiple), (None, None));
    assert_eq!(read.status, "");
    assert!(read.unread.is_empty(), "{:?}", read.unread);
    // Each thing is with the page's own words.
    assert!(
        read.quotes.contains(&"1 pcs. / 0.7378 €".to_owned()),
        "{:?}",
        read.quotes
    );
    assert!(
        read.quotes.contains(&"Available: 207 pcs.".to_owned()),
        "{:?}",
        read.quotes
    );

    // A table of quantity, unit price and extended price, in dollars;
    // the rows that link to other parts are theirs.
    let page = fixture("buying/pages/partsbarn-tl072cp.txt");
    let read = read_page(&page, "TL072CP", "USD").unwrap();
    assert_eq!(read.currency.as_deref(), Some("USD"));
    assert_eq!(
        steps(&read.breaks),
        [(1, "0.52"), (10, "0.452"), (100, "0.363")]
    );
    assert_eq!(read.stock, Some(1676));
    assert_eq!((read.minimum, read.multiple), (Some(1), Some(1)));
    assert_eq!(read.lead, "26 Weeks");
    assert_eq!(read.status, "active");
    assert_eq!(read.vat, "");
    // Which dollar a `$` is, the shop's currency says.
    let read = read_page(&page, "TL072CP", "CAD").unwrap();
    assert_eq!(read.currency.as_deref(), Some("CAD"));

    // A page that turns to its substitutes before it says how many it
    // has and what it costs: their rows link elsewhere and are not
    // read. A price to five places is not money as it is kept, so the
    // list ends before it and no step is skipped.
    let page = fixture("buying/pages/partsbarn-njm4558d.txt");
    let read = read_page(&page, "NJM4558D", "USD").unwrap();
    assert_eq!(
        steps(&read.breaks),
        [(1, "1.61"), (10, "1.172"), (50, "0.9978"), (100, "0.9437")]
    );
    assert_eq!(read.stock, Some(67927));
    assert_eq!(read.status, "nrnd");

    // A page whose price is not in its text: none is made up.
    let page = fixture("buying/pages/partsbarn-no-price.txt");
    let read = read_page(&page, "JRC4558D", "USD").unwrap();
    assert!(read.breaks.is_empty());
    assert_eq!(read.currency, None);
    assert_eq!(read.stock, Some(0));
    assert_eq!((read.minimum, read.multiple), (Some(25), Some(25)));
    assert_eq!(read.status, "nrnd");
    assert_eq!(read.unread, ["a price"]);

    // One price, and a number written the German way.
    let page = fixture("buying/pages/pedalkram-10k.txt");
    let read = read_page(&page, "MF0207FTE52-10K", "EUR").unwrap();
    assert_eq!(steps(&read.breaks), [(1, "0.05")]);
    assert_eq!(read.stock, Some(35));
    assert_eq!(read.vat, "incl");

    // A page of another part that only mentions a longer number: not
    // this part's page.
    let page = fixture("buying/pages/other-part.txt");
    assert_eq!(
        read_page(&page, "TL072CP", "USD").unwrap_err(),
        "the page does not name TL072CP"
    );
    // And of the part it is of.
    let read = read_page(&page, "NE5532P", "USD").unwrap();
    assert_eq!(steps(&read.breaks), [(1, "0.90")]);
    assert_eq!(read.stock, Some(12));
}

fn seller(id: &str, name: &str, host: &str, countries: &[&str], currency: &str) -> Seller {
    Seller {
        id: id.to_owned(),
        name: name.to_owned(),
        fronts: vec![Front {
            host: host.to_owned(),
            countries: countries.iter().map(|c| (*c).to_owned()).collect(),
            currency: currency.to_owned(),
            search: format!("https://{host}/search?q={{number}}"),
            vat: String::new(),
        }],
        kinds: vec!["general".to_owned()],
        small: "yes".to_owned(),
        paste: String::new(),
        upload: String::new(),
        order: String::new(),
        notes: String::new(),
        source: format!("https://{host}/help"),
        read: "2026-12-26".to_owned(),
    }
}

fn offer(part: &str, seller: &str, address: &str, currency: &str, breaks: &[(u32, &str)]) -> Offer {
    Offer {
        part: part.to_owned(),
        seller: seller.to_owned(),
        address: address.to_owned(),
        currency: currency.to_owned(),
        breaks: breaks
            .iter()
            .map(|(quantity, each)| Break {
                quantity: *quantity,
                each: (*each).to_owned(),
            })
            .collect(),
        stock: Some(1000),
        read: "2026-12-20".to_owned(),
        by: "hand".to_owned(),
        ..Offer::default()
    }
}

/// A real part's record: a maker, a number, a datasheet and the page it
/// was confirmed on.
fn real(id: &str, kind: &str, maker: &str, number: &str) -> Part {
    let mut part: Part = serde_json::from_value(serde_json::json!({
        "id": id, "kind": kind, "manufacturer": maker, "number": number,
        "datasheet": format!("https://maker.example/{number}.pdf"),
    }))
    .unwrap();
    part.params = BTreeMap::from([
        (
            "confirmed".to_owned(),
            format!("https://maker.example/{number}"),
        ),
        ("confirmed_on".to_owned(), "2026-12-26".to_owned()),
    ]);
    part
}

#[test]
fn a_part_is_real_only_with_a_maker_a_number_a_datasheet_and_a_page() {
    let part = real("TL072CP", "opamp", "Texas Instruments", "TL072CP");
    assert_eq!(unresolved(&part), Vec::<String>::new());
    let mut class = part.clone();
    class.manufacturer = "any".to_owned();
    assert_eq!(unresolved(&class), ["a maker", "the maker's part number"]);
    let mut bare = part.clone();
    bare.datasheet.clear();
    bare.params.remove("confirmed_on");
    assert_eq!(
        unresolved(&bare),
        [
            "a datasheet",
            "the page and the day its number was confirmed on"
        ]
    );
    // No part of the seed is one yet: none was confirmed on a page.
    assert!(
        parts::seed()
            .iter()
            .all(|part| !unresolved(part).is_empty())
    );
}

#[test]
fn what_is_bought_where_is_worked_out_for_a_region() {
    // The booster with two of its parts real ones: its transistor and
    // its 10k resistor.
    let (text, _) = (fixture("circuits/booster.json"), ());
    let mut circuit = Circuit::from_json(&text).unwrap();
    for component in &mut circuit.components {
        match component.reference.as_str() {
            "Q1" => component.part = Some("2N5088BU".to_owned()),
            "R2" => component.part = Some("MFR-25FBF52-10K".to_owned()),
            _ => {}
        }
    }
    let mut catalogue = parts::seed();
    catalogue.push(real("2N5088BU", "npn", "onsemi", "2N5088BU"));
    catalogue.push(real(
        "MFR-25FBF52-10K",
        "resistor",
        "Yageo",
        "MFR-25FBF52-10K",
    ));
    let bom = derive(&circuit, &catalogue, &Kept::default(), None);
    let fitted = bom.lines.iter().filter(|line| line.fit).count();
    assert_eq!(usize::try_from(bom.needs).unwrap(), fitted - 2);
    assert!(bom.text().contains(&format!(
        "{} lines are still only needs: no real part with a maker's number confirmed on a page",
        bom.needs
    )));

    let sellers = [
        seller(
            "teilehaus",
            "Teilehaus",
            "www.teilehaus.example",
            &["DE", "AT"],
            "EUR",
        ),
        seller(
            "pedalkram",
            "Pedalkram",
            "www.pedalkram.example",
            &["EU"],
            "EUR",
        ),
        seller(
            "partsbarn",
            "Partsbarn",
            "www.partsbarn.example",
            &["US", "CA"],
            "USD",
        ),
        seller(
            "worldparts",
            "Worldparts",
            "www.worldparts.example",
            &["*"],
            "USD",
        ),
    ];
    let mut offers = vec![
        // The transistor: 0.30 at Teilehaus, 0.25 at Pedalkram.
        offer(
            "2N5088BU",
            "teilehaus",
            "https://www.teilehaus.example/p/1",
            "EUR",
            &[(1, "0.30"), (10, "0.24")],
        ),
        offer(
            "2N5088BU",
            "pedalkram",
            "https://www.pedalkram.example/p/9",
            "EUR",
            &[(1, "0.25")],
        ),
        offer(
            "2N5088BU",
            "partsbarn",
            "https://www.partsbarn.example/p/7",
            "USD",
            &[(1, "0.41"), (10, "0.33")],
        ),
        // The resistor: only Teilehaus in euros, sold from ten up.
        offer(
            "MFR-25FBF52-10K",
            "teilehaus",
            "https://www.teilehaus.example/p/2",
            "EUR",
            &[(10, "0.021"), (100, "0.012")],
        ),
        offer(
            "MFR-25FBF52-10K",
            "partsbarn",
            "https://www.partsbarn.example/p/8",
            "USD",
            &[(1, "0.10")],
        ),
        offer(
            "MFR-25FBF52-10K",
            "worldparts",
            "https://www.worldparts.example/p/3",
            "USD",
            &[(1, "0.02")],
        ),
    ];
    offers[1].stock = None;
    offers[1].vat = "incl".to_owned();
    offers[3].lead = "3 Weeks".to_owned();
    let place = Place {
        region: "DE".to_owned(),
        currency: String::new(),
    };
    let asked = Asked {
        place: &place,
        builds: 1,
        prefer: "lowest",
        only: &[],
        today: "2026-12-26",
    };
    let buying = plan(&bom, &catalogue, &sellers, &offers, &asked).unwrap();
    assert_eq!(
        (buying.region.as_str(), buying.currency.as_str()),
        ("DE", "EUR")
    );
    // Who sends to Germany: not the shop for the States.
    let serving: Vec<&str> = buying.serving.iter().map(|s| s.seller.as_str()).collect();
    assert_eq!(serving, ["teilehaus", "pedalkram", "worldparts"]);
    let line = |reference: &str| {
        buying
            .lines
            .iter()
            .find(|line| line.refs.iter().any(|r| r == reference))
            .unwrap()
    };
    // Each line at its lowest: the transistor from Pedalkram.
    let q1 = line("Q1");
    assert!(q1.resolved);
    assert_eq!(q1.offers.len(), 2);
    assert_eq!(q1.offers[q1.chosen.unwrap()].seller, "pedalkram");
    assert_eq!(
        q1.said,
        "1 from Pedalkram at 0.25 EUR each, 0.25 EUR; stock not stated, 6 days old"
    );
    // The resistor: ten are bought for the one needed, 10 x 0.021 =
    // 0.21; the dollar price is shown and never held against it.
    let r2 = line("R2");
    let chosen = &r2.offers[r2.chosen.unwrap()];
    assert_eq!((chosen.seller.as_str(), chosen.buy), ("teilehaus", 10));
    assert_eq!(chosen.cost.as_deref(), Some("0.21"));
    assert!(
        chosen
            .notes
            .contains(&"10 are bought for the 1 needed: it sells no fewer".to_owned())
    );
    assert!(chosen.notes.contains(&"lead time 3 Weeks".to_owned()));
    assert_eq!(r2.offers[1].seller, "worldparts");
    assert!(!r2.offers[1].comparable);
    // A line that is still a need has no offer, and says why.
    let need = line("R1");
    assert!(!need.resolved && need.offers.is_empty());
    assert!(
        need.said.starts_with("no offer: it is still only a need ("),
        "{}",
        need.said
    );
    assert_eq!(buying.needs, bom.needs);
    assert_eq!(usize::try_from(buying.unoffered).unwrap(), fitted - 2);
    assert_eq!(buying.longest_lead, "3 Weeks");
    // By seller: one line each, 0.21 and 0.25.
    let by: Vec<(&str, u32, &str)> = buying
        .sellers
        .iter()
        .map(|s| (s.seller.as_str(), s.lines, s.amount.as_str()))
        .collect();
    assert_eq!(by, [("pedalkram", 1, "0.25"), ("teilehaus", 1, "0.21")]);
    assert!(buying.sellers.iter().all(|s| s.shipping == "not known"));
    assert_eq!(buying.short, 1);

    // From the fewest sellers: both from Teilehaus, 0.30 + 0.21.
    let fewest = Asked {
        prefer: "fewest",
        ..asked.clone()
    };
    let buying = plan(&bom, &catalogue, &sellers, &offers, &fewest).unwrap();
    let by: Vec<(&str, u32, &str)> = buying
        .sellers
        .iter()
        .map(|s| (s.seller.as_str(), s.lines, s.amount.as_str()))
        .collect();
    assert_eq!(by, [("teilehaus", 2, "0.51")]);

    // Ten builds: ten transistors at the price for ten, 10 x 0.24.
    let ten = Asked {
        builds: 10,
        prefer: "fewest",
        ..asked.clone()
    };
    let buying = plan(&bom, &catalogue, &sellers, &offers, &ten).unwrap();
    let q1 = buying
        .lines
        .iter()
        .find(|line| line.refs == ["Q1"])
        .unwrap();
    assert_eq!(q1.offers[q1.chosen.unwrap()].cost.as_deref(), Some("2.40"));

    // The States: other sellers, in dollars.
    let place = Place {
        region: "US".to_owned(),
        currency: String::new(),
    };
    let states = Asked {
        place: &place,
        ..asked.clone()
    };
    let buying = plan(&bom, &catalogue, &sellers, &offers, &states).unwrap();
    assert_eq!(buying.currency, "USD");
    let serving: Vec<&str> = buying.serving.iter().map(|s| s.seller.as_str()).collect();
    assert_eq!(serving, ["partsbarn", "worldparts"]);
    let by: Vec<(&str, u32, &str)> = buying
        .sellers
        .iter()
        .map(|s| (s.seller.as_str(), s.lines, s.amount.as_str()))
        .collect();
    assert_eq!(by, [("partsbarn", 1, "0.41"), ("worldparts", 1, "0.02")]);

    // Only one seller, and its basket, read back by splitting lines.
    let only = ["partsbarn".to_owned()];
    let one = Asked {
        place: &place,
        only: &only,
        ..asked.clone()
    };
    let buying = plan(&bom, &catalogue, &sellers, &offers, &one).unwrap();
    let (name, basket) = buying.basket(&sellers[2]).unwrap();
    assert_eq!(name, "partsbarn-basket.csv");
    let rows: Vec<Vec<&str>> = basket.lines().map(|row| row.split(',').collect()).collect();
    assert_eq!(
        rows[0],
        [
            "Manufacturer Part Number",
            "Manufacturer",
            "Quantity",
            "Reference",
            "Page"
        ]
    );
    let mut bought: Vec<(&str, &str, &str)> = rows[1..]
        .iter()
        .map(|row| (row[0], row[2], row[3]))
        .collect();
    bought.sort_unstable();
    assert_eq!(
        bought,
        [("2N5088BU", "1", "Q1"), ("MFR-25FBF52-10K", "1", "R2")]
    );
    // A seller with a quick order gets its lines.
    let mut quick = sellers[2].clone();
    quick.paste = "{quantity}, {number}".to_owned();
    let (name, basket) = buying.basket(&quick).unwrap();
    assert_eq!(name, "partsbarn-order.txt");
    let mut lines: Vec<&str> = basket.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["1, 2N5088BU", "1, MFR-25FBF52-10K"]);
    assert_eq!(
        buying.basket(&sellers[0]).unwrap_err(),
        "nothing of this bill is bought from Teilehaus for US"
    );

    // An old offer is stale, and one that has none is passed over.
    let later = Asked {
        today: "2027-02-01",
        ..asked.clone()
    };
    let place = Place {
        region: "DE".to_owned(),
        currency: String::new(),
    };
    let later = Asked {
        place: &place,
        ..later
    };
    offers[1].stock = Some(0);
    let buying = plan(&bom, &catalogue, &sellers, &offers, &later).unwrap();
    let q1 = buying
        .lines
        .iter()
        .find(|line| line.refs == ["Q1"])
        .unwrap();
    let chosen = &q1.offers[q1.chosen.unwrap()];
    assert_eq!(chosen.seller, "teilehaus");
    assert!(
        chosen.stale && chosen.age == "43 days old",
        "{}",
        chosen.age
    );

    // What cannot be asked.
    let nowhere = Place::default();
    let refused = |asked: Asked| plan(&bom, &catalogue, &sellers, &offers, &asked).unwrap_err();
    assert!(
        refused(Asked {
            place: &nowhere,
            ..asked.clone()
        })
        .starts_with("say where you are: ")
    );
    let odd = Place {
        region: "ZZ".to_owned(),
        currency: String::new(),
    };
    assert!(
        refused(Asked {
            place: &odd,
            ..asked.clone()
        })
        .starts_with("what ZZ pays in is not in the short table")
    );
    assert!(
        refused(Asked {
            prefer: "nearest",
            ..asked.clone()
        })
        .starts_with("`nearest` is not a way to split a bill")
    );
    let nobody = ["nobody".to_owned()];
    assert!(
        refused(Asked {
            only: &nobody,
            ..asked
        })
        .starts_with("there is no seller `nobody`")
    );
}

/// The overdrive's bill counts no need once every line's part is a real
/// one, and counts the line again whose part loses its confirmation.
#[test]
fn a_whole_bill_of_real_parts_has_no_needs_left() {
    let mut circuit = Circuit::from_json(&fixture("circuits/overdrive.json")).unwrap();
    let mut catalogue = parts::seed();
    let bill = derive(&circuit, &catalogue, &Kept::default(), None);
    assert_eq!(bill.lines.len(), 23);
    assert_eq!(bill.needs, 23);
    for (at, line) in bill.lines.iter().enumerate() {
        let id = format!("REAL-{at}");
        catalogue.push(real(&id, &line.kind, "A Maker", &id));
        for component in &mut circuit.components {
            // A device's sections are its components: U1 is U1a and U1b.
            let of_line = line.refs.iter().any(|reference| {
                component.reference == *reference
                    || component
                        .reference
                        .strip_prefix(reference.as_str())
                        .is_some_and(|section| {
                            section.len() == 1 && section.chars().all(|c| c.is_ascii_lowercase())
                        })
            });
            if of_line {
                component.part = Some(id.clone());
            }
        }
    }
    let bill = derive(&circuit, &catalogue, &Kept::default(), None);
    assert_eq!(bill.lines.len(), 23);
    assert_eq!(bill.needs, 0, "{}", bill.text());
    assert!(!bill.text().contains("still only"), "{}", bill.text());
    for line in &bill.lines {
        assert!(
            line.datasheet.starts_with("https://maker.example/REAL-"),
            "{line:?}"
        );
    }

    // One part whose number no page confirmed is a need again.
    catalogue
        .iter_mut()
        .find(|part| part.id == "REAL-4")
        .unwrap()
        .params
        .remove("confirmed");
    let bill = derive(&circuit, &catalogue, &Kept::default(), None);
    assert_eq!(bill.needs, 1);
    assert!(
        bill.text().contains(
            "1 line is still only a need: no real part with a maker's number confirmed on a page"
        ),
        "{}",
        bill.text()
    );
}
