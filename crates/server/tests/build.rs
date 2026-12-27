//! The production plan through the backend (`docs/build.md`): the
//! overdrive with its board and its box gets a plan whose orders are by
//! seller for a region, whose test sheet is its run at rest, and which
//! is another plan the moment a resistor changes; and the units built
//! are a quiet log in the database.

use std::fs;

mod common;

use common::Bench;
use daudio_core::{ProjectPath, ServerInfo};
use daudio_server::client;
use daudio_server::projects::Start;
use daudio_server::sim::Ngspice;
use serde_json::{Value, json};

fn fixture(path: &str) -> String {
    let file = format!("{}/../../fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn ngspice() -> bool {
    if Ngspice::find().is_ok() {
        return true;
    }
    assert!(
        std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
        "DAUDIO_SIM_TESTS=required, and there is no ngspice"
    );
    eprintln!("skipped: there is no ngspice");
    false
}

/// A projects repository with the overdrive, its routed board and its
/// 125B, selected in a backend.
async fn overdrive(bench: &Bench) -> (daudio_server::Server, ServerInfo) {
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    for (file, from) in [
        ("circuit.json", "circuits/overdrive.json"),
        ("board.json", "boards/placed/overdrive-125B-routed.json"),
        ("enclosure.json", "enclosures/overdrive-125B.json"),
    ] {
        fs::write(directory.join(file), fixture(from)).unwrap();
    }
    let server = bench.start().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    (server, info)
}

async fn plan(info: &ServerInfo) -> Value {
    client::get(info, "/api/build?project=overdrive")
        .await
        .unwrap()
}

fn gate<'a>(plan: &'a Value, name: &str) -> &'a Value {
    plan["gates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|gate| gate["name"] == name)
        .unwrap_or_else(|| panic!("no gate {name}"))
}

#[tokio::test]
async fn the_orders_are_by_seller_for_the_region_with_what_their_pages_said() {
    let bench = Bench::empty();
    let (server, info) = overdrive(&bench).await;

    // Nobody said where it is built: that gate fails and says how to.
    let nowhere = plan(&info).await;
    let offers = gate(&nowhere["plan"], "offers");
    assert_eq!(offers["state"], "fail");
    assert_eq!(offers["command"], "daudio bom region CC");
    assert_eq!(nowhere["plan"]["ready"], false);
    let sellers = |answer: &Value| -> Vec<String> {
        answer["plan"]["orders"]
            .as_array()
            .unwrap()
            .iter()
            .map(|order| order["from"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(sellers(&nowhere), ["board", "enclosure"]);

    // Two shops that do not exist, one for each side of the sea, and
    // what a page of each said today of the diode.
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    for (id, name, countries, currency) in [
        ("teilehaus", "Teilehaus", json!(["DE", "AT"]), "EUR"),
        ("partsbarn", "Partsbarn", json!(["US", "CA"]), "USD"),
    ] {
        client::post(
            &info,
            "/api/buying/seller",
            &json!({
                "id": id, "name": name, "kinds": ["general"], "small": "yes",
                "fronts": [{
                    "host": format!("www.{id}.example"), "countries": countries,
                    "currency": currency,
                    "search": format!("https://www.{id}.example/search?q={{number}}"),
                }],
                "source": format!("https://www.{id}.example/help"), "read": today,
            }),
        )
        .await
        .unwrap();
        client::post(
            &info,
            "/api/buying/offer",
            &json!({
                "part": "1N914", "seller": id,
                "address": format!("https://www.{id}.example/p/1N914"),
                "currency": currency,
                "breaks": [{ "quantity": 1, "each": "0.20" }, { "quantity": 10, "each": "0.15" }],
                "stock": 500, "read": today, "by": "hand",
                "quotes": ["1+ 0.20"],
            }),
        )
        .await
        .unwrap();
    }
    client::post(
        &info,
        "/api/bom/edit",
        &json!({ "project": "overdrive", "ops": [{ "op": "region", "region": "US" }] }),
    )
    .await
    .unwrap();

    // Built in the States: the American shop's order, and not the
    // German one's. Two diodes are fitted and two are spare.
    let states = plan(&info).await;
    assert_eq!(sellers(&states), ["partsbarn", "board", "enclosure"]);
    let order = states["plan"]["orders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|order| order["from"] == "partsbarn")
        .unwrap();
    assert_eq!(order["name"], "Partsbarn");
    let lines = order["lines"].to_string();
    assert!(lines.contains("4 x") && lines.contains("1N914"), "{lines}");
    assert_eq!(order["amount"], "0.80 USD; shipping not known");
    assert_eq!(order["lead"], "no page read states a lead time");
    assert_eq!(
        order["command"],
        "daudio build plan --to DIR, which writes order-partsbarn.txt"
    );
    // The other lines have no offer there, and the gate counts them.
    let offers = gate(&states["plan"], "offers");
    assert_eq!(offers["state"], "fail");
    assert!(
        offers["said"].as_str().unwrap().contains("no offer"),
        "{offers}"
    );

    // Ten of them: twenty fitted, two spare, at the price for ten.
    client::post(
        &info,
        "/api/build/edit",
        &json!({ "project": "overdrive", "ops": [{ "op": "units", "units": 10 }] }),
    )
    .await
    .unwrap();
    let ten = plan(&info).await;
    let order = ten["plan"]["orders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|order| order["from"] == "partsbarn")
        .unwrap();
    assert!(order["lines"].to_string().contains("22 x"), "{order}");
    assert_eq!(order["amount"], "3.30 USD; shipping not known");
    assert_ne!(ten["plan"]["of"], states["plan"]["of"]);

    // What is kept is written once: the same again leaves the file be.
    let file = bench.projects.path().join("projects/overdrive/build.json");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{\n  \"format\": 1,\n  \"units\": 10\n}\n"
    );
    let written = fs::metadata(&file).unwrap().modified().unwrap();
    client::post(
        &info,
        "/api/build/edit",
        &json!({ "project": "overdrive", "ops": [{ "op": "units", "units": 10 }] }),
    )
    .await
    .unwrap();
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), written);
    assert!(
        client::post(
            &info,
            "/api/build/edit",
            &json!({ "project": "overdrive", "ops": [{ "op": "units", "units": 0 }] }),
        )
        .await
        .is_err()
    );
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_test_sheet_is_the_run_at_rest_until_a_resistor_changes() {
    if !ngspice() {
        return;
    }
    let bench = Bench::empty();
    let (server, info) = overdrive(&bench).await;

    // Nothing was run: the sheet has no figures and says how to get them.
    let before = plan(&info).await;
    assert_eq!(before["plan"]["tests"]["first_power"], json!([]));
    assert_eq!(gate(&before["plan"], "heat")["state"], "unknown");

    let report = client::post(
        &info,
        "/api/sim/run",
        &json!({ "project": "overdrive", "name": "op" }),
    )
    .await
    .unwrap();
    let nets = &report["tables"][0];
    assert_eq!(nets["name"], "nets");
    let ran = plan(&info).await;
    let sheet = ran["plan"]["tests"]["first_power"].as_array().unwrap();
    let mut held = 0;
    for (row, net) in nets["rows"].as_array().unwrap().iter().enumerate() {
        let volts = nets["columns"][0]["values"][row].as_f64().unwrap();
        let reading = sheet.iter().find(|reading| reading["name"] == *net);
        if volts.abs() < 0.05 {
            assert!(reading.is_none(), "{net} is at nothing and on the sheet");
            continue;
        }
        let reading = reading.unwrap_or_else(|| panic!("{net} is not on the sheet"));
        // What the run found, a tenth either way and never closer than
        // a tenth of a volt.
        let within = (volts.abs() * 0.1).max(0.1);
        let (low, high) = (
            reading["low"].as_f64().unwrap(),
            reading["high"].as_f64().unwrap(),
        );
        assert!(
            (low - (volts - within)).abs() < 1e-9 && (high - (volts + within)).abs() < 1e-9,
            "{net} at {volts}: {reading}"
        );
        assert_eq!(reading["unit"], "V");
        held += 1;
    }
    assert!(held >= 10, "only {held} voltages");
    // The supply's current is on it too, and the supply is 9 V.
    let current = sheet
        .iter()
        .find(|reading| reading["name"] == "9V current")
        .expect("the supply's current");
    assert!(
        current["expect"].as_str().unwrap().contains(" at 9.00 V"),
        "{current}"
    );
    assert_eq!(gate(&ran["plan"], "heat")["state"], "pass");
    // The run is not what a plan is made from: the same project.
    assert_eq!(ran["plan"]["of"], before["plan"]["of"]);

    // A resistor is changed: the plan is of something else, which is
    // what marks one written before as out of date, and the figures of
    // the old run are not shown as this circuit's.
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "project": "overdrive",
                 "ops": [{ "op": "set", "ref": "R1", "field": "value", "value": "12k" }] }),
    )
    .await
    .unwrap();
    let changed = plan(&info).await;
    assert_ne!(changed["plan"]["of"], ran["plan"]["of"]);
    assert_eq!(changed["plan"]["tests"]["first_power"], json!([]));
    let written = serde_json::to_string(&ran["plan"]).unwrap();
    let now: daudio_core::build::Plan = serde_json::from_value(changed["plan"].clone()).unwrap();
    assert!(daudio_server::build::out_of_date(&written, &now).unwrap());
    let same: daudio_core::build::Plan = serde_json::from_value(ran["plan"].clone()).unwrap();
    assert!(!daudio_server::build::out_of_date(&written, &same).unwrap());
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_built_unit_is_logged_once_and_the_same_again_writes_nothing() {
    let bench = Bench::empty();
    let (server, info) = overdrive(&bench).await;
    let database = bench.projects.path().join("bench.sqlite");
    let unit = json!({
        "project": "overdrive",
        "unit": { "serial": "OD-0001", "built": "2027-01-31", "result": "pass",
                  "readings": { "vref": "4.48" }, "note": "the first" },
    });
    let logged = client::post(&info, "/api/build/unit", &unit).await.unwrap();
    assert_eq!(logged["changed"], true);
    assert_eq!(logged["outside"], json!([]));
    // It says which plan it was built to.
    let of = plan(&info).await["plan"]["of"].clone();
    assert_eq!(logged["unit"]["of"], of);

    let units = client::get(&info, "/api/build/units?project=overdrive")
        .await
        .unwrap();
    assert_eq!(
        units["units"],
        json!([{ "serial": "OD-0001", "built": "2027-01-31", "of": of, "result": "pass",
                 "readings": { "vref": "4.48" }, "note": "the first" }])
    );
    // The same again: nothing is written, to the byte.
    let before = fs::read(&database).unwrap();
    let again = client::post(&info, "/api/build/unit", &unit).await.unwrap();
    assert_eq!(again["changed"], false);
    assert_eq!(fs::read(&database).unwrap(), before);

    // Measured again, the record of that serial number is replaced, and
    // a second unit comes after it.
    let mut second = unit.clone();
    second["unit"]["readings"] = json!({ "vref": "4.51", "vcc": "8.9" });
    assert_eq!(
        client::post(&info, "/api/build/unit", &second)
            .await
            .unwrap()["changed"],
        true
    );
    let mut other = unit.clone();
    other["unit"]["serial"] = json!("OD-0002");
    other["unit"]["result"] = json!("fail");
    client::post(&info, "/api/build/unit", &other)
        .await
        .unwrap();
    let units = client::get(&info, "/api/build/units?project=overdrive")
        .await
        .unwrap();
    let units = units["units"].as_array().unwrap();
    assert_eq!(units.len(), 2);
    assert_eq!(
        units[0]["readings"],
        json!({ "vcc": "8.9", "vref": "4.51" })
    );
    assert_eq!(units[1]["serial"], "OD-0002");
    assert_eq!(units[1]["result"], "fail");

    // What is no record is refused, and nothing of it is kept.
    for wrong in [
        json!({ "serial": "no good", "built": "2027-01-31" }),
        json!({ "serial": "OD-0003", "built": "31.1.2027" }),
        json!({ "serial": "OD-0003", "built": "2027-01-31", "result": "maybe" }),
    ] {
        assert!(
            client::post(
                &info,
                "/api/build/unit",
                &json!({ "project": "overdrive", "unit": wrong })
            )
            .await
            .is_err(),
            "{wrong}"
        );
    }
    let after = client::get(&info, "/api/build/units?project=overdrive")
        .await
        .unwrap();
    assert_eq!(after["units"].as_array().unwrap().len(), 2);
    server.shutdown().await.unwrap();
}
