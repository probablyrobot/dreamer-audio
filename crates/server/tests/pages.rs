//! The pages, in a real browser without a window.

mod common;

use std::fs;

use common::browser::Browser;
use common::{Bench, connect, event_where, git, path};
use daudio_core::circuit::Circuit;
use daudio_core::scene::{PAPER, Sheet};
use daudio_core::{Event, ProjectPath};
use daudio_server::client;
use daudio_server::projects::{Start, Versions};
use daudio_server::render;
use serde_json::json;

const TOPS: [&str; 10] = [
    "amps", "filters", "hi-fi", "ideas", "old", "pedals", "power", "preamps", "synth", "tests",
];
const SUBS: [&str; 2] = ["built", "drafts"];

/// 200 projects: ten folders, two folders in each, ten projects in each
/// of those, as `amps/built/amps built 01`.
fn two_hundred(bench: &Bench) {
    let store = bench.store();
    for top in TOPS {
        for sub in SUBS {
            let folder = path(&format!("{top}/{sub}"));
            for number in 1..=10 {
                let name = format!("{top} {sub} {number:02}");
                store.create(&folder, &name, &Start::Empty).unwrap();
            }
        }
    }
}

fn selected(event: &Event, wanted: &str) -> bool {
    matches!(event, Event::ProjectSelected { project: Some(project) } if project.to_string() == wanted)
}

const ROWS: &str = "document.querySelectorAll('[role=treeitem]').length";

#[tokio::test]
async fn the_projects_pane_draws_searches_and_selects_among_200_projects() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    two_hundred(&bench);
    let store = bench.store();
    let special = "amps/drafts/amps drafts 07";
    let directory = store.directory(&path(special));
    fs::write(
        directory.join("notes.md"),
        "# Notes\nGermanium, leaky ones.\n",
    )
    .unwrap();
    fs::write(
        directory.join("circuit.json"),
        r#"{"format": 1, "components": [{"ref": "Q1", "kind": "npn", "model": "QN_SMALL", "part": "2N5088", "pins": {}}]}"#,
    )
    .unwrap();

    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    // Everything is committed, so no project starts with the changed mark.
    Versions::new(store.repository().clone(), git())
        .commit(None, Some("Two hundred projects"))
        .unwrap();
    let mut socket = connect(&server).await;

    // 12% of a 1920-pixel window.
    let url = format!(
        "http://127.0.0.1:{}/projects#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 230, 900).await;

    // The tree draws: 10 folders, 20 folders in them, 200 projects.
    page.wait_for(&format!("{ROWS} === 230")).await;
    assert_eq!(
        page.eval("document.querySelectorAll('[data-kind=project]').length")
            .await,
        200
    );
    assert_eq!(
        page.eval("document.querySelectorAll('.changed').length")
            .await,
        0
    );
    assert_eq!(
        page.eval("document.querySelector('[data-state]').textContent")
            .await,
        ""
    );
    // One line per row, and nothing wider than the pane.
    let heights = page
        .eval(
            "[...new Set([...document.querySelectorAll('[role=treeitem]')]\
             .map((row) => row.offsetHeight))]",
        )
        .await;
    assert_eq!(heights.as_array().unwrap().len(), 1, "{heights}");
    assert_eq!(
        page.eval(
            "(() => { const list = document.querySelector('[data-list]'); \
             return list.scrollWidth <= list.clientWidth && \
             document.documentElement.scrollWidth <= 230; })()"
        )
        .await,
        true
    );

    // A folder closes with a click, and that is remembered over a reload.
    page.click("[data-path='amps']").await;
    page.wait_for(&format!("{ROWS} === 208")).await;
    assert_eq!(
        page.eval("document.querySelector(\"[data-path='amps']\").getAttribute('aria-expanded')")
            .await,
        "false"
    );
    let remembered = bench.projects.path().join(".cache/ui/projects-pane.json");
    assert_eq!(
        fs::read_to_string(remembered).unwrap(),
        r#"{"closed":["amps"]}"#
    );
    page.reload().await;
    page.wait_for(&format!("{ROWS} === 208")).await;

    // `/` goes to the search field; a word from a project's notes narrows
    // the rows to that project, and Enter selects it.
    page.press("/").await;
    assert_eq!(
        page.eval("document.activeElement.matches('[data-search]')")
            .await,
        true
    );
    page.type_text("germanium").await;
    page.wait_for(&format!("{ROWS} === 1")).await;
    assert_eq!(
        page.eval("document.querySelector('[role=treeitem]').dataset.path")
            .await,
        special
    );
    assert_eq!(
        page.eval("document.querySelector('[role=treeitem] .where').textContent")
            .await,
        "amps/drafts"
    );
    page.press("Enter").await;
    event_where(&mut socket, |event| selected(event, special)).await;

    // Escape brings the tree back, with the closed folder opened onto the
    // selected project, which carries the mark and the keyboard.
    page.press("Escape").await;
    page.wait_for(&format!("{ROWS} === 230")).await;
    assert_eq!(
        page.eval("document.querySelector('[data-search]').value")
            .await,
        ""
    );
    assert_eq!(
        page.eval("document.activeElement.matches('[data-list]')")
            .await,
        true
    );
    assert_eq!(
        page.eval("document.querySelector('[aria-current=true]').dataset.path")
            .await,
        special
    );
    assert_eq!(
        page.eval("document.querySelector('.active').dataset.path")
            .await,
        special
    );

    // Arrow keys move through the tree; Enter selects.
    page.press("ArrowDown").await;
    page.press("Enter").await;
    event_where(&mut socket, |event| {
        selected(event, "amps/drafts/amps drafts 08")
    })
    .await;
    // The page hears of the selection on its own connection, and moves
    // the keyboard's row to it: a key pressed before that is undone.
    page.wait_for(
        "document.querySelector('[aria-current=true]').dataset.path === \
         'amps/drafts/amps drafts 08'",
    )
    .await;
    page.press("ArrowUp").await;
    page.press("ArrowUp").await;
    assert_eq!(
        page.eval("document.querySelector('.active').dataset.path")
            .await,
        "amps/drafts/amps drafts 06"
    );
    // Left goes to the folder, left again closes it, right opens it.
    page.press("ArrowLeft").await;
    assert_eq!(
        page.eval("document.querySelector('.active').dataset.path")
            .await,
        "amps/drafts"
    );
    page.press("ArrowLeft").await;
    page.wait_for(&format!("{ROWS} === 220")).await;
    page.press("ArrowRight").await;
    page.wait_for(&format!("{ROWS} === 230")).await;
    page.press("End").await;
    assert_eq!(
        page.eval("document.querySelector('.active').dataset.path")
            .await,
        "tests/drafts/tests drafts 10"
    );
    page.press("Home").await;
    assert_eq!(
        page.eval("document.querySelector('.active').dataset.path")
            .await,
        "amps"
    );

    // Search by name narrows to a folder's worth, and by part to one.
    page.press("/").await;
    page.type_text("pedals built").await;
    page.wait_for(&format!("{ROWS} === 10")).await;
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[role=treeitem]')]\
             .every((row) => row.dataset.path.startsWith('pedals/built/'))"
        )
        .await,
        true
    );
    page.eval("document.querySelector('[data-search]').select()")
        .await;
    page.type_text("2n50").await;
    page.wait_for(&format!(
        "{ROWS} === 1 && document.querySelector('[role=treeitem]').dataset.path === '{special}'"
    ))
    .await;
    page.eval("document.querySelector('[data-search]').select()")
        .await;
    page.type_text("zzzz").await;
    page.wait_for("document.querySelector('[data-state]').textContent === 'Nothing found.'")
        .await;
    // In the results, down and Enter work from the search field.
    page.eval("document.querySelector('[data-search]').select()")
        .await;
    page.type_text("synth drafts").await;
    page.wait_for(&format!("{ROWS} === 10")).await;
    page.press("ArrowDown").await;
    page.press("ArrowDown").await;
    page.shot("projects-search").await;
    page.press("Enter").await;
    event_where(&mut socket, |event| {
        selected(event, "synth/drafts/synth drafts 03")
    })
    .await;
    page.press("Escape").await;
    page.wait_for(&format!("{ROWS} === 230")).await;

    // A click selects.
    let clicked = "hi-fi/built/hi-fi built 02";
    page.click(&format!("[data-path='{clicked}']")).await;
    event_where(&mut socket, |event| selected(event, clicked)).await;
    page.wait_for(&format!(
        "document.querySelector('[aria-current=true]')?.dataset.path === '{clicked}'"
    ))
    .await;

    // A project with uncommitted changes is marked, and so are the folders
    // it is in.
    let edited = "pedals/built/pedals built 03";
    fs::write(
        store.directory(&path(edited)).join("notes.md"),
        "# Notes\nRebiased.\n",
    )
    .unwrap();
    page.wait_for(&format!(
        "document.querySelector(\"[data-path='{edited}'] .changed\") !== null"
    ))
    .await;
    let marked = page
        .eval("[...document.querySelectorAll('.changed')].map((dot) => dot.parentElement.dataset.path)")
        .await;
    assert_eq!(marked, json!(["pedals", "pedals/built", edited]));
    let foot = page
        .eval("document.querySelector('[data-versions]').textContent")
        .await;
    assert!(foot.as_str().unwrap().starts_with("main"), "{foot}");
    assert!(foot.as_str().unwrap().contains("changed"), "{foot}");

    page.shot("projects-tree").await;

    // A project made elsewhere appears without a reload. The rows that
    // did not change are the nodes they were: a list that is rebuilt
    // while the mouse button is down loses the click.
    page.eval("window.kept = [...document.querySelectorAll('[role=treeitem]')].slice(0, 5)")
        .await;
    store
        .create(&ProjectPath::root(), "newcomer", &Start::Empty)
        .unwrap();
    page.wait_for(&format!("{ROWS} === 231")).await;
    assert_eq!(
        page.eval(
            "window.kept.every((row, index) => \
             row === document.querySelectorAll('[role=treeitem]')[index])"
        )
        .await,
        true
    );

    drop(page);
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_symbol_page_draws_every_symbol_in_every_rotation_on_the_grid() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let count = daudio_core::symbol::library().len();

    let url = format!(
        "http://127.0.0.1:{}/symbols#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1500, 5200).await;
    page.wait_for(&format!(
        "document.querySelectorAll('figure').length === {}",
        count * 4
    ))
    .await;
    assert_eq!(
        page.eval("document.querySelectorAll('figure .symbol path').length > 200")
            .await,
        true
    );

    // Where the page drew each pin, in the grid units of its picture: the
    // rotation the page applies must leave every one on a grid point, where
    // the library says it is.
    let drawn = page
        .eval(
            "[...document.querySelectorAll('figure')].map((figure) => { \
               const picture = figure.querySelector('svg'); \
               const back = picture.getScreenCTM().inverse(); \
               return [figure.dataset.symbol, Number(figure.dataset.rot), \
                 [...figure.querySelectorAll('.pin')].map((pin) => { \
                   const m = back.multiply(pin.getScreenCTM()); \
                   const x = pin.cx.baseVal.value, y = pin.cy.baseVal.value; \
                   return [m.a * x + m.c * y + m.e, m.b * x + m.d * y + m.f]; })]; })",
        )
        .await;
    let library = daudio_core::symbol::library();
    let drawn = drawn.as_array().unwrap();
    assert_eq!(drawn.len(), count * 4);
    for figure in drawn {
        let id = figure[0].as_str().unwrap();
        let rot = figure[1].as_u64().unwrap() as u16;
        let symbol = library.iter().find(|symbol| symbol.id == id).unwrap();
        let pins = figure[2].as_array().unwrap();
        assert_eq!(pins.len(), symbol.pins.len(), "{id}");
        for (pin, at) in symbol.pins.iter().zip(pins) {
            let wanted = symbol.pin_at(pin, rot);
            let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
            assert!(
                (x - wanted[0]).abs() < 1e-3 && (y - wanted[1]).abs() < 1e-3,
                "{id}.{} at {rot} degrees is drawn at ({x}, {y}), not {wanted:?}",
                pin.name
            );
        }
    }
    // No label is drawn outside its picture.
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('figure')].every((figure) => { \
               const box = figure.querySelector('svg').getBoundingClientRect(); \
               return [...figure.querySelectorAll('.labels text')].every((text) => { \
                 const r = text.getBoundingClientRect(); \
                 return r.width === 0 || (r.left >= box.left && r.right <= box.right && \
                   r.top >= box.top && r.bottom <= box.bottom); }); })"
        )
        .await,
        true
    );
    page.shot("symbols").await;
    drop(page);
    server.shutdown().await.unwrap();
}

fn fixture(name: &str) -> String {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/circuits/");
    fs::read_to_string(format!("{file}{name}")).unwrap()
}

/// The pieces of a drawing by key, as the browser serializes them: of the
/// page's canvas, or of a stored picture given as text.
async fn pieces(page: &mut common::browser::Page<'_>, stored: Option<&str>) -> serde_json::Value {
    let source = match stored {
        Some(text) => format!(
            "new DOMParser().parseFromString({}, 'image/svg+xml')",
            serde_json::to_string(text).unwrap()
        ),
        None => "document".to_owned(),
    };
    page.eval(&format!(
        "Object.fromEntries([...({source}).querySelectorAll('.scene > [data-key]')]\
         .map((node) => [node.getAttribute('data-key'), new XMLSerializer().serializeToString(node)]))"
    ))
    .await
}

#[tokio::test]
async fn the_canvas_draws_the_reference_circuits_as_their_stored_pictures() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let names = ["booster", "overdrive", "tube-amp", "power-amp"];
    for name in names {
        let made = store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
        fs::write(
            store.directory(&made).join("circuit.json"),
            fixture(&format!("{name}.json")),
        )
        .unwrap();
    }
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1100, 1000).await;
    page.wait_for("document.querySelector('[data-state]').textContent === 'No project selected.'")
        .await;

    for name in names {
        client::post(&info, "/api/project/select", &json!({ "project": name }))
            .await
            .unwrap();
        let stored = fixture(&format!("pictures/{name}.svg"));
        let count = stored.matches("data-key=").count();
        page.wait_for(&format!(
            "document.querySelector('[data-project]').textContent === '{name}' && \
             document.querySelectorAll('[data-scene] > [data-key]').length === {count}"
        ))
        .await;
        // Piece for piece what the stored picture has, in the same order.
        let drawn = pieces(&mut page, None).await;
        let wanted = pieces(&mut page, Some(&stored)).await;
        assert_eq!(drawn.as_object().unwrap().len(), count, "{name}");
        for (key, piece) in wanted.as_object().unwrap() {
            assert_eq!(drawn[key], *piece, "{name}: {key}");
        }
        let order =
            "[...document.querySelectorAll('[data-scene] > [data-key]')].map((n) => n.dataset.key)";
        let keys: Vec<String> = stored
            .lines()
            .filter_map(|line| {
                line.split("data-key=\"")
                    .nth(1)?
                    .split('"')
                    .next()
                    .map(str::to_owned)
            })
            .collect();
        assert_eq!(page.eval(order).await, json!(keys), "{name}");
        // The backend's own picture of it, made with no page, has the
        // canvas's pieces: the same keys, the same markup.
        let circuit = Circuit::from_json(&fixture(&format!("{name}.json"))).unwrap();
        let sheet = Sheet {
            stage: None,
            palette: PAPER,
            title: None,
        };
        let backend = render::picture(&circuit, &sheet).unwrap();
        assert_eq!(
            pieces(&mut page, Some(&backend.svg)).await,
            drawn,
            "{name}: the backend's picture is not the canvas's"
        );
        // The whole circuit is in view, and the drawing has a size.
        assert_eq!(
            page.eval(
                "(() => { const c = document.querySelector('[data-canvas]').getBoundingClientRect(); \
                 const s = document.querySelector('[data-scene]').getBoundingClientRect(); \
                 return s.width > 200 && s.left >= c.left - 1 && s.right <= c.right + 1 && \
                   s.top >= c.top - 1 && s.bottom <= c.bottom + 1; })()"
            )
            .await,
            true,
            "{name} is not fitted to the pane"
        );
        assert_eq!(
            page.eval("document.querySelector('[data-problems]').textContent")
                .await,
            ""
        );
        page.shot(&format!("canvas-{name}")).await;
    }
    drop(page);
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_canvas_redraws_only_what_changed_and_shows_what_it_is_pointed_at() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    let file = store.directory(&made).join("circuit.json");
    fs::write(&file, fixture("booster.json")).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "booster" }),
    )
    .await
    .unwrap();

    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1100, 700).await;
    let all = "[...document.querySelectorAll('[data-scene] > [data-key]')]";
    page.wait_for(&format!("{all}.length === 22")).await;
    assert_eq!(
        page.eval("document.querySelectorAll('.changed').length")
            .await,
        0
    );

    // Every piece is marked; then one value changes on disk.
    page.eval(&format!("{all}.forEach((node) => {{ node.old = true; }})"))
        .await;
    let changed = fixture("booster.json").replace("\"value\": \"10k\"", "\"value\": \"22k\"");
    fs::write(&file, &changed).unwrap();
    page.wait_for(
        "document.querySelector(\"[data-key='component:R2'] .val\")?.textContent === '22k'",
    )
    .await;
    // Only that component's piece is a new node, and it is the one lit.
    let new = format!("{all}.filter((node) => !node.old).map((node) => node.dataset.key)");
    assert_eq!(page.eval(&new).await, json!(["component:R2"]));
    assert_eq!(
        page.eval("[...document.querySelectorAll('.changed')].map((node) => node.dataset.key)")
            .await,
        json!(["component:R2"])
    );
    assert_eq!(page.eval(&format!("{all}.length")).await, 22);

    // A component removed and a wire moved: those pieces, and the frame
    // that shrinks around what is left, and nothing else.
    page.eval(&format!("{all}.forEach((node) => {{ node.old = true; }})"))
        .await;
    let mut circuit: serde_json::Value = serde_json::from_str(&changed).unwrap();
    circuit["components"]
        .as_array_mut()
        .unwrap()
        .retain(|c| c["ref"] != "C3");
    circuit["nets"]
        .as_array_mut()
        .unwrap()
        .retain(|n| n["name"] != "sw");
    let switch = circuit["components"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["ref"] == "SW1");
    switch.unwrap()["pins"]["2"] = json!("out");
    fs::write(&file, circuit.to_string()).unwrap();
    page.wait_for("document.querySelector(\"[data-key='component:C3']\") === null")
        .await;
    page.wait_for(&format!("{new}.length >= 2")).await;
    assert_eq!(page.eval(&new).await, json!(["stage:out", "net:out"]));
    // The page says what is wrong with the file as it now stands.
    let problems = page
        .eval("document.querySelector('[data-problems]').textContent")
        .await;
    assert_eq!(problems, "");

    // Hovering a component shows what it is.
    page.hover("[data-key='component:Q1'] .hit").await;
    page.wait_for("!document.querySelector('[data-info]').hidden")
        .await;
    let shown = page
        .eval("document.querySelector('[data-info]').innerText")
        .await;
    let shown = shown.as_str().unwrap();
    for word in [
        "Q1",
        "npn",
        "QN_SMALL",
        "2N5088",
        "Gain stage",
        "pin c",
        "gnd",
    ] {
        assert!(shown.contains(word), "no `{word}` in: {shown}");
    }

    // Pointing at a stage by its name brings it into view: the view is
    // then narrower than the whole and holds the stage.
    let view = "document.querySelector('[data-canvas]').viewBox.baseVal";
    let whole = page.eval(&format!("{view}.width")).await.as_f64().unwrap();
    let left = page.eval(&format!("{view}.x")).await.as_f64().unwrap();
    let shown = client::post(&info, "/api/circuit/show", &json!({ "target": "volume" }))
        .await
        .unwrap();
    assert_eq!(shown["key"], "stage:out");
    page.wait_for(&format!(
        "{view}.width < {whole} - 1 || Math.abs({view}.x - {left}) > 0.5"
    ))
    .await;
    assert_eq!(
        page.eval(&format!(
            "(() => {{ const v = {view}; \
             const s = document.querySelector(\"[data-key='stage:out'] rect\"); \
             const x = s.x.baseVal.value, y = s.y.baseVal.value; \
             return v.x <= x && v.y <= y && v.x + v.width >= x + s.width.baseVal.value && \
               v.y + v.height >= y + s.height.baseVal.value; }})()"
        ))
        .await,
        true
    );
    // A component pointed at is lit and described.
    client::post(&info, "/api/circuit/show", &json!({ "target": "RV1" }))
        .await
        .unwrap();
    page.wait_for(
        "document.querySelector(\"[data-key='component:RV1']\").classList.contains('changed')",
    )
    .await;
    page.wait_for("document.querySelector('[data-info]').innerText.includes('Volume')")
        .await;
    assert!(
        client::post(&info, "/api/circuit/show", &json!({ "target": "Q9" }))
            .await
            .is_err()
    );

    // F fits the whole again.
    page.press("f").await;
    page.wait_for(&format!("Math.abs({view}.width - {whole}) < 4"))
        .await;

    // A file that cannot be read says so, and is drawn again once it can.
    fs::write(&file, "{\"format\": 1, \"components\": [").unwrap();
    page.wait_for("document.querySelector('[data-state]').textContent.startsWith('The circuit cannot be read')")
        .await;
    assert_eq!(page.eval(&format!("{all}.length")).await, 0);
    fs::write(&file, fixture("booster.json")).unwrap();
    page.wait_for(&format!("{all}.length === 22")).await;
    drop(page);
    server.shutdown().await.unwrap();
}

/// Whether there is an ngspice to make a simulation with; said when not.
fn ngspice() -> bool {
    let found = daudio_server::sim::Ngspice::at("ngspice".into()).is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice on this computer");
    }
    found
}

#[tokio::test]
async fn the_canvas_shows_what_a_run_at_rest_found_and_marks_it_stale_after_an_edit() {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    let file = store.directory(&made).join("circuit.json");
    fs::write(&file, fixture("booster.json")).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let select = json!({ "project": "booster" });
    client::post(&info, "/api/project/select", &select)
        .await
        .unwrap();
    let url = |page: &str| format!("http://127.0.0.1:{}/{page}#token={}", info.port, info.token);
    let rest = json!({ "settings": { "name": "rest", "kind": "op" } });
    let edit = |ops: serde_json::Value| {
        let info = info.clone();
        async move {
            client::post(&info, "/api/circuit/edit", &json!({ "ops": ops }))
                .await
                .unwrap()
        }
    };

    let mut page = browser.open(&url("circuit"), 1100, 700).await;
    page.wait_for("document.querySelectorAll('[data-scene] > [data-key]').length === 22")
        .await;
    // Before any run there is nothing over the drawing and nothing to show.
    let readings = "[...document.querySelectorAll('[data-overlay] > .reading')]";
    assert_eq!(page.eval(&format!("{readings}.length")).await, 0);
    assert_eq!(
        page.eval("document.querySelector('[data-voltages]').hidden")
            .await,
        true
    );

    // A run at rest: its voltages lie over the nets, and the page says
    // which run they are from.
    let report = client::post(&info, "/api/sim/run", &rest).await.unwrap();
    let volts = |report: &serde_json::Value, net: &str| -> f64 {
        let nets = &report["tables"][0];
        assert_eq!(nets["name"], "nets");
        let row = nets["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|name| name == net)
            .unwrap();
        nets["columns"][0]["values"][row].as_f64().unwrap()
    };
    // The booster as it stands gives its transistor too much base current
    // for its 10k: it rests saturated, and the run says so.
    let collector = volts(&report, "c");
    assert!(collector < 0.2, "the collector: {collector}");
    let warning = report["warnings"][0]["message"].as_str().unwrap();
    assert!(warning.starts_with("Q1 is saturated: "), "{warning}");
    page.wait_for(&format!("{readings}.length > 0")).await;
    let keys = page
        .eval(&format!("{readings}.map((node) => node.dataset.key)"))
        .await;
    // Every net that is drawn and was measured, but the ground.
    assert_eq!(
        keys,
        json!([
            "reading:net:b",
            "reading:net:c",
            "reading:net:in",
            "reading:net:o",
            "reading:net:out",
            "reading:net:sw",
            "reading:net:vcc"
        ])
    );
    let said = "document.querySelector('[data-results]').textContent";
    let line = page.eval(said).await;
    let line = line.as_str().unwrap();
    assert!(line.starts_with("from rest, "), "{line}");
    assert!(
        line.ends_with("· 1 warning") && !line.contains("stale"),
        "{line}"
    );
    // The warning is marked on the transistor, and says what it is.
    page.wait_for("document.querySelector(\"[data-overlay] > [data-key='warning:Q1']\") !== null")
        .await;
    let panel = "document.querySelector('[data-info]').innerText";
    page.hover("[data-key='warning:Q1'] .sign").await;
    page.wait_for(&format!("{panel}.includes('Q1 is saturated')"))
        .await;
    page.shot("results-warning").await;
    let text = |net: &str| {
        format!("document.querySelector(\"[data-key='reading:net:{net}'] .volts\").textContent")
    };
    assert_eq!(page.eval(&text("vcc")).await, "9.00 V");
    assert_eq!(
        page.eval(&text("c")).await,
        format!("{:.0} mV", collector * 1e3).as_str()
    );

    // They are not all shown until asked for; one shows under the pointer.
    let shown = |net: &str| {
        format!(
            "getComputedStyle(document.querySelector(\"[data-key='reading:net:{net}'] .volts\")).display"
        )
    };
    assert_eq!(page.eval(&shown("c")).await, "none");
    page.hover_on_path("[data-key='reading:net:c'] path.reach", 0.1)
        .await;
    page.wait_for(&format!("{} !== 'none'", shown("c"))).await;
    assert_eq!(page.eval(&shown("vcc")).await, "none");
    page.wait_for(&format!("{panel}.includes('at rest')")).await;
    let about = page.eval(panel).await;
    assert!(
        about
            .as_str()
            .unwrap()
            .contains(&format!("{:.0} mV", collector * 1e3)),
        "{about}"
    );
    page.shot("results-hover").await;
    page.click("[data-voltages]").await;
    page.wait_for(&format!("{} !== 'none'", shown("vcc"))).await;
    assert_eq!(
        page.eval("document.querySelector('[data-voltages]').getAttribute('aria-pressed')")
            .await,
        "true"
    );
    page.shot("results-all").await;

    // A component under the pointer says what it carries and dissipates.
    page.hover("[data-key='component:R2'] .hit").await;
    page.wait_for(&format!("{panel}.includes('dissipates')"))
        .await;
    let about = page.eval(panel).await;
    let about = about.as_str().unwrap();
    let through = (9.0 - collector) / 10e3;
    for word in [
        format!("{:.0} µA", through * 1e6),
        format!("{:.2} mW", through * through * 10e3 * 1e3),
        format!("c, {:.0} mV", collector * 1e3),
    ] {
        assert!(about.contains(&word), "no `{word}` in: {about}");
    }

    // Moving a part changes nothing that was measured: not stale.
    edit(json!([{ "op": "move", "item": "R2", "at": [22, 14] }])).await;
    page.wait_for("document.querySelector(\"[data-key='component:R2']\").innerHTML.includes('22')")
        .await;
    assert_eq!(
        page.eval("document.querySelector('[data-overlay]').classList.contains('stale')")
            .await,
        false
    );

    // A change to the circuit itself: what is shown is of another circuit,
    // and says so.
    edit(json!([{ "op": "set", "ref": "R1", "field": "value", "value": "6.8M" }])).await;
    page.wait_for("document.querySelector('[data-overlay]').classList.contains('stale')")
        .await;
    let line = page.eval(said).await;
    assert!(
        line.as_str()
            .unwrap()
            .contains("stale: the circuit has changed since"),
        "{line}"
    );
    // The old numbers stay, marked.
    assert_eq!(
        page.eval(&text("c")).await,
        format!("{:.0} mV", collector * 1e3).as_str()
    );
    page.hover("[data-key='component:R2'] .hit").await;
    page.wait_for(&format!("{panel}.includes('dissipates (stale)')"))
        .await;
    page.shot("results-stale").await;

    // Run again: fresh, and with less base current the transistor works,
    // so the mark on it is gone.
    let report = client::post(&info, "/api/sim/run", &rest).await.unwrap();
    let collector = volts(&report, "c");
    assert!(
        (1.0..8.0).contains(&collector),
        "the collector: {collector}"
    );
    assert!(report.get("warnings").is_none(), "{report}");
    page.wait_for("!document.querySelector('[data-overlay]').classList.contains('stale')")
        .await;
    page.wait_for("document.querySelector(\"[data-overlay] > [data-key='warning:Q1']\") === null")
        .await;
    let line = page.eval(said).await;
    let line = line.as_str().unwrap();
    assert!(
        !line.contains("warning") && !line.contains("stale"),
        "{line}"
    );
    assert_eq!(
        page.eval(&text("c")).await,
        format!("{collector:.2} V").as_str()
    );
    page.shot("results-fresh").await;

    // The analysis pane has the same run: what it said, and what the
    // probes the circuit has read.
    let mut page = browser.open(&url("analysis"), 700, 500).await;
    page.wait_for("document.querySelectorAll('[data-probes] tr').length === 2")
        .await;
    assert_eq!(
        page.eval("document.querySelector('[data-run]').textContent")
            .await,
        "rest: operating point"
    );
    let probe = page
        .eval("document.querySelector(\"[data-probes] tr[data-probe='ic'] td\").textContent")
        .await;
    assert!(probe.as_str().unwrap().ends_with("µA"), "{probe}");
    let lines = page
        .eval("document.querySelector('[data-report]').innerText")
        .await;
    let lines = lines.as_str().unwrap();
    assert!(
        lines.contains("supplies: 9V at 9.00 V") && lines.contains("nets: b "),
        "{lines}"
    );
    page.shot("results-analysis").await;
    server.shutdown().await.unwrap();
}
