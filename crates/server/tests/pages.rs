//! The pages, in a real browser without a window.

mod common;

use std::fs;

use common::browser::Browser;
use common::{Bench, connect, event_where, git, path};
use daudio_core::circuit::Circuit;
use daudio_core::scene::{DARK, PAPER, Sheet};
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
    // The page hears of a selection on its own connection, after or before
    // this test does on its: it moves the keyboard's row there and scrolls
    // to it, so what is pressed or clicked next waits for that.
    page.wait_for(&format!(
        "document.querySelector('[aria-current=true]')?.dataset.path === '{}'",
        special
    ))
    .await;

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
    // The page hears of a selection on its own connection, after or before
    // this test does on its: it moves the keyboard's row there and scrolls
    // to it, so what is pressed or clicked next waits for that.
    page.wait_for(&format!(
        "document.querySelector('[aria-current=true]')?.dataset.path === '{}'",
        "synth/drafts/synth drafts 03"
    ))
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

    shares_the_tokens(&mut page).await;
    // The line of versions is a lamp, lit amber while something is not
    // committed.
    assert_eq!(
        page.eval("document.querySelector('[data-versions]').dataset.lamp")
            .await,
        "warn"
    );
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
async fn the_projects_pane_shows_the_newest_answer_and_enter_is_for_what_was_typed() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    for name in ["alpha", "beta"] {
        store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
    }
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    Versions::new(store.repository().clone(), git())
        .commit(None, Some("Two projects"))
        .unwrap();
    let create = |name: &'static str| {
        let info = info.clone();
        async move {
            let op = daudio_core::ProjectOp::Create {
                name: name.into(),
                folder: ProjectPath::root(),
                template: None,
                from: None,
            };
            client::post(
                &info,
                "/api/projects/op",
                &serde_json::to_value(&op).unwrap(),
            )
            .await
            .unwrap();
        }
    };

    let url = format!(
        "http://127.0.0.1:{}/projects#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 230, 900).await;
    page.wait_for(&format!("{ROWS} === 2")).await;
    page.wait_for("document.querySelector('[data-versions]').textContent !== ''")
        .await;

    // The next answer of each kind named in `hold` reaches the page only
    // when the test lets it: it is the backend's answer of that moment,
    // kept back.
    page.eval(
        "(() => { const real = window.fetch; window.hold = {}; window.holding = 0; window.let_go = 0; \
         window.waiting = []; \
         window.fetch = async (...given) => { \
           const answer = await real(...given); \
           const path = new URL(String(given[0]?.url ?? given[0]), location.href).pathname; \
           if (window.hold[path]) { delete window.hold[path]; \
             window.holding += 1; await new Promise((done) => window.waiting.push(done)); window.let_go += 1; } \
           return answer; }; return true; })()",
    )
    .await;
    page.eval("window.hold = { '/api/projects': true, '/api/versions': true }, true")
        .await;
    create("gamma").await;
    // Both answers are in hand and held: they say three projects.
    page.wait_for("window.holding === 2").await;
    create("delta").await;
    let names = "[...document.querySelectorAll('[role=treeitem]')].map((row) => row.dataset.path).join(' ')";
    page.wait_for(&format!("{names} === 'alpha beta delta gamma'"))
        .await;
    let status = client::get(&info, "/api/versions").await.unwrap();
    let count = status["changes"].as_array().unwrap().len();
    let versions = "document.querySelector('[data-versions]').textContent";
    page.wait_for(&format!("{versions}.includes('{count} changed')"))
        .await;
    // The older answers arrive now, and change nothing.
    assert_eq!(page.eval("window.let_go").await, 0);
    page.eval("window.waiting.forEach((done) => done()), true")
        .await;
    page.wait_for("window.let_go === 2").await;
    two_frames(&mut page).await;
    assert_eq!(page.eval(names).await, "alpha beta delta gamma");
    assert!(
        page.eval(versions)
            .await
            .as_str()
            .unwrap()
            .contains(&format!("{count} changed"))
    );

    // Enter in the same instant as the last letter, before the list has
    // been searched: it is for what was typed, not for the row that
    // happened to be first.
    assert_eq!(
        client::get(&info, "/api/state").await.unwrap()["project"],
        json!(null)
    );
    page.eval(
        "(() => { const search = document.querySelector('[data-search]'); search.focus(); \
         search.value = 'beta'; search.dispatchEvent(new Event('input', { bubbles: true })); \
         search.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })); \
         return true; })()",
    )
    .await;
    page.wait_for("document.querySelector('[aria-current=true]')?.dataset.path === 'beta'")
        .await;
    assert_eq!(
        client::get(&info, "/api/state").await.unwrap()["project"],
        "beta"
    );
    // And once the list is of what was typed, Enter is the row's as ever.
    page.eval(
        "(() => { const search = document.querySelector('[data-search]'); search.value = 'gamma'; \
         search.dispatchEvent(new Event('input', { bubbles: true })); return true; })()",
    )
    .await;
    page.wait_for(&format!("{names} === 'gamma'")).await;
    page.press("Enter").await;
    page.wait_for("document.querySelector('[aria-current=true]')?.dataset.path === 'gamma'")
        .await;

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

/// The schematic is switched between its two arrangements with a part
/// picked, which stays picked: by the button, by its key and by a
/// command. The single sheet is the stored picture piece for piece, has
/// no frames, and is what the pane shows the project as the next time.
/// `/sheet` is that sheet alone, and a pick there reaches the others.
#[tokio::test]
async fn the_schematic_is_switched_to_a_single_sheet_with_a_part_picked() {
    use daudio_core::circuit::Arrangement;
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    for (name, text) in [
        ("overdrive", fixture("overdrive.json")),
        // One that keeps no single sheet: it has that drawing all the
        // same, and nothing is written for it.
        ("bare", {
            let mut bare = Circuit::from_json(&fixture("booster.json")).unwrap();
            bare.single = None;
            bare.to_json()
        }),
    ] {
        let made = store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
        fs::write(store.directory(&made).join("circuit.json"), text).unwrap();
    }
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let mut socket = connect(&server).await;
    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let selected = "document.querySelector(\"[data-scene] > [data-key='component:R4']\")?.classList\
                    .contains('selected') === true";
    let frames = "document.querySelectorAll(\"[data-scene] > [data-key^='stage:']\").length";
    let pressed = "document.querySelector('[data-single]').getAttribute('aria-pressed')";
    {
        let mut page = browser.open(&url, 1200, 800).await;
        page.wait_for("document.querySelector(\"[data-key='component:R4']\") !== null")
            .await;
        assert_eq!(page.eval("window.daudioCanvas.sheet()").await, "staged");
        assert_eq!(page.eval(pressed).await, "false");
        assert_eq!(page.eval(frames).await, 5);
        page.click("[data-key='component:R4'] .hit").await;
        page.wait_for(selected).await;
        let staged = pieces(&mut page, None).await;

        // The button: the single sheet, piece for piece the stored one.
        page.click("[data-single]").await;
        let stored = fixture("pictures/overdrive-single.svg");
        let count = stored.matches("data-key=").count();
        page.wait_for(&format!(
            "window.daudioCanvas.sheet() === 'single' && {frames} === 0 && \
             document.querySelectorAll('[data-scene] > [data-key]').length === {count}"
        ))
        .await;
        page.wait_for(selected).await;
        assert_eq!(
            page.eval("window.daudioCanvas.pinned()").await,
            json!({ "ref": "R4" })
        );
        assert_eq!(page.eval(pressed).await, "true");
        assert_eq!(
            page.eval("document.querySelector('[data-canvas]').dataset.arranged")
                .await,
            "single"
        );
        let drawn = pieces(&mut page, None).await;
        let wanted = pieces(&mut page, Some(&stored)).await;
        for (key, piece) in wanted.as_object().unwrap() {
            // What is picked carries its mark in the page.
            if key != "component:R4" {
                assert_eq!(drawn[key], *piece, "{key}");
            }
        }
        // The same parts, in other places, with the nets between the
        // stages drawn.
        assert_ne!(drawn["component:C9"], staged["component:C9"]);
        assert!(
            drawn["net:o1"].as_str().unwrap().contains("<line")
                || drawn["net:o1"].as_str().unwrap().contains("<path")
        );
        page.shot("single-sheet").await;

        // Its key puts it back, with the part still picked.
        page.press("1").await;
        page.wait_for(&format!(
            "window.daudioCanvas.sheet() === 'staged' && {frames} === 5"
        ))
        .await;
        page.wait_for(selected).await;
        let again = pieces(&mut page, None).await;
        assert_eq!(again["component:C9"], staged["component:C9"]);

        // A command asks for the sheet, from another view too, and for
        // a piece in it.
        page.press("b").await;
        page.wait_for("window.daudioCanvas.view() === 'board'")
            .await;
        assert_eq!(
            page.eval("document.querySelector('[data-single]').hidden")
                .await,
            true
        );
        let shown = client::post(
            &info,
            "/api/circuit/show",
            &json!({ "sheet": "single", "target": "Q2" }),
        )
        .await
        .unwrap();
        assert_eq!(shown["sheet"], "single");
        page.wait_for(&format!(
            "window.daudioCanvas.view() === 'schematic' && \
             window.daudioCanvas.sheet() === 'single' && {frames} === 0 && \
             document.querySelector(\"[data-key='component:Q2']\") !== null"
        ))
        .await;
        assert!(
            client::post(&info, "/api/circuit/show", &json!({ "sheet": "folded" }))
                .await
                .is_err()
        );
    }

    // The next time, the project is looked at as it was left.
    {
        let mut page = browser.open(&url, 1200, 800).await;
        page.wait_for(&format!(
            "window.daudioCanvas.sheet() === 'single' && {frames} === 0 && \
             document.querySelector(\"[data-key='component:R4']\") !== null"
        ))
        .await;
    }

    // The sheet's own page: that drawing and no other view, and what is
    // picked there is told to the other panes as its own.
    {
        let sheet = format!("http://127.0.0.1:{}/sheet#token={}", info.port, info.token);
        let mut page = browser.open(&sheet, 900, 600).await;
        page.wait_for(&format!(
            "window.daudioCanvas.sheet() === 'single' && {frames} === 0 && \
             document.querySelector(\"[data-key='component:R4']\") !== null"
        ))
        .await;
        assert_eq!(page.eval("document.title").await, "Single sheet");
        assert_eq!(
            page.eval(
                "[document.querySelector('[data-views]').hidden, \
                 document.querySelector('[data-single]').hidden]"
            )
            .await,
            json!([true, true])
        );
        page.press("b").await;
        page.press("1").await;
        client::post(
            &info,
            "/api/circuit/show",
            &json!({ "view": "board", "sheet": "staged" }),
        )
        .await
        .unwrap();
        page.click("[data-key='component:R4'] .hit").await;
        page.wait_for(selected).await;
        assert_eq!(
            page.eval("[window.daudioCanvas.view(), window.daudioCanvas.sheet()]")
                .await,
            json!(["schematic", "single"])
        );
        let told = event_where(
            &mut socket,
            |event| matches!(event, Event::Highlight { from, .. } if from == "sheet"),
        )
        .await;
        assert!(
            matches!(&told, Event::Highlight { devices, .. } if devices == &["R4".to_owned()]),
            "{told:?}"
        );
        // A pick from the circuit's pane is shown here.
        client::post(
            &info,
            "/api/circuit/highlight",
            &json!({ "project": "overdrive", "refs": ["Q1"], "from": "circuit" }),
        )
        .await
        .unwrap();
        page.wait_for(
            "document.querySelector(\"[data-key='component:Q1']\")?.classList.contains('picked') === true",
        )
        .await;
    }

    // A circuit that keeps no single sheet is drawn as one all the same,
    // reads well, and is not written until that drawing is changed.
    let file = store
        .directory(&"bare".parse::<ProjectPath>().unwrap())
        .join("circuit.json");
    let before = fs::read_to_string(&file).unwrap();
    let answer = client::get(&info, "/api/circuit?project=bare&sheet=single")
        .await
        .unwrap();
    assert_eq!(answer["arrangement"], "single");
    assert_eq!(answer["kept"], false);
    assert_eq!(answer["lint"], json!([]));
    let bare = Circuit::from_json(&before).unwrap();
    assert_eq!(
        answer["scene"],
        serde_json::to_value(daudio_core::scene::Scene::of(
            &bare.arranged(Arrangement::Single)
        ))
        .unwrap()
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    assert!(
        client::get(&info, "/api/circuit?project=bare&sheet=folded")
            .await
            .is_err()
    );
    let moved = client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "project": "bare", "ops": [{ "op": "rotate", "item": "R1", "rot": 90, "sheet": "single" }] }),
    )
    .await
    .unwrap();
    assert_eq!(
        moved["changes"],
        json!(["R1 is turned 90, on the single sheet"])
    );
    let after = Circuit::from_json(&fs::read_to_string(&file).unwrap()).unwrap();
    assert!(after.single.is_some());
    // The staged drawing is as it was, and the single one is the one
    // that was shown, with that part turned.
    let mut staged = after.clone();
    staged.single = None;
    assert_eq!(staged.to_json(), before);
    let kept = client::get(&info, "/api/circuit?project=bare&sheet=single")
        .await
        .unwrap();
    assert_eq!(kept["kept"], true);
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
        // The whole circuit is in view, and the drawing has a size. The
        // view is set on a frame of its own, which is waited for.
        let fitted = "(() => { const c = document.querySelector('[data-canvas]').getBoundingClientRect(); \
             const s = document.querySelector('[data-scene]').getBoundingClientRect(); \
             return s.width > 200 && s.left >= c.left - 1 && s.right <= c.right + 1 && \
               s.top >= c.top - 1 && s.bottom <= c.bottom + 1; })()";
        page.wait_for(fitted).await;
        assert_eq!(
            page.eval(fitted).await,
            true,
            "{name} is not fitted to the pane: {}",
            page.eval(
                "(() => { const c = document.querySelector('[data-canvas]').getBoundingClientRect(); \
                 const s = document.querySelector('[data-scene]').getBoundingClientRect(); \
                 return [c.left, c.top, c.right, c.bottom, s.left, s.top, s.right, s.bottom].join(' '); })()"
            )
            .await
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
async fn the_canvas_draws_a_circuit_with_control_characters_and_takes_no_error_into_the_page() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    // A part and a control's name with characters no drawing can hold.
    let mut booster: serde_json::Value = serde_json::from_str(&fixture("booster.json")).unwrap();
    for component in booster["components"].as_array_mut().unwrap() {
        if component["ref"] == "Q1" {
            component["part"] = json!("2N\u{1}50\u{1b}88");
        }
    }
    for control in booster["controls"].as_array_mut().unwrap() {
        control["name"] = json!(format!("{}\u{7}", control["name"].as_str().unwrap()));
    }
    let made = store
        .create(&ProjectPath::root(), "spoiled", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        booster.to_string(),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1100, 1000).await;
    page.wait_for("document.querySelector('[data-state]').textContent === 'No project selected.'")
        .await;
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "spoiled" }),
    )
    .await
    .unwrap();
    // Every piece the booster has is drawn, the part's among them with
    // what of its name can be shown, and what is wrong is said.
    let count = fixture("pictures/booster.svg").matches("data-key=").count();
    page.wait_for(&format!(
        "document.querySelectorAll('[data-scene] > [data-key]').length === {count}"
    ))
    .await;
    let none = "document.querySelectorAll('parsererror, .unread').length";
    assert_eq!(page.eval(none).await, 0);
    assert_eq!(
        page.eval("document.querySelector('[data-scene]').textContent.includes('2N5088')")
            .await,
        true
    );
    page.wait_for(
        "document.querySelector('[data-problems]').textContent === '3 problems' && \
         document.querySelector('[data-problems]').title.includes('Q1.part: holds a control character (U+0001)')",
    )
    .await;

    // And a piece that is no SVG, whoever made it, is an empty group in
    // the page and not the browser's message about it.
    let read = |svg: &str| {
        format!(
            "import('./lib/piece.js').then(({{ piece }}) => {{ const node = piece({}); \
             return [node.namespaceURI, node.localName, node.getAttribute('class'), \
               node.childNodes.length, node.ownerDocument === document, \
               node.querySelectorAll('parsererror').length]; }})",
            json!(svg)
        )
    };
    let svg = "http://www.w3.org/2000/svg";
    for ill in [
        "<g data-key=\"x\"><text>a\u{1}b</text></g>",
        "<g><text>open",
        "<g>&nbsp;</g>",
        "",
        "words and no element",
    ] {
        assert_eq!(
            page.eval(&read(ill)).await,
            json!([svg, "g", "unread", 0, true, 0]),
            "{ill:?}"
        );
    }
    assert_eq!(
        page.eval(&read("<g class=\"wire\"><path d=\"M0 0L1 1\"/></g>"))
            .await,
        json!([svg, "g", "wire", 1, true, 0])
    );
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
    // Its other drawing has no place for what is gone either.
    circuit["single"]["components"]
        .as_array_mut()
        .unwrap()
        .retain(|c| c["ref"] != "C3");
    circuit["single"]["nets"]
        .as_array_mut()
        .unwrap()
        .retain(|n| n["name"] != "sw");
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

#[tokio::test]
async fn the_canvas_links_a_part_to_its_datasheet_and_its_references() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("booster.json"),
    )
    .unwrap();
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
    page.wait_for("document.querySelectorAll('[data-scene] > [data-key]').length === 22")
        .await;

    // Q1 is a 2N5088, which the catalogue has. The seed's names its
    // maker's sheet; this catalogue's owner has taken that out, so
    // there is nothing to read yet.
    client::post(
        &info,
        "/api/parts/edit",
        &json!({ "id": "2N5088", "change": { "datasheet": "" } }),
    )
    .await
    .unwrap();
    page.hover("[data-key='component:Q1'] .hit").await;
    page.wait_for("!document.querySelector('[data-info]').hidden")
        .await;
    assert_eq!(
        page.eval("document.querySelectorAll('[data-info] a').length")
            .await,
        0
    );

    // Its datasheet is recorded, from a file on this computer, and the
    // panel that is open links to it without being asked again.
    let sheet = "https://www.example.com/datasheets/2n5088.pdf";
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/refs/small-signal-npn.txt"
    );
    let added = client::post(
        &info,
        "/api/refs/add",
        &json!({ "address": sheet, "what": "datasheet", "part": "2N5088", "file": file,
                 "title": "2N5088 small-signal NPN transistor" }),
    )
    .await
    .unwrap();
    assert_eq!(added["reference"]["kept"], "database");
    page.wait_for("document.querySelectorAll('[data-info] a').length === 1")
        .await;
    let link = page
        .eval(
            "(() => { const a = document.querySelector('[data-info] a'); \
             return [a.previousSibling === null ? a.parentElement.previousElementSibling.textContent : '', \
             a.href, a.textContent, a.target, a.rel, getComputedStyle(a).pointerEvents]; })()",
        )
        .await;
    assert_eq!(
        link,
        json!([
            "datasheet",
            sheet,
            "www.example.com",
            "_blank",
            "noreferrer noopener",
            "auto"
        ])
    );

    // Something else to read about the part is a link by its title.
    let note = "https://www.example.org/notes/low-noise-transistors";
    client::post(
        &info,
        "/api/refs/add",
        &json!({ "address": note, "what": "article", "part": "2N5088",
                 "title": "Choosing a low-noise transistor" }),
    )
    .await
    .unwrap();
    page.wait_for("document.querySelectorAll('[data-info] a').length === 2")
        .await;
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-info] a')].map((a) => \
             [a.parentElement.previousElementSibling.textContent, a.textContent, a.href])"
        )
        .await,
        json!([
            ["datasheet", "www.example.com", sheet],
            ["article", "Choosing a low-noise transistor", note]
        ])
    );
    page.shot("canvas-datasheet").await;

    // A component whose part the catalogue does not have links nowhere.
    page.hover("[data-key='component:R1'] .hit").await;
    page.wait_for("document.querySelector('[data-info]').innerText.includes('R1')")
        .await;
    assert_eq!(
        page.eval("document.querySelectorAll('[data-info] a').length")
            .await,
        0
    );

    // What the backend answers for the project is what the panel showed.
    let linked = client::get(&info, "/api/refs?project=booster")
        .await
        .unwrap();
    assert_eq!(linked["components"]["Q1"]["datasheet"], sheet);
    assert_eq!(
        linked["components"]["Q1"]["references"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(linked["references"], json!([]));
}

/// Waits for the page to have drawn two frames.
async fn two_frames(page: &mut common::browser::Page<'_>) {
    page.eval(
        "new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))",
    )
    .await;
}

/// The canvas's view box as four numbers; what is not a number is null.
async fn view_box(page: &mut common::browser::Page<'_>) -> Vec<Option<f64>> {
    let view = page
        .eval(
            "document.querySelector('[data-canvas]').getAttribute('viewBox').split(' ')\
             .map((part) => (Number.isFinite(Number(part)) ? Number(part) : null))",
        )
        .await;
    view.as_array()
        .unwrap()
        .iter()
        .map(serde_json::Value::as_f64)
        .collect()
}

/// Whether two views are one: fitting a view into the pane it already
/// fits works it out again, to the last digit or two.
fn same_view(one: &[Option<f64>], other: &[Option<f64>]) -> bool {
    one.len() == 4
        && other.len() == 4
        && one.iter().zip(other).all(|pair| match pair {
            (Some(a), Some(b)) => (a - b).abs() < 1e-9,
            _ => false,
        })
}

#[tokio::test]
async fn the_canvas_keeps_its_names_and_its_view_through_what_goes_wrong() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    // The booster with a second control, whose reference begins as the
    // first one's does.
    let circuit = fixture("booster.json")
        .replace(
            r#"    {"ref": "RV1", "kind": "potentiometer""#,
            r#"    {"ref": "RV10", "kind": "potentiometer", "value": "10k lin", "pins": {"1": "gnd", "2": "out", "3": "o"}, "stage": "out", "at": [48, 20], "rot": 270},
    {"ref": "RV1", "kind": "potentiometer""#,
        )
        .replace(
            r#"    {"ref": "RV1", "name": "Volume", "setting": 0.7}"#,
            r#"    {"ref": "RV1", "name": "Volume", "setting": 0.7},
    {"ref": "RV10", "name": "Bright", "setting": 0.2}"#,
        );
    assert!(circuit.contains("RV10") && circuit.contains("Bright"));
    fs::write(store.directory(&made).join("circuit.json"), circuit).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    select(&info, "booster").await;

    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1100, 700).await;
    // The page's connections are kept where the test can close one.
    page.before_load(
        "window.sockets = []; window.WebSocket = class extends WebSocket { \
         constructor(...given) { super(...given); window.sockets.push(this); } };",
    )
    .await;
    page.reload().await;
    page.wait_for("window.sockets?.length === 1 && document.querySelector(\"[data-key='component:RV10']\") !== null")
        .await;
    two_frames(&mut page).await;

    // A control's name is its own component's: RV10 is not shown RV1's.
    let details = "[...document.querySelectorAll('[data-info] dt')].map((term) => \
                   `${term.textContent}=${term.nextElementSibling.textContent}`)";
    page.click("[data-key='component:RV10'] .hit").await;
    page.wait_for(&format!("{details}.some((row) => row.startsWith('RV10='))"))
        .await;
    let rows = page.eval(details).await.to_string();
    assert!(rows.contains("\"Bright=0.2\""), "{rows}");
    // (Its stage is called Volume too; the control of that name is RV1's.)
    assert!(!rows.contains("\"Volume=0.7\""), "{rows}");

    // The view, moved by hand.
    let fitted = view_box(&mut page).await;
    page.drag([500.0, 500.0], [430.0, 470.0]).await;
    two_frames(&mut page).await;
    let moved = view_box(&mut page).await;
    assert!(!same_view(&moved, &fitted), "{moved:?}");
    assert!(moved.iter().all(Option::is_some), "{moved:?}");

    // A pane of no size, as one that is hidden has: the view waits as it
    // is, and is numbers before, during and after.
    page.eval("document.querySelector('[data-canvas]').style.display = 'none'")
        .await;
    two_frames(&mut page).await;
    let now = view_box(&mut page).await;
    assert!(same_view(&now, &moved), "{now:?} {moved:?}");
    page.eval("document.querySelector('[data-canvas]').style.display = ''")
        .await;
    two_frames(&mut page).await;
    let now = view_box(&mut page).await;
    assert!(same_view(&now, &moved), "{now:?} {moved:?}");
    page.drag([500.0, 500.0], [510.0, 505.0]).await;
    two_frames(&mut page).await;
    let after = view_box(&mut page).await;
    assert!(after.iter().all(Option::is_some), "{after:?}");
    assert!(!same_view(&after, &moved), "{after:?}");
    // And what fits a view into a pane gives numbers for a pane of none.
    let numbers = page
        .eval(
            "import('/lib/view.js').then(({ fit, pan, zoom }) => { \
             const none = { width: 0, height: 0 }; \
             const view = pan(fit([0, 0, 100, 50], none, 4), 10, 10, none); \
             const closer = zoom(view, 2, { x: 5, y: 5 }, { min: 1, max: 1000 }); \
             return [view, closer].every((one) => [one.x, one.y, one.w, one.h].every(Number.isFinite)); })",
        )
        .await;
    assert_eq!(numbers, json!(true));

    // A press the browser takes away ends the drag: the view does not go
    // on following the pointer, and letting go is no click.
    let pinned = page
        .eval("JSON.stringify(window.daudioCanvas.pinned())")
        .await;
    page.mouse("mousePressed", [500.0, 500.0], true).await;
    page.mouse("mouseMoved", [480.0, 490.0], true).await;
    page.mouse("mouseMoved", [460.0, 480.0], true).await;
    two_frames(&mut page).await;
    let dragged = view_box(&mut page).await;
    assert!(!same_view(&dragged, &after), "{dragged:?}");
    page.eval(
        "document.querySelector('[data-canvas]').dispatchEvent(\
         new PointerEvent('pointercancel', { pointerId: 1, bubbles: true })) && true",
    )
    .await;
    page.mouse("mouseMoved", [400.0, 440.0], true).await;
    page.mouse("mouseMoved", [300.0, 400.0], true).await;
    two_frames(&mut page).await;
    let now = view_box(&mut page).await;
    assert!(same_view(&now, &dragged), "{now:?} {dragged:?}");
    page.mouse("mouseReleased", [300.0, 400.0], false).await;
    page.mouse("mouseMoved", [320.0, 420.0], false).await;
    two_frames(&mut page).await;
    let now = view_box(&mut page).await;
    assert!(same_view(&now, &dragged), "{now:?} {dragged:?}");
    assert_eq!(
        page.eval("JSON.stringify(window.daudioCanvas.pinned())")
            .await,
        pinned
    );

    // The connection is lost and comes back: the circuit is asked for
    // again, and the view stays where it was moved to.
    let asked = "performance.getEntriesByType('resource')\
                 .filter((entry) => entry.name.includes('/api/circuit?')).length";
    let before = page.eval(asked).await.as_u64().unwrap();
    page.eval("window.sockets[0].close()").await;
    page.wait_for(&format!(
        "window.sockets.length === 2 && window.sockets[1].readyState === 1 && {asked} > {before}"
    ))
    .await;
    two_frames(&mut page).await;
    page.wait_for("document.querySelector(\"[data-key='component:RV10']\") !== null")
        .await;
    two_frames(&mut page).await;
    let now = view_box(&mut page).await;
    assert!(same_view(&now, &dragged), "{now:?} {dragged:?}");
    assert_eq!(
        page.eval("JSON.stringify(window.daudioCanvas.pinned())")
            .await,
        pinned
    );
    page.shot("canvas-held").await;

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
    // The booster with its bias resistor taken from the supply in place
    // of the collector: a mistake a run at rest finds.
    let biased = r#""pins": {"1": "b", "2": "c"}"#;
    let booster = fixture("booster.json");
    assert_eq!(booster.matches(biased).count(), 1);
    fs::write(
        &file,
        booster.replace(biased, r#""pins": {"1": "b", "2": "vcc"}"#),
    )
    .unwrap();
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
    // From the supply, 2.2M gives the transistor too much base current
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
    // The heat of the parts comes with the run, and is said only when
    // asked for. The booster's transistor takes next to nothing of what
    // it may: it gets no mark, and the legend says that one is left out.
    let legend = "document.querySelector('[data-heat-legend]')";
    assert_eq!(
        page.eval("document.querySelector('[data-heat]').hidden")
            .await,
        false
    );
    assert_eq!(page.eval(&format!("{legend}.hidden")).await, true);
    page.click("[data-heat]").await;
    page.wait_for(&format!("{legend}.hidden === false")).await;
    let drawn = client::get(&info, "/api/circuit").await.unwrap();
    let of_q1 = drawn["results"]["heat"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["ref"] == "Q1")
        .unwrap_or_else(|| panic!("{}", drawn["results"]["heat"]));
    // The 2N5088's record states its power, its junction's limit and
    // its thermal resistance in free air, all its maker's sheet's: it
    // is held to the power, and its junction's temperature is said.
    assert_eq!(of_q1["state"], "fine");
    assert!(
        (25.0..25.1).contains(&of_q1["junction"].as_f64().unwrap()),
        "{of_q1}"
    );
    assert!(
        of_q1["text"].as_str().unwrap().contains(
            " at rest, under 1 % of what it may take; in free air: its junction at about 25 °C \
             of 150 °C"
        ),
        "{of_q1}"
    );
    let shown_heat = page
        .eval(&format!(
            "({{ said: {legend}.textContent, \
             marks: document.querySelectorAll(\"[data-overlay] > .heat\").length, \
             pressed: document.querySelector('[data-heat]').getAttribute('aria-pressed') }})"
        ))
        .await;
    assert!(
        shown_heat["said"]
            .as_str()
            .unwrap()
            .contains("1 part under 1 % of what it may take is not marked"),
        "{shown_heat}"
    );
    assert_eq!(shown_heat["marks"], 0);
    assert_eq!(shown_heat["pressed"], "true");
    page.shot("heat").await;
    page.click("[data-heat]").await;
    page.wait_for(&format!("{legend}.hidden")).await;
    page.click("[data-voltages]").await;
    page.wait_for(&format!("{} !== 'none'", shown("vcc"))).await;
    assert_eq!(
        page.eval("document.querySelector('[data-voltages]').getAttribute('aria-pressed')")
            .await,
        "true"
    );
    // The sheet: the drawing in the tokens' colours, a grid behind it,
    // a status line under it and the title block a picture file has.
    shares_the_tokens(&mut page).await;
    let sheet = page
        .eval(
            "(() => { const q = (s) => document.querySelector(s); \
             const hex = (s) => '#' + getComputedStyle(q(s)).color.match(/\\d+/g).slice(0, 3) \
               .map((v) => Number(v).toString(16).padStart(2, '0')).join(''); \
             return { probe: hex(\".canvas [data-key='probe:out']\"), \
               supply: hex('.canvas .net.supply'), ground: hex('.canvas .net.ground'), \
               grid: getComputedStyle(q('[data-sheet-area]')).backgroundSize, \
               pitch: q('[data-zoom]').dataset.pitch, \
               zoom: q('[data-zoom]').textContent, every: q('[data-zoom]').dataset.grid, \
               lamp: q('[data-results]').dataset.lamp, \
               block: [...q('[data-sheet]').children].map((n) => n.textContent), \
               project: q('[data-project]').textContent, count: q('[data-count]').textContent }; })()",
        )
        .await;
    assert_eq!(sheet["probe"], DARK.probes[0], "{sheet}");
    assert_eq!(sheet["supply"], DARK.supply, "{sheet}");
    assert_eq!(sheet["ground"], DARK.ground, "{sheet}");
    // The grid is the sheet's background: a dot a step, 20.8 pixels apart.
    let pitch: f64 = sheet["pitch"].as_str().unwrap().parse().unwrap();
    assert!((pitch - 1100.0 / 52.8).abs() < 0.5, "{sheet}");
    let size: f64 = sheet["grid"]
        .as_str()
        .unwrap()
        .split("px")
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!((size - pitch).abs() < 0.01, "{sheet}");
    assert_eq!(sheet["every"], "1", "{sheet}");
    assert!(
        sheet["zoom"].as_str().unwrap().ends_with(" px/step"),
        "{sheet}"
    );
    assert_eq!(sheet["count"], "8 parts, 8 nets", "{sheet}");
    // A run with a warning lights its lamp amber.
    assert_eq!(sheet["lamp"], "warn", "{sheet}");
    let block: Vec<&str> = sheet["block"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| word.as_str().unwrap())
        .collect();
    assert_eq!(
        block[..3],
        ["Booster", "project", sheet["project"].as_str().unwrap()],
        "{block:?}"
    );
    assert_eq!([block[3], block[5]], ["revision", "date"], "{block:?}");
    assert_eq!(block.len(), 7, "{block:?}");
    // Moving the view: eight events of a trackpad in one frame change
    // the view on the screen once, and while the hand moves the canvas
    // says so, and stops saying so when it has rested.
    let moved = page
        .eval(
            "(async () => { const c = document.querySelector('[data-canvas]'); let changes = 0; \
             const seen = new MutationObserver((list) => { changes += list.length; }); \
             seen.observe(c, { attributes: true, attributeFilter: ['viewBox'] }); \
             const before = c.viewBox.baseVal.x; \
             for (let n = 0; n < 8; n += 1) c.dispatchEvent(new WheelEvent('wheel', \
               { deltaX: 3, deltaY: 2, bubbles: true, cancelable: true })); \
             const moving = c.classList.contains('moving'); \
             await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))); \
             seen.disconnect(); \
             const by = (c.viewBox.baseVal.x - before) * c.getBoundingClientRect().width / c.viewBox.baseVal.width; \
             await new Promise((done) => setTimeout(done, 400)); \
             return [changes, Math.round(by), moving, c.classList.contains('moving')]; })()",
        )
        .await;
    // All eight are in it: 8 times 3 pixels.
    assert_eq!(moved, json!([1, 24, true, false]));
    page.click("[data-fit]").await;
    // Seen from further off, the grid thins to every fifth step or tenth.
    for _ in 0..12 {
        page.eval(
            "document.querySelector('[data-canvas]').dispatchEvent(new WheelEvent('wheel', \
             { deltaY: 400, ctrlKey: true, clientX: 500, clientY: 300, bubbles: true, cancelable: true }))",
        )
        .await;
    }
    page.wait_for("document.querySelector('[data-zoom]').dataset.grid !== '1'")
        .await;
    page.click("[data-fit]").await;
    page.wait_for("document.querySelector('[data-zoom]').dataset.grid === '1'")
        .await;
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
    page.wait_for("document.querySelector('[data-report]').children.length > 0")
        .await;
    let built = dsp_for_pages();
    if built {
        page.wait_for("document.querySelectorAll('[data-probes] tr').length === 2")
            .await;
    } else {
        // What the run said is there without the analysis code, and
        // the pane says what is missing.
        let state = page
            .eval("document.querySelector('[data-state]').textContent")
            .await;
        assert!(state.as_str().unwrap().contains("tools/build-web.sh"));
    }
    assert_eq!(
        page.eval("document.querySelector('[data-run]').textContent")
            .await,
        "rest: operating point"
    );
    if built {
        let probe = page
            .eval("document.querySelector(\"[data-probes] tr[data-probe='ic'] td\").textContent")
            .await;
        assert!(probe.as_str().unwrap().ends_with("µA"), "{probe}");
    }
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

/// Whether the DSP crate is built for the pages; said when not.
fn dsp_for_pages() -> bool {
    let built = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/pkg/daudio_dsp_wasm.js"
    );
    let found = std::path::Path::new(built).exists();
    if !found {
        assert!(
            std::env::var("DAUDIO_PAGE_TESTS").as_deref() != Ok("required"),
            "DAUDIO_PAGE_TESTS=required, and web/pkg is not built: run tools/build-web.sh"
        );
        eprintln!("skipped: web/pkg is not built; run tools/build-web.sh");
        return false;
    }
    // Built from the crates as they are now, not as they once were.
    let changed = |path: &std::path::Path| fs::metadata(path).unwrap().modified().unwrap();
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let newest = ["crates/dsp/src", "crates/dsp-wasm/src"]
        .into_iter()
        .flat_map(|directory| fs::read_dir(root.join(directory)).unwrap())
        .map(|entry| changed(&entry.unwrap().path()))
        .max()
        .unwrap();
    assert!(
        changed(std::path::Path::new(built)) >= newest,
        "web/pkg is older than the DSP crate: run tools/build-web.sh"
    );
    true
}

/// A column of a report's table, as numbers.
/// A page has the bench's tokens: the faces, the display's colour and
/// the probes' colours, which are the drawing's own.
async fn shares_the_tokens(page: &mut common::browser::Page<'_>) {
    let tokens = page
        .eval(
            "(() => { const of = (name) => \
             getComputedStyle(document.documentElement).getPropertyValue(name).trim(); \
             return [of('--well'), of('--probe-0'), of('--probe-5'), of('--supply'), \
             of('--mono').length > 0, of('--sans').length > 0]; })()",
        )
        .await;
    assert_eq!(
        tokens,
        json!([
            DARK.paper,
            DARK.probes[0],
            DARK.probes[5],
            DARK.supply,
            true,
            true
        ])
    );
}

fn column_of(report: &serde_json::Value, table: &str, column: &str) -> Vec<f64> {
    let table = report["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["name"] == table)
        .unwrap_or_else(|| panic!("no table `{table}`"));
    let column = table["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["name"] == column)
        .unwrap_or_else(|| panic!("no column `{column}`"));
    column["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_f64().unwrap_or(f64::NAN))
        .collect()
}

/// A percentage as the pane says one.
fn percent(ratio: f64) -> String {
    let value = ratio * 100.0;
    if value < 0.1 {
        format!("{value:.3} %")
    } else if value < 10.0 {
        format!("{value:.2} %")
    } else {
        format!("{value:.1} %")
    }
}

#[tokio::test]
async fn the_analysis_pane_draws_each_view_and_reads_out_what_the_dsp_crate_finds() {
    use daudio_core::results::eng;
    use daudio_dsp::fft::{Window, spectrum};
    use daudio_dsp::{dbu, dbv, response, spectrogram, tone};

    if !ngspice() || !dsp_for_pages() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let file = store.directory(&made).join("circuit.json");
    fs::write(&file, fixture("overdrive.json")).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let run = |settings: serde_json::Value| {
        let info = info.clone();
        async move {
            client::post(&info, "/api/sim/run", &json!({ "settings": settings }))
                .await
                .unwrap()
        }
    };
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );

    // Nothing has run: the pane says so and shows no view.
    let mut page = browser.open(&url, 900, 640).await;
    page.wait_for(
        "document.querySelector('[data-state]').textContent.startsWith('Nothing has run')",
    )
    .await;
    let shown = "[...document.querySelectorAll('[data-view]')].filter((v) => !v.hidden).map((v) => v.dataset.view)";
    assert_eq!(page.eval(shown).await, json!([]));

    // A frequency response.
    let ac = run(json!({ "name": "band", "kind": "ac" })).await;
    page.wait_for("window.daudioAnalysis?.drawn.response !== undefined")
        .await;
    assert_eq!(page.eval(shown).await, json!(["response"]));
    let frequencies = column_of(&ac, "response", "frequency");
    let gain = column_of(&ac, "response", "gain");
    let phase = column_of(&ac, "response", "phase");
    let band = response::band(&frequencies, &gain, 3.0).unwrap();
    let text = |view: &str, part: &str| {
        format!("document.querySelector('[data-view=\"{view}\"] [data-{part}]').textContent")
    };
    assert_eq!(
        page.eval(&text("response", "figures")).await,
        format!(
            "{:+.1} dB at {}, −3 dB at {} and {}",
            band.peak,
            eng(band.peak_at, "Hz"),
            eng(band.low.unwrap(), "Hz"),
            eng(band.high.unwrap(), "Hz")
        )
        .as_str()
    );
    let from = page.eval(&text("response", "from")).await;
    assert!(from.as_str().unwrap().starts_with("from band, "), "{from}");
    assert!(!from.as_str().unwrap().contains("stale"));
    // The cursor at 2 kHz, between two points of the sweep.
    page.eval("window.daudioAnalysis.plots.response.setCursor(2000)")
        .await;
    let radians: Vec<f64> = phase.iter().map(|degrees| degrees.to_radians()).collect();
    let delay = response::group_delay(&frequencies, &radians);
    assert_eq!(
        page.eval(&text("response", "readout")).await,
        format!(
            "{} · {:+.1} dB, {:.1}°, delay {}",
            eng(2000.0, "Hz"),
            response::at(&frequencies, &gain, 2000.0).unwrap(),
            response::at(&frequencies, &phase, 2000.0).unwrap(),
            eng(response::at(&frequencies, &delay, 2000.0).unwrap(), "s")
        )
        .as_str()
    );
    // The phase's plot has the same cursor.
    assert_eq!(
        page.eval("window.daudioAnalysis.plots.phase.cursor.x")
            .await,
        2000
    );
    // A marker at 1 kHz: what lies between it and the cursor is what the
    // crate finds between those two marks, and the phase's plot has it.
    page.eval("window.daudioAnalysis.plots.response.setMarker(1000)")
        .await;
    let mark = |curve: &[f64]| {
        response::between(
            [1000.0, response::at(&frequencies, curve, 1000.0).unwrap()],
            [2000.0, response::at(&frequencies, curve, 2000.0).unwrap()],
        )
    };
    assert_eq!(
        page.eval(&text("response", "delta")).await,
        format!(
            "Δ from marker at {}: {:+.2} oct · {:+.1} dB, {:+.1}°",
            eng(1000.0, "Hz"),
            mark(&gain).octaves,
            mark(&gain).change,
            mark(&phase).change
        )
        .as_str()
    );
    assert_eq!(
        page.eval("window.daudioAnalysis.plots.phase.marker.x")
            .await,
        1000
    );
    shares_the_tokens(&mut page).await;
    page.shot("analysis-response").await;

    // A sine through it: the scope, the spectrum and the spectrogram,
    // as tabs in a pane this short, the scope first.
    let sine = run(json!({
        "name": "sine", "kind": "tran",
        "signal": { "kind": "sine", "frequency": "1k", "amplitude": "100m" }
    }))
    .await;
    page.wait_for("window.daudioAnalysis.drawn.scope !== undefined")
        .await;
    assert_eq!(page.eval(shown).await, json!(["scope"]));
    assert_eq!(
        page.eval("[...document.querySelectorAll('[data-tabs] button')].map((b) => b.textContent)")
            .await,
        json!(["Scope", "Response", "Spectrum", "Spectrogram"])
    );
    let time = column_of(&sine, "waveforms", "time");
    let names: Vec<String> = sine["tables"][0]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|column| column["name"].as_str().unwrap().to_owned())
        .collect();
    let input = column_of(&sine, "waveforms", &names[1]);
    let output = column_of(&sine, "waveforms", &names[2]);
    let rate = (time.len() - 1) as f64 / (time[time.len() - 1] - time[0]);
    // The cursor on a sample reads the sample.
    let sample = 777;
    page.eval(&format!(
        "window.daudioAnalysis.plots.scope.setCursor({})",
        time[sample]
    ))
    .await;
    // The input, the output, and the probe the circuit has.
    assert_eq!(names[1..], ["in", "out", "clipped"]);
    let probe = column_of(&sine, "waveforms", &names[3]);
    assert_eq!(
        page.eval(&text("scope", "readout")).await,
        format!(
            "{} · in {} · out {} · clipped {}",
            eng(time[sample], "s"),
            eng(input[sample], "V"),
            eng(output[sample], "V"),
            eng(probe[sample], "V")
        )
        .as_str()
    );
    // A marker 48 samples earlier: the time between, the frequency of
    // what repeats once in it, and how much each trace changed.
    let marked = sample - 48;
    page.eval(&format!(
        "window.daudioAnalysis.plots.scope.setMarker({})",
        time[marked]
    ))
    .await;
    let change = |samples: &[f64]| {
        let found = response::between(
            [time[marked], samples[marked]],
            [time[sample], samples[sample]],
        );
        format!(
            "{}{}",
            if found.change >= 0.0 { "+" } else { "" },
            eng(found.change, "V")
        )
    };
    let across = response::between([time[marked], 0.0], [time[sample], 0.0]);
    assert_eq!(
        page.eval(&text("scope", "delta")).await,
        format!(
            "Δ from marker at {}: {} · 1/Δ {} · in {} · out {} · clipped {}",
            eng(time[marked], "s"),
            eng(across.across, "s"),
            eng(across.rate, "Hz"),
            change(&input),
            change(&output),
            change(&probe)
        )
        .as_str()
    );
    page.eval("window.daudioAnalysis.plots.scope.setMarker(null)")
        .await;
    assert_eq!(page.eval(&text("scope", "delta")).await, "");
    // The legend: the circuit's probes, `clipped` and `out`, in the first
    // and second probes' colours, as on the drawing, and the input in
    // the first colour neither has. Pressing one
    // puts its trace out of the plot and of the readout, and back.
    let legend = "[...document.querySelectorAll('[data-view=\"scope\"] [data-legend] button')]";
    assert_eq!(
        page.eval(&format!(
            "{legend}.map((b) => [b.dataset.trace, b.getAttribute('aria-pressed')])"
        ))
        .await,
        json!([["in", "true"], ["out", "true"], ["clipped", "true"]])
    );
    assert_eq!(
        page.eval("window.daudioAnalysis.plots.scope.traces.map((trace) => trace.colour)")
            .await,
        json!([DARK.probes[2], DARK.probes[1], DARK.probes[0]])
    );
    page.click("[data-view='scope'] [data-legend] [data-trace='in']")
        .await;
    assert_eq!(
        page.eval("window.daudioAnalysis.plots.scope.shown().map((trace) => trace.name)")
            .await,
        json!(["out", "clipped"])
    );
    assert_eq!(
        page.eval(&text("scope", "readout")).await,
        format!(
            "{} · out {} · clipped {}",
            eng(time[sample], "s"),
            eng(output[sample], "V"),
            eng(probe[sample], "V")
        )
        .as_str()
    );
    page.click("[data-view='scope'] [data-legend] [data-trace='in']")
        .await;
    assert_eq!(
        page.eval("window.daudioAnalysis.plots.scope.shown().length")
            .await,
        3
    );
    let figures = page.eval(&text("scope", "figures")).await;
    let said: Vec<String> = [("in", &input), ("out", &output), ("clipped", &probe)]
        .into_iter()
        .map(|(name, samples)| {
            let level = daudio_dsp::level::level(samples);
            format!(
                "{name}: {} rms, {} peak, crest {:.2}",
                eng(level.ac_rms, "V"),
                eng(level.peak(), "V"),
                level.crest()
            )
        })
        .collect();
    assert_eq!(figures, said.join(" · ").as_str());
    // A pointer over the plot reads out too.
    page.hover("[data-view='scope'] [data-plot]").await;
    page.wait_for(&format!(
        "{}.includes('{}')",
        text("scope", "readout"),
        names[2]
    ))
    .await;
    page.shot("analysis-scope").await;

    // The spectrum, with the tone's harmonics marked and measured.
    page.click("[data-tab='spectrum']").await;
    page.wait_for("window.daudioAnalysis.drawn.spectrum !== undefined")
        .await;
    assert_eq!(page.eval(shown).await, json!(["spectrum"]));
    let measured = tone::measure(&output, rate, 1000.0, 9).unwrap();
    let harmonics = &measured.harmonics;
    let figures = page.eval(&text("spectrum", "figures")).await;
    let figures = figures.as_str().unwrap();
    let said = format!(
        "{}: {} peak, {:+.1} dBV · THD {} · THD+N {} · even {} · odd {} · \
         H2 {:+.1} dB, H3 {:+.1} dB, H4 {:+.1} dB, H5 {:+.1} dB",
        eng(1000.0, "Hz"),
        eng(harmonics.fundamental, "V"),
        dbv(harmonics.fundamental / 2f64.sqrt()),
        percent(harmonics.thd()),
        percent(measured.thd_and_noise),
        percent(harmonics.even()),
        percent(harmonics.odd()),
        harmonics.level(2).unwrap(),
        harmonics.level(3).unwrap(),
        harmonics.level(4).unwrap(),
        harmonics.level(5).unwrap()
    );
    assert_eq!(figures, said);
    // It is what the run itself reported.
    let reported = column_of(&sine, "harmonics", "level");
    assert!((harmonics.level(3).unwrap() - reported[2]).abs() < 1e-9);
    assert_eq!(
        page.eval("window.daudioAnalysis.plots.spectrum.marks.map((mark) => mark.label)")
            .await,
        json!(["1", "2", "3", "4", "5", "6", "7", "8", "9"])
    );
    // The cursor on the third harmonic reads its bin, through the window
    // in use; another window and another unit need no new run.
    let read = |window: Window, unit: &str| {
        let found = spectrum(&output, rate, window);
        let bin = found.bin_of(3000.0);
        let rms = found.amplitudes[bin] / 2f64.sqrt();
        let level = if unit == "dBu" { dbu(rms) } else { dbv(rms) };
        format!("{} · {level:+.1} {unit}", eng(found.frequency(bin), "Hz"))
    };
    page.eval("window.daudioAnalysis.plots.spectrum.setCursor(3000)")
        .await;
    assert_eq!(
        page.eval(&text("spectrum", "readout")).await,
        read(Window::BlackmanHarris, "dBV").as_str()
    );
    let choose = |view: &str, part: &str, value: &str| {
        format!(
            "(() => {{ const s = document.querySelector('[data-view=\"{view}\"] [data-{part}]'); \
             s.value = '{value}'; s.dispatchEvent(new Event('change')); }})()"
        )
    };
    page.eval(&choose("spectrum", "window", "flat-top")).await;
    page.eval(&choose("spectrum", "unit", "dBu")).await;
    page.wait_for("window.daudioAnalysis.drawn.spectrum.unit === 'dBu'")
        .await;
    page.eval("window.daudioAnalysis.plots.spectrum.setCursor(3000)")
        .await;
    assert_eq!(
        page.eval(&text("spectrum", "readout")).await,
        read(Window::FlatTop, "dBu").as_str()
    );
    // Zoomed to the harmonics, with nothing run again.
    page.eval("window.daudioAnalysis.plots.spectrum.zoomTo([500, 12000])")
        .await;
    page.shot("analysis-spectrum").await;
    assert_eq!(
        page.eval("window.daudioAnalysis.plots.spectrum.range().x")
            .await,
        json!([500, 12000])
    );

    // The spectrogram.
    page.click("[data-tab='spectrogram']").await;
    page.wait_for("window.daudioAnalysis.drawn.spectrogram !== undefined")
        .await;
    let gram = spectrogram::spectrogram(&output, rate, 1024, 256, Window::Hann);
    let figures = page.eval(&text("spectrogram", "figures")).await;
    assert!(
        figures.as_str().unwrap().starts_with(&format!(
            "{}: {} blocks of 1024 samples, {} a bin",
            names[2],
            gram.columns.len(),
            eng(gram.bin, "Hz")
        )),
        "{figures}"
    );
    page.eval(
        "window.daudioAnalysis.plots.spectrogram.setCursor({ time: 0.012, frequency: 1000 })",
    )
    .await;
    let amplitude = gram.columns[gram.column_at(0.012)][(1000.0 / gram.bin).round() as usize];
    assert_eq!(
        page.eval(&text("spectrogram", "readout")).await,
        format!(
            "{} · {} · {:+.1} dBV",
            eng(0.012, "s"),
            eng(1000.0, "Hz"),
            dbv(amplitude / 2f64.sqrt())
        )
        .as_str()
    );
    page.shot("analysis-spectrogram").await;

    // Distortion against level: a sweep of the sine's amplitude.
    let swept = run(json!({
        "name": "thd", "kind": "tran",
        "sweep": { "control": "amplitude", "values": ["3m", "10m", "30m", "100m", "300m"] }
    }))
    .await;
    page.wait_for("window.daudioAnalysis.drawn.distortion !== undefined")
        .await;
    assert_eq!(page.eval(shown).await, json!(["distortion"]));
    let of = |name: &str| column_of(&swept, "distortion", name);
    page.eval("window.daudioAnalysis.plots.distortion.setCursor(0.027)")
        .await;
    assert_eq!(
        page.eval(&text("distortion", "readout")).await,
        format!(
            "{} in: {} out · THD {} · even {} · odd {} · H2 {:+.1} dB, H3 {:+.1} dB",
            eng(0.03, "V"),
            eng(of("output")[2], "V"),
            percent(of("thd")[2] / 100.0),
            percent(of("even")[2] / 100.0),
            percent(of("odd")[2] / 100.0),
            of("second")[2],
            of("third")[2]
        )
        .as_str()
    );
    let from = page.eval(&text("distortion", "from")).await;
    assert!(from.as_str().unwrap().contains(", against level"), "{from}");
    page.shot("analysis-distortion").await;

    // A change to the circuit: what is shown is stale, and says so. Then
    // the response again, with the one from before laid under it.
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "ops": [{ "op": "set", "ref": "C3", "field": "value", "value": "470n" }] }),
    )
    .await
    .unwrap();
    page.wait_for(&format!("{}.includes('stale')", text("distortion", "from")))
        .await;
    let again = run(json!({ "name": "band", "kind": "ac" })).await;
    page.wait_for(&format!("{shown}.join() === 'response'"))
        .await;
    page.wait_for(&format!(
        "{}.startsWith('from band') && !{0}.includes('stale')",
        text("response", "from")
    ))
    .await;
    assert_eq!(
        page.eval("window.daudioAnalysis.drawn.response.gain.length")
            .await,
        1
    );
    let options = "[...document.querySelector('[data-view=\"response\"] [data-compare]').options].map((o) => o.textContent)";
    let offered = page.eval(options).await;
    let offered = offered.as_array().unwrap();
    assert_eq!(offered.len(), 2, "{offered:?}");
    assert!(offered[1].as_str().unwrap().starts_with("band, "));
    assert!(offered[1].as_str().unwrap().ends_with("(stale)"));
    page.eval(
        "(() => { const s = document.querySelector('[data-view=\"response\"] [data-compare]'); \
         s.selectedIndex = 1; s.dispatchEvent(new Event('change')); })()",
    )
    .await;
    page.wait_for("window.daudioAnalysis.drawn.response.gain.length === 2")
        .await;
    assert_eq!(
        page.eval(
            "window.daudioAnalysis.drawn.response.gain.map((trace) => trace.dashed === true)"
        )
        .await,
        json!([false, true])
    );
    // Both are read at the cursor: after, then before.
    page.eval("window.daudioAnalysis.plots.response.setCursor(100)")
        .await;
    let readout = page.eval(&text("response", "readout")).await;
    let readout = readout.as_str().unwrap();
    let after = response::at(
        &column_of(&again, "response", "frequency"),
        &column_of(&again, "response", "gain"),
        100.0,
    )
    .unwrap();
    let before = response::at(&frequencies, &gain, 100.0).unwrap();
    assert!((after - before).abs() > 0.1, "{after} and {before}");
    assert!(readout.contains(&format!("{after:+.1} dB")), "{readout}");
    assert!(readout.contains(&format!("{before:+.1} dB")), "{readout}");
    page.shot("analysis-compare").await;

    // In a tall pane every view is there at once, under one another.
    let mut page = browser.open(&url, 900, 1700).await;
    page.wait_for("window.daudioAnalysis?.drawn.spectrogram !== undefined")
        .await;
    page.wait_for(&format!("{shown}.length === 5")).await;
    assert_eq!(
        page.eval(shown).await,
        json!(["scope", "response", "spectrum", "distortion", "spectrogram"])
    );
    assert_eq!(
        page.eval("document.querySelector('[data-tabs]').hidden")
            .await,
        true
    );
    page.shot("analysis-stacked").await;
    server.shutdown().await.unwrap();
}

/// The generator's panel shows what the backend makes of its settings,
/// says what is wrong with settings that make nothing, runs the signal
/// through the circuit, and is as it was left when the pane comes back.
#[tokio::test]
async fn the_generator_panel_shows_its_signal_and_runs_it_through_the_circuit() {
    use daudio_core::generator::Generated;
    use daudio_server::generator::picture;

    if !ngspice() || !dsp_for_pages() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("overdrive.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 900, 760).await;
    page.wait_for("window.daudioAnalysis?.generator !== undefined && document.querySelector('[data-signal-state]').textContent === 'ready'")
        .await;
    shares_the_tokens(&mut page).await;
    let says = "document.querySelector('[data-signal-says]').textContent";
    let value = |name: &str| format!("document.querySelector('[data-{name}]').value");

    // It starts at a guitar's level: a sine of 100 mV peak. What the
    // pane says of it and what it draws are what the backend's own
    // function gives for those settings.
    let guitar: Generated =
        serde_json::from_str(r#"{"wave": "sine", "frequency": "1kHz", "level": "100mV"}"#).unwrap();
    let wanted = picture(&guitar).unwrap();
    assert_eq!(page.eval(says).await, json!(wanted.text));
    assert_eq!(
        wanted.text,
        "sine 1kHz 100mV: peaks at 100 mV, 70.7 mV rms, over its first 3.00 ms"
    );
    assert_eq!(
        page.eval(
            "(({ x, y }) => [y.length, y[24], x[24]])(window.daudioAnalysis.generator.plot.traces[0])"
        )
        .await,
        json!([wanted.volts.len(), wanted.volts[24], 24.0 / wanted.rate])
    );
    assert_eq!(
        page.eval(&format!(
            "[{}, {}, {}]",
            value("wave"),
            value("level"),
            value("level-unit")
        ))
        .await,
        json!(["sine", "100", "mV"])
    );
    let fields = "[...document.querySelectorAll('[data-fields] [data-setting]')].map((input) => input.dataset.setting)";
    assert_eq!(
        page.eval(fields).await,
        json!([
            "frequency",
            "note",
            "phase",
            "offset",
            "fade_in",
            "fade_out",
            "full_scale"
        ])
    );
    page.shot("generator").await;

    // The level in another unit: -10 dBV is 316 mV rms.
    page.eval(
        "(() => { const level = document.querySelector('[data-level]'); level.value = '-10'; \
         const unit = document.querySelector('[data-level-unit]'); unit.value = 'dBV'; \
         unit.dispatchEvent(new Event('input', { bubbles: true })); })()",
    )
    .await;
    page.wait_for(&format!(
        "{says}.startsWith('sine 1kHz -10dBV: peaks at 447 mV, 316 mV rms')"
    ))
    .await;

    page.shot("generator-dbv").await;
    // Settings that make nothing say why, and cannot be run.
    page.eval(
        "(() => { const level = document.querySelector('[data-level]'); level.value = 'loud'; \
         level.dispatchEvent(new Event('input', { bubbles: true })); })()",
    )
    .await;
    page.wait_for("document.querySelector('[data-signal-state]').textContent === 'not a signal'")
        .await;
    let said = page.eval(says).await;
    assert!(
        said.as_str()
            .unwrap()
            .starts_with("level is louddBV; write a peak (100mV)"),
        "{said}"
    );
    assert_eq!(
        page.eval("document.querySelector('[data-run-signal]').disabled")
            .await,
        true
    );

    page.shot("generator-refused").await;
    // A preset sets the waveform and its settings: the pair for
    // intermodulation has no frequency to set.
    page.eval(
        "(() => { const preset = document.querySelector('[data-preset]'); \
         preset.value = 'SMPTE intermodulation'; \
         preset.dispatchEvent(new Event('change', { bubbles: true })); })()",
    )
    .await;
    page.wait_for(&format!("{says}.startsWith('smpte 100mV: ')"))
        .await;
    assert_eq!(page.eval(&value("wave")).await, json!("smpte"));
    assert_eq!(
        page.eval(fields).await,
        json!(["offset", "fade_in", "fade_out", "full_scale"])
    );

    page.shot("generator-smpte").await;
    // Run: the signal goes through the circuit, and the pane shows what
    // came of it as it does any run.
    page.click("[data-run-signal]").await;
    page.wait_for("window.daudioAnalysis.drawn.scope !== undefined")
        .await;
    page.wait_for("document.querySelector('[data-signal-state]').textContent === 'ran'")
        .await;
    let report = page
        .eval("document.querySelector('[data-report]').textContent")
        .await;
    assert!(
        report
            .as_str()
            .unwrap()
            .contains("intermodulation (SMPTE): "),
        "{report}"
    );
    page.shot("generator-ran").await;
    // Three tenths of a second at 96 kHz is 28 801 points a trace, far
    // more than the run of 20 ms the pane was first made for: drawing
    // them places each point once. Under a quarter of a second, where
    // finding the range again for every point took a minute.
    let took = page
        .eval(
            "(() => { const from = performance.now(); window.daudioAnalysis.plots.scope.draw(); \
             return performance.now() - from; })()",
        )
        .await;
    assert!(
        took.as_f64().unwrap() < 250.0,
        "{took} ms to draw the scope"
    );

    // A sweep gives the response and the distortion against frequency,
    // each in the view a sweep of settings is drawn in.
    page.eval(
        "(() => { const preset = document.querySelector('[data-preset]'); \
         preset.value = 'sweep 20 Hz to 20 kHz'; \
         preset.dispatchEvent(new Event('change', { bubbles: true })); })()",
    )
    .await;
    page.wait_for(&format!("{says}.startsWith('sweep 20Hz to 20kHz 100mV: ')"))
        .await;
    page.click("[data-run-signal]").await;
    page.wait_for("window.daudioAnalysis.drawn.distortion !== undefined")
        .await;
    assert_eq!(
        page.eval("window.daudioAnalysis.drawn.distortion.swept")
            .await,
        json!("frequency")
    );
    // At the cursor it reads as a sweep of settings does: the overdrive
    // at 1 kHz and this level makes some tenth of its output harmonics,
    // nearly all of them odd.
    page.eval("window.daudioAnalysis.plots.distortion.setCursor(1000)")
        .await;
    let readout = page
        .eval("document.querySelector('[data-view=\"distortion\"] [data-readout]').textContent")
        .await;
    let readout = readout.as_str().unwrap();
    assert!(readout.starts_with("1.00 kHz in: "), "{readout}");
    assert!(
        readout.contains(" out · THD 9.9") || readout.contains(" out · THD 10."),
        "{readout}"
    );
    page.shot("generator-sweep").await;
    page.click("[data-tab='response']").await;
    page.wait_for("window.daudioAnalysis.drawn.response !== undefined")
        .await;
    page.shot("generator-sweep-response").await;

    // Opened again, it is as it was left.
    let mut page = browser.open(&url, 900, 760).await;
    page.wait_for("window.daudioAnalysis?.generator !== undefined && document.querySelector('[data-signal-state]').textContent === 'ready'")
        .await;
    assert_eq!(page.eval(&value("wave")).await, json!("sweep"));
    assert_eq!(page.eval(&value("level")).await, json!("100"));
    server.shutdown().await.unwrap();
}

/// What the pane calls a mark, as `web/bom.js` has it.
fn mark_name(kind: &str) -> &'static str {
    match kind {
        "under_rated" => "under-rated",
        "little_margin" => "little margin",
        "not_chosen" => "no part",
        "no_price" => "no price",
        other => panic!("the test names no mark `{other}`"),
    }
}

/// The rows of the pane, as the list the core derives would give them:
/// id, quantity, references, what, and the marks' names.
fn rows_of(bom: &daudio_core::bom::Bom) -> serde_json::Value {
    let lines = bom.lines.iter().map(|line| {
        let mut marks: Vec<&str> = Vec::new();
        if !line.fit {
            marks.push("not fitted");
        }
        marks.extend(line.marks.iter().map(|mark| mark_name(&mark.kind)));
        json!([
            format!("line:{}", line.refs.join(",")),
            line.quantity.to_string(),
            line.refs.join(", "),
            line.description,
            marks,
        ])
    });
    let extras = bom.extras.iter().map(|line| {
        let marks: Vec<&str> = line
            .marks
            .iter()
            .map(|mark| mark_name(&mark.kind))
            .collect();
        json!([
            format!("extra:{}", line.extra.id),
            line.extra.quantity.to_string(),
            line.extra.id,
            line.extra.description,
            marks,
        ])
    });
    lines.chain(extras).collect()
}

/// The catalogue, as the backend has it.
async fn catalogue(info: &daudio_core::ServerInfo) -> Vec<daudio_core::parts::Part> {
    let answer = client::get(info, "/api/parts").await.unwrap();
    serde_json::from_value(answer["parts"].clone()).unwrap()
}

/// The pane says where each line is bought for the region it is given:
/// another region gives other sellers and another currency, a line with
/// no offer says so, and every word of it is the backend's. The shops do
/// not exist, and nothing is asked of the web.
#[tokio::test]
async fn the_bill_of_materials_pane_says_where_to_buy_for_a_region() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    fs::write(directory.join("circuit.json"), fixture("booster.json")).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "booster" }),
    )
    .await
    .unwrap();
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
                "source": format!("https://www.{id}.example/help"), "read": "2026-12-26",
            }),
        )
        .await
        .unwrap();
    }
    // The offers were read today, by the backend's own clock: what the
    // pane says of their age is held to below, and a day written here
    // would be today on one day only.
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    for (seller, currency, one, ten, stock) in [
        ("teilehaus", "EUR", "0.09", "0.07", 140),
        ("partsbarn", "USD", "0.11", "0.085", 9),
    ] {
        client::post(
            &info,
            "/api/buying/offer",
            &json!({
                "part": "2N5088", "seller": seller,
                "address": format!("https://www.{seller}.example/p/2N5088"),
                "currency": currency,
                "breaks": [{ "quantity": 1, "each": one }, { "quantity": 10, "each": ten }],
                "stock": stock, "read": today, "by": "hand",
                "quotes": [format!("1+ {one}")],
            }),
        )
        .await
        .unwrap();
    }
    let url = format!("http://127.0.0.1:{}/bom#token={}", info.port, info.token);
    let planned = |query: &'static str| {
        let info = info.clone();
        async move {
            client::get(&info, &format!("/api/buying?project=booster{query}"))
                .await
                .unwrap()
        }
    };
    let text =
        |selector: &str| format!("(document.querySelector('{selector}')?.textContent ?? '')");
    let cell = |id: &str| text(&format!("[data-lines] tr[data-id=\"{id}\"] td.buy"));
    let set = |selector: &str, value: &str| {
        format!(
            "(() => {{ const field = document.querySelector('{selector}'); field.value = \
             '{value}'; field.dispatchEvent(new Event('change')); return true; }})()"
        )
    };

    // 28% of a 1440-pixel window.
    let mut page = browser.open(&url, 403, 760).await;
    page.wait_for("document.querySelectorAll('[data-lines] tr').length === 7")
        .await;
    // Nobody said where: the pane asks, in the backend's words, and
    // shows no seller.
    let nowhere = planned("").await;
    assert!(nowhere["buying"].is_null());
    let why = nowhere["why"].as_str().unwrap();
    assert!(why.contains("say where you are"), "{why}");
    page.wait_for(&format!("{} === {}", text("[data-buying]"), json!(why)))
        .await;
    assert_eq!(page.eval(&cell("line:Q1")).await, "");

    // Typing a country keeps it with the project, and the plan for it
    // is shown: the German shop, in euros, with its page as a link.
    page.eval(&set("[data-region]", "de")).await;
    page.wait_for(&format!("{} === 'Teilehaus 0.09 EUR'", cell("line:Q1")))
        .await;
    assert_eq!(
        daudio_server::bom::kept(&directory).unwrap().place.region,
        "DE"
    );
    let germany = planned("").await;
    assert_eq!(germany["place"]["from"], "project");
    assert_eq!(
        page.eval(&text("[data-buying]")).await,
        germany["buying"]["brief"]
    );
    assert_eq!(
        page.eval("document.querySelector('[data-lines] tr[data-id=\"line:Q1\"] td.buy a').href")
            .await,
        "https://www.teilehaus.example/p/2N5088"
    );
    let totals = "[...document.querySelectorAll('[data-sellers] li .fig')].map((item) => \
                  item.textContent)";
    assert_eq!(
        page.eval(totals).await,
        json!(["Teilehaus: 1 line, 0.09 EUR; shipping not known"])
    );
    // A line that is only a need says so, and has no seller.
    assert_eq!(page.eval(&cell("line:R2")).await, "a need");
    assert_eq!(
        page.eval(&text("[data-sum]")).await,
        "8 to buy · 7 unpriced · 7 only needs"
    );
    page.shot("bom-buying-de").await;

    // The region is changed behind the pane, and it follows: another
    // seller, in dollars.
    client::post(
        &info,
        "/api/bom/edit",
        &json!({ "project": "booster", "ops": [{ "op": "region", "region": "US" }] }),
    )
    .await
    .unwrap();
    page.wait_for(&format!("{} === 'Partsbarn 0.11 USD'", cell("line:Q1")))
        .await;
    assert_eq!(
        page.eval("document.querySelector('[data-region]').value")
            .await,
        "US"
    );
    // Ten built: ten at the price for ten, of a shop that said it has
    // nine.
    page.eval(&set("[data-builds]", "10")).await;
    page.wait_for(&format!("{} === 'Partsbarn 0.85 USD'", cell("line:Q1")))
        .await;
    let ten = planned("&builds=10").await;
    assert_eq!(
        page.eval(&text("[data-buying]")).await,
        ten["buying"]["brief"]
    );

    // The picked line says each offer as the backend does, and what it
    // lacks to be a real part. The list is drawn again whenever the
    // backend says something changed, and that may fall between the
    // press and the release: here it is made to, and the click is not
    // lost for it.
    page.eval(
        "document.addEventListener('mousedown', () => \
           document.querySelector('[data-filter]').dispatchEvent(new Event('input')), \
           { capture: true, once: true })",
    )
    .await;
    page.click("[data-lines] tr[data-id=\"line:Q1\"] td.qty")
        .await;
    page.wait_for("document.querySelector('[data-line] [data-offer=\"partsbarn\"]') !== null")
        .await;
    let line = ten["buying"]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["refs"] == json!(["Q1"]))
        .unwrap();
    let said = page
        .eval(&text("[data-line] [data-offer=\"partsbarn\"]"))
        .await;
    let said = said.as_str().unwrap();
    assert!(
        said.starts_with(line["offers"][0]["said"].as_str().unwrap()),
        "{said}"
    );
    assert!(
        said.starts_with("10 from Partsbarn at 0.085 USD each, 0.85 USD; 9 in stock, "),
        "{said}"
    );
    let detail = page.eval(&text("[data-line]")).await;
    let detail = detail.as_str().unwrap();
    assert!(detail.contains("still a need"), "{detail}");
    assert!(
        detail.contains("9 in stock, read today; it said it has fewer than are bought"),
        "{detail}"
    );
    assert!(!detail.contains("Teilehaus"), "{detail}");

    // What is bought from the seller, as a file to give to it: the
    // pane says what the backend named, and that nothing is ordered.
    let basket = client::get(
        &info,
        "/api/buying/basket?project=booster&builds=10&seller=partsbarn",
    )
    .await
    .unwrap();
    assert!(
        basket["text"]
            .as_str()
            .unwrap()
            .contains("2N5088,onsemi,10,Q1,https://www.partsbarn.example/p/2N5088"),
        "{basket}"
    );
    // The list is loaded again whenever the backend says something
    // changed, and that may fall between the press on Basket and its
    // release: here it is made to, by the region changed behind the
    // pane to another country the same shop sells to at the same
    // prices. The click is not lost for it.
    let region = |code: &'static str| {
        let info = info.clone();
        async move {
            client::post(
                &info,
                "/api/bom/edit",
                &json!({ "project": "booster", "ops": [{ "op": "region", "region": code }] }),
            )
            .await
            .unwrap();
        }
    };
    let saved = json!(format!(
        "Saved {}. Nothing is ordered.",
        basket["name"].as_str().unwrap()
    ));
    let at = page.place_of("[data-basket=\"partsbarn\"]").await;
    page.mouse("mousePressed", at, true).await;
    region("CA").await;
    page.wait_for(&format!("{}.includes(' in CA')", text("[data-buying]")))
        .await;
    page.mouse("mouseReleased", at, false).await;
    page.wait_for(&format!("{} === {saved}", text("[data-state]")))
        .await;
    // And what the pane said stays said when the list is loaded again
    // for something else: the region is put back behind the pane.
    region("US").await;
    page.wait_for(&format!("{}.includes(' in US')", text("[data-buying]")))
        .await;
    assert_eq!(page.eval(&text("[data-state]")).await, saved);

    // A region that is no country is refused in the backend's words,
    // and the project keeps the one it had.
    page.eval(&set("[data-region]", "9!")).await;
    page.wait_for(&format!(
        "{}.includes('a region is a country as two capital letters')",
        text("[data-state]")
    ))
    .await;
    assert_eq!(
        daudio_server::bom::kept(&directory).unwrap().place.region,
        "US"
    );
    page.shot("bom-buying-us").await;
}

#[tokio::test]
async fn the_bill_of_materials_pane_draws_a_circuits_list_and_picks_out_its_lines() {
    use daudio_core::bom::derive;
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "booster", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    fs::write(directory.join("circuit.json"), fixture("booster.json")).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "booster" }),
    )
    .await
    .unwrap();
    let mut socket = connect(&server).await;
    let url = |page: &str| format!("http://127.0.0.1:{}/{page}#token={}", info.port, info.token);
    let circuit = || {
        Circuit::from_json(&fs::read_to_string(directory.join("circuit.json")).unwrap()).unwrap()
    };
    let kept = || daudio_server::bom::kept(&directory).unwrap();
    let rows = "[...document.querySelectorAll('[data-lines] tr')].map((row) => [row.dataset.id, \
                row.querySelector('.qty').textContent, row.querySelector('.refs').textContent, \
                row.querySelector('.what .text').textContent, \
                [...row.querySelectorAll('.mark')].map((mark) => mark.textContent)])";
    let count =
        |wanted: usize| format!("document.querySelectorAll('[data-lines] tr').length === {wanted}");

    // 28% of a 1440-pixel window.
    let mut page = browser.open(&url("bom"), 403, 760).await;
    page.wait_for(&count(7)).await;
    // The rows are the list the core derives, line for line.
    let derived = derive(&circuit(), &catalogue(&info).await, &kept(), None);
    assert_eq!(page.eval(rows).await, rows_of(&derived));
    assert_eq!(
        page.eval("document.querySelector('[data-sum]').textContent")
            .await,
        "8 to buy · 7 unpriced · 7 only needs"
    );
    assert_eq!(
        page.eval("[...document.querySelectorAll('[data-notes] li')].map((li) => li.textContent)")
            .await,
        json!(["no run at rest says what the parts must withstand: ratings are not checked"])
    );
    // At this width the references, the quantity and what to buy are
    // there, the price and the sheet have given way, and nothing runs off
    // the side.
    let shown = "['qty', 'refs', 'what', 'each', 'sheet'].map((name) => \
                 getComputedStyle(document.querySelector(`th.${name}`)).display !== 'none')";
    assert_eq!(
        page.eval(shown).await,
        json!([true, true, true, false, false])
    );
    assert_eq!(
        page.eval(
            "(() => { const box = document.querySelector('[data-scroll]'); \
             return box.scrollWidth <= box.clientWidth && \
             document.documentElement.scrollWidth <= innerWidth; })()"
        )
        .await,
        true
    );

    // Picking a line tells every pane which components it is for, and
    // says below what the narrow table has no room for.
    page.click("tr[data-id='line:C1,C2'] .refs").await;
    let picked = event_where(&mut socket, |event| {
        matches!(event, Event::Highlight { .. })
    })
    .await;
    assert_eq!(
        picked,
        Event::Highlight {
            project: path("booster"),
            devices: vec!["C1".to_owned(), "C2".to_owned()],
            keys: vec!["component:C1".to_owned(), "component:C2".to_owned()],
            net: None,
            from: "bom".to_owned(),
        }
    );
    assert_eq!(
        page.eval(
            "[document.querySelector(\"tr[data-id='line:C1,C2']\").getAttribute('aria-selected'), \
             document.querySelector('[data-line]').hidden, \
             [...document.querySelectorAll('[data-line] dt')].map((dt) => dt.textContent), \
             [...document.querySelectorAll('[data-line] dd')].map((dd) => dd.textContent)]"
        )
        .await,
        json!([
            "true",
            false,
            ["C1, C2", "buy", "value", "no part", "no price", "would do"],
            [
                "capacitor",
                "2 x any 100n capacitor",
                "100n",
                "no part is chosen: choose one with `daudio circuit set REF part ID`",
                "it has no price",
                "C-FILM-100V, C-FILM-400V, C-FILM-63V, C-PP-630V"
            ]
        ])
    );
    shares_the_tokens(&mut page).await;
    page.shot("bom-narrow").await;

    // The reverse: a component picked on the canvas picks its line here,
    // and the pane does not say it back.
    client::post(
        &info,
        "/api/circuit/highlight",
        &json!({ "project": "booster", "refs": ["Q1"], "from": "circuit" }),
    )
    .await
    .unwrap();
    page.wait_for(
        "document.querySelector(\"tr[data-id='line:Q1']\").getAttribute('aria-selected') === 'true'",
    )
    .await;
    assert_eq!(
        page.eval("document.querySelectorAll(\"tr[aria-selected='true']\").length")
            .await,
        1
    );
    // Escape lets go of it, and says so: the next the others hear from
    // this pane is that, and nothing about Q1.
    page.press("Escape").await;
    let let_go = event_where(
        &mut socket,
        |event| matches!(event, Event::Highlight { from, .. } if from == "bom"),
    )
    .await;
    assert!(
        matches!(&let_go, Event::Highlight { devices, keys, .. } if devices.is_empty() && keys.is_empty()),
        "{let_go:?}"
    );
    assert_eq!(
        page.eval("document.querySelector('[data-line]').hidden")
            .await,
        true
    );
    // A component that is not there is refused.
    assert!(
        client::post(
            &info,
            "/api/circuit/highlight",
            &json!({ "project": "booster", "refs": ["Q9"], "from": "circuit" }),
        )
        .await
        .is_err()
    );

    // What the project keeps is changed behind the pane, and it follows:
    // a price, a capacitor that is not fitted, an enclosure.
    client::post(
        &info,
        "/api/bom/edit",
        &json!({ "project": "booster", "ops": [
            { "op": "price", "ref": "Q1", "price": { "each": "0.35", "currency": "EUR",
                "date": "2026-12-20", "source": "an invoice" } },
            { "op": "fit", "refs": ["C3"], "fit": false },
            { "op": "extra", "id": "enclosure", "description": "1590B die-cast enclosure",
                "quantity": 1 },
        ] }),
    )
    .await
    .unwrap();
    page.wait_for(&count(8)).await;
    let derived = derive(&circuit(), &catalogue(&info).await, &kept(), None);
    assert_eq!(page.eval(rows).await, rows_of(&derived));
    assert_eq!(
        page.eval("document.querySelector('[data-sum]').textContent")
            .await,
        "8 to buy · 0.35 EUR · 6 unpriced · 6 only needs"
    );

    // Filtering by words, and by what has something wrong.
    page.click("[data-filter]").await;
    page.type_text("capac").await;
    page.wait_for(&count(2)).await;
    assert_eq!(
        page.eval("[...document.querySelectorAll('[data-lines] tr')].map((row) => row.dataset.id)")
            .await,
        json!(["line:C3", "line:C1,C2"])
    );
    page.press("Escape").await;
    page.wait_for(&count(8)).await;
    page.click("[data-marked]").await;
    page.wait_for(&count(0)).await;
    assert_eq!(
        page.eval("document.querySelector('[data-state]').textContent")
            .await,
        "No line matches."
    );
    page.click("[data-marked]").await;
    page.wait_for(&count(8)).await;

    // Sorting by a column, the other way, and back to the list's order.
    let ids = "[...document.querySelectorAll('[data-lines] tr')].map((row) => row.dataset.id)";
    let listed = page.eval(ids).await;
    page.click("[data-sort='quantity']").await;
    assert_eq!(
        page.eval(&format!("{ids}.at(-1)")).await,
        "line:C1,C2",
        "the line of two is last"
    );
    assert_eq!(
        page.eval("document.querySelector('th.qty').getAttribute('aria-sort')")
            .await,
        "ascending"
    );
    page.click("[data-sort='quantity']").await;
    assert_eq!(page.eval(&format!("{ids}[0]")).await, "line:C1,C2");
    page.click("[data-sort='quantity']").await;
    assert_eq!(page.eval(ids).await, listed);

    // The export is the core's, and the pane's buttons give it.
    for (format, text) in [("csv", derived.csv()), ("table", derived.table())] {
        let exported = client::get(
            &info,
            &format!("/api/bom/export?project=booster&format={format}"),
        )
        .await
        .unwrap();
        assert_eq!(exported["text"], text, "{format}");
    }
    assert!(
        client::get(&info, "/api/bom/export?project=booster&format=xlsx")
            .await
            .is_err()
    );
    page.click("[data-export='table']").await;
    page.wait_for(
        "['Copied the table.', 'Saved bom.md.'].includes(document.querySelector('[data-state]').textContent)",
    )
    .await;
    page.click("[data-export='csv']").await;
    page.wait_for("document.querySelector('[data-state]').textContent === 'Saved bom.csv.'")
        .await;

    // In a wider pane the columns come back in their order: the price
    // before the sheet.
    drop(page);
    let mut page = browser.open(&url("bom"), 500, 760).await;
    page.wait_for(&count(8)).await;
    assert_eq!(
        page.eval(shown).await,
        json!([true, true, true, true, false])
    );
    assert_eq!(
        page.eval("document.querySelector(\"tr[data-id='line:Q1'] .each\").textContent")
            .await,
        "0.35 EUR"
    );
    drop(page);
    let mut page = browser.open(&url("bom"), 700, 760).await;
    page.wait_for(&count(8)).await;
    assert_eq!(
        page.eval(shown).await,
        json!([true, true, true, true, true])
    );
    drop(page);

    // On the canvas, the line picked in the pane is marked, and a
    // component pinned there is told to the pane.
    let mut page = browser.open(&url("circuit"), 1100, 700).await;
    page.wait_for("document.querySelectorAll('[data-scene] > [data-key]').length === 22")
        .await;
    client::post(
        &info,
        "/api/circuit/highlight",
        &json!({ "project": "booster", "refs": ["C1", "C2"], "from": "bom" }),
    )
    .await
    .unwrap();
    page.wait_for("document.querySelectorAll('[data-scene] .picked').length === 2")
        .await;
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-scene] .picked')].map((node) => node.dataset.key).sort()"
        )
        .await,
        json!(["component:C1", "component:C2"])
    );
    page.shot("canvas-picked").await;
    page.click("[data-key='component:Q1'] .hit").await;
    let pinned = event_where(
        &mut socket,
        |event| matches!(event, Event::Highlight { from, .. } if from == "circuit"),
    )
    .await;
    assert!(
        matches!(&pinned, Event::Highlight { devices, .. } if devices == &["Q1".to_owned()]),
        "{pinned:?}"
    );
    assert_eq!(
        page.eval("document.querySelectorAll('[data-scene] .picked').length")
            .await,
        0
    );
    drop(page);

    // With a run at rest the pane says what each part sees, and marks
    // the capacitor chosen below it. The booster's collector sits low
    // (issue 70), so the part made for this is rated for less still.
    if !ngspice() {
        return;
    }
    client::post(
        &info,
        "/api/parts/add",
        &json!({ "id": "C-TEST-100MV", "kind": "capacitor", "source": "made for a test",
                 "datasheet": "https://www.example.com/c-test.pdf",
                 "params": { "voltage": "0.1", "value_min": "1n", "value_max": "1u" } }),
    )
    .await
    .unwrap();
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "ops": [{ "op": "set", "ref": "C2", "field": "part", "value": "C-TEST-100MV" }] }),
    )
    .await
    .unwrap();
    let mut page = browser.open(&url("bom"), 700, 760).await;
    page.wait_for(&count(9)).await;
    assert_eq!(
        page.eval("getComputedStyle(document.querySelector('th.need')).display")
            .await,
        "none",
        "nothing is measured yet"
    );
    page.click("[data-run]").await;
    page.wait_for("document.querySelector(\"tr[data-id='line:C2'] .mark.bad\") !== null")
        .await;
    let answer = client::get(&info, "/api/bom?project=booster")
        .await
        .unwrap();
    assert_eq!(answer["stale"], false);
    assert_eq!(answer["bom"]["measured"], true);
    let line = answer["bom"]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["refs"] == json!(["C2"]))
        .unwrap();
    let need = &line["needs"][0];
    assert_eq!(need["rating_text"], "100 mV");
    assert!(need["seen"].as_f64().unwrap() > 0.1, "{need}");
    assert_eq!(
        page.eval(
            "(() => { const row = document.querySelector(\"tr[data-id='line:C2']\"); \
             return [row.querySelector('.need').textContent, \
             [...row.querySelectorAll('.mark')].map((mark) => mark.textContent), \
             row.querySelector('.mark.bad').title, \
             row.querySelector('.sheet a').href, row.querySelector('.sheet a').rel, \
             document.querySelector('[data-run]').textContent.trim()]; })()"
        )
        .await,
        json!([
            format!("{} / 100 mV", need["seen_text"].as_str().unwrap()),
            ["under-rated", "no price"],
            line["marks"][0]["message"],
            "https://www.example.com/c-test.pdf",
            "noreferrer noopener",
            "Measure again"
        ])
    );
    page.click("[data-marked]").await;
    page.wait_for(&count(1)).await;
    page.shot("bom-measured").await;

    // A change to the circuit makes what was measured stale: the pane
    // says so and claims no rating.
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "ops": [{ "op": "set", "ref": "R1", "field": "value", "value": "6.8M" }] }),
    )
    .await
    .unwrap();
    page.click("[data-marked]").await;
    page.wait_for(
        "[...document.querySelectorAll('[data-notes] li')].some((li) => \
         li.textContent.startsWith('the circuit has changed since it was last run at rest'))",
    )
    .await;
    assert_eq!(
        page.eval("document.querySelector(\"tr[data-id='line:C2'] .mark.bad\")")
            .await,
        serde_json::Value::Null
    );
}

/// The sound panel plays what a render gave. Started from outside, as an
/// agent starts it, it waits for a click and says so; after one it plays,
/// and what the backend holds is what is heard: the other sound of two,
/// matched in level, round a stretch the scope shows. A render's sound is
/// drawn by the scope from the files the render wrote.
#[tokio::test]
async fn the_sound_panel_plays_a_render_and_switches_between_two_sounds() {
    use daudio_core::playback::{Playback, Sound, matched_gains};

    if !ngspice() || !dsp_for_pages() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("overdrive.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    // A steady tone, so that how loud each sound is can be read at any
    // moment of it.
    let report = client::post_within(
        &info,
        "/api/sim/run",
        &json!({ "settings": {
            "name": "heard", "kind": "render", "time": "1s",
            "signal": { "kind": "generator", "wave": "sine", "frequency": "220Hz", "level": "100mV" },
        }}),
        std::time::Duration::from_secs(300),
    )
    .await
    .unwrap();
    let rendered = &report["audio"][0];
    let state = || async {
        let answer = client::get(&info, "/api/play").await.unwrap();
        let sounds: Vec<Sound> = serde_json::from_value(answer["sounds"].clone()).unwrap();
        let playback: Option<Playback> =
            serde_json::from_value(answer["playback"].clone()).unwrap();
        (sounds, playback)
    };
    let (sounds, playback) = state().await;
    assert_eq!(
        sounds
            .iter()
            .map(|sound| sound.id.as_str())
            .collect::<Vec<_>>(),
        ["1:out", "1:in"]
    );
    assert!(playback.is_none());
    let (out, went_in) = (&sounds[0], &sounds[1]);
    // The two are not equally loud as they were written, or matching
    // them would show nothing.
    assert!(out.rms > went_in.rms * 1.5, "{} {}", out.rms, went_in.rms);

    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 900, 900).await;
    page.wait_for("window.daudioAnalysis?.sound?.state().sounds.length === 2 && window.daudioAnalysis.drawn.scope !== undefined")
        .await;
    shares_the_tokens(&mut page).await;
    let lamp = "document.querySelector('[data-play-state]').dataset.state";
    assert_eq!(page.eval(lamp).await, json!("stopped"));
    assert_eq!(
        page.eval(
            "[...document.querySelector('[data-sound-a]').options].map((option) => option.value)"
        )
        .await,
        json!(["1:out", "1:in"])
    );

    // The scope draws the render's sound from its files: the samples it
    // holds are the file's, as volts.
    let file =
        daudio_dsp::wav::read(&fs::read(rendered["output"].as_str().unwrap()).unwrap()).unwrap();
    let samples = file.mono();
    let scale = rendered["output_full_scale"].as_f64().unwrap();
    assert_eq!(
        page.eval("(({ traces }) => [traces.length, traces[1].y.length, traces[1].y[4800], traces[1].x[4800]])(window.daudioAnalysis.drawn.scope)")
            .await,
        json!([2, samples.len(), f64::from(samples[4800]) * scale, 0.1])
    );

    // Started from outside, before anyone has clicked in the page: the
    // pane says it waits, and the backend says so to whoever asks.
    client::post(&info, "/api/play", &json!({ "op": "start" }))
        .await
        .unwrap();
    page.wait_for(&format!("{lamp} === 'waiting'")).await;
    let mut waited = None;
    for _ in 0..50 {
        let (_, playback) = state().await;
        waited = playback.and_then(|playback| {
            let state = playback.heard.as_ref()?.state.clone();
            Some((state, playback.said()))
        });
        if waited.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let (heard, said) = waited.expect("the pane says what it does");
    assert_eq!(heard, "waiting");
    assert!(
        said.iter().any(|line| line.contains("waiting for a click")),
        "{said:?}"
    );
    page.shot("sound-waiting").await;

    // A click on Play lets it out. What comes out of the engine is
    // listened to with an analyser: nothing is heard, the browser being
    // muted, but the samples go by.
    page.click("[data-play]").await;
    page.wait_for(&format!("{lamp} === 'playing'")).await;
    assert_eq!(
        page.eval("document.querySelector('[data-play-state]').textContent")
            .await,
        json!("playing, worklet")
    );
    page.eval(
        "window.tap = (() => {
            const engine = window.daudioAnalysis.sound.engine.engine;
            const analyser = engine.context.createAnalyser();
            analyser.fftSize = 8192;
            engine.node.connect(analyser);
            return () => {
                const held = new Float32Array(analyser.fftSize);
                analyser.getFloatTimeDomainData(held);
                return Math.sqrt(held.reduce((sum, value) => sum + value * value, 0) / held.length);
            };
        })(), true",
    )
    .await;
    let position = "window.daudioAnalysis.sound.engine.position()";
    page.wait_for(&format!("{position} > 0.25")).await;
    // A steady tone read over 8192 samples that are not whole cycles of
    // it: within 2 % of its root mean square.
    let near = |found: f64, wanted: f64| (found / wanted - 1.0).abs() < 0.02;
    page.wait_for("window.tap() > 0").await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let level = page.eval("window.tap()").await.as_f64().unwrap();
    assert!(near(level, out.rms), "{level} against {}", out.rms);

    // The input beside it, and over to it: the same place in time, the
    // other sound.
    page.eval("(() => { const b = document.querySelector('[data-sound-b]'); b.value = '1:in'; b.dispatchEvent(new Event('change')); return true; })()")
        .await;
    page.wait_for("window.daudioAnalysis.sound.state().playback?.b?.id === '1:in' && !document.querySelector('[data-hear=\"b\"]').disabled")
        .await;
    page.click("[data-hear=\"b\"]").await;
    page.wait_for("window.daudioAnalysis.sound.state().playback.hear === 'b'")
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    let level = page.eval("window.tap()").await.as_f64().unwrap();
    assert!(near(level, went_in.rms), "{level} against {}", went_in.rms);

    // Matched, the louder comes down to the quieter: A is now as loud
    // as B, by the gain the backend gave.
    page.click("[data-matched]").await;
    page.wait_for("window.daudioAnalysis.sound.state().playback.matched")
        .await;
    let (_, playback) = state().await;
    let playback = playback.unwrap();
    assert_eq!(playback.gains, matched_gains(out.rms, went_in.rms));
    assert!(playback.gains.0 < 0.7 && playback.gains.1 == 1.0);
    page.click("[data-hear=\"a\"]").await;
    page.wait_for("window.daudioAnalysis.sound.state().playback.hear === 'a'")
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    let level = page.eval("window.tap()").await.as_f64().unwrap();
    assert!(near(level, went_in.rms), "{level} against {}", went_in.rms);
    page.shot("sound-matched").await;

    // A stretch the scope shows is gone round: the playing stays in it,
    // and it is marked on the scope.
    let loop_shown = "document.querySelector('[data-loop-shown]')";
    assert_eq!(
        page.eval(&format!("{loop_shown}.disabled")).await,
        json!(true)
    );
    page.eval("window.daudioAnalysis.plots.scope.zoomTo([0.5, 0.75]), true")
        .await;
    assert_eq!(
        page.eval(&format!("{loop_shown}.disabled")).await,
        json!(false)
    );
    page.click("[data-loop-shown]").await;
    page.wait_for("window.daudioAnalysis.sound.state().playback.loop !== undefined")
        .await;
    let (_, playback) = state().await;
    assert_eq!(playback.unwrap().region, Some((0.5, 0.75)));
    assert_eq!(
        page.eval("[window.daudioAnalysis.plots.scope.region, window.daudioAnalysis.plots.spectrogram.region]")
            .await,
        json!([[0.5, 0.75], [0.5, 0.75]])
    );
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    for _ in 0..4 {
        let at = page.eval(position).await.as_f64().unwrap();
        assert!((0.5..=0.75).contains(&at), "at {at}");
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }
    page.shot("sound-loop").await;
    // The backend knows where the pane is.
    let (_, playback) = state().await;
    let heard = playback.unwrap().heard.expect("the pane says what it does");
    assert_eq!(
        (heard.state.as_str(), heard.engine.as_str()),
        ("playing", "worklet")
    );
    assert!((0.5..=0.75).contains(&heard.position), "{}", heard.position);

    // Stopped from outside, it stops here, and nothing comes out.
    client::post(&info, "/api/play", &json!({ "op": "stop" }))
        .await
        .unwrap();
    page.wait_for(&format!(
        "{lamp} === 'stopped' && document.querySelector('[data-stop]').disabled"
    ))
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert_eq!(page.eval("window.tap()").await.as_f64(), Some(0.0));

    // The other engine, where the first cannot be had: asked for in the
    // address, it plays the same asking.
    let url = format!(
        "http://127.0.0.1:{}/analysis?engine=buffer#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 900, 900).await;
    page.wait_for("window.daudioAnalysis?.sound?.state().sounds.length === 2")
        .await;
    page.click("[data-play]").await;
    page.wait_for(&format!("{lamp} === 'playing'")).await;
    assert_eq!(
        page.eval("document.querySelector('[data-play-state]').textContent")
            .await,
        json!("playing, buffer")
    );
    let first = page.eval(position).await.as_f64().unwrap();
    page.wait_for(&format!(
        "{position} > {first} + 0.1 || {position} < {first}"
    ))
    .await;
    page.shot("sound-buffer").await;
    drop(page);
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_sound_library_is_searched_shown_added_to_and_played_through_the_circuit() {
    use daudio_server::sounds;

    if !ngspice() || !dsp_for_pages() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("overdrive.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 900, 900).await;
    let state = "document.querySelector('[data-sounds-state]').textContent";
    let says = "document.querySelector('[data-sound-says]').textContent";
    let names = "[...document.querySelector('[data-sound-list]').options].map((o) => o.value)";
    let value = |name: &str| format!("document.querySelector('[data-{name}]').value");
    page.wait_for(&format!(
        "window.daudioAnalysis?.library !== undefined && {state} === '12 sounds' \
         && window.daudioAnalysis?.source !== undefined"
    ))
    .await;
    // The library is under the source bar when the source is a sound.
    page.click("[data-kind='sound']").await;
    page.wait_for("!document.querySelector('[data-sounds]').hidden")
        .await;
    shares_the_tokens(&mut page).await;

    // The starter set, and the ones that answer a search.
    page.eval(
        "(() => { const search = document.querySelector('[data-sound-search]'); \
         search.value = 'bass-di'; search.dispatchEvent(new Event('input', { bubbles: true })); })()",
    )
    .await;
    page.wait_for(&format!("{state} === '1 sound'")).await;
    assert_eq!(page.eval(names).await, json!(["bass-di"]));
    // What the pane says of it and draws is the backend's picture of
    // it, and its level and source are its record's.
    let library = sounds::Library::starter_only();
    let wanted = sounds::picture(&library, "bass-di", 600).unwrap();
    page.wait_for(&format!("{says}.endsWith({:?})", wanted.text))
        .await;
    let record = library.find("bass-di").unwrap();
    let source = record.source.as_ref().unwrap();
    assert_eq!(
        page.eval(&format!(
            "[{}, {}, {}]",
            value("sound-full-scale"),
            value("source-kind"),
            value("source-resistance")
        ))
        .await,
        json!([record.full_scale, source.kind, source.resistance])
    );
    assert_eq!(
        page.eval(
            "(({ y }) => [y.length, y[200], y[201]])(window.daudioAnalysis.library.plot.traces[0])"
        )
        .await,
        json!([1200, wanted.low[100], wanted.high[100]])
    );
    let licence = page
        .eval("document.querySelector('[data-sound-licence]').textContent")
        .await;
    assert!(licence.as_str().unwrap().starts_with("made"), "{licence}");
    page.shot("sounds").await;

    // A file dropped on the panel: half a second of a note. Without a
    // licence it is not added.
    page.eval(
        "(() => { const rate = 48000, count = rate / 2; \
         const bytes = new DataView(new ArrayBuffer(44 + 2 * count)); \
         const text = (at, word) => [...word].forEach((c, n) => bytes.setUint8(at + n, c.charCodeAt(0))); \
         text(0, 'RIFF'); bytes.setUint32(4, 36 + 2 * count, true); text(8, 'WAVEfmt '); \
         bytes.setUint32(16, 16, true); bytes.setUint16(20, 1, true); bytes.setUint16(22, 1, true); \
         bytes.setUint32(24, rate, true); bytes.setUint32(28, 2 * rate, true); \
         bytes.setUint16(32, 2, true); bytes.setUint16(34, 16, true); text(36, 'data'); \
         bytes.setUint32(40, 2 * count, true); \
         for (let n = 0; n < count; n += 1) \
           bytes.setInt16(44 + 2 * n, 16384 * Math.sin((2 * Math.PI * 110 * n) / rate), true); \
         window.daudioAnalysis.library.offer(new File([bytes], 'My Riff (take 2).wav')); })()",
    )
    .await;
    page.wait_for("!document.querySelector('[data-drop]').hidden")
        .await;
    assert_eq!(
        page.eval(&value("drop-name")).await,
        json!("my-riff-take-2")
    );
    page.shot("sounds-drop").await;
    page.click("[data-drop-add]").await;
    page.wait_for(&format!("{state} === 'not added'")).await;
    let refused = page.eval(says).await;
    assert!(
        refused
            .as_str()
            .unwrap()
            .starts_with("this sound is not kept: its licence is not known"),
        "{refused}"
    );
    assert!(!bench.projects.path().join("sounds").exists());
    // With one it is, as a guitar straight in, and is the one chosen.
    page.eval(
        "(() => { document.querySelector('[data-drop-licence]').value = 'own'; \
         document.querySelector('[data-drop-instrument]').value = 'guitar'; \
         document.querySelector('[data-drop-capture]').value = 'di'; })()",
    )
    .await;
    page.click("[data-drop-add]").await;
    page.wait_for(&format!(
        "{} === 'my-riff-take-2' && {says}.startsWith('added my-riff-take-2')",
        value("sound-list")
    ))
    .await;
    assert!(
        bench
            .projects
            .path()
            .join("sounds/my-riff-take-2.wav")
            .is_file()
    );
    assert_eq!(
        page.eval(&format!(
            "[{}, {}, document.querySelector('[data-drop]').hidden]",
            value("source-kind"),
            value("sound-full-scale")
        ))
        .await,
        json!(["pickup", "1V", true])
    );

    // Rendered through the circuit at another level than its record's:
    // full scale as 200 mV, so the note of half of it is 100 mV.
    page.eval("(() => { document.querySelector('[data-sound-full-scale]').value = '200mV'; })()")
        .await;
    assert_eq!(
        page.eval("window.daudioAnalysis.library.settings('render')")
            .await,
        json!({
            "name": "sound-render",
            "kind": "render",
            "signal": { "kind": "sound", "name": "my-riff-take-2", "full_scale": "200mV" },
            "driver": { "kind": "pickup", "resistance": "6k", "inductance": "2.5", "capacitance": "500p" },
        })
    );
    page.click("[data-sound-render]").await;
    page.wait_for(&format!("{state} === 'rendered'")).await;
    let runs = client::get(&info, "/api/sim/runs?project=overdrive")
        .await
        .unwrap();
    assert_eq!(runs["runs"][0]["name"], "sound-render", "{runs}");
    assert!(runs["runs"][0]["audio"].as_u64().unwrap() > 0, "{runs}");
    page.shot("sounds-rendered").await;
    server.shutdown().await.unwrap();
}

/// The overdrive's board, drawn in the pane the schematic is in: what is
/// picked in one view is picked in the other, the board is seen from
/// either side with its layers shown or not, and the pane says what a
/// piece measures.
/// A view is set a frame after its pieces are drawn and marked, so a
/// test that has seen the mark may find a piece where the last view put
/// it. A click aimed at once then went where the piece no longer was
/// when the browser's frame came between the finding and the press: on
/// the board, to the board's edge in place of Q1, after which nothing
/// told the other panes of Q1 and the wait for that ran out. Here the
/// thing moves as soon as it is found, every time, and the click is
/// where it comes to rest.
#[tokio::test]
async fn a_click_lands_on_a_thing_that_moves_after_it_is_found() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let mut page = browser.open("about:blank", 600, 400).await;
    page.wait_for("document.body !== null").await;
    page.eval(
        "(() => { \
           const thing = document.createElement('button'); \
           thing.id = 'thing'; \
           thing.style.cssText = 'position: absolute; left: 20px; top: 20px; width: 40px; height: 20px'; \
           document.body.append(thing); \
           window.clicks = []; \
           document.addEventListener('click', (event) => window.clicks.push(event.target.id || 'elsewhere')); \
           const measure = thing.getBoundingClientRect.bind(thing); \
           let found = false; \
           thing.getBoundingClientRect = () => { \
             const box = measure(); \
             if (!found) { found = true; queueMicrotask(() => { thing.style.left = '400px'; thing.style.top = '300px'; }); } \
             return box; }; \
           return true; })()",
    )
    .await;
    page.click("#thing").await;
    page.wait_for("window.clicks.length > 0").await;
    assert_eq!(page.eval("window.clicks").await, json!(["thing"]));
    assert_eq!(
        page.eval("document.querySelector('#thing').style.left")
            .await,
        "400px"
    );
}

#[tokio::test]
async fn the_canvas_shows_the_board_with_what_was_picked_on_the_schematic() {
    use daudio_core::board::Board;
    use daudio_core::board::scene::{Seen, Sheet as BoardSheet, picture};
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    fs::write(directory.join("circuit.json"), fixture("overdrive.json")).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let mut socket = connect(&server).await;

    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1200, 800).await;
    page.wait_for("document.querySelector(\"[data-key='component:U1a']\") !== null")
        .await;
    assert_eq!(page.eval("window.daudioCanvas.view()").await, "schematic");
    assert_eq!(
        page.eval("document.querySelector('[data-board-tools]').hidden")
            .await,
        true
    );

    // No board yet: the board's view says so, and how to start one.
    page.click("[data-view='board']").await;
    page.wait_for(
        "document.querySelector('[data-state]').textContent.startsWith('This project has no board yet')",
    )
    .await;
    assert_eq!(
        page.eval("document.querySelectorAll('[data-scene] > [data-key]').length")
            .await,
        0
    );
    page.press("s").await;
    page.wait_for("document.querySelector(\"[data-key='component:U1a']\") !== null")
        .await;

    // A board is started, its parts set out in rows, and one connection
    // routed. Placing is not built yet, so the file is written here.
    let started = client::post(
        &info,
        "/api/board/start",
        &json!({ "project": "overdrive", "size": [100_000, 60_000] }),
    )
    .await
    .unwrap();
    assert_eq!(started["board"]["parts"].as_array().unwrap().len(), 39);
    let file = directory.join("board.json");
    let mut board = Board::from_json(&fs::read_to_string(&file).unwrap()).unwrap();
    for (index, placed) in board.parts.iter_mut().enumerate() {
        let (column, row) = ((index % 7) as i32, (index / 7) as i32);
        placed.at = Some([10_000 + column * 13_000, 8_000 + row * 9_000]);
    }
    let catalogue = catalogue(&info).await;
    let circuit = Circuit::from_json(&fixture("overdrive.json")).unwrap();
    // One connection of the supply, straight from pad to pad.
    let wire = board
        .airwires(&circuit, &catalogue)
        .into_iter()
        .find(|wire| wire.net == "vcc")
        .expect("something of vcc to connect");
    let mut value = serde_json::to_value(&board).unwrap();
    value["tracks"] = json!([{ "net": "vcc", "layer": "front", "width": 500,
                               "points": [wire.a, wire.b] }]);
    let board = Board::from_json(&value.to_string()).unwrap();
    assert_eq!(board.problems(), Vec::new());
    fs::write(&file, board.to_json()).unwrap();

    // A component is picked on the schematic: one half of the op-amp.
    page.click("[data-key='component:U1a'] .hit").await;
    page.wait_for(
        "document.querySelector(\"[data-key='component:U1a']\").classList.contains('selected')",
    )
    .await;
    // Pinned, and not only pointed at, which marks it too.
    page.wait_for("window.daudioCanvas.pinned()?.ref === 'U1a'")
        .await;
    let pinned = event_where(
        &mut socket,
        |event| matches!(event, Event::Highlight { from, .. } if from == "circuit"),
    )
    .await;
    assert!(
        matches!(&pinned, Event::Highlight { devices, net, .. }
            if devices == &["U1".to_owned()] && net.is_none()),
        "{pinned:?}"
    );

    // On the board it is the whole case, and it is picked there.
    page.click("[data-view='board']").await;
    page.wait_for(
        "document.querySelector(\"[data-key='part:U1']\")?.classList.contains('selected') === true",
    )
    .await;
    assert_eq!(page.eval("window.daudioCanvas.view()").await, "board");
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-views] button')]\
             .map((b) => [b.dataset.view, b.getAttribute('aria-pressed')])"
        )
        .await,
        json!([
            ["schematic", "false"],
            ["board", "true"],
            ["enclosure", "false"]
        ])
    );
    let shown = page
        .eval("document.querySelector('[data-info]').innerText")
        .await;
    let shown = shown.as_str().unwrap().to_owned();
    for word in ["U1", "DIP-8", "side", "front", "takes", "pad 1", "U1a.out"] {
        assert!(shown.contains(word), "nothing of {word} in: {shown}");
    }
    // The scale is written on the frame that sets the view, which is
    // waited for: a slow browser has not drawn it yet when it is asked.
    page.wait_for("document.querySelector('[data-zoom]').textContent.endsWith('px/mm')")
        .await;
    assert!(
        page.eval("document.querySelector('[data-zoom]').textContent")
            .await
            .as_str()
            .unwrap()
            .ends_with("px/mm")
    );
    assert_eq!(
        page.eval("document.querySelector('[data-problems]').dataset.lamp")
            .await,
        "warn"
    );
    assert!(
        page.eval("document.querySelector('[data-problems]').textContent")
            .await
            .as_str()
            .unwrap()
            .ends_with("left to do")
    );

    // Piece for piece the backend's picture of the board, made with no
    // page: the same keys, the same markup.
    let sheet = BoardSheet {
        seen: Seen::default(),
        palette: PAPER,
        title: None,
    };
    let backend = picture(&board, &circuit, &catalogue, &sheet);
    let drawn = pieces(&mut page, None).await;
    assert!(drawn.as_object().unwrap().len() > 45, "{drawn:?}");
    let wanted = pieces(&mut page, Some(&backend.svg)).await;
    // The page marks what is picked; the picture does not.
    let unmarked = |piece: &serde_json::Value| {
        piece
            .as_str()
            .unwrap()
            .replace(" selected", "")
            .replace(" on-net", "")
    };
    assert_eq!(
        drawn.as_object().unwrap().len(),
        wanted.as_object().unwrap().len()
    );
    for (key, piece) in wanted.as_object().unwrap() {
        assert_eq!(unmarked(&drawn[key]), unmarked(piece), "{key}");
    }
    for key in [
        "edge",
        "copper:front:vcc",
        "part:U1",
        "part:R1",
        "port:in",
        "pad:gnd",
    ] {
        assert!(drawn.get(key).is_some(), "no piece {key}");
    }
    assert!(
        drawn
            .as_object()
            .unwrap()
            .keys()
            .any(|key| key.starts_with("air:")),
        "nothing left to connect is drawn"
    );
    // All of it is in view.
    assert_eq!(
        page.eval(
            "(() => { const c = document.querySelector('[data-canvas]').getBoundingClientRect(); \
             const s = document.querySelector('[data-scene]').getBoundingClientRect(); \
             return s.width > 200 && s.left >= c.left - 1 && s.right <= c.right + 1 && \
               s.top >= c.top - 1 && s.bottom <= c.bottom + 1; })()"
        )
        .await,
        true
    );
    page.shot("board-overdrive").await;

    // Back on the schematic it is still picked, as the section it was.
    page.press("s").await;
    page.wait_for(
        "document.querySelector(\"[data-key='component:U1a']\")?.classList.contains('selected') === true",
    )
    .await;
    page.press("b").await;
    page.wait_for(
        "document.querySelector(\"[data-key='part:U1']\")?.classList.contains('selected') === true",
    )
    .await;

    // A thing picked on the board is told to the other panes.
    page.click("[data-key='part:Q1'] .hit").await;
    // A click that went elsewhere is said here, with what the page
    // shows, and not as an event that never came.
    page.wait_for("window.daudioCanvas.pinned()?.ref === 'Q1'")
        .await;
    let pinned = event_where(
        &mut socket,
        |event| matches!(event, Event::Highlight { devices, .. } if devices == &["Q1".to_owned()]),
    )
    .await;
    assert!(matches!(&pinned, Event::Highlight { from, .. } if from == "circuit"));

    // What another pane picks is marked on the board: components, or a
    // net, which is its pads and its copper.
    client::post(
        &info,
        "/api/circuit/highlight",
        &json!({ "project": "overdrive", "refs": ["C1", "U1b"], "from": "bom" }),
    )
    .await
    .unwrap();
    page.wait_for("document.querySelectorAll('[data-scene] .picked').length === 2")
        .await;
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-scene] .picked')].map((node) => node.dataset.key).sort()"
        )
        .await,
        json!(["part:C1", "part:U1"])
    );
    let picked = client::post(
        &info,
        "/api/circuit/highlight",
        &json!({ "project": "overdrive", "net": "vcc", "from": "bom" }),
    )
    .await
    .unwrap();
    assert_eq!(picked["keys"], json!(["net:vcc"]));
    page.wait_for(
        "document.querySelector(\"[data-key='copper:front:vcc']\").classList.contains('picked')",
    )
    .await;
    assert_eq!(
        page.eval(
            "(() => { const all = [...document.querySelectorAll('[data-scene] .picked')]; \
             return all.length > 3 && all.every((node) => node.dataset.net === 'vcc'); })()"
        )
        .await,
        true
    );
    page.shot("board-net-picked").await;
    // A net that is not the circuit's, or a net with components, is
    // refused.
    for body in [
        json!({ "project": "overdrive", "net": "nowhere", "from": "bom" }),
        json!({ "project": "overdrive", "net": "vcc", "refs": ["C1"], "from": "bom" }),
    ] {
        assert!(
            client::post(&info, "/api/circuit/highlight", &body)
                .await
                .is_err(),
            "{body}"
        );
    }
    // The same pick, on the schematic, is the net's wires.
    page.press("s").await;
    page.wait_for(
        "document.querySelector(\"[data-key='net:vcc']\")?.classList.contains('picked') === true",
    )
    .await;
    page.press("b").await;
    page.wait_for(
        "document.querySelector(\"[data-key='copper:front:vcc']\")?.classList.contains('picked') === true",
    )
    .await;

    // Pointing at a thing says what it measures.
    page.press("Escape").await;
    page.hover("[data-key='part:R1'] .hit").await;
    page.wait_for("document.querySelector('[data-info]').innerText.includes('AXIAL-10.16')")
        .await;
    let shown = page
        .eval("document.querySelector('[data-info]').innerText")
        .await;
    let shown = shown.as_str().unwrap().to_owned();
    for word in ["R1", "at", "mm", "takes", "12.46 mm by 3 mm", "pad 2"] {
        assert!(shown.contains(word), "nothing of {word} in: {shown}");
    }

    // A layer's copper is hidden and shown again; pads with holes stay.
    let showing = |selector: &str| {
        format!("getComputedStyle(document.querySelector(\"{selector}\")).display !== 'none'")
    };
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-layers] button')]\
             .map((b) => [b.dataset.layer, b.getAttribute('aria-pressed')])"
        )
        .await,
        json!([
            ["front", "true"],
            ["back", "true"],
            ["silk", "true"],
            ["air", "true"]
        ])
    );
    page.click("[data-layer='front']").await;
    page.wait_for(&format!("!({})", showing("[data-key='copper:front:vcc']")))
        .await;
    assert_eq!(page.eval(&showing("[data-key='part:R1'] .pad")).await, true);
    page.click("[data-layer='air']").await;
    page.wait_for(&format!("!({})", showing(".pcb.air"))).await;
    page.click("[data-layer='silk']").await;
    page.wait_for(&format!("!({})", showing("[data-key='part:R1'] .silk")))
        .await;
    page.shot("board-layers-hidden").await;
    page.click("[data-layer='front']").await;
    page.click("[data-layer='silk']").await;
    page.wait_for(&showing("[data-key='copper:front:vcc']"))
        .await;

    // Seen from the back it is mirrored, and what is on the front is
    // behind; what was pinned stays pinned.
    page.click("[data-key='part:Q1'] .hit").await;
    let middle = "(() => { const r = document.querySelector(\"[data-key='part:C1'] .hit\")\
                  .getBoundingClientRect(); return r.x + r.width / 2; })()";
    let before = page.eval(middle).await.as_f64().unwrap();
    page.click("[data-flip]").await;
    page.wait_for("document.querySelector('[data-count]').textContent.endsWith('from the back')")
        .await;
    page.wait_for(
        "document.querySelector(\"[data-key='part:Q1']\")?.classList.contains('selected') === true",
    )
    .await;
    assert_eq!(
        page.eval("document.querySelector(\"[data-key='part:Q1']\").classList.contains('behind')")
            .await,
        true
    );
    // C1 is the first thing, at the left; from the back it is at the
    // right, once the frame that sets the view has been drawn.
    assert!(before < 600.0, "{before}");
    page.wait_for(&format!("{middle} > 600")).await;
    page.shot("board-from-the-back").await;

    // A change to the board on disk is drawn without asking.
    let mut value = serde_json::to_value(&board).unwrap();
    value["holes"] = json!([{ "at": [4000, 4000], "drill": 3200 }]);
    fs::write(
        &file,
        Board::from_json(&value.to_string()).unwrap().to_json(),
    )
    .unwrap();
    page.wait_for("document.querySelector(\"[data-key='hole:4000,4000']\") !== null")
        .await;

    // The pane remembers how this project was looked at.
    page.reload().await;
    page.wait_for("document.querySelector(\"[data-key='part:Q1']\") !== null")
        .await;
    assert_eq!(page.eval("window.daudioCanvas.view()").await, "board");
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-flip]').getAttribute('aria-pressed'), \
             document.querySelector(\"[data-layer='air']\").getAttribute('aria-pressed'), \
             document.querySelector(\"[data-layer='front']\").getAttribute('aria-pressed')]"
        )
        .await,
        json!(["true", "false", "true"])
    );
    shares_the_tokens(&mut page).await;
    drop(page);
    server.shutdown().await.unwrap();
}

/// One project, three views: the schematic, the board and the enclosure,
/// with a part picked in one picked in the others, the heat laid over
/// each, and how the project is looked at kept for the next time.
#[tokio::test]
async fn the_canvas_goes_from_schematic_to_board_to_enclosure_and_back_with_a_part_picked_and_the_heat_on()
 {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "tube-amp", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    fs::write(directory.join("circuit.json"), fixture("tube-amp.json")).unwrap();
    let chassis = format!(
        "{}/../../fixtures/enclosures/tube-amp-chassis.json",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::copy(chassis, directory.join("enclosure.json")).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let of = json!({ "project": "tube-amp" });
    client::post(&info, "/api/project/select", &of)
        .await
        .unwrap();
    // A board with everything placed, and a run at rest.
    client::post(
        &info,
        "/api/board/start",
        &json!({ "project": "tube-amp", "size": [300_000, 160_000] }),
    )
    .await
    .unwrap();
    client::post(
        &info,
        "/api/board/edit",
        &json!({ "project": "tube-amp", "ops": [{ "op": "place_all" }] }),
    )
    .await
    .unwrap();
    client::post(
        &info,
        "/api/sim/run",
        &json!({ "settings": { "name": "rest", "kind": "op" } }),
    )
    .await
    .unwrap();

    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1300, 850).await;
    let selected = |key: &str| {
        format!(
            "document.querySelector(\"[data-scene] > [data-key='{key}']\")?.classList\
             .contains('selected') === true"
        )
    };
    // Whether a piece laid over the drawing is there and can be seen.
    let seen = |key: &str| {
        format!(
            "(() => {{ const node = document.querySelector(\"[data-overlay] > [data-key='{key}']\"); \
             return node !== null && getComputedStyle(node).display !== 'none'; }})()"
        )
    };
    let views = "[...document.querySelectorAll('[data-views] button')]\
                 .map((b) => [b.dataset.view, b.getAttribute('aria-pressed')])";
    page.wait_for("document.querySelector(\"[data-key='component:RV1']\") !== null")
        .await;
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-views] button')].map((b) => b.textContent)"
        )
        .await,
        json!(["Schematic", "Board", "Enclosure"])
    );

    // The schematic: a control is picked and the heat is turned on.
    page.click("[data-key='component:RV1'] .hit").await;
    page.wait_for(&selected("component:RV1")).await;
    page.wait_for("document.querySelector('[data-heat]').hidden === false")
        .await;
    assert_eq!(page.eval(&seen("heat:V4")).await, false);
    page.click("[data-heat]").await;
    page.wait_for(&seen("heat:V4")).await;
    assert_eq!(
        page.eval("window.daudioCanvas.overlays()").await,
        json!(["heat"])
    );
    page.shot("views-schematic").await;

    // The board: the same control is picked, and the heat is still on,
    // in the board's own pieces.
    page.click("[data-view='board']").await;
    page.wait_for(&selected("part:RV1")).await;
    assert_eq!(page.eval("window.daudioCanvas.view()").await, "board");
    assert_eq!(
        page.eval("window.daudioCanvas.pinned()").await,
        json!({ "ref": "RV1" })
    );
    page.wait_for(&seen("heat:V4")).await;
    assert_eq!(
        page.eval(
            "document.querySelector(\"[data-overlay] > [data-key='heat:V4']\").classList.contains('pcb')"
        )
        .await,
        true
    );
    assert_eq!(
        page.eval("document.querySelector('[data-heat]').getAttribute('aria-pressed')")
            .await,
        "true"
    );
    // Turned off and on again here, it is the board's that goes and comes.
    page.press("h").await;
    page.wait_for(&format!("!{}", seen("heat:V4"))).await;
    page.press("h").await;
    page.wait_for(&seen("heat:V4")).await;
    // The nets by their class: the board's supplies in the supply's colour.
    assert_eq!(
        page.eval("document.querySelector('[data-classes]').hidden")
            .await,
        false
    );
    page.press("c").await;
    page.wait_for("document.querySelector('[data-scene]').classList.contains('classes')")
        .await;
    assert!(
        page.eval("document.querySelector('[data-classes-style]').textContent")
            .await
            .as_str()
            .unwrap()
            .contains(".classes .pcb.air[data-net=\"bp\"]{color:var(--supply"),
    );
    // And every net's voltage, beside a pad of it.
    page.press("v").await;
    page.wait_for(&seen("reading:net:bp")).await;
    page.shot("views-board").await;
    page.press("v").await;
    page.press("c").await;
    page.wait_for("window.daudioCanvas.overlays().join() === 'heat'")
        .await;

    // The enclosure: the control is the hole it comes through, and the
    // heat is the box's.
    page.press("e").await;
    page.wait_for(&selected("part:RV1")).await;
    assert_eq!(page.eval("window.daudioCanvas.view()").await, "enclosure");
    assert_eq!(
        page.eval(views).await,
        json!([
            ["schematic", "false"],
            ["board", "false"],
            ["enclosure", "true"]
        ])
    );
    let shown = page
        .eval("document.querySelector('[data-info]').innerText")
        .await;
    let shown = shown.as_str().unwrap().to_owned();
    for word in ["RV1", "control", "panel", "front", "hole", "behind"] {
        assert!(shown.contains(word), "nothing of {word} in: {shown}");
    }
    // The heat does not take the shaded solid away; the drawing is what
    // is looked at from here on.
    if page.eval("window.daudioCanvas.can3d()").await == json!(true) {
        page.wait_for("window.daudioCanvas.shaded() !== null").await;
        page.press("3").await;
        page.wait_for("window.daudioCanvas.shaded() === null").await;
    }
    page.wait_for(&seen("heat:panel:top")).await;
    assert!(
        page.eval("document.querySelector(\"[data-overlay] > [data-key='heat:air']\").textContent")
            .await
            .as_str()
            .unwrap()
            .contains("the air inside is at "),
    );
    // A box has no nets: nothing else is offered over it.
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-voltages]').hidden, \
              document.querySelector('[data-classes]').hidden, \
              document.querySelector('[data-heat]').hidden, \
              document.querySelector('[data-board-tools]').hidden, \
              document.querySelector('[data-box-tools]').hidden]"
        )
        .await,
        json!([true, true, false, true, false])
    );
    // The scale is written on the frame that sets the view, which is
    // waited for: a slow browser has not drawn it yet when it is asked.
    page.wait_for("document.querySelector('[data-zoom]').textContent.endsWith('px/mm')")
        .await;
    assert!(
        page.eval("document.querySelector('[data-zoom]').textContent")
            .await
            .as_str()
            .unwrap()
            .ends_with("px/mm")
    );
    // Its panels side by side: all five of a folded chassis.
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-scene] > .box.panel')].map((n) => n.dataset.key)"
        )
        .await,
        json!([
            "panel:top",
            "panel:front",
            "panel:back",
            "panel:left",
            "panel:right"
        ])
    );
    page.shot("views-enclosure-flat").await;
    // As a box, the panels that face away are not drawn, and turning it
    // brings the others round. The control stays picked while its panel
    // is in sight.
    page.click("[data-solid]").await;
    page.wait_for("document.querySelectorAll('[data-scene] > .box.panel').length === 3")
        .await;
    page.wait_for(&selected("part:RV1")).await;
    assert_eq!(
        page.eval("window.daudioCanvas.look()").await,
        json!({ "solid": true, "turn": 30 })
    );
    page.wait_for(&seen("heat:panel:front")).await;
    page.shot("views-enclosure-solid").await;
    for _ in 0..6 {
        page.press("]").await;
    }
    page.wait_for("window.daudioCanvas.look().turn === 210")
        .await;
    page.wait_for(
        "document.querySelector(\"[data-scene] > [data-key='panel:back']\") !== null && \
         document.querySelector(\"[data-scene] > [data-key='panel:front']\") === null",
    )
    .await;
    // Its panel faces away now: it has no piece here, and is picked still.
    assert_eq!(
        page.eval("document.querySelector(\"[data-key='part:RV1']\") === null")
            .await,
        true
    );
    assert_eq!(
        page.eval("window.daudioCanvas.pinned()").await,
        json!({ "ref": "RV1" })
    );

    // And back, through the board, to the schematic: picked throughout,
    // the heat on throughout.
    page.press("b").await;
    page.wait_for(&selected("part:RV1")).await;
    page.wait_for(&seen("heat:V4")).await;
    page.press("s").await;
    page.wait_for(&selected("component:RV1")).await;
    page.wait_for(&seen("heat:V4")).await;
    assert_eq!(page.eval("window.daudioCanvas.view()").await, "schematic");
    assert_eq!(
        page.eval("window.daudioCanvas.overlays()").await,
        json!(["heat"])
    );

    // Somebody asks for a view, and for a piece in it.
    let shown = client::post(
        &info,
        "/api/circuit/show",
        &json!({ "view": "enclosure", "target": "RV3" }),
    )
    .await
    .unwrap();
    assert_eq!(shown["key"], "component:RV3");
    assert_eq!(shown["view"], "enclosure");
    page.wait_for("window.daudioCanvas.view() === 'enclosure'")
        .await;
    page.wait_for("window.daudioCanvas.pinned()?.ref === 'RV3'")
        .await;
    let refused = client::post(&info, "/api/circuit/show", &json!({ "view": "3d" }))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("there is no view `3d`; the views are schematic, board, enclosure"),
        "{refused}"
    );

    // How the project was looked at is kept: opened again, it is the
    // enclosure as a box turned as it was, with the heat on.
    page.wait_for(&seen("heat:panel:top")).await;
    let mut again = browser.open(&url, 1300, 850).await;
    again
        .wait_for("document.querySelectorAll('[data-scene] > .box.panel').length === 3")
        .await;
    assert_eq!(again.eval("window.daudioCanvas.view()").await, "enclosure");
    assert_eq!(
        again.eval("window.daudioCanvas.look()").await,
        json!({ "solid": true, "turn": 210 })
    );
    assert_eq!(
        again.eval("window.daudioCanvas.overlays()").await,
        json!(["heat"])
    );
    again.wait_for(&seen("heat:panel:top")).await;
}

/// From a pane just opened, with no command typed: a sound of the
/// library is picked and played through the circuit, then the
/// generator's signal; a sound is added from a file with the button,
/// renamed and removed. What sounds is read off the engine's tap, the
/// browser being muted.
#[tokio::test]
async fn a_source_is_picked_and_played_through_the_circuit_from_the_pane() {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("overdrive.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 1000).await;
    let doing = "document.querySelector('[data-source-state]').dataset.doing";
    let chosen = "document.querySelector('[data-source-says]').textContent";
    let disabled = |name: &str| format!("document.querySelector('[data-{name}]').disabled");
    page.wait_for(
        "window.daudioAnalysis?.source !== undefined && window.daudioAnalysis?.library !== undefined \
         && window.daudioAnalysis?.generator !== undefined \
         && Boolean(window.daudioAnalysis?.sound)",
    )
    .await;
    // Nothing has run: the pane says what to press, not a command.
    let empty = page
        .eval("document.querySelector('[data-state]').textContent")
        .await;
    assert_eq!(
        empty,
        "Nothing has run yet. Choose a source above and press Play through the circuit to hear \
         it, or Run a transient under it to see it."
    );
    shares_the_tokens(&mut page).await;
    page.shot("source-empty").await;

    // A sound of the library: the bar says which, and its panel is the
    // one under the bar.
    page.click("[data-kind='sound']").await;
    page.wait_for("!document.querySelector('[data-sounds]').hidden")
        .await;
    assert_eq!(
        page.eval("document.querySelector('[data-generator]').hidden")
            .await,
        true
    );
    page.eval(
        "(() => { const list = document.querySelector('[data-sound-list]'); list.value = 'test-tone'; \
         list.dispatchEvent(new Event('change', { bubbles: true })); })()",
    )
    .await;
    page.wait_for(&format!("{chosen}.startsWith('test-tone, test')"))
        .await;
    // Half a second of it, so that the run is short.
    page.eval("(() => { document.querySelector('[data-source-time]').value = '0.05s'; })()")
        .await;
    page.wait_for(&format!("!{}", disabled("play-through")))
        .await;

    // What is sounding, by the engine's tap: the largest sample of the
    // block that is going out.
    let sounding = "(() => { const block = window.daudioAnalysis.sound.engine.block(); \
                    return block ? Math.max(...block.map(Math.abs)) : 0; })()";
    // One press renders and then plays, with what went in to switch to.
    page.click("[data-play-through]").await;
    page.wait_for(&format!("{doing} === 'rendering'")).await;
    assert_eq!(
        page.eval("document.querySelector('[data-source-cancel]').hidden")
            .await,
        false
    );
    page.wait_for(&format!("{doing} === 'playing'")).await;
    page.wait_for(&format!("{sounding} > 0.001")).await;
    page.wait_for("Number(document.querySelector('[data-meter]').dataset.rms) > 0.0005")
        .await;
    let meter = page
        .eval("document.querySelector('[data-meter-says]').textContent")
        .await;
    assert!(
        meter.as_str().unwrap().contains("dBFS rms, peak"),
        "{meter}"
    );
    let playing = client::get(&info, "/api/play").await.unwrap();
    let a = playing["playback"]["a"]["id"].as_str().unwrap().to_owned();
    let b = playing["playback"]["b"]["id"].as_str().unwrap().to_owned();
    assert!(a.ends_with(":out") && b.ends_with(":in"), "{a} {b}");
    assert_eq!(
        playing["playback"]["a"]["of"], "the sound test-tone",
        "{playing}"
    );
    assert_eq!(
        playing["playback"]["heard"]["state"], "playing",
        "{playing}"
    );
    // The run it made is the one the views show, and the pane says so.
    let runs = client::get(&info, "/api/sim/runs?project=overdrive")
        .await
        .unwrap();
    assert_eq!(runs["runs"][0]["name"], "play", "{runs}");
    page.wait_for(
        "document.querySelector('[data-view=\"scope\"] [data-from]').textContent.startsWith('from play')",
    )
    .await;
    page.shot("source-playing").await;

    // What went in, and back; then stopped.
    page.click("[data-source-hear='b']").await;
    page.wait_for(
        "document.querySelector('[data-source-hear=\"b\"]').getAttribute('aria-pressed') === 'true'",
    )
    .await;
    let heard = client::get(&info, "/api/play").await.unwrap();
    assert_eq!(heard["playback"]["hear"], "b");
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{doing} === 'stopped'")).await;
    page.wait_for(&format!("{sounding} === 0")).await;

    // The sound alone needs no run: it is heard as it is.
    page.click("[data-play-alone]").await;
    page.wait_for(&format!("{doing} === 'playing'")).await;
    let alone = client::get(&info, "/api/play").await.unwrap();
    assert_eq!(alone["playback"]["a"]["id"], "sound:test-tone", "{alone}");
    assert!(alone["playback"]["b"].is_null(), "{alone}");
    page.wait_for(&format!("{sounding} > 0.001")).await;
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{doing} === 'stopped'")).await;

    // The generator: a waveform is a key, and the same press plays it.
    page.click("[data-kind='generator']").await;
    page.wait_for("!document.querySelector('[data-generator]').hidden")
        .await;
    page.click("[data-wave-is='square']").await;
    page.wait_for(
        "document.querySelector('[data-wave-is=\"square\"]').getAttribute('aria-pressed') === 'true' \
         && document.querySelector('[data-signal-state]').textContent === 'ready'",
    )
    .await;
    page.wait_for(&format!("{chosen}.startsWith('square')"))
        .await;
    let makes = page
        .eval("document.querySelector('[data-signal-makes]').textContent")
        .await;
    assert!(
        makes
            .as_str()
            .unwrap()
            .starts_with("Run a transient makes the analysis named generator"),
        "{makes}"
    );
    page.click("[data-play-through]").await;
    page.wait_for(&format!("{doing} === 'playing'")).await;
    page.wait_for(&format!("{sounding} > 0.001")).await;
    let generated = client::get(&info, "/api/play").await.unwrap();
    assert!(
        generated["playback"]["a"]["of"]
            .as_str()
            .unwrap()
            .contains("square"),
        "{generated}"
    );
    page.shot("source-generator").await;
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{doing} === 'stopped'")).await;
    // The two runs are there to bring back.
    assert_eq!(
        page.eval("document.querySelector('[data-shown-run]').options.length")
            .await,
        3
    );

    // A sound from a file, with the button: it opens the file chooser,
    // and the file chosen is asked about as a dropped one is.
    page.click("[data-kind='sound']").await;
    page.wait_for("!document.querySelector('[data-sounds]').hidden")
        .await;
    page.eval(
        "(() => { window.asked = 0; const input = document.querySelector('[data-sound-file]'); \
         input.addEventListener('click', (event) => { window.asked += 1; event.preventDefault(); }); })()",
    )
    .await;
    page.click("[data-sound-add]").await;
    page.wait_for("window.asked === 1").await;
    page.eval(
        "(() => { const rate = 48000, count = rate / 2; \
         const bytes = new DataView(new ArrayBuffer(44 + 2 * count)); \
         const text = (at, word) => [...word].forEach((c, n) => bytes.setUint8(at + n, c.charCodeAt(0))); \
         text(0, 'RIFF'); bytes.setUint32(4, 36 + 2 * count, true); text(8, 'WAVEfmt '); \
         bytes.setUint32(16, 16, true); bytes.setUint16(20, 1, true); bytes.setUint16(22, 1, true); \
         bytes.setUint32(24, rate, true); bytes.setUint32(28, 2 * rate, true); \
         bytes.setUint16(32, 2, true); bytes.setUint16(34, 16, true); text(36, 'data'); \
         bytes.setUint32(40, 2 * count, true); \
         for (let n = 0; n < count; n += 1) \
           bytes.setInt16(44 + 2 * n, 16384 * Math.sin((2 * Math.PI * 110 * n) / rate), true); \
         const chosen = new DataTransfer(); chosen.items.add(new File([bytes], 'Low A.wav')); \
         const input = document.querySelector('[data-sound-file]'); input.files = chosen.files; \
         input.dispatchEvent(new Event('change', { bubbles: true })); })()",
    )
    .await;
    page.wait_for("!document.querySelector('[data-drop]').hidden")
        .await;
    page.eval("(() => { document.querySelector('[data-drop-licence]').value = 'own'; })()")
        .await;
    page.click("[data-drop-add]").await;
    let listed = "[...document.querySelector('[data-sound-list]').options].map((o) => o.value)";
    page.wait_for(&format!("{listed}.includes('low-a')")).await;
    page.wait_for("document.querySelector('[data-sound-list]').value === 'low-a'")
        .await;
    assert!(bench.projects.path().join("sounds/low-a.wav").is_file());

    // Renamed, and then removed: each asks first.
    page.wait_for(&format!("!{}", disabled("sound-rename")))
        .await;
    page.click("[data-sound-rename]").await;
    page.wait_for("!document.querySelector('[data-ask]').hidden")
        .await;
    page.eval("(() => { document.querySelector('[data-ask-text]').value = 'low-a-110'; })()")
        .await;
    page.click("[data-ask-ok]").await;
    page.wait_for(&format!("{listed}.includes('low-a-110')"))
        .await;
    assert!(bench.projects.path().join("sounds/low-a-110.wav").is_file());
    assert!(!bench.projects.path().join("sounds/low-a.wav").exists());
    page.wait_for("document.querySelector('[data-sound-list]').value === 'low-a-110'")
        .await;
    page.shot("source-library").await;
    // The list was read again after the rename, and its buttons are
    // not to be had while it is.
    page.wait_for(&format!("!{}", disabled("sound-remove")))
        .await;
    page.click("[data-sound-remove]").await;
    page.wait_for("!document.querySelector('[data-ask]').hidden")
        .await;
    page.click("[data-ask-ok]").await;
    page.wait_for(&format!("!{listed}.includes('low-a-110')"))
        .await;
    assert!(!bench.projects.path().join("sounds/low-a-110.wav").exists());
    assert!(
        bench
            .projects
            .path()
            .join(".trash/sounds")
            .read_dir()
            .unwrap()
            .count()
            >= 2
    );
    // A sound that comes with the app keeps its name and stays.
    assert_eq!(page.eval(&disabled("sound-remove")).await, true);

    // Another backend on the same projects has the runs to show, and
    // their sounds to play: they were kept in the cache.
    server.shutdown().await.unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let again = client::get(&info, "/api/sim/runs?project=overdrive")
        .await
        .unwrap();
    assert_eq!(again["runs"].as_array().unwrap().len(), 2, "{again}");
    assert_eq!(
        [&again["runs"][0]["id"], &again["runs"][1]["id"]],
        [&json!(2), &json!(1)],
        "{again}"
    );
    assert_eq!(again["runs"][1]["name"], "play", "{again}");
    assert_eq!(again["runs"][1]["stale"], false, "{again}");
    let sounds = client::get(&info, "/api/play?project=overdrive")
        .await
        .unwrap();
    let ids: Vec<&str> = sounds["sounds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sound| sound["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["2:out", "2:in", "1:out", "1:in"]);
    let report = client::get(&info, "/api/sim/report?project=overdrive&id=1")
        .await
        .unwrap();
    assert_eq!(report["report"]["name"], "play", "{report}");
    // A new run is numbered after them.
    client::post(
        &info,
        "/api/sim/run",
        &json!({ "project": "overdrive", "settings": { "name": "rest", "kind": "op" } }),
    )
    .await
    .unwrap();
    let after = client::get(&info, "/api/sim/runs?project=overdrive")
        .await
        .unwrap();
    assert_eq!(after["runs"][0]["id"], 3, "{after}");
    server.shutdown().await.unwrap();
}

/// A knob turned in the pane is a trial position: the runs the pane
/// shows are made again with it, the circuit's file is as it was until
/// the positions are kept, and going back to what is stored brings the
/// first curves back. A position tried from outside shows on the knob.
#[tokio::test]
async fn a_knob_turned_in_the_pane_is_tried_and_the_runs_follow() {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let file = store.directory(&made).join("circuit.json");
    fs::write(&file, fixture("overdrive.json")).unwrap();
    let stored = fs::read(&file).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    // The response and a short transient, as the knobs are stored.
    for settings in [
        json!({ "name": "response", "kind": "ac" }),
        json!({ "name": "wave", "kind": "tran", "time": "20ms" }),
    ] {
        client::post(&info, "/api/sim/run", &json!({ "settings": settings }))
            .await
            .unwrap();
    }
    // The newest run of a kind: its number, whether it is stale, and
    // what it found, in its first line.
    let newest = |kind: &'static str| {
        let info = info.clone();
        async move {
            let runs = client::get(&info, "/api/sim/runs?project=overdrive")
                .await
                .unwrap();
            let run = runs["runs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|run| run["kind"] == kind)
                .unwrap()
                .clone();
            (
                run["id"].as_u64().unwrap(),
                run["stale"].as_bool().unwrap(),
                run["says"].as_str().unwrap().to_owned(),
            )
        }
    };
    let (first_id, stale, first_said) = newest("ac").await;
    assert!(!stale);

    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    // Tall, so that the scope and the response are both drawn.
    let mut page = browser.open(&url, 1100, 2400).await;
    let knob = |name: &str| format!("document.querySelector('[data-control=\"{name}\"]')");
    let doing = "document.querySelector('[data-controls]').dataset.doing";
    let scope_stale = "document.querySelector('[data-view=\"scope\"]').classList.contains('stale')";
    page.wait_for(&format!(
        "document.querySelectorAll('[data-knobs] .knob').length === 3 \
         && {}.dataset.turn === '0.500' && {doing} === 'stored'",
        knob("RV1")
    ))
    .await;
    page.wait_for(
        "!document.querySelector('[data-view=\"scope\"]').hidden \
         && !document.querySelector('[data-view=\"response\"]').hidden",
    )
    .await;
    assert_eq!(
        page.eval(&format!(
            "{}.querySelector('.name').textContent",
            knob("RV1")
        ))
        .await,
        "Drive"
    );
    let figure = page
        .eval(&format!(
            "{}.querySelector('.figure').textContent",
            knob("RV1")
        ))
        .await;
    assert!(figure.as_str().unwrap().starts_with("0.50 · "), "{figure}");
    shares_the_tokens(&mut page).await;
    page.shot("controls-stored").await;

    // Drive turned all the way up, with the keys: a trial position.
    page.click("[data-control='RV1'] .dial").await;
    page.press("End").await;
    page.wait_for(&format!(
        "{}.dataset.turn === '1.000' && {}.dataset.tried === 'true'",
        knob("RV1"),
        knob("RV1")
    ))
    .await;
    // The transient is of another position now: stale, and dimmed,
    // until it has been made again.
    page.wait_for(scope_stale).await;
    page.wait_for(&format!("!{scope_stale} && {doing} === 'tried'"))
        .await;
    // The response was made again, and with more drive it is another.
    let (turned_id, stale, turned_said) = newest("ac").await;
    assert!(turned_id > first_id && !stale, "{turned_id} {stale}");
    assert_ne!(turned_said, first_said);
    let (_, stale, _) = newest("tran").await;
    assert!(!stale);
    page.wait_for(
        "document.querySelector('[data-view=\"response\"] [data-from]').textContent.startsWith('from response') \
         && !document.querySelector('[data-view=\"response\"]').classList.contains('stale')",
    )
    .await;
    assert_eq!(
        page.eval("document.querySelector('[data-controls-state]').textContent")
            .await,
        "trial positions: not stored"
    );
    // Nothing of that is in the circuit's file.
    assert_eq!(fs::read(&file).unwrap(), stored);
    page.shot("controls-tried").await;

    // Back to stored: the first curves again, and the run of them is
    // the one that was kept, not made twice.
    page.click("[data-controls-back]").await;
    page.wait_for(&format!(
        "{}.dataset.turn === '0.500' && {}.dataset.tried === 'false'",
        knob("RV1"),
        knob("RV1")
    ))
    .await;
    page.wait_for(&format!("!{scope_stale} && {doing} === 'stored'"))
        .await;
    let (_, stale, back_said) = newest("ac").await;
    assert!(!stale);
    assert_eq!(back_said, first_said);

    // A position tried from outside, as the agent's tool and the
    // command do it, shows on the knob.
    let answer = client::post(
        &info,
        "/api/controls",
        &json!({ "project": "overdrive", "op": "set", "ref": "RV2", "setting": 0.2 }),
    )
    .await
    .unwrap();
    assert_eq!(answer["tried"], true, "{answer}");
    page.wait_for(&format!(
        "{}.dataset.turn === '0.200' && {}.dataset.tried === 'true'",
        knob("RV2"),
        knob("RV2")
    ))
    .await;
    page.wait_for(&format!("!{scope_stale} && {doing} === 'tried'"))
        .await;

    // Held as A, and turned on: the response at the new position is
    // laid over the one that was held.
    let (held_id, _, _) = newest("ac").await;
    page.click("[data-controls-hold]").await;
    page.wait_for("!document.querySelector('[data-controls-release]').hidden")
        .await;
    page.click("[data-control='RV1'] .dial").await;
    page.press("Home").await;
    page.wait_for(&format!("{}.dataset.turn === '0.000'", knob("RV1")))
        .await;
    page.wait_for(&format!(
        "document.querySelector('[data-view=\"response\"] [data-compare]').value === '{held_id}' \
         && !document.querySelector('[data-view=\"response\"]').classList.contains('stale')"
    ))
    .await;
    page.wait_for("window.daudioAnalysis.plots.response.traces.length >= 2")
        .await;
    let differs = page
        .eval("document.querySelector('[data-view=\"response\"] [data-differs]').textContent")
        .await;
    let differs = differs.as_str().unwrap();
    // With no drive there is less gain than there was at half.
    assert!(
        differs.starts_with("against response ") && differs.contains("largest gain -"),
        "{differs}"
    );
    page.shot("controls-held").await;

    // Kept: now the file has them, and nothing is tried.
    assert_eq!(fs::read(&file).unwrap(), stored);
    page.click("[data-controls-keep]").await;
    page.wait_for(&format!("{doing} === 'stored'")).await;
    let kept = fs::read_to_string(&file).unwrap();
    assert!(
        kept.contains(r#"{"ref": "RV1", "name": "Drive", "setting": 0}"#)
            && kept.contains(r#"{"ref": "RV2", "name": "Tone", "setting": 0.2}"#),
        "{kept}"
    );
    assert_eq!(
        page.eval(&format!("{}.dataset.tried", knob("RV1"))).await,
        "false"
    );
    server.shutdown().await.unwrap();
}

/// A pane shorter than what the analysis pane shows is scrolled: the
/// last thing in it is reached, where it was cut off at the pane's
/// lower edge with no way down, since the body of a pane does not
/// scroll. Nothing above is squeezed to make room.
#[tokio::test]
async fn the_analysis_pane_scrolls_to_what_is_below_its_pane() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("overdrive.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 650, 320).await;
    page.wait_for(
        "document.querySelectorAll('[data-knobs] .knob').length === 3          && window.daudioAnalysis?.settled()",
    )
    .await;
    let found = page
        .eval(
            r#"(() => {
              const root = document.querySelector('#page');
              const shown = [...root.children].filter((part) => !part.hidden && part.offsetParent !== null);
              const heights = () => shown.map((part) => Math.round(part.getBoundingClientRect().height));
              const before = heights();
              const last = shown.at(-1);
              const below = last.getBoundingClientRect().bottom > window.innerHeight;
              root.scrollTop = root.scrollHeight;
              return {
                below,
                reached: last.getBoundingClientRect().bottom <= window.innerHeight + 1,
                squeezed: shown.filter((part) => part.scrollHeight > part.clientHeight + 1
                  && getComputedStyle(part).overflowY === 'hidden').length,
                same: JSON.stringify(before) === JSON.stringify(heights()),
                sideways: document.documentElement.scrollWidth > window.innerWidth,
              };
            })()"#,
        )
        .await;
    assert_eq!(
        found,
        json!({ "below": true, "reached": true, "squeezed": 0, "same": true, "sideways": false }),
        "the pane is 320 px tall and shows more than that"
    );
}

/// A knob turned changes its figure's words and brings its "stored"
/// key: neither moves a knob, the one turned or another, at a width
/// where the knobs stand in more than one row and at one where they
/// stand in one. The line that says a check found the circuit outside
/// the limit at every stepping moves none either, and widens nothing.
#[tokio::test]
async fn a_knob_s_words_changing_moves_no_knob_in_the_analysis_pane() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("overdrive.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    for width in [700, 1400] {
        let mut page = browser.open(&url, width, 900).await;
        page.wait_for(
            "document.querySelectorAll('[data-knobs] .knob').length === 3 \
             && window.daudioAnalysis?.settled()",
        )
        .await;
        let found = page
            .eval(
                r#"(() => {
                  const knobs = [...document.querySelectorAll('[data-knobs] .knob')];
                  const places = () => JSON.stringify(knobs.map((knob) => {
                    const box = knob.getBoundingClientRect();
                    const dial = knob.querySelector('.dial').getBoundingClientRect();
                    return [box.left, box.top, box.width, box.height, dial.left, dial.top]
                      .map((figure) => Math.round(figure * 10));
                  }));
                  const before = places();
                  const says = [];
                  for (const knob of knobs) {
                    for (const words of ['0', '0.93 · 7.16 kΩ | 2.84 kΩ, log', '1.00 · 1000.00 MΩ | 1000.00 MΩ, reverse log']) {
                      knob.querySelector('.figure').textContent = words;
                      for (const shown of [true, false]) {
                        knob.querySelector('.reset').hidden = !shown;
                        says.push(places() === before);
                      }
                    }
                  }
                  const tops = new Set(knobs.map((knob) => Math.round(knob.getBoundingClientRect().top)));
                  return {
                    still: says.every((same) => same),
                    rows: tops.size,
                    sideways: document.documentElement.scrollWidth > window.innerWidth,
                  };
                })()"#,
            )
            .await;
        assert_eq!(found["still"], json!(true), "at {width} px: {found}");
        assert_eq!(found["sideways"], json!(false), "at {width} px: {found}");
        assert_eq!(
            found["rows"],
            json!(if width == 700 { 2 } else { 1 }),
            "at {width} px: {found}"
        );
        // Nor does what a check found outside the limit at every
        // stepping, which comes while the circuit plays: the line at
        // its longest, and one no backend writes that has a word with
        // nowhere to fold, widen nothing and move no knob, and the line
        // is as tall with them as it is with nothing in it. All of it
        // is the line's title where it is cut.
        let found = page
            .eval(
                r#"(() => {
                  const live = document.querySelector('[data-live]');
                  const line = live.querySelector('[data-live-outside]');
                  const pane = live.closest('.analysis-pane');
                  const knobs = [...document.querySelectorAll('[data-knobs] .knob')];
                  const places = () => JSON.stringify([
                    ...knobs.map((knob) => {
                      const box = knob.getBoundingClientRect();
                      return [box.left, box.top, box.width, box.height];
                    }),
                    [live.getBoundingClientRect().width, line.getBoundingClientRect().height, document.documentElement.scrollWidth,
                     pane.scrollWidth, line.scrollWidth - line.clientWidth],
                  ].map((one) => one.map((figure) => Math.round(figure * 10))));
                  const was = [live.hidden, line.textContent];
                  live.hidden = false;
                  line.textContent = '';
                  const before = places();
                  const says = {};
                  for (const [name, words] of Object.entries({
                    longest: 'Outside 0.5 dB at every stepping: 123.45 dB at best at 0.001 V and A control with a long name at 0.25, and 14 more settings. Render with ngspice is the exact one.',
                    unbroken: 'Outside'.repeat(80),
                  })) {
                    line.textContent = words;
                    says[name] = places() === before;
                  }
                  const shown = line.getBoundingClientRect();
                  const out = {
                    ...says,
                    tall: Math.round(shown.height) > 0,
                    within: shown.right <= live.getBoundingClientRect().right + 0.5,
                    colour: getComputedStyle(line).color !== getComputedStyle(live.querySelector('[data-live-says]')).color,
                  };
                  [live.hidden, line.textContent] = was;
                  return out;
                })()"#,
            )
            .await;
        assert_eq!(
            found,
            json!({ "longest": true, "unbroken": true, "tall": true, "within": true, "colour": true }),
            "at {width} px"
        );
    }
    server.shutdown().await.unwrap();
}

/// A press that starts a run moves nothing: over every frame from the
/// press until what it started has ended, the pane keeps its
/// arrangement (tabs or all at once), what stands above the views stays
/// where it is and as tall as it is, no text changes its size or its
/// face, the panels are all there, and the view that is shown changes
/// at most once, when the run arrives. The pane is as wide as the
/// bench's, where a longer word in a row is a line more.
#[tokio::test]
async fn the_analysis_pane_holds_still_while_a_press_starts_a_run() {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("overdrive.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    for settings in [
        json!({ "name": "response", "kind": "ac" }),
        json!({ "name": "wave", "kind": "tran", "time": "20ms" }),
    ] {
        client::post(&info, "/api/sim/run", &json!({ "settings": settings }))
            .await
            .unwrap();
    }
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 650, 900).await;
    let doing = "document.querySelector('[data-controls]').dataset.doing";
    let source = "document.querySelector('[data-source-state]').dataset.doing";
    page.wait_for(&format!(
        "document.querySelectorAll('[data-knobs] .knob').length === 3 && {doing} === 'stored' \
         && Boolean(window.daudioAnalysis?.sound) && window.daudioAnalysis.settled() \
         && !document.querySelector('[data-play-through]').disabled \
         && !document.querySelector('[data-tabs]').hidden \
         && document.querySelectorAll('[data-tabs] button').length >= 2 \
         && document.querySelectorAll('#page > [data-view]:not([hidden])').length === 1"
    ))
    .await;
    // The pane has drawn what there was when it opened.
    page.wait_for("new Promise((done) => setTimeout(() => done(true), 500))")
        .await;
    page.wait_for("window.daudioAnalysis.settled()").await;
    // What a frame is held to. A thing above the views by where it is
    // and how tall; a text by its size and face, under a name that is
    // its own from frame to frame.
    page.eval(
        r#"(() => {
          const root = document.querySelector('#page');
          const frame = () => {
            const above = {};
            for (const part of root.children) {
              if (part.dataset.view !== undefined || part.hidden) continue;
              if (part.matches('.report, .readings')) continue;
              const box = part.getBoundingClientRect();
              above[part.className.split(' ')[0] || part.tagName] = `${Math.round(box.top)} ${Math.round(box.height)}`;
            }
            const fonts = {};
            for (const one of root.querySelectorAll('h2, button, label, .lamp, .figure, .readout, li, th, td')) {
              if (one.offsetParent === null) continue;
              const style = getComputedStyle(one);
              const name = `${one.parentElement.className} ${one.tagName} ${one.className} ${[...one.attributes].filter((a) => a.name.startsWith('data-')).map((a) => a.name).join(' ')}`;
              (fonts[name] ??= new Set()).add(`${style.fontSize} ${style.fontFamily}`);
            }
            return {
              stacked: root.classList.contains('stacked'),
              rendering: document.querySelector('[data-source-state]').dataset.doing === 'rendering',
              above,
              fonts,
              panels: root.querySelectorAll(':scope > [data-view]').length,
              shown: [...root.querySelectorAll(':scope > [data-view]:not([hidden])')].map((view) => view.dataset.view).join(),
            };
          };
          const watch = (window.watch = { frames: [], on: false });
          const tick = () => {
            if (!watch.on) return;
            watch.frames.push(frame());
            requestAnimationFrame(tick);
          };
          watch.start = () => {
            watch.frames = [frame()];
            watch.on = true;
            requestAnimationFrame(tick);
          };
          // What changed over the frames, in words: nothing, when the
          // pane held still.
          // With `rendering`, only the frames until the render ended
          // are held: what it made then arrives, the sounds to compare
          // first, and has its room.
          watch.stop = (rendering = false) => {
            watch.on = false;
            watch.frames.push(frame());
            const arrived = watch.frames.findIndex((one) => one.above.player !== undefined);
            const until = !rendering
              ? watch.frames.length
              : arrived < 0
                ? watch.frames.findLastIndex((one) => one.rendering) + 1
                : arrived;
            const [first, ...rest] = watch.frames.slice(0, until);
            const found = new Set();
            const fonts = {};
            let views = 0;
            let last = first;
            for (const one of [first, ...rest]) {
              if (one.stacked !== first.stacked) found.add('the arrangement changed between tabs and all at once');
              if (one.panels !== 5) found.add(`there were ${one.panels} views in the document`);
              for (const name of new Set([...Object.keys(first.above), ...Object.keys(one.above)])) {
                if (one.above[name] !== first.above[name]) found.add(`${name} was at ${first.above[name]} and then at ${one.above[name]}`);
              }
              for (const [name, set] of Object.entries(one.fonts)) {
                fonts[name] ??= new Set();
                for (const font of set) fonts[name].add(font);
              }
              if (one.shown !== last.shown) views += 1;
              last = one;
            }
            for (const [name, set] of Object.entries(fonts)) {
              if (set.size > 1) found.add(`the text of ${name} was ${[...set].join(' and ')}`);
            }
            if (views > 1) found.add(`the view shown changed ${views} times`);
            return { frames: rest.length + 1, found: [...found] };
          };
        })()"#,
    )
    .await;
    // A key is as wide when it cannot be pressed as when it can: a row
    // that wraps would else be laid out anew by a press that disables
    // one, at whatever width of pane and of letters puts it at the edge.
    let widths = page
        .eval(
            "[...document.querySelectorAll('[data-source] button, [data-controls] button')]\
             .filter((key) => !key.hidden).map((key) => { const was = key.disabled; \
             key.disabled = false; const can = key.getBoundingClientRect().width; \
             key.disabled = true; const cannot = key.getBoundingClientRect().width; \
             key.disabled = was; return can === cannot ? null : `${key.textContent}: ${can} and ${cannot}`; })\
             .filter(Boolean)",
        )
        .await;
    assert_eq!(
        widths,
        json!([]),
        "keys whose width follows whether they can be pressed"
    );
    let pause = "new Promise((done) => setTimeout(() => done(true), 600))";
    let ended = format!(
        "['stored', 'tried'].includes({doing}) && {source} !== 'rendering' \
         && window.daudioAnalysis.settled()"
    );
    // Each press, and what to wait for once it has been made.
    let presses: [(&str, &str, &str); 6] = [
        ("sweep of RV1", "[data-control='RV1'] .sweep", ""),
        ("sweep of RV2", "[data-control='RV2'] .sweep", ""),
        ("sweep of RV3", "[data-control='RV3'] .sweep", ""),
        ("a knob turned", "[data-control='RV1'] .dial", "ArrowUp"),
        ("back to stored", "[data-controls-back]", ""),
        ("Run a transient", "[data-run-signal]", ""),
    ];
    for (what, selector, key) in presses {
        if key.is_empty() {
            page.eval("window.watch.start()").await;
            page.click(selector).await;
        } else {
            // The click only takes the dial: the key is the press.
            page.click(selector).await;
            page.wait_for(&ended).await;
            page.eval("window.watch.start()").await;
            page.press(key).await;
        }
        // What the press started is going, or was over within a frame;
        // then it and what follows it are over, the runs that come when
        // a knob has rested too.
        page.wait_for(pause).await;
        page.wait_for(&ended).await;
        page.wait_for("new Promise((done) => setTimeout(() => done(true), 1200))")
            .await;
        page.wait_for(&ended).await;
        let seen = page.eval("window.watch.stop()").await;
        // Fewer when the computer is busy, but never none.
        assert!(seen["frames"].as_u64().unwrap() > 3, "{what}: {seen}");
        assert_eq!(seen["found"], json!([]), "{what}: {seen}");
        page.shot(&format!("still-{}", what.replace(' ', "-")))
            .await;
    }

    // Play through the circuit: nothing moves while it renders. What
    // the render made then arrives, the two sounds to compare and what
    // is playing, and takes its room.
    page.eval("(() => { document.querySelector('[data-source-time]').value = '0.05s'; })()")
        .await;
    page.eval("window.watch.start()").await;
    page.click("[data-play-through]").await;
    page.wait_for(&format!("{source} === 'rendering'")).await;
    page.wait_for(&format!("{source} !== 'rendering'")).await;
    let seen = page.eval("window.watch.stop(true)").await;
    assert!(seen["frames"].as_u64().unwrap() > 3, "rendering: {seen}");
    assert_eq!(seen["found"], json!([]), "rendering: {seen}");
    page.shot("still-playing").await;
}

/// What is playing and what a render made are two answers, and either
/// may be first: the playback the press asked for, which the source bar
/// writes under itself, and the list of sounds, with which Compare two
/// renders arrives. Each order is made to happen here, by holding one
/// answer back until the other has been drawn, and in both nothing
/// that stands above what the render made moves or changes its height:
/// not when the first arrives, not when the second does, and not when
/// the sound is stopped again.
#[tokio::test]
async fn what_plays_and_what_was_rendered_arrive_in_either_order_and_move_nothing() {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    // A project for each order: one that has no render yet.
    for name in ["list-last", "playback-last"] {
        let made = store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
        fs::write(
            store.directory(&made).join("circuit.json"),
            fixture("overdrive.json"),
        )
        .unwrap();
    }
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let readout = "document.querySelector('[data-source-readout]').textContent";
    let player = "document.querySelector('[data-player]').hidden";
    // Which answer is held, what must be so while it is, and what when
    // it has come.
    let orders = [
        ("list-last", "list", format!("{readout} !== '' && {player}")),
        (
            "playback-last",
            "playback",
            format!("{readout} === '' && !{player}"),
        ),
    ];
    for (project, held, first) in orders {
        client::post(&info, "/api/project/select", &json!({ "project": project }))
            .await
            .unwrap();
        let mut page = browser.open(&url, 650, 900).await;
        page.wait_for(
            "document.querySelectorAll('[data-knobs] .knob').length === 3 \
             && Boolean(window.daudioAnalysis?.sound) && window.daudioAnalysis.settled() \
             && !document.querySelector('[data-play-through]').disabled \
             && document.querySelector('[data-player]').hidden",
        )
        .await;
        page.wait_for("new Promise((done) => setTimeout(() => done(true), 500))")
            .await;
        page.eval(
            r#"(() => {
              // What is held waits here until it is let go. The
              // playback, before it is asked for: the list says what is
              // playing too, so that one asked for would come with it.
              // The list, as the player's asking for it when it hears
              // of the render (the source bar asks for the list too,
              // for itself, and is not kept waiting).
              const hold = (window.hold = { which: null, waiting: [] });
              const wait = () => new Promise((go) => hold.waiting.push(go));
              const real = window.fetch;
              window.fetch = async (path, init) => {
                if (String(path) === '/api/play' && hold.which === 'playback') await wait();
                return real(path, init);
              };
              const sound = window.daudioAnalysis.sound;
              const refresh = sound.refresh;
              sound.refresh = async () => {
                if (hold.which === 'list') await wait();
                return refresh();
              };
              hold.go = () => {
                hold.which = null;
                for (const go of hold.waiting.splice(0)) go();
              };
              // Every frame: where each thing above what the render
              // made is, and how tall.
              const root = document.querySelector('#page');
              const frame = () => {
                const above = {};
                for (const part of root.children) {
                  if (part.matches('[data-player]')) break;
                  if (part.hidden) continue;
                  const box = part.getBoundingClientRect();
                  above[part.className.split(' ')[0]] = `${Math.round(box.top)} ${Math.round(box.height)}`;
                }
                return above;
              };
              const watch = (window.watch = { frames: [frame()], on: true });
              const tick = () => {
                if (!watch.on) return;
                watch.frames.push(frame());
                requestAnimationFrame(tick);
              };
              requestAnimationFrame(tick);
              watch.stop = () => {
                watch.on = false;
                watch.frames.push(frame());
                const [first] = watch.frames;
                const found = new Set();
                for (const one of watch.frames) {
                  for (const name of new Set([...Object.keys(first), ...Object.keys(one)])) {
                    if (one[name] !== first[name]) found.add(`${name} was at ${first[name]} and then at ${one[name]}`);
                  }
                }
                return { frames: watch.frames.length, above: Object.keys(first), found: [...found] };
              };
              document.querySelector('[data-source-time]').value = '0.05s';
              return true;
            })()"#,
        )
        .await;
        page.eval(&format!(
            "(() => {{ window.hold.which = '{held}'; return true; }})()"
        ))
        .await;
        page.click("[data-play-through]").await;
        // The one that was not held has come and is drawn, and the held
        // one is waiting: this order is the one that happened.
        page.wait_for(&format!("{first} && window.hold.waiting.length > 0"))
            .await;
        page.wait_for("new Promise((done) => setTimeout(() => done(true), 300))")
            .await;
        assert_eq!(page.eval(&first).await, json!(true), "{project}");
        page.shot(&format!("either-order-{project}-first")).await;
        page.eval("(() => { window.hold.go(); return true; })()")
            .await;
        page.wait_for(&format!("{readout} !== '' && !{player}"))
            .await;
        page.wait_for("new Promise((done) => setTimeout(() => done(true), 600))")
            .await;
        page.shot(&format!("either-order-{project}-both")).await;
        // And stopped again: what was said of the playing goes, and its
        // room stays.
        page.click("[data-source-stop]").await;
        page.wait_for(&format!("{readout} === ''")).await;
        page.wait_for("new Promise((done) => setTimeout(() => done(true), 300))")
            .await;
        let seen = page.eval("window.watch.stop()").await;
        assert!(seen["frames"].as_u64().unwrap() > 3, "{project}: {seen}");
        // The source bar is among what is held, and the strip of knobs.
        for name in ["source", "controls"] {
            assert!(
                seen["above"].as_array().unwrap().contains(&json!(name)),
                "{project}: {seen}"
            );
        }
        assert_eq!(seen["found"], json!([]), "{project}: {seen}");
    }
    server.shutdown().await.unwrap();
}

/// The controls page is the build's face: with a box, each knob is
/// where its hole is on the box's top. A knob turned there is the same
/// trial position the backend holds for every pane, and is stored only
/// when kept.
#[tokio::test]
async fn the_controls_page_shows_the_face_of_the_build_with_knobs_that_turn() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    let file = directory.join("circuit.json");
    fs::write(&file, fixture("overdrive.json")).unwrap();
    fs::write(
        directory.join("enclosure.json"),
        fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/enclosures/overdrive-125B.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let stored = fs::read(&file).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/controls#token={}",
        info.port, info.token
    );
    // Narrow, as beside the other panes or on a telephone.
    let mut page = browser.open(&url, 420, 760).await;
    page.wait_for(
        "document.querySelectorAll('[data-face] .knob').length === 3 \
         && document.querySelector('[data-face] [data-kind=\"footswitch\"]') !== null \
         && document.querySelector('[data-face] [data-kind=\"lamp\"]') !== null",
    )
    .await;
    // Level is on the left of the box's top and Drive on the right, as
    // they are drilled, and the footswitch is under them all.
    let middles = page
        .eval(
            "JSON.stringify(['RV3', 'RV2', 'RV1'].map((name) => { \
               const box = document.querySelector(`[data-control=\"${name}\"] .dial`).getBoundingClientRect(); \
               return Math.round(box.left + box.width / 2); }))",
        )
        .await;
    let middles: Vec<i64> = serde_json::from_str(middles.as_str().unwrap()).unwrap();
    assert!(
        middles[0] < middles[1] && middles[1] < middles[2],
        "{middles:?}"
    );
    assert_eq!(
        page.eval(
            "document.querySelector('.on-face[data-kind=\"footswitch\"]').getBoundingClientRect().top \
             > document.querySelector('[data-control=\"RV1\"] .dial').getBoundingClientRect().bottom"
        )
        .await,
        true
    );
    shares_the_tokens(&mut page).await;

    // Tone turned down with the keys: tried, and the backend has it.
    page.click("[data-control='RV2'] .dial").await;
    page.press("Home").await;
    page.wait_for(
        "document.querySelector('[data-control=\"RV2\"]').dataset.turn === '0.000' \
         && document.querySelector('#page').dataset.doing === 'tried'",
    )
    .await;
    let answer = client::get(&info, "/api/controls?project=overdrive")
        .await
        .unwrap();
    assert_eq!(answer["tried"], true);
    assert_eq!(answer["controls"][1]["now"], 0.0, "{answer}");
    assert_eq!(answer["controls"][1]["stored"], 0.5);
    assert_eq!(fs::read(&file).unwrap(), stored);
    assert!(
        page.eval("document.querySelector('[data-said]').textContent")
            .await
            .as_str()
            .unwrap()
            .contains("(tried; stored"),
    );
    page.shot("controls-face").await;

    // A position tried elsewhere shows here too.
    client::post(
        &info,
        "/api/controls",
        &json!({ "project": "overdrive", "op": "set", "ref": "RV1", "setting": 0.9 }),
    )
    .await
    .unwrap();
    page.wait_for("document.querySelector('[data-control=\"RV1\"]').dataset.turn === '0.900'")
        .await;
    // Back to stored, from the page.
    page.click("[data-controls-back]").await;
    page.wait_for(
        "document.querySelector('[data-control=\"RV2\"]').dataset.turn === '0.500' \
         && document.querySelector('#page').dataset.doing === 'stored'",
    )
    .await;
    assert_eq!(fs::read(&file).unwrap(), stored);
    server.shutdown().await.unwrap();
}

/// The enclosure as a shaded solid (issue 126): the overdrive's box with
/// its knobs, jacks and footswitch, turned by the pointer and by a
/// command, with a thing picked on it picked for the other panes.
#[tokio::test(flavor = "multi_thread")]
async fn the_enclosure_is_a_shaded_solid_turned_by_the_pointer_and_by_a_command() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    fs::write(directory.join("circuit.json"), fixture("overdrive.json")).unwrap();
    for (from, to) in [
        ("enclosures/overdrive-125B.json", "enclosure.json"),
        ("boards/placed/overdrive-125B-routed.json", "board.json"),
    ] {
        let from = format!("{}/../../fixtures/{from}", env!("CARGO_MANIFEST_DIR"));
        fs::copy(from, directory.join(to)).unwrap();
    }
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();

    // What the backend makes of it: the box, its lid with four screws,
    // four bosses, the board, and what is on the panels.
    let solid = client::get(&info, "/api/enclosure/solid?project=overdrive")
        .await
        .unwrap();
    assert_eq!(solid["model"]["size"], json!([65.5, 121.2, 39.8]));
    assert_eq!(solid["look"]["orbit"], json!([-35, 35]));
    let solids = solid["model"]["solids"].as_array().unwrap();
    for name in [
        "body",
        "lid",
        "board",
        "boss 1",
        "screw 4",
        "RV1",
        "in",
        "footswitch",
    ] {
        assert!(solids.iter().any(|one| one["name"] == name), "no {name}");
    }

    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1300, 850).await;
    // The project is drawn before a key is pressed: until then the pane
    // is still putting the view back as it was last looked at, and a
    // key pressed then is undone.
    page.wait_for("document.querySelector('[data-scene] > [data-key]') !== null")
        .await;
    // The test browser draws 3D with the processor (`browser.rs`), so
    // the page can: where it cannot, that is said here and not passed
    // over. The drawing that stands in for it has its own test below.
    assert_eq!(
        page.eval("window.daudioCanvas.can3d()").await,
        true,
        "the test browser has no WebGL: {}",
        page.eval(
            "(() => { const c = document.createElement('canvas'); \
             return ['webgl2', 'webgl'].map((name) => name + ': ' + (c.getContext(name) ? 'yes' : 'no')).join(', '); })()"
        )
        .await
    );
    page.press("e").await;
    page.wait_for("window.daudioCanvas.view() === 'enclosure'")
        .await;
    page.wait_for("(window.daudioCanvas.shaded()?.solids ?? 0) > 0")
        .await;
    let state = page.eval("window.daudioCanvas.shaded()").await;
    assert_eq!(state["solids"], json!(solids.len()), "{state}");
    assert_eq!(state["look"]["orbit"], json!([-35, 35]));
    assert!(
        state["api"] == "webgl2" || state["api"] == "webgl",
        "{state}"
    );
    // It is the solid that is seen, and the drawing is not.
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-solid-canvas]').hidden, \
             getComputedStyle(document.querySelector('[data-canvas]')).visibility]"
        )
        .await,
        json!([false, "hidden"])
    );
    // Something is drawn in the middle of it, and it is not the ground.
    let middle = page
        .eval(
            "(() => { const r = document.querySelector('[data-solid-canvas]')\
             .getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()",
        )
        .await;
    let middle = [middle[0].as_f64().unwrap(), middle[1].as_f64().unwrap()];
    let at_middle = page
        .eval(&format!(
            "window.daudioCanvas.solid().colourAt({}, {})",
            middle[0], middle[1]
        ))
        .await;
    let corner = page
        .eval("(() => { const r = document.querySelector('[data-solid-canvas]')\
               .getBoundingClientRect(); return window.daudioCanvas.solid().colourAt(r.x + 6, r.y + 6); })()")
        .await;
    assert_ne!(at_middle, corner, "nothing is drawn");
    // Its artwork is laid on the top, once its picture is made; the
    // box is the colour its artwork says.
    assert_eq!(solid["model"]["art"][0]["panel"], "top");
    assert_eq!(solids[0]["colour"], json!([0x2f, 0x33, 0x38]));
    page.wait_for("window.daudioCanvas.shaded().art.join() === 'top'")
        .await;
    page.shot("solid-first").await;

    // The pointer turns it: 100 to the right is 40 degrees round, 50 up
    // is 20 degrees lower.
    page.drag(middle, [middle[0] + 100.0, middle[1] - 50.0])
        .await;
    page.wait_for("window.daudioCanvas.shaded().look.orbit[0] === -75")
        .await;
    assert_eq!(
        page.eval("window.daudioCanvas.shaded().look.orbit").await,
        json!([-75, 15])
    );
    assert!(
        page.eval("document.querySelector('[data-count]').textContent")
            .await
            .as_str()
            .unwrap()
            .starts_with("turned -75° round, raised 15°")
    );

    // A knob is picked where it is seen, and is picked for every pane.
    page.press("r").await;
    let knob = page
        .eval(
            "(() => { const r = document.querySelector('[data-solid-canvas]').getBoundingClientRect(); \
             for (let y = r.y + 10; y < r.bottom; y += 6) for (let x = r.x + 10; x < r.right; x += 6) \
             if (window.daudioCanvas.solid().under(x, y)?.what === 'RV2') return [x, y]; return null; })()",
        )
        .await;
    assert!(knob.is_array(), "RV2 is nowhere to be seen");
    let knob = [
        knob[0].as_f64().unwrap() + 2.0,
        knob[1].as_f64().unwrap() + 2.0,
    ];
    page.drag(knob, knob).await;
    page.wait_for("window.daudioCanvas.pinned()?.ref === 'RV2'")
        .await;
    assert_eq!(
        page.eval("window.daudioCanvas.shaded().picked").await,
        json!(["RV2"])
    );
    page.shot("solid-picked").await;

    // A command says how to look at it, and the pane does.
    let said = client::post(
        &info,
        "/api/enclosure/look",
        &json!({ "project": "overdrive", "orbit": [140, 25], "apart": 30000, "ghost": true }),
    )
    .await
    .unwrap();
    assert_eq!(
        said["said"],
        "turned 140 degrees round and raised 25, the lid 30 mm off, the walls seen through"
    );
    page.wait_for("window.daudioCanvas.shaded().look.orbit[0] === 140")
        .await;
    assert_eq!(
        page.eval("window.daudioCanvas.shaded().look").await,
        json!({ "orbit": [140, 25], "apart": 30000, "section": null, "ghost": true })
    );
    assert_eq!(
        page.eval("document.querySelector('[data-count]').textContent")
            .await,
        "turned 140° round, raised 25°, the lid off, seen through"
    );
    page.shot("solid-commanded").await;
    // What is not a look is refused.
    let refused = client::post(
        &info,
        "/api/enclosure/look",
        &json!({ "project": "overdrive", "orbit": [0, 120] }),
    )
    .await
    .unwrap_err();
    assert!(
        refused.to_string().contains("raised -90 to 90"),
        "{refused}"
    );

    // It turns for a number of frames and says how long each took.
    let measured = page.eval("window.daudioCanvas.solid().measure(30)").await;
    assert_eq!(measured["frames"], 30, "{measured}");

    // The drawing it was is still to be had.
    page.press("3").await;
    page.wait_for("window.daudioCanvas.shaded() === null").await;
    // And it has the artwork too, each mark a piece that says what it is.
    page.wait_for("document.querySelector(\"[data-scene] > [data-key='art:title']\") !== null")
        .await;
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll(\"[data-scene] > [data-key^='art:']\")].map((piece) => \
             piece.dataset.key).join(' ')"
        )
        .await,
        "art:scale-RV1 art:name-RV1 art:scale-RV2 art:name-RV2 art:scale-RV3 art:name-RV3 \
         art:title art:bolt"
    );
    page.shot("solid-flat").await;
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-solid-canvas]').hidden, \
             getComputedStyle(document.querySelector('[data-canvas]')).visibility]"
        )
        .await,
        json!([true, "visible"])
    );
}

/// Where the page cannot draw in three dimensions, the enclosure is the
/// drawing it was, and nothing of the solid is offered or breaks: opened
/// with `&no3d`, which is what a browser without WebGL gets.
#[tokio::test(flavor = "multi_thread")]
async fn without_3d_the_enclosure_is_its_drawing_and_a_command_to_turn_it_harms_nothing() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    fs::write(directory.join("circuit.json"), fixture("overdrive.json")).unwrap();
    let from = format!(
        "{}/../../fixtures/enclosures/overdrive-125B.json",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::copy(from, directory.join("enclosure.json")).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}&no3d",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1300, 850).await;
    page.wait_for("document.querySelector('[data-scene] > [data-key]') !== null")
        .await;
    assert_eq!(page.eval("window.daudioCanvas.can3d()").await, false);
    page.press("e").await;
    page.wait_for("window.daudioCanvas.view() === 'enclosure'")
        .await;
    page.wait_for("document.querySelector(\"[data-scene] > [data-key='panel:top']\") !== null")
        .await;
    // The drawing is seen, the solid and its buttons are not.
    let seen = "[document.querySelector('[data-solid-canvas]').hidden, \
                document.querySelector('[data-shaded-tools]').hidden, \
                document.querySelector('[data-box-tools]').hidden, \
                getComputedStyle(document.querySelector('[data-canvas]')).visibility, \
                window.daudioCanvas.shaded()]";
    assert_eq!(
        page.eval(seen).await,
        json!([true, true, false, "visible", null])
    );
    // Its key does nothing, and the drawn box still turns.
    page.press("3").await;
    page.press("o").await;
    page.wait_for("window.daudioCanvas.look().solid === true")
        .await;
    assert_eq!(
        page.eval(seen).await,
        json!([true, true, false, "visible", null])
    );
    // A command that turns the solid is answered, and changes nothing
    // here: the artwork is still on the drawing.
    client::post(
        &info,
        "/api/enclosure/look",
        &json!({ "project": "overdrive", "orbit": [140, 25] }),
    )
    .await
    .unwrap();
    page.press("o").await;
    page.wait_for("window.daudioCanvas.look().solid === false")
        .await;
    assert_eq!(
        page.eval(seen).await,
        json!([true, true, false, "visible", null])
    );
    assert_eq!(
        page.eval("document.querySelector(\"[data-scene] > [data-key='art:title']\") !== null")
            .await,
        true
    );
}

/// What is wrong with where a page's words are: every piece of text that
/// is seen, as the boxes its lines take, held against every other and
/// against the panel it is in. A text cut short by its own box (a long
/// name with an ellipsis) is taken as what is left of it. Two texts may
/// not be drawn over one another, none may be outside its panel, none
/// under a plot, and no panel may be over the next. Nothing is said of a
/// page that is right.
const TEXTS: &str = r#"(() => {
  const seen = (element) => {
    // What a closed <details> holds is not drawn, and the browser may
    // still give the place it would have: that is no text of the page.
    if (!element.checkVisibility()) return false;
    for (let e = element; e; e = e.parentElement) {
      const style = getComputedStyle(e);
      if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') return false;
    }
    return true;
  };
  // What of a box its ancestors let through.
  const clipped = (box, element) => {
    let [left, top, right, bottom] = box;
    for (let e = element; e && e !== document.documentElement; e = e.parentElement) {
      const style = getComputedStyle(e);
      if (style.overflowX !== 'visible' || style.overflowY !== 'visible') {
        const r = e.getBoundingClientRect();
        left = Math.max(left, r.left); top = Math.max(top, r.top);
        right = Math.min(right, r.right); bottom = Math.min(bottom, r.bottom);
      }
    }
    return [left, top, right, bottom];
  };
  const panel = (element) => element.closest('section, nav, header, footer, aside, dialog, .bar, [data-panel]') ?? document.body;
  const texts = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const words = node.textContent.trim();
    const parent = node.parentElement;
    if (!words || !parent || parent.closest('option, script, style, svg, title') || !seen(parent)) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    for (const r of range.getClientRects()) {
      const box = clipped([r.left, r.top, r.right, r.bottom], parent);
      if (box[2] - box[0] < 1 || box[3] - box[1] < 1) continue;
      texts.push({ words: words.slice(0, 40), box, raw: [r.left, r.top, r.right, r.bottom], parent, panel: panel(parent) });
    }
  }
  const over = (a, b, by) => Math.min(a[2], b[2]) - Math.max(a[0], b[0]) > by && Math.min(a[3], b[3]) - Math.max(a[1], b[1]) > by;
  const wrong = [];
  for (let i = 0; i < texts.length; i += 1) {
    for (let j = i + 1; j < texts.length; j += 1) {
      const [a, b] = [texts[i], texts[j]];
      if (a.parent === b.parent && a.words === b.words) continue;
      if (over(a.box, b.box, 1.5)) wrong.push(`"${a.words}" and "${b.words}" are drawn over one another`);
    }
  }
  for (const text of texts) {
    const r = text.panel.getBoundingClientRect();
    const [left, top, right, bottom] = text.box;
    if (left < r.left - 1 || top < r.top - 1 || right > r.right + 1 || bottom > r.bottom + 1) {
      wrong.push(`"${text.words}" is outside its panel (${text.panel.className || text.panel.tagName})`);
    }
    if (right > document.documentElement.clientWidth + 1) wrong.push(`"${text.words}" is off the page's right edge`);
    // A text that its own box cuts to nothing readable.
    const whole = text.raw[2] - text.raw[0];
    if (whole > 40 && right - left < 24) wrong.push(`"${text.words}" is cut to ${Math.round(right - left)} px`);
  }
  for (const canvas of document.querySelectorAll('canvas')) {
    if (!seen(canvas)) continue;
    const r = canvas.getBoundingClientRect();
    const box = clipped([r.left, r.top, r.right, r.bottom], canvas.parentElement);
    for (const text of texts) {
      if (over(box, text.box, 1.5)) wrong.push(`"${text.words}" is over a plot`);
    }
  }
  const panels = [...new Set(texts.map((text) => text.panel))].filter((p) => p !== document.body);
  for (let i = 0; i < panels.length; i += 1) {
    for (let j = i + 1; j < panels.length; j += 1) {
      const [a, b] = [panels[i], panels[j]];
      if (a.contains(b) || b.contains(a)) continue;
      const [ra, rb] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
      if (over([ra.left, ra.top, ra.right, ra.bottom], [rb.left, rb.top, rb.right, rb.bottom], 1.5)) {
        wrong.push(`the panels ${a.className || a.tagName} and ${b.className || b.tagName} are over one another`);
      }
    }
  }
  return [...new Set(wrong)];
})()"#;

/// The widths a pane is held at: the bench's own, a narrower and a wider.
const WIDTHS: [u32; 3] = [650, 420, 1100];

/// Issue 141: in the analysis pane at the bench's width, after a
/// transient and a response that are both stale, no text is over another
/// and none is outside its panel, with every view under the last and
/// with one view at a time; and so for the other panes' chrome.
#[tokio::test(flavor = "multi_thread")]
async fn no_text_of_a_pane_is_over_another_or_outside_its_panel_at_any_width() {
    if !ngspice() || !dsp_for_pages() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&path("reference"), "overdrive", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("overdrive.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "reference/overdrive" }),
    )
    .await
    .unwrap();
    for settings in [
        json!({ "name": "op", "kind": "op" }),
        json!({ "name": "play", "kind": "tran",
                "signal": { "kind": "sine", "frequency": "1k", "amplitude": "200m" } }),
        json!({ "name": "ac", "kind": "ac" }),
    ] {
        client::post(&info, "/api/sim/run", &json!({ "settings": settings }))
            .await
            .unwrap();
    }
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "ops": [{ "op": "set", "ref": "C3", "field": "value", "value": "470n" }] }),
    )
    .await
    .unwrap();
    let address =
        |pane: &str| format!("http://127.0.0.1:{}/{pane}#token={}", info.port, info.token);

    // The analysis pane, as tall as the bench's and tall enough for
    // every view at once.
    let mut page = browser.open(&address("analysis"), 650, 900).await;
    page.wait_for("window.daudioAnalysis?.drawn.response !== undefined")
        .await;
    page.wait_for(
        "document.querySelector('[data-view=\"response\"] [data-from]').textContent.includes('stale') \
         || document.querySelector('[data-view=\"response\"]').hidden",
    )
    .await;
    let shown = "[...document.querySelectorAll('[data-view]')].filter((v) => !v.hidden).map((v) => v.dataset.view)";
    for height in [900, 2400] {
        for width in WIDTHS {
            page.resize(width, height).await;
            page.wait_for("window.daudioAnalysis.settled()").await;
            page.shot_whole(&format!("layout-analysis-{width}x{height}"))
                .await;
            let views = page.eval(shown).await;
            assert_eq!(
                page.eval(TEXTS).await,
                json!([]),
                "the analysis pane {width} by {height}, showing {views}"
            );
            // A plot is tall enough to read, and a view holds all that
            // is in it.
            let plots = page
                .eval(
                    "[...document.querySelectorAll('[data-view]:not([hidden]) canvas')].map((c) => \
                     [c.matches('.lesser'), Math.round(c.getBoundingClientRect().height)])",
                )
                .await;
            for plot in plots.as_array().unwrap() {
                let least = if plot[0] == json!(true) { 70 } else { 130 };
                assert!(
                    plot[1].as_i64().unwrap() >= least,
                    "a plot is {} px tall in a pane {width} by {height}",
                    plot[1]
                );
            }
            assert_eq!(
                page.eval(
                    "[...document.querySelectorAll('[data-view]:not([hidden])')].filter((v) => \
                     v.scrollHeight > v.clientHeight + 1).map((v) => v.dataset.view)"
                )
                .await,
                json!([]),
                "a view is shorter than what is in it, {width} by {height}"
            );
        }
    }
    // In the tall pane every view is there; each tab of the short one
    // is held to the same.
    page.resize(650, 2400).await;
    page.wait_for(&format!("{shown}.length >= 3")).await;
    page.resize(650, 900).await;
    page.wait_for("window.daudioAnalysis.settled()").await;
    let tabs = page
        .eval("[...document.querySelectorAll('[data-tabs] button')].map((b) => b.dataset.tab)")
        .await;
    for tab in tabs.as_array().unwrap() {
        let tab = tab.as_str().unwrap();
        page.click(&format!("[data-tab='{tab}']")).await;
        page.wait_for(&format!("{shown}.join() === '{tab}'")).await;
        page.wait_for("window.daudioAnalysis.settled()").await;
        page.shot_whole(&format!("layout-analysis-650-{tab}")).await;
        assert_eq!(page.eval(TEXTS).await, json!([]), "the {tab} view alone");
    }
    // The header says the whole of the project's name.
    assert_eq!(
        page.eval(
            "(() => { const e = document.querySelector('.bar [data-project]'); \
             return [e.textContent, e.scrollWidth <= e.clientWidth + 1]; })()"
        )
        .await,
        json!(["reference/overdrive", true])
    );

    // The other panes' chrome, at the same widths.
    for (pane, ready) in [
        (
            "bom",
            "document.querySelectorAll('[data-lines] tr').length > 0",
        ),
        (
            "projects",
            "document.querySelectorAll('[data-list] li').length > 0",
        ),
        (
            "circuit",
            "document.querySelector('[data-scene] > [data-key]') !== null",
        ),
    ] {
        let mut page = browser.open(&address(pane), 650, 900).await;
        page.wait_for(ready).await;
        for width in WIDTHS {
            page.resize(width, 900).await;
            page.shot_whole(&format!("layout-{pane}-{width}")).await;
            assert_eq!(
                page.eval(TEXTS).await,
                json!([]),
                "the {pane} pane {width} wide"
            );
        }
    }
    server.shutdown().await.unwrap();
}

/// Keeps a picture as a candidate for the top of a project's box, as
/// `daudio enclosure art generate` does with one a model made.
fn keep_candidate(
    store: &daudio_server::projects::Store,
    directory: &std::path::Path,
    picture: &[u8],
    by: &str,
    model: &str,
) {
    let circuit = daudio_server::boards::circuit(directory).unwrap();
    let catalogue = daudio_server::parts::all_of(store.repository()).unwrap();
    let found = daudio_server::enclosure::kept(directory).unwrap();
    let sides = daudio_server::enclosure::candidate_sides(
        directory,
        &found,
        &["top".to_owned()],
        picture,
        "made in a test",
    )
    .unwrap();
    let ops: Vec<daudio_core::enclosure::EnclosureOp> =
        serde_json::from_value(json!([{ "op": "art_candidate", "sides": sides, "by": by,
        "model": model, "prompt": "a heron in reeds", "made": "2026-12-29T14:03:11Z" }]))
        .unwrap();
    daudio_server::enclosure::edit(directory, &circuit, &catalogue, &ops).unwrap();
}

/// The chassis pane shows the pictures an image model made for the box
/// side by side, each on the box as it would stand with who made it,
/// and a press makes one the picture of its panel, takes it off again
/// and forgets one. The box is one made up here, and the pictures are
/// the tests' own: nobody is asked for one.
#[tokio::test]
async fn the_chassis_pane_shows_the_candidates_and_a_press_chooses_one() {
    use daudio_core::enclosure::EnclosureOp;
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "heron", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    let circuit = daudio_server::boards::circuit(&directory).unwrap();
    let catalogue = daudio_server::parts::all_of(store.repository()).unwrap();
    let change = |ops: serde_json::Value| {
        let ops: Vec<EnclosureOp> = serde_json::from_value(ops).unwrap();
        daudio_server::enclosure::edit(&directory, &circuit, &catalogue, &ops).unwrap()
    };
    change(json!([
        { "op": "shape", "kind": "extrusion", "size": [110000, 80000, 42000], "thickness": 2000 },
        { "op": "material", "id": "AL-EXTRUDED", "finish": "anodised" },
        { "op": "place", "what": "depth", "kind": "control", "panel": "top", "at": [25000, 28000] },
        { "op": "place", "what": "tone", "kind": "control", "panel": "top", "at": [85000, 28000] },
        { "op": "place", "what": "on", "kind": "lamp", "panel": "top", "at": [55000, 60000] },
    ]));
    // Two pictures that are not the same one: the fixture, and the box
    // itself drawn here.
    let picture = fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/images/picture.png"
    ))
    .unwrap();
    let other = daudio_server::render::png_of_sheet(
        &daudio_core::scene::Picture {
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 110 80\">\
                  <rect width=\"110\" height=\"80\" fill=\"#1d3a5a\"/>\
                  <circle cx=\"30\" cy=\"55\" r=\"18\" fill=\"#e8d9a8\"/></svg>"
                .to_owned(),
            size: [110.0, 80.0],
        },
        12.0,
        1600,
    )
    .unwrap()
    .bytes;
    keep_candidate(&store, &directory, &picture, "openai", "a-model");
    keep_candidate(&store, &directory, &other, "bfl", "another-model");
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "heron" }))
        .await
        .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/chassis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1200, 900).await;
    let shown = "Boolean(window.daudioChassis?.settled()) && window.daudioChassis.looked() \
                 && [...document.querySelectorAll('[data-candidates] img')].every((one) => \
                 one.complete && one.naturalWidth > 0)";
    page.wait_for(&format!(
        "{shown} && document.querySelectorAll('[data-candidates] figure').length === 2"
    ))
    .await;
    // The box with every candidate: those on it, which `enclosure.json`
    // holds, and those on no panel, which their own folder does.
    let tracked = || {
        let text = fs::read_to_string(directory.join("enclosure.json")).unwrap();
        serde_json::from_str::<serde_json::Value>(&text).unwrap()
    };
    let kept = || {
        let mut kept = tracked();
        let waiting = fs::read_to_string(directory.join("art/candidates/candidates.json"))
            .map(|text| serde_json::from_str::<Vec<serde_json::Value>>(&text).unwrap())
            .unwrap_or_default();
        let mut all: Vec<serde_json::Value> = kept["candidates"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .chain(waiting)
            .collect();
        all.sort_by_key(|one| one["id"].as_str().unwrap().to_owned());
        if !all.is_empty() {
            kept["candidates"] = serde_json::Value::Array(all);
        }
        kept
    };
    let before = kept();
    assert!(tracked().get("candidates").is_none());

    // Each is the backend's word for it, with who made it, and its
    // picture is the box shaded with it on: 360 pixels a side.
    let answer = client::get(&info, "/api/chassis?project=heron")
        .await
        .unwrap();
    assert_eq!(
        answer["candidates"][0]["said"],
        "for the top, by openai (a-model), 102 pixels to an inch"
    );
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-candidates] figure')].map((one) => \
             [one.dataset.candidate, one.dataset.chosen, one.querySelector('figcaption').textContent, \
              one.querySelector('img').naturalWidth, \
              [...one.querySelectorAll('button')].map((button) => button.textContent).join()])"
        )
        .await,
        json!([
            ["g1", "false", "g1: for the top, by openai (a-model), 102 pixels to an inch", 360,
             "Choose,Discard"],
            ["g2", "false", "g2: for the top, by bfl (another-model), 305 pixels to an inch", 360,
             "Choose,Discard"],
        ])
    );
    assert_eq!(
        page.eval("document.querySelector('[data-candidates-title]').textContent")
            .await,
        "Pictures made for it"
    );
    // The two pictures are not one picture.
    assert_eq!(
        page.eval(
            "new Set([...document.querySelectorAll('[data-candidates] img')].map((one) => one.src)).size"
        )
        .await,
        2
    );
    page.shot("chassis-candidates").await;

    // A press chooses: it is the picture of its panel, in the file and
    // on the page, and the other stays a candidate.
    page.click("[data-choose=\"g2\"]").await;
    page.wait_for(&format!(
        "{shown} && document.querySelector('[data-candidate=\"g2\"]').dataset.chosen === 'true'"
    ))
    .await;
    let file = kept();
    assert_eq!(file["artwork"]["marks"][0]["id"], "generated-top");
    assert_eq!(
        file["artwork"]["marks"][0]["mark"]["file"],
        file["candidates"][1]["sides"][0]["file"]
    );
    assert_eq!(file["candidates"], before["candidates"]);
    // Chosen, it is part of what the project's repository versions:
    // the one on the box, with its picture in `art/`.
    assert_eq!(tracked()["candidates"], json!([file["candidates"][1]]));
    assert!(
        directory
            .join("art")
            .join(file["candidates"][1]["sides"][0]["file"].as_str().unwrap())
            .is_file()
    );
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-choose=\"g2\"]').textContent, \
              document.querySelector('[data-candidate=\"g2\"] figcaption').textContent, \
              document.querySelector('[data-candidate=\"g1\"]').dataset.chosen, \
              document.querySelector('[data-state]').textContent]"
        )
        .await,
        json!([
            "Take off",
            "g2: for the top, by bfl (another-model), 305 pixels to an inch. On the box",
            "false",
            "the candidate g2, by bfl (another-model), is now the picture of the top: it is \
             part of the project, in its `art/`, and is versioned with it; choosing it back \
             takes it off again",
        ])
    );
    page.shot("chassis-candidate-chosen").await;
    // The other in its place, and off again: the box is as it was.
    page.click("[data-choose=\"g1\"]").await;
    page.wait_for(&format!(
        "{shown} && document.querySelector('[data-candidate=\"g1\"]').dataset.chosen === 'true' \
         && document.querySelector('[data-candidate=\"g2\"]').dataset.chosen === 'false'"
    ))
    .await;
    assert_eq!(kept()["artwork"]["marks"].as_array().unwrap().len(), 1);
    page.click("[data-choose=\"g1\"]").await;
    page.wait_for(&format!(
        "{shown} && document.querySelector('[data-candidate=\"g1\"]').dataset.chosen === 'false'"
    ))
    .await;
    assert_eq!(kept(), before);
    // Forgotten: its tile goes, and the title with the last.
    page.click("[data-discard=\"g1\"]").await;
    page.wait_for(&format!(
        "{shown} && document.querySelectorAll('[data-candidates] figure').length === 1"
    ))
    .await;
    assert_eq!(kept()["candidates"].as_array().unwrap().len(), 1);
    page.click("[data-discard=\"g2\"]").await;
    page.wait_for(&format!(
        "{shown} && document.querySelectorAll('[data-candidates] figure').length === 0 \
         && document.querySelector('[data-candidates-title]').textContent === ''"
    ))
    .await;
    assert!(kept().get("candidates").is_none());

    // The picture's route refuses what is not a candidate, and asks
    // nobody.
    let refused = client::get(&info, "/api/enclosure/candidate?project=heron&id=g7")
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("there is no candidate `g7`"),
        "{refused}"
    );
    server.shutdown().await.unwrap();
}

/// A graphic laid over a corner of a panel with a lamp on it is wrong
/// twice until it is said to be a picture that may be cut. Said, by the
/// box in the pane's list of marks, the pane calls nothing of it wrong,
/// notes what is cut off and what is hidden, and draws it cut at the
/// panel's edge.
#[tokio::test]
async fn the_chassis_pane_says_a_picture_may_be_cut_and_draws_it_cut() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    fs::write(directory.join("circuit.json"), fixture("overdrive.json")).unwrap();
    fs::copy(
        format!("{fixtures}/enclosures/overdrive-125B.json"),
        directory.join("enclosure.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    // The lamp near the bottom right corner, and a graphic 30 mm square
    // over the corner and the lamp.
    client::post(
        &info,
        "/api/enclosure/edit",
        &json!({ "project": "overdrive", "ops": [
            { "op": "place", "what": "lamp", "panel": "top", "at": [54000, 108000] },
            { "op": "art", "id": "corner", "panel": "top", "colour": "#e8a23d", "mark": {
                "kind": "graphic", "at": [56000, 111200], "size": [30000, 30000],
                "view": [0, 0, 24000, 24000], "paths": ["M0 12L12 0L24 12L12 24Z"],
                "source": "diamond.svg" } },
        ] }),
    )
    .await
    .unwrap();
    let listed = || async {
        client::get(&info, "/api/chassis?project=overdrive")
            .await
            .unwrap()
    };
    let url = format!(
        "http://127.0.0.1:{}/chassis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1200, 820).await;
    let settled = "Boolean(window.daudioChassis?.settled())";
    let of_it = |list: &str| {
        format!(
            "[...document.querySelectorAll('[data-{list}] li')].map((one) => one.textContent)\
             .filter((line) => line.includes('`corner`'))"
        )
    };
    page.wait_for(&format!(
        "{settled} && document.querySelector('[data-cut=\"corner\"]') !== null"
    ))
    .await;

    // Not said: the two faults, the lamp counts them, and the drawing
    // runs past the panel.
    assert_eq!(
        page.eval(&of_it("faults")).await,
        json!([
            "the mark `corner` is within 1.5 mm of the edge of the top, or over it",
            "the mark `corner` on the top is under lamp's flange"
        ])
    );
    assert_eq!(
        page.eval("document.querySelector('[data-lamp]').textContent")
            .await,
        "2 wrong"
    );
    // The marks are listed as the backend has them, and only what can
    // be such a picture has a box to say so.
    let answer = listed().await;
    let rows = page
        .eval(
            "[...document.querySelectorAll('[data-marks] tr')].map((row) => ({ \
             id: row.cells[0].textContent, kind: row.cells[1].textContent, \
             panel: row.cells[2].textContent, may_be_cut: row.querySelector('input').checked, \
             can_be_cut: !row.querySelector('input').disabled }))",
        )
        .await;
    let expected: Vec<serde_json::Value> = answer["chassis"]["marks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mark| {
            json!({ "id": mark["id"], "kind": mark["kind"], "panel": mark["panel"],
                "may_be_cut": mark["may_be_cut"], "can_be_cut": mark["can_be_cut"] })
        })
        .collect();
    assert!(expected.len() > 1);
    assert_eq!(rows, json!(expected));
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-marks] input')].filter((box) => !box.disabled)\
             .map((box) => box.dataset.cut)"
        )
        .await,
        json!(["bolt", "corner"])
    );
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-marks] input')]\
             .every((box) => box.title !== '')"
        )
        .await,
        true
    );
    // Whether the mark is drawn through a clip, and how much of its
    // shape's own box is then on the page: the piece's box is what is
    // painted of it.
    let past = "(() => { \
        const piece = document.querySelector('[data-faces] [data-key=\"art:corner\"]'); \
        const clip = piece.querySelector('clipPath rect'); \
        const held = piece.querySelector('g[clip-path]'); \
        return { cut: clip !== null && held !== null \
                   && held.getAttribute('clip-path') === `url(#${clip.parentNode.id})`, \
                 size: clip ? [clip.getAttribute('width'), clip.getAttribute('height')] : null }; \
        })()";
    let whole = page.eval(past).await;
    assert_eq!(whole["cut"], false, "{whole}");
    // What is painted of it: the page's own answer for a point of the
    // mark inside its panel, and for one 2 mm past the panel's right
    // edge, which the mark as it is covers too.
    let hit = |dx: f64| {
        format!(
            "(() => {{ const top = document.querySelector(\
             '[data-faces] [data-key=\"panel:top\"] .face').getBoundingClientRect(); \
             const scale = top.width / 65.5; \
             const found = document.elementFromPoint(top.left + (65.5 + {dx}) * scale, \
             top.top + 111.2 * scale); \
             return found !== null && found.closest('[data-key=\"art:corner\"]') !== null; }})()"
        )
    };
    assert_eq!(page.eval(&hit(-3.0)).await, true);
    assert_eq!(page.eval(&hit(2.0)).await, true);
    page.shot("chassis-picture-over-the-edge").await;

    // Said, by its box in the list.
    page.eval("document.querySelector('[data-cut=\"corner\"]').click()")
        .await;
    page.wait_for(&format!(
        "{settled} && window.daudioChassis.answer().chassis.marks\
         .find((one) => one.id === 'corner').may_be_cut === true \
         && document.querySelector('[data-lamp]').textContent === 'as it should be'"
    ))
    .await;
    assert_eq!(page.eval(&of_it("faults")).await, json!([]));
    assert_eq!(listed().await["check"]["faults"], json!([]));
    let notes = page.eval(&of_it("notes")).await;
    assert_eq!(
        notes,
        json!([
            "the mark `corner` runs over the right and bottom edges of the top and is cut \
             there: about 33 % of the rectangle it takes is off the panel",
            "the mark `corner` on the top goes under lamp's flange: about 13 % of the rectangle \
             it takes on the panel is not seen"
        ])
    );
    assert_eq!(
        page.eval("document.querySelector('[data-state]').textContent")
            .await,
        "may be cut by the panel's edge and lie partly under what is on the panel: corner"
    );
    let file = fs::read_to_string(directory.join("enclosure.json")).unwrap();
    assert!(file.contains("\"may_be_cut\": true"), "{file}");
    // The drawing is cut: the mark is drawn through a clip the size of
    // its panel.
    page.wait_for(
        "document.querySelector('[data-faces] [data-key=\"art:corner\"] clipPath') !== null",
    )
    .await;
    let cut = page.eval(past).await;
    assert_eq!(cut, json!({ "cut": true, "size": ["65.5", "121.2"] }));
    // What is painted of it is inside its panel: past the edge there
    // is no more of it.
    assert_eq!(page.eval(&hit(-3.0)).await, true);
    assert_eq!(page.eval(&hit(2.0)).await, false);
    page.shot("chassis-picture-may-be-cut").await;

    // And it lies under what is on the panel, as on the box: the lamp's
    // piece is drawn after it.
    assert_eq!(
        page.eval(
            "(() => { const keys = [...document.querySelectorAll('[data-faces] > [data-key]')]\
             .map((one) => one.dataset.key); \
             const lamp = keys.findIndex((key) => key.endsWith(':lamp') || key === 'lamp'); \
             return lamp >= 0 && keys.indexOf('art:corner') < lamp; })()"
        )
        .await,
        true
    );
    page.shot("chassis-picture-may-be-cut").await;

    // Unsaid by the same box, the faults are back.
    page.eval("document.querySelector('[data-cut=\"corner\"]').click()")
        .await;
    page.wait_for(&format!(
        "{settled} && document.querySelector('[data-lamp]').textContent === '2 wrong'"
    ))
    .await;
    assert!(
        !fs::read_to_string(directory.join("enclosure.json"))
            .unwrap()
            .contains("may_be_cut")
    );
}

/// The chassis pane shows the box as the backend lists it and changes
/// it by hand through the operations a command gives: a thing is picked,
/// finished, moved by its fields and by a drag, put on and taken off,
/// and the box is finished. What breaks the real box's check is said,
/// and what is refused is said in words.
#[tokio::test]
async fn the_chassis_pane_lists_the_box_and_changes_it_by_hand() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    fs::write(directory.join("circuit.json"), fixture("overdrive.json")).unwrap();
    fs::copy(
        format!("{fixtures}/enclosures/overdrive-125B.json"),
        directory.join("enclosure.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/chassis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1200, 820).await;
    let settled = "Boolean(window.daudioChassis?.settled())";
    page.wait_for(&format!(
        "{settled} && document.querySelectorAll('[data-things] tr').length > 0"
    ))
    .await;
    let listed = || async {
        client::get(&info, "/api/chassis?project=overdrive")
            .await
            .unwrap()
    };
    let kept = || {
        let text = fs::read_to_string(directory.join("enclosure.json")).unwrap();
        serde_json::from_str::<serde_json::Value>(&text).unwrap()
    };
    let item = |file: &serde_json::Value, what: &str| {
        file["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["what"] == what)
            .cloned()
    };

    // The list is the backend's, word for word, and every piece of its
    // drawing is on the page.
    let answer = listed().await;
    let things = answer["chassis"]["things"].as_array().unwrap();
    let rows = page
        .eval(
            "[...document.querySelectorAll('[data-things] tr')].map((row) => \
             [...row.cells].map((cell) => cell.textContent))",
        )
        .await;
    let expected: Vec<serde_json::Value> = things
        .iter()
        .map(|thing| {
            json!([
                thing["what"],
                thing["kind"],
                thing["panel"],
                thing["place"],
                thing["finish"].as_str().unwrap_or("")
            ])
        })
        .collect();
    assert_eq!(rows, json!(expected));
    assert_eq!(
        page.eval("document.querySelectorAll('[data-faces] > [data-key]').length")
            .await,
        json!(answer["scene"]["items"].as_array().unwrap().len())
    );
    assert_eq!(
        page.eval("document.querySelector('[data-box]').value")
            .await,
        "125B"
    );
    assert_eq!(
        page.eval("document.querySelector('[data-lamp]').textContent")
            .await,
        "as it should be"
    );
    // Nothing is picked: what is of a thing says why it is off.
    assert_eq!(
        page.eval("document.querySelector('[data-colour]').title")
            .await,
        "Pick a thing on a panel, on the solid or in the list."
    );

    // Picked in the list: its fields are the backend's figures, and its
    // piece on the panel is marked.
    page.click("[data-things] tr[data-what=\"RV1\"]").await;
    page.wait_for("window.daudioChassis.picked() === 'RV1'")
        .await;
    let rv1 = things.iter().find(|thing| thing["what"] == "RV1").unwrap();
    let at = [
        rv1["at"][0].as_i64().unwrap(),
        rv1["at"][1].as_i64().unwrap(),
    ];
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-thing-name]').textContent, \
             Number(document.querySelector('[data-x]').value) * 1000, \
             Number(document.querySelector('[data-y]').value) * 1000, \
             document.querySelector('[data-faces] .picked').dataset.key, \
             document.querySelector('[data-colour]').disabled]"
        )
        .await,
        json!(["RV1, a control on the top", at[0], at[1], "part:RV1", false])
    );

    // A finish, by its controls: each is an operation, and what comes
    // back is shown.
    let set = |selector: &str, value: &str| {
        format!(
            "(() => {{ const one = document.querySelector('{selector}'); one.value = '{value}'; \
             one.dispatchEvent(new Event('input', {{ bubbles: true }})); \
             one.dispatchEvent(new Event('change', {{ bubbles: true }})); return true; }})()"
        )
    };
    let finish_shown = |what: &str, text: &str| {
        format!(
            "document.querySelector('[data-things] tr[data-what=\"{what}\"]')?.cells[4].textContent \
             === '{text}'"
        )
    };
    page.eval(&set("[data-colour]", "#f2e8c9")).await;
    page.wait_for(&finish_shown("RV1", "#f2e8c9")).await;
    page.eval(&set("[data-gloss]", "gloss")).await;
    page.wait_for(&finish_shown("RV1", "#f2e8c9, gloss")).await;
    page.eval(&set("[data-made-of]", "metal")).await;
    page.wait_for(&finish_shown("RV1", "#f2e8c9, metal, gloss"))
        .await;
    assert_eq!(
        item(&kept(), "RV1").unwrap()["finish"],
        json!({ "colour": "#f2e8c9", "made_of": "metal", "gloss": "gloss" })
    );
    assert_eq!(
        page.eval("document.querySelector('[data-state]').textContent")
            .await,
        "RV1 is #f2e8c9, metal, gloss"
    );
    // The solid is drawn with it: the knob's colour is the one chosen.
    let solid = client::get(&info, "/api/enclosure/solid?project=overdrive")
        .await
        .unwrap();
    let knob = solid["model"]["solids"]
        .as_array()
        .unwrap()
        .iter()
        .find(|solid| solid["name"] == "RV1" && solid["role"] == "knob")
        .unwrap()
        .clone();
    assert_eq!(knob["colour"], json!([0xf2, 0xe8, 0xc9]));
    if page.eval("Boolean(window.daudioChassis.viewer())").await == json!(true) {
        // Picked or not, the solid shows a thing in its own colours.
        page.wait_for(
            "window.daudioChassis.viewer().state().solids > 10 \
             && window.daudioChassis.viewer().state().picked.length === 0",
        )
        .await;
    }
    page.shot("chassis-finished").await;
    // Its usual colour again.
    page.click("[data-usual]").await;
    page.wait_for(&finish_shown("RV1", "metal, gloss")).await;

    // A knob, chosen among the ones the backend lists: the operation is
    // the command's, and the solid's knob is another shape for it.
    let knob_of = |solid: &serde_json::Value| {
        solid["model"]["solids"]
            .as_array()
            .unwrap()
            .iter()
            .find(|solid| solid["name"] == "RV1" && solid["role"] == "knob")
            .unwrap()["points"]
            .clone()
    };
    let plain_knob = knob_of(&solid);
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-knob]').value, \
             document.querySelector('[data-shaft]').value, \
             document.querySelector('[data-knob]').options.length, \
             document.querySelector('[data-shaft]').options.length]"
        )
        .await,
        json!(["plain", "round-6", 8, 4])
    );
    page.eval(&set("[data-shaft]", "round-6.35")).await;
    page.wait_for(
        "document.querySelector('[data-state]').textContent \
         === 'RV1 has a plain knob on its round-6.35 shaft'",
    )
    .await;
    page.eval(&set("[data-knob]", "davies-1400")).await;
    page.wait_for(
        "document.querySelector('[data-state]').textContent \
         === 'RV1 has the `davies-1400` knob on its round-6.35 shaft'",
    )
    .await;
    let fitted = item(&kept(), "RV1").unwrap();
    assert_eq!(
        (fitted["knob"].clone(), fitted["shaft"].clone()),
        (json!("davies-1400"), json!("round-6.35"))
    );
    let with_knob = client::get(&info, "/api/enclosure/solid?project=overdrive")
        .await
        .unwrap();
    assert_ne!(knob_of(&with_knob), plain_knob);
    // One that does not go on the shaft is refused in words, the knob
    // stays the one it was, and the pane goes on working.
    page.eval(&set("[data-knob]", "chicken-head")).await;
    page.wait_for(
        "document.querySelector('[data-state]').textContent.includes('it does not go on') \
         && document.querySelector('[data-knob]').value === 'davies-1400' \
         && !document.querySelector('[data-knob]').disabled",
    )
    .await;
    assert_eq!(item(&kept(), "RV1").unwrap()["knob"], json!("davies-1400"));
    page.shot("chassis-knob").await;
    // The usual shaft again, and then the plain knob, which goes on no
    // wider one: for what follows.
    page.eval(&set("[data-shaft]", "round-6")).await;
    page.wait_for(
        "document.querySelector('[data-state]').textContent.startsWith(\
         'RV1 has the `davies-1400` knob on its round-6 shaft: its hole of 6.35 mm is 0.35 mm wider')",
    )
    .await;
    page.eval(&set("[data-knob]", "plain")).await;
    page.wait_for(
        "document.querySelector('[data-state]').textContent \
         === 'RV1 has the `plain` knob on its round-6 shaft'",
    )
    .await;

    // Moved by a drag on its panel: where it is let go is its place, to
    // the half millimetre, on the same panel.
    let middle = page
        .eval(
            "(() => { const box = document.querySelector('[data-faces] [data-key=\"part:RV1\"] .hit')\
             .getBoundingClientRect(); return [box.x + box.width / 2, box.y + box.height / 2]; })()",
        )
        .await;
    let from = [middle[0].as_f64().unwrap(), middle[1].as_f64().unwrap()];
    // How many points of the pane a millimetre of the panel is.
    let scale = page
        .eval(
            "document.querySelector('[data-faces] [data-key=\"part:RV1\"] g[transform]')\
             .getScreenCTM().a",
        )
        .await
        .as_f64()
        .unwrap();
    page.drag(from, [from[0] - 4.0 * scale, from[1] + 6.0 * scale])
        .await;
    page.wait_for(&format!(
        "{settled} && window.daudioChassis.answer().chassis.things.find((one) => one.what === 'RV1')\
         .at[0] !== {}",
        at[0]
    ))
    .await;
    let moved = item(&kept(), "RV1").unwrap();
    let now = [
        moved["at"][0].as_i64().unwrap(),
        moved["at"][1].as_i64().unwrap(),
    ];
    assert_eq!(moved["panel"], "top");
    assert!(
        (now[0] - (at[0] - 4000)).abs() <= 500 && (now[1] - (at[1] + 6000)).abs() <= 500,
        "{at:?} to {now:?}"
    );
    assert!(now[0] % 500 == 0 && now[1] % 500 == 0, "{now:?}");
    // Its finish went with it.
    assert_eq!(
        moved["finish"],
        json!({ "made_of": "metal", "gloss": "gloss" })
    );

    // Where the drag left it, it is in another knob's way: the pane
    // allowed that, and says so.
    page.wait_for(
        "document.querySelector('[data-faults]').textContent.includes('in each other') \
         && document.querySelector('[data-lamp]').textContent.endsWith('wrong')",
    )
    .await;
    // Over the edge by its field: allowed too, and what is wrong with
    // the real box is said.
    page.eval(&set("[data-x]", "64")).await;
    page.wait_for(
        "document.querySelector('[data-lamp]').textContent.endsWith('wrong') \
         && document.querySelector('[data-faults]').textContent.includes('over the edge')",
    )
    .await;
    let faults = page
        .eval("[...document.querySelectorAll('[data-faults] li')].map((one) => one.textContent)")
        .await;
    assert_eq!(faults, listed().await["check"]["faults"]);
    assert!(faults.to_string().contains("RV1"), "{faults}");
    page.shot("chassis-wrong").await;
    // What is no length is refused in words, and nothing is changed.
    page.eval(&set("[data-y]", "high")).await;
    page.wait_for(
        "document.querySelector('[data-state]').textContent.startsWith('A place is millimetres')",
    )
    .await;
    // Back where it was.
    page.eval(&set("[data-y]", &format!("{}", at[1] as f64 / 1000.0)))
        .await;
    page.eval(&set("[data-x]", &format!("{}", at[0] as f64 / 1000.0)))
        .await;
    page.wait_for(
        "document.querySelector('[data-lamp]').textContent === 'as it should be' \
         && document.querySelectorAll('[data-faults] li').length === 0",
    )
    .await;
    let back = item(&kept(), "RV1").unwrap();
    assert_eq!(back["at"], json!(at));
    // Both figures typed one after the other, with the pane drawn again
    // between them from the box as it was: each moves the knob along its
    // own way, and the second does not give the first one's back. (A draw
    // came between them by chance on a busy computer; here it is made.)
    page.eval(&format!(
        "(() => {{ const type = (name, value) => {{ const one = document.querySelector(name); \
           one.value = value; one.dispatchEvent(new Event('input', {{ bubbles: true }})); \
           one.dispatchEvent(new Event('change', {{ bubbles: true }})); }}; \
         type('[data-y]', '{}'); \
         document.querySelector('[data-new-name]').dispatchEvent(new Event('input', {{ bubbles: true }})); \
         type('[data-x]', '{}'); return true; }})()",
        (at[1] + 2000) as f64 / 1000.0,
        (at[0] - 3000) as f64 / 1000.0
    ))
    .await;
    page.wait_for(&format!(
        "{settled} && (() => {{ const one = window.daudioChassis.answer().chassis.things\
         .find((one) => one.what === 'RV1'); return one.at[0] === {} && one.at[1] === {}; }})()",
        at[0] - 3000,
        at[1] + 2000
    ))
    .await;
    assert_eq!(
        item(&kept(), "RV1").unwrap()["at"],
        json!([at[0] - 3000, at[1] + 2000])
    );
    page.eval(&set("[data-y]", &format!("{}", at[1] as f64 / 1000.0)))
        .await;
    page.eval(&set("[data-x]", &format!("{}", at[0] as f64 / 1000.0)))
        .await;
    page.wait_for(&format!(
        "{settled} && (() => {{ const one = window.daudioChassis.answer().chassis.things\
         .find((one) => one.what === 'RV1'); return one.at[0] === {} && one.at[1] === {}; }})()",
        at[0], at[1]
    ))
    .await;

    // Something more: a kind that needs what the pane does not ask is
    // refused in the backend's words; another is put on, picked, and
    // taken off again.
    let count = things.len();
    page.eval(&set("[data-new-name]", "slots")).await;
    page.eval(&set("[data-new-kind]", "vent")).await;
    page.eval(&set("[data-new-panel]", "bottom")).await;
    page.click("[data-add]").await;
    page.wait_for("document.querySelector('[data-state]').dataset.lamp === 'bad'")
        .await;
    let refused = page
        .eval("document.querySelector('[data-state]').textContent")
        .await;
    let refused = refused.as_str().unwrap();
    assert!(
        refused.contains("slots is a vent and needs its size") && !refused.contains('`'),
        "{refused}"
    );
    assert_eq!(kept()["items"].as_array().unwrap().len(), count);
    page.eval(&set("[data-new-name]", "post")).await;
    page.eval(&set("[data-new-kind]", "mount")).await;
    page.click("[data-add]").await;
    page.wait_for(
        "window.daudioChassis.picked() === 'post' \
         && document.querySelector('[data-thing-name]').textContent === 'post, a mount on the bottom'",
    )
    .await;
    assert!(item(&kept(), "post").is_some());
    page.click("[data-remove]").await;
    page.wait_for(&format!(
        "{settled} && window.daudioChassis.picked() === null \
         && document.querySelectorAll('[data-things] tr').length === {count}"
    ))
    .await;
    assert!(item(&kept(), "post").is_none());

    // The box: its finish, its colour and its gloss.
    page.eval(&set("[data-finish]", "painted")).await;
    page.wait_for("window.daudioChassis.answer().chassis.box.finish === 'painted'")
        .await;
    page.eval(&set("[data-box-colour]", "#7a1f1f")).await;
    page.eval(&set("[data-box-gloss]", "matte")).await;
    page.wait_for(
        "window.daudioChassis.answer().chassis.box.colour === '#7a1f1f' \
         && window.daudioChassis.answer().chassis.box.gloss_said === true",
    )
    .await;
    let file = kept();
    assert_eq!(
        (
            file["finish"].as_str(),
            file["gloss"].as_str(),
            file["artwork"]["colour"].as_str(),
            file["material"].as_str()
        ),
        (
            Some("painted"),
            Some("matte"),
            Some("#7a1f1f"),
            Some("AL-DIECAST")
        )
    );
    page.shot("chassis-painted").await;
    page.click("[data-box-usual]").await;
    page.wait_for("window.daudioChassis.answer().chassis.box.colour_said === false")
        .await;
    assert_eq!(
        page.eval("document.querySelector('[data-box-usual]').title")
            .await,
        "The box has its finish's usual colour."
    );

    // A change from outside, as a command makes it, is shown without
    // being asked for.
    client::post(
        &info,
        "/api/enclosure/edit",
        &json!({ "project": "overdrive", "ops": [
            { "op": "finish", "what": "lamp", "colour": "#30c040" } ] }),
    )
    .await
    .unwrap();
    page.wait_for(&finish_shown("lamp", "#30c040")).await;
    server.shutdown().await.unwrap();
}

/// What goes into the page for the fuzz: a generator of numbers that a
/// seed fixes, a press of one control chosen by it, and what is held
/// after every press. `SEED` is put in its place.
const FUZZ: &str = r#"window.fuzz = (() => {
  const faults = [];
  addEventListener('error', (event) => faults.push(`an uncaught error: ${event.message}`));
  addEventListener('unhandledrejection', (event) =>
    faults.push(`a rejected promise nobody caught: ${event.reason?.message ?? event.reason} ${String(event.reason?.stack ?? '').split('\n').slice(1, 5).join(' ')}`));
  const was = console.error;
  console.error = (...said) => {
    faults.push(`console.error: ${said.map((one) => one?.message ?? String(one)).join(' ')}`);
    was(...said);
  };
  let seed = SEED;
  const random = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const pick = (list) => list[Math.floor(random() * list.length)];
  // A run is kept short: the test is of the pane, not of the circuit.
  const TIMES = ['20ms', '10ms', 'abc'];
  const WORDS = ['', '1kHz', 'abc', '0.5', '-3', '2', '100Hz, 2kHz -6', 'A4', '5ms', '0'];
  const KEYS = ['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End'];
  const root = () => document.querySelector('#page');
  const said = (one) =>
    `${one.tagName.toLowerCase()}[${Object.keys(one.dataset).join(',')}] "${(one.textContent ?? '').trim().slice(0, 24)}"`;
  const changed = (one) => {
    one.dispatchEvent(new Event('input', { bubbles: true }));
    one.dispatchEvent(new Event('change', { bubbles: true }));
  };
  let since = null;
  const busyWith = () => {
    const pane = window.daudioAnalysis ?? {};
    return [
      pane.generator?.busy() && 'the generator',
      pane.library?.busy() && 'the sound library',
      document.querySelector('[data-source-state]').dataset.doing === 'rendering' && 'the source bar',
      ['quick', 'slow'].includes(document.querySelector('[data-controls]').dataset.doing) &&
        `the controls strip (${document.querySelector('[data-controls]').dataset.doing})`,
    ].filter(Boolean);
  };
  const busy = () => busyWith().length > 0;
  // Presses one control that can be pressed, and says which.
  function step() {
    const all = [...root().querySelectorAll('button, select, input, [data-knobs] [aria-valuenow]')].filter(
      (one) => one.offsetParent !== null && !one.disabled && one.type !== 'file',
    );
    const one = pick(all);
    let did = said(one);
    if (one.matches('select')) {
      const option = pick([...one.options]);
      if (option) one.value = option.value;
      changed(one);
      did += ` = ${one.value}`;
    } else if (one.matches('input[type=checkbox]')) {
      one.click();
    } else if (one.matches('input')) {
      one.value = pick(one.matches('[data-time], [data-source-time]') ? TIMES : WORDS);
      changed(one);
      did += ` = ${one.value}`;
    } else if (one.matches('[aria-valuenow]')) {
      const key = pick(KEYS);
      one.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
      did += ` ${key}`;
    } else {
      one.click();
    }
    return did;
  }
  // What is wrong now: nothing, when the pane is as it must be.
  function check(limit) {
    const found = faults.splice(0);
    const text = root().innerText;
    const raw = /`|\{"|\[\{|signal\.|Failed to fetch|TypeError|undefined|\bNaN\b|\[object/.exec(text);
    if (raw) found.push(`the pane shows what nobody should read: …${text.slice(Math.max(0, raw.index - 80), raw.index + 80)}…`);
    for (const one of root().querySelectorAll('button:disabled, select:disabled, input:disabled')) {
      if (!one.title) found.push(`${said(one)} is disabled and does not say why`);
    }
    if (busy()) {
      since ??= performance.now();
      const long = performance.now() - since;
      // A run that is long is cancelled, as a person would: whatever is
      // busy shows a Cancel, and after it the pane is busy no more.
      if (long > 8000) {
        const cancels = [...root().querySelectorAll('[data-run-cancel], [data-sound-cancel], [data-source-cancel], [data-controls-cancel]')].filter(
          (one) => one.offsetParent !== null,
        );
        if (cancels.length === 0) found.push('the pane is busy and shows no Cancel');
        for (const one of cancels) one.click();
      }
      if (long > limit) found.push(`the pane has been busy for more than ${limit / 1000} s, Cancel pressed and all: ${busyWith().join(', ')}; ${document.querySelector('[data-source-state]').textContent}; ${document.querySelector('[data-play-state]')?.textContent ?? ''}`);
    } else {
      since = null;
    }
    return found;
  }
  // The backend as the pane sees it: slow, or failing every nth time.
  const fetched = window.fetch.bind(window);
  let count = 0;
  let how = { slow: 0, every: 0 };
  window.fetch = async (...asked) => {
    count += 1;
    if (how.slow) await new Promise((done) => setTimeout(done, how.slow));
    if (how.every && count % how.every === 0) {
      if (count % (2 * how.every) === 0) throw new TypeError('made to fail');
      return new Response(JSON.stringify({ error: { code: 'failed', message: 'The backend was made to fail this once.' } }), {
        status: 500,
        headers: { 'Content-Type': 'application/json' },
      });
    }
    // A live model is not held to ngspice here. The pane asks for that
    // by itself when one plays, and the backend goes on with it for
    // as long as the computer takes, whatever is pressed after: the
    // presses after it would be held to the computer's time and not
    // to the pane. The pane says that it was not held, and why.
    const url = typeof asked[0] === 'string' ? asked[0] : (asked[0]?.url ?? String(asked[0]));
    if (url.includes('/api/live/check')) {
      return new Response(JSON.stringify({ error: { code: 'refused', message: 'The check is left out of this test.' } }), {
        status: 422,
        headers: { 'Content-Type': 'application/json' },
      });
    }
    return fetched(...asked);
  };
  return { step, check, busy, backend: (next) => (how = next) };
})(); true"#;

/// What goes into any other page for its fuzz: as [`FUZZ`], without
/// what is the analysis pane's own. A press is of a button, a choice, a
/// field, a knob, or a row or a piece that can be picked; a link is
/// never followed. `SEED` is put in its place.
const FUZZ_ANY: &str = r#"window.fuzz = (() => {
  const faults = [];
  addEventListener('error', (event) => faults.push(`an uncaught error: ${event.message}`));
  addEventListener('unhandledrejection', (event) =>
    faults.push(`a rejected promise nobody caught: ${event.reason?.message ?? event.reason} ${String(event.reason?.stack ?? '').split('\n').slice(1, 5).join(' ')}`));
  const was = console.error;
  console.error = (...said) => {
    faults.push(`console.error: ${said.map((one) => one?.message ?? String(one)).join(' ')}`);
    was(...said);
  };
  let seed = SEED;
  const random = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const pick = (list) => list[Math.floor(random() * list.length)];
  const WORDS = ['', 'r1', 'abc', '10k', '0', '-3', 'over', 'EU', '"', '<b>', '2'];
  const KEYS = ['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End'];
  const root = () => document.querySelector('#page');
  const said = (one) =>
    `${one.tagName.toLowerCase()}[${Object.keys(one.dataset ?? {}).join(',')}] "${(one.textContent ?? '').trim().slice(0, 24)}"`;
  const changed = (one) => {
    one.dispatchEvent(new Event('input', { bubbles: true }));
    one.dispatchEvent(new Event('change', { bubbles: true }));
  };
  function step() {
    const all = [
      ...root().querySelectorAll(
        'button, select, input, summary, [aria-valuenow], [role=treeitem], [role=option], tbody tr, svg [data-key]',
      ),
    ].filter((one) => (one.offsetParent !== null || one.ownerSVGElement) && !one.disabled && one.type !== 'file' && !one.closest('a'));
    if (all.length === 0) return 'nothing to press';
    const one = pick(all);
    let did = said(one);
    if (one.matches('select')) {
      const option = pick([...one.options]);
      if (option) one.value = option.value;
      changed(one);
      did += ` = ${one.value}`;
    } else if (one.matches('input[type=checkbox], input[type=radio]')) {
      one.click();
    } else if (one.matches('input')) {
      one.value = pick(WORDS);
      changed(one);
      did += ` = ${one.value}`;
    } else if (one.matches('[aria-valuenow]')) {
      const key = pick(KEYS);
      one.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
      did += ` ${key}`;
    } else if (one.ownerSVGElement) {
      one.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window }));
    } else {
      one.click();
    }
    return did;
  }
  function check() {
    const found = faults.splice(0);
    const text = root().innerText;
    const raw = /\{"|\[\{|Failed to fetch|TypeError|undefined|\bNaN\b|\[object/.exec(text);
    if (raw) found.push(`the pane shows what nobody should read: …${text.slice(Math.max(0, raw.index - 80), raw.index + 80)}…`);
    for (const one of root().querySelectorAll('button:disabled, select:disabled, input:disabled')) {
      if (!one.title) found.push(`${said(one)} is disabled and does not say why`);
    }
    return found;
  }
  const fetched = window.fetch.bind(window);
  let count = 0;
  let how = { slow: 0, every: 0 };
  window.fetch = async (...asked) => {
    count += 1;
    if (how.slow) await new Promise((done) => setTimeout(done, how.slow));
    if (how.every && count % how.every === 0) {
      if (count % (2 * how.every) === 0) throw new TypeError('made to fail');
      return new Response(JSON.stringify({ error: { code: 'failed', message: 'The backend was made to fail this once.' } }), {
        status: 500,
        headers: { 'Content-Type': 'application/json' },
      });
    }
    return fetched(...asked);
  };
  return { step, check, random, backend: (next) => (how = next) };
})(); true"#;

/// The other panes under random presses, as the analysis pane is held:
/// the bill of materials, the circuit pane in each of its views with
/// drags and its keys besides, the chassis pane with drags, the controls page, the plan and the
/// project tree, each with the backend as it is, slow, failing every
/// few requests, and stopped and started again. After every press
/// nothing is thrown or rejected unseen, nothing is shown that nobody
/// should read, and nothing is disabled without saying why; after each
/// pane's presses it
/// still does what it is for. `DAUDIO_FUZZ_SEEDS` and
/// `DAUDIO_FUZZ_PRESSES` are as for the analysis pane's (40 presses a
/// part here).
#[tokio::test]
async fn the_other_panes_stay_usable_under_random_presses() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let seeds: Vec<u32> = std::env::var("DAUDIO_FUZZ_SEEDS")
        .unwrap_or_else(|_| "1".to_owned())
        .split(',')
        .map(|seed| seed.trim().parse().expect("a seed is a whole number"))
        .collect();
    let presses: usize = std::env::var("DAUDIO_FUZZ_PRESSES")
        .ok()
        .and_then(|count| count.parse().ok())
        .unwrap_or(40);
    // Each pane: what says it is drawn, and what puts it back to where
    // it shows what it is for, whatever was typed into it.
    let panes = [
        (
            "bom",
            "document.querySelectorAll('#page tbody tr').length > 0",
            "(() => { const filter = document.querySelector('[data-filter]'); filter.value = ''; \
             filter.dispatchEvent(new Event('input', { bubbles: true })); \
             const marked = document.querySelector('[data-marked]'); \
             if (marked.getAttribute('aria-pressed') === 'true') marked.click(); return true; })()",
        ),
        (
            "circuit",
            "document.querySelectorAll('#page svg [data-key]').length > 0",
            "(() => { document.querySelector('[data-view=\"schematic\"]').click(); return true; })()",
        ),
        (
            "chassis",
            "Boolean(window.daudioChassis?.settled()) \
             && document.querySelectorAll('[data-box] option').length > 1 \
             && document.querySelectorAll('[data-faces] [data-key]').length > 0",
            "true",
        ),
        (
            "controls",
            "document.querySelectorAll('#page .knob').length > 0",
            "true",
        ),
        (
            "plan",
            "document.querySelectorAll('[data-gates] tr').length === 9",
            "true",
        ),
        (
            "projects",
            "document.querySelector('#page').innerText.includes('overdrive')",
            "(() => { const search = document.querySelector('[data-search]'); search.value = ''; \
             search.dispatchEvent(new Event('input', { bubbles: true })); return true; })()",
        ),
    ];
    for seed in seeds {
        let bench = Bench::empty();
        let store = bench.store();
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
        let made = store
            .create(&ProjectPath::root(), "overdrive", &Start::Empty)
            .unwrap();
        let directory = store.directory(&made);
        fs::write(directory.join("circuit.json"), fixture("overdrive.json")).unwrap();
        for (file, from) in [
            ("board.json", "boards/placed/overdrive-125B-routed.json"),
            ("enclosure.json", "enclosures/overdrive-125B.json"),
        ] {
            fs::copy(format!("{fixtures}/{from}"), directory.join(file)).unwrap();
        }
        // Two pictures made for its box, for the chassis pane's presses
        // to choose among, take off and forget.
        let picture = fs::read(format!("{fixtures}/images/picture.png")).unwrap();
        keep_candidate(&store, &directory, &picture, "openai", "a-model");
        keep_candidate(&store, &directory, &picture, "bfl", "another-model");
        let other = store
            .create(&ProjectPath::root(), "booster", &Start::Empty)
            .unwrap();
        fs::write(
            store.directory(&other).join("circuit.json"),
            fixture("booster.json"),
        )
        .unwrap();
        let mut server = Some(bench.start_with_pages().await);
        let mut info = server.as_ref().unwrap().info().clone();
        for (pane, drawn, back) in panes {
            client::post(
                &info,
                "/api/project/select",
                &json!({ "project": "overdrive" }),
            )
            .await
            .unwrap();
            let url = format!("http://127.0.0.1:{}/{pane}#token={}", info.port, info.token);
            let mut page = browser.open(&url, 1000, 900).await;
            page.wait_for(drawn).await;
            page.eval(&FUZZ_ANY.replace("SEED", &seed.to_string()))
                .await;
            let mut done: Vec<String> = Vec::new();
            for (part, backend) in [
                ("the backend as it is", "{ slow: 0, every: 0 }"),
                ("a slow backend", "{ slow: 120, every: 0 }"),
                ("a backend that fails", "{ slow: 0, every: 5 }"),
                (
                    "a backend stopped and started again",
                    "{ slow: 0, every: 0 }",
                ),
            ] {
                page.eval(&format!("window.fuzz.backend({backend}); true"))
                    .await;
                let restarted = part == "a backend stopped and started again";
                for press in 0..presses {
                    if restarted && press == presses / 3 {
                        server.take().unwrap().shutdown().await.unwrap();
                    }
                    if restarted && press == 2 * presses / 3 {
                        // As `daudio up` does after the backend is started
                        // again: the pane is opened with the new token.
                        server = Some(bench.start_with_pages_on(info.port).await);
                        info = server.as_ref().unwrap().info().clone();
                        client::post(
                            &info,
                            "/api/project/select",
                            &json!({ "project": "overdrive" }),
                        )
                        .await
                        .unwrap();
                        page.eval(&format!(
                            "location.hash = '#token={}'; location.reload(); true",
                            info.token
                        ))
                        .await;
                        page.wait_for(&format!("window.fuzz === undefined && {drawn}"))
                            .await;
                        page.eval(&FUZZ_ANY.replace("SEED", &(seed + 1).to_string()))
                            .await;
                    }
                    // The canvas is moved and keyed as well as pressed.
                    let did = if matches!(pane, "circuit" | "chassis") && press % 3 == 1 {
                        let at = page
                            .eval("[0, 1, 2, 3].map(() => window.fuzz.random())")
                            .await;
                        let at: Vec<f64> = at
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|x| x.as_f64().unwrap())
                            .collect();
                        let (from, to) = (
                            [150.0 + 700.0 * at[0], 150.0 + 600.0 * at[1]],
                            [150.0 + 700.0 * at[2], 150.0 + 600.0 * at[3]],
                        );
                        page.drag(from, to).await;
                        format!("a drag from {from:?} to {to:?}")
                    } else if pane == "circuit" && press % 3 == 2 {
                        let keys = [
                            "f", "1", "x", "o", "[", "]", "3", "l", "g", "k", "r", "b", "s", "e",
                            "h", "v", "c", "Escape",
                        ];
                        let which = page
                            .eval(&format!(
                                "Math.floor(window.fuzz.random() * {})",
                                keys.len()
                            ))
                            .await
                            .as_u64()
                            .unwrap();
                        #[allow(clippy::cast_possible_truncation)]
                        let key = keys[which as usize];
                        page.press(key).await;
                        format!("the key {key}")
                    } else {
                        page.eval("window.fuzz.step()")
                            .await
                            .as_str()
                            .unwrap_or_default()
                            .to_owned()
                    };
                    done.push(format!("{part}: {did}"));
                    // Among the presses another project is selected, as a
                    // click in the projects pane or a command does: the
                    // one with no board and no box, and back.
                    if press % 7 == 5 && server.is_some() {
                        let next = if (press / 7) % 2 == 0 {
                            "booster"
                        } else {
                            "overdrive"
                        };
                        select(&info, next).await;
                        done.push(format!("{part}: {next} selected"));
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                    let found = page.eval("window.fuzz.check()").await;
                    assert_eq!(
                        found,
                        json!([]),
                        "seed {seed}, the {pane} pane, after {} presses, the last ones:\n  {}",
                        done.len(),
                        done[done.len().saturating_sub(12)..].join("\n  ")
                    );
                    // Nothing of the overdrive's box is held or shown
                    // under the name of the project that has none. The
                    // chassis pane's presses can give that one a box of
                    // its own: then the backend says so, and it is its own.
                    let strays = page.eval(STRAYS).await;
                    if strays != json!([]) {
                        let own = server.is_some()
                            && client::get(&info, "/api/enclosure?project=booster")
                                .await
                                .is_ok_and(|answer| answer["exists"] == true);
                        assert!(
                            own,
                            "{strays}: seed {seed}, the {pane} pane, after {} presses, the last ones:\n  {}",
                            done.len(),
                            done[done.len().saturating_sub(12)..].join("\n  ")
                        );
                    }
                }
            }
            // And it still does what it is for.
            page.eval("window.fuzz.backend({ slow: 0, every: 0 }); true")
                .await;
            client::post(
                &info,
                "/api/project/select",
                &json!({ "project": "overdrive" }),
            )
            .await
            .unwrap();
            page.eval(back).await;
            page.wait_for(drawn).await;
            assert_eq!(
                page.eval("window.fuzz.check()").await,
                json!([]),
                "seed {seed}, the {pane} pane, at the end"
            );
        }
        server.take().unwrap().shutdown().await.unwrap();
    }
}

/// Some hundreds of random presses over every control of the analysis
/// pane, with runs really made: with the backend as it is, slow,
/// failing every few requests, and stopped and started again. After
/// every press nothing is shown that is a raw refusal, nothing is
/// thrown or rejected unseen, nothing is disabled without saying why,
/// nothing overlaps, and the pane is not busy for ever; after each part
/// the pane can still run and play.
///
/// `DAUDIO_FUZZ_SEEDS` is the seeds, with commas between (`1` if it is
/// not set); `DAUDIO_FUZZ_PRESSES` how many presses each of the four parts has (60).
#[tokio::test]
async fn the_analysis_pane_stays_usable_under_random_presses() {
    if !ngspice() || !dsp_for_pages() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let seeds: Vec<u32> = std::env::var("DAUDIO_FUZZ_SEEDS")
        .unwrap_or_else(|_| "1".to_owned())
        .split(',')
        .map(|seed| seed.trim().parse().expect("a seed is a whole number"))
        .collect();
    let presses: usize = std::env::var("DAUDIO_FUZZ_PRESSES")
        .ok()
        .and_then(|count| count.parse().ok())
        .unwrap_or(60);
    // How long the pane may be busy: a run of the test is short.
    const BUSY: u32 = 45_000;
    for seed in seeds {
        let bench = Bench::empty();
        let store = bench.store();
        let made = store
            .create(&ProjectPath::root(), "booster", &Start::Empty)
            .unwrap();
        fs::write(
            store.directory(&made).join("circuit.json"),
            fixture("booster.json"),
        )
        .unwrap();
        let mut server = Some(bench.start_with_pages().await);
        let mut info = server.as_ref().unwrap().info().clone();
        let prepare = |info: daudio_core::ServerInfo| async move {
            client::post(
                &info,
                "/api/project/select",
                &json!({ "project": "booster" }),
            )
            .await
            .unwrap();
        };
        prepare(info.clone()).await;
        for settings in [
            json!({ "name": "response", "kind": "ac" }),
            json!({ "name": "wave", "kind": "tran", "time": "20ms" }),
        ] {
            client::post(&info, "/api/sim/run", &json!({ "settings": settings }))
                .await
                .unwrap();
        }
        let url = format!(
            "http://127.0.0.1:{}/analysis#token={}",
            info.port, info.token
        );
        let mut page = browser.open(&url, 900, 1000).await;
        let ready = "Boolean(window.daudioAnalysis?.sound && window.daudioAnalysis.generator \
                     && window.daudioAnalysis.library && window.daudioAnalysis.source) \
                     && window.daudioAnalysis.settled()";
        page.wait_for(ready).await;
        let short = "(() => { for (const [name, value] of [['[data-time]', '20ms'], \
                     ['[data-source-time]', '20ms']]) { const one = document.querySelector(name); \
                     one.value = value; one.dispatchEvent(new Event('input', { bubbles: true })); \
                     one.dispatchEvent(new Event('change', { bubbles: true })); } return true; })()";
        page.eval(short).await;
        page.eval(&FUZZ.replace("SEED", &seed.to_string())).await;

        let mut done: Vec<String> = Vec::new();
        for (part, backend) in [
            ("as it is", "{ slow: 0, every: 0 }"),
            ("slow", "{ slow: 300, every: 0 }"),
            ("failing every fifth request", "{ slow: 0, every: 5 }"),
            ("stopped and started again", "{ slow: 0, every: 0 }"),
        ] {
            page.eval(&format!("window.fuzz.backend({backend}); true"))
                .await;
            let restarted = part == "stopped and started again";
            for press in 0..presses {
                if restarted && press == presses / 3 {
                    server.take().unwrap().shutdown().await.unwrap();
                }
                if restarted && press == 2 * presses / 3 {
                    // As `daudio up` does after the backend is started
                    // again: the pane is opened with the new token.
                    server = Some(bench.start_with_pages_on(info.port).await);
                    info = server.as_ref().unwrap().info().clone();
                    prepare(info.clone()).await;
                    page.eval(&format!(
                        "location.hash = '#token={}'; location.reload(); true",
                        info.token
                    ))
                    .await;
                    page.wait_for(&format!("window.fuzz === undefined && {ready}"))
                        .await;
                    page.eval(short).await;
                    page.eval(&FUZZ.replace("SEED", &(seed + 1).to_string()))
                        .await;
                }
                let did = page.eval("window.fuzz.step()").await;
                done.push(did.as_str().unwrap_or_default().to_owned());
                // What the press started has begun, and a draw is over.
                page.eval("new Promise((done) => setTimeout(() => done(true), 40))")
                    .await;
                let found = page.eval(&format!("window.fuzz.check({BUSY})")).await;
                let last: Vec<&String> = done.iter().rev().take(12).rev().collect();
                assert_eq!(
                    found,
                    json!([]),
                    "seed {seed}, the backend {part}, press {press}: after {last:#?}"
                );
                if press % 10 == 9 {
                    // Nothing is over anything else, as issue 142 holds.
                    page.wait_for("window.daudioAnalysis.settled()").await;
                    assert_eq!(
                        page.eval(TEXTS).await,
                        json!([]),
                        "seed {seed}, the backend {part}, press {press}: after {last:#?}"
                    );
                }
            }
            // What was started comes to an end by itself, in time.
            let started = std::time::Instant::now();
            while page.eval("window.fuzz.busy()").await == json!(true) {
                assert_eq!(
                    page.eval(&format!("window.fuzz.check({BUSY})")).await,
                    json!([]),
                    "seed {seed}, the backend {part}: while what was started ends"
                );
                assert!(
                    started.elapsed() < std::time::Duration::from_millis(u64::from(BUSY)),
                    "seed {seed}, the backend {part}: the pane stayed busy after the presses"
                );
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            page.eval("window.fuzz.backend({ slow: 0, every: 0 }); true")
                .await;
            // And the pane can still be used: a preset's signal runs,
            // whatever was typed into the settings before.
            page.eval(
                "document.querySelector('[data-kind=\"generator\"]').click(); \
                 (() => { const preset = document.querySelector('[data-preset]'); \
                 preset.value = preset.options[1].value; \
                 preset.dispatchEvent(new Event('change', { bubbles: true })); })(); true",
            )
            .await;
            page.eval(short).await;
            // The settings are looked at a moment after they change;
            // the lamp says `ready` again then, whatever it said.
            page.eval("new Promise((done) => setTimeout(() => done(true), 400))")
                .await;
            let usable = "!document.querySelector('[data-play-through]').disabled \
                 && !document.querySelector('[data-run-signal]').disabled \
                 && document.querySelector('[data-signal-state]').textContent === 'ready'";
            let started = std::time::Instant::now();
            while page.eval(usable).await != json!(true) {
                if started.elapsed() > std::time::Duration::from_secs(15) {
                    let why = page
                        .eval(
                            "[document.querySelector('[data-play-through]').title, \
                             document.querySelector('[data-run-signal]').title, \
                             document.querySelector('[data-signal-state]').textContent, \
                             document.querySelector('[data-signal-says]').textContent, \
                             document.querySelector('[data-source-state]').textContent]",
                        )
                        .await;
                    let last: Vec<&String> = done.iter().rev().take(12).rev().collect();
                    panic!(
                        "seed {seed}, the backend {part}: the pane cannot be used after the \
                         presses: {why}\nafter {last:#?}"
                    );
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            // The press is a mouse's, at the place the button had a
            // moment before, and a pane that draws what plays live may
            // have moved it since: it is pressed until the button has
            // it. A press the button had that starts no run is the
            // pane's fault, and is held below.
            page.eval(
                "(() => { window.runPressed = false; \
                 document.querySelector('[data-run-signal]').addEventListener('click', \
                 () => { window.runPressed = true; }, { once: true }); \
                 const lamp = document.querySelector('[data-signal-state]'); \
                 window.runSaid = []; \
                 new MutationObserver(() => window.runSaid.push(lamp.textContent)) \
                 .observe(lamp, { childList: true, characterData: true, subtree: true }); \
                 return true; })()",
            )
            .await;
            let pressing = std::time::Instant::now();
            loop {
                page.click("[data-run-signal]").await;
                if page.eval("window.runPressed").await == json!(true) {
                    break;
                }
                let over = page
                    .eval(
                        "(() => { const run = document.querySelector('[data-run-signal]'); \
                         const box = run.getBoundingClientRect(); \
                         const over = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2); \
                         return [run.disabled, run.title, over === run ? 'itself' : (over?.outerHTML ?? 'nothing').slice(0, 160)]; })()",
                    )
                    .await;
                assert!(
                    pressing.elapsed() < std::time::Duration::from_secs(15),
                    "seed {seed}, the backend {part}: Run cannot be pressed after the presses \
                     (disabled, why, what is over it): {over}"
                );
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            // The run is ngspice's, and when it is over is the
            // computer's time, not the page's.
            let ran = std::time::Instant::now();
            loop {
                let says = page
                    .eval(
                        "[document.querySelector('[data-signal-state]').textContent, \
                         document.querySelector('[data-signal-says]').textContent, \
                         document.querySelector('[data-source-state]').textContent, \
                         window.runSaid]",
                    )
                    .await;
                // All the lamp said since the press, not only what it
                // says when it is looked at: a run that is over may
                // have the settings looked at again after it, and the
                // lamp is `ready` then.
                let said = says[3].as_array().expect("what the lamp said");
                if said.iter().any(|word| word == "ran") {
                    break;
                }
                // It says what it is doing for as long as it is doing
                // it; anything else it will not get past by waiting.
                assert!(
                    says[0] == "running" && ran.elapsed() < HELD_WITHIN,
                    "seed {seed}, the backend {part}: the signal has not run after the \
                     presses (the lamp, the line under the picture, what plays, and all \
                     the lamp said since Run was pressed): {says}"
                );
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            assert_eq!(
                page.eval(&format!("window.fuzz.check({BUSY})")).await,
                json!([]),
                "seed {seed}, the backend {part}: after the presses"
            );
        }
        server.take().unwrap().shutdown().await.unwrap();
    }
}

/// The generator's lamp is the run's from the press to its end and
/// after: what the settings make is asked of the backend a moment
/// after they change, and an answer to that which comes late, while
/// the run goes on or after it is over, does not say `ready` in the
/// run's place. Settings changed after the run do.
#[tokio::test]
async fn the_analysis_pane_s_lamp_is_the_run_s_whatever_is_answered_late() {
    if !ngspice() || !dsp_for_pages() {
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
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("booster.json"),
    )
    .unwrap();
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
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 900, 1000).await;
    let state = "document.querySelector('[data-signal-state]').textContent";
    page.wait_for(&format!(
        "Boolean(window.daudioAnalysis?.generator) && {state} === 'ready'"
    ))
    .await;
    // What is asked about the settings waits here while `hold` is set,
    // and is let through by the test.
    page.eval(
        "(() => { const real = window.fetch; window.held = []; window.hold = false; \
         window.fetch = (input, init) => { \
           const url = typeof input === 'string' ? input : input.url; \
           if (window.hold && url.includes('/api/sim/signal')) { \
             return new Promise((done) => window.held.push(() => done(real(input, init)))); \
           } \
           return real(input, init); }; \
         window.letThrough = () => { window.hold = false; \
           const all = window.held.length; window.held.splice(0).forEach((one) => one()); return all; }; \
         return true; })()",
    )
    .await;
    // A setting changed: a short run, so that what is held is the lamp.
    let changed = |time: &str| {
        format!(
            "(() => {{ const one = document.querySelector('[data-time]'); one.value = '{time}'; \
             one.dispatchEvent(new Event('input', {{ bubbles: true }})); return true; }})()"
        )
    };
    // The line that says what a run makes is written when the answer
    // about the settings is taken in: it says when one has been, held
    // by the test or not.
    let taken = |time: &str| {
        format!(
            "document.querySelector('[data-signal-makes]').textContent\
             .includes('{time} of this signal')"
        )
    };
    page.eval(&changed("20ms")).await;
    page.wait_for(&format!("{} && {state} === 'ready'", taken("20ms")))
        .await;

    // What the lamp is made to say is listened to from before a press,
    // each word as it is written: a run of some twenty milliseconds
    // may be over before the test can look at the lamp, and a lamp
    // read after the press then says `ran`.
    page.eval(
        "(() => { window.lamps = []; \
         new MutationObserver((changes) => { \
           for (const change of changes) for (const word of change.addedNodes) { \
             if (window.lamps.at(-1) !== word.data) window.lamps.push(word.data); } }) \
           .observe(document.querySelector('[data-signal-state]'), { childList: true }); \
         return true; })()",
    )
    .await;
    // Answered while the run goes on, or after it if the run is the
    // quicker: either way the lamp is not `ready`.
    page.eval("window.hold = true").await;
    page.eval(&changed("21ms")).await;
    page.wait_for("window.held.length === 1").await;
    page.eval("window.lamps.length = 0; true").await;
    page.click("[data-run-signal]").await;
    page.wait_for("window.lamps[0] === 'running'").await;
    assert_eq!(page.eval("window.letThrough()").await, 1);
    page.wait_for(&taken("21ms")).await;
    page.wait_for("window.lamps.at(-1) === 'ran'").await;
    assert_eq!(page.eval("window.lamps").await, json!(["running", "ran"]));
    assert_eq!(page.eval(state).await, "ran");

    // Answered after the run is over.
    page.eval("window.hold = true").await;
    page.eval(&changed("22ms")).await;
    page.wait_for("window.held.length === 1").await;
    page.eval("window.lamps.length = 0; true").await;
    page.click("[data-run-signal]").await;
    page.wait_for("window.lamps.at(-1) === 'ran'").await;
    assert_eq!(page.eval("window.letThrough()").await, 1);
    page.wait_for(&taken("22ms")).await;
    assert_eq!(page.eval("window.lamps").await, json!(["running", "ran"]));
    assert_eq!(page.eval(state).await, "ran");

    // Settings changed after the run are looked at, and say so.
    page.eval(&changed("23ms")).await;
    page.wait_for(&format!("{state} === 'ready'")).await;
    server.shutdown().await.unwrap();
}

/// Every waveform's button and every preset gives a signal that runs
/// as it is: one press, then Run, and no refusal on the way.
#[tokio::test]
async fn every_waveform_and_every_preset_runs_from_one_press() {
    if !ngspice() || !dsp_for_pages() {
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
    fs::write(
        store.directory(&made).join("circuit.json"),
        fixture("booster.json"),
    )
    .unwrap();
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
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 900, 1000).await;
    page.wait_for(
        "Boolean(window.daudioAnalysis?.generator) \
         && document.querySelector('[data-signal-state]').textContent === 'ready'",
    )
    .await;
    let state = "document.querySelector('[data-signal-state]').textContent";
    let says = "document.querySelector('[data-signal-says]')";
    let waves = page
        .eval("[...document.querySelectorAll('[data-wave-is]')].map((b) => b.dataset.waveIs)")
        .await;
    let waves: Vec<String> = serde_json::from_value(waves).unwrap();
    assert_eq!(waves.len(), 16, "{waves:?}");
    let presets = page
        .eval("[...document.querySelector('[data-preset]').options].map((o) => o.value).filter(Boolean)")
        .await;
    let presets: Vec<String> = serde_json::from_value(presets).unwrap();
    assert_eq!(presets.len(), 9, "{presets:?}");
    // The run is kept short: what is held is that it runs.
    let short = "(() => { const one = document.querySelector('[data-time]'); one.value = '20ms'; \
                 one.dispatchEvent(new Event('input', { bubbles: true })); return true; })()";
    let mut ran = 0;
    for (what, press) in waves
        .iter()
        .map(|wave| {
            (
                format!("the waveform {wave}"),
                format!("document.querySelector('[data-wave-is=\"{wave}\"]').click(); true"),
            )
        })
        .chain(presets.iter().map(|preset| {
            (
                format!("the preset {preset}"),
                format!(
                    "(() => {{ const one = document.querySelector('[data-preset]'); one.value = {}; \
                     one.dispatchEvent(new Event('change', {{ bubbles: true }})); return true; }})()",
                    json!(preset)
                ),
            )
        }))
    {
        page.eval(&press).await;
        page.eval(short).await;
        // What the press made is looked at: the lamp leaves `ran`, and
        // comes to `ready` or to a refusal.
        page.eval("new Promise((done) => setTimeout(() => done(true), 250))")
            .await;
        page.wait_for(&format!("['ready', 'not a signal'].includes({state})"))
            .await;
        assert_eq!(
            page.eval(&format!("[{state}, {says}.classList.contains('bad')]"))
                .await,
            json!(["ready", false]),
            "{what}: {}",
            page.eval(&format!("{says}.textContent")).await
        );
        // Every setting the waveform cannot do without is shown, filled.
        assert_eq!(
            page.eval(
                "[...document.querySelectorAll('[data-fields] select')].filter((one) => \
                 one.dataset.setting === 'chord' && one.value === '').length"
            )
            .await,
            json!(0),
            "{what}"
        );
        assert_eq!(
            page.eval("document.querySelector('[data-run-signal]').disabled")
                .await,
            json!(false),
            "{what}"
        );
        page.click("[data-run-signal]").await;
        page.wait_for(&format!("['ran', 'did not run'].includes({state})"))
            .await;
        assert_eq!(
            page.eval(state).await,
            json!("ran"),
            "{what}: {}",
            page.eval(&format!("{says}.textContent")).await
        );
        ran += 1;
    }
    assert_eq!(ran, 25);
    // A multitone starts with a usual set, shown; tones of one's own
    // are written beside it, and an empty line of them still runs.
    page.eval("document.querySelector('[data-wave-is=\"multitone\"]').click(); true")
        .await;
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-setting=\"set\"]').value, \
             document.querySelector('[data-setting=\"tones\"]').closest('label').hidden]"
        )
        .await,
        json!(["octaves", true])
    );
    page.eval(
        "(() => { const one = document.querySelector('[data-setting=\"set\"]'); one.value = ''; \
         one.dispatchEvent(new Event('input', { bubbles: true })); return true; })()",
    )
    .await;
    page.eval("new Promise((done) => setTimeout(() => done(true), 250))")
        .await;
    page.wait_for(&format!("['ready', 'not a signal'].includes({state})"))
        .await;
    assert_eq!(
        page.eval(&format!(
            "[{state}, document.querySelector('[data-setting=\"tones\"]').closest('label').hidden, \
             window.daudioAnalysis.generator.signal().tones.length]"
        ))
        .await,
        json!(["ready", false, 3])
    );
    // What is typed wrong is said in words, with no field's name in
    // code marks and no JSON.
    page.eval(
        "(() => { const one = document.querySelector('[data-level]'); one.value = 'loud'; \
         one.dispatchEvent(new Event('input', { bubbles: true })); return true; })()",
    )
    .await;
    page.wait_for(&format!("{state} === 'not a signal'")).await;
    let said = page.eval(&format!("{says}.textContent")).await;
    let said = said.as_str().unwrap();
    assert!(said.starts_with("level is loud"), "{said}");
    assert!(!said.contains('`') && !said.contains("signal."), "{said}");
    let why = page
        .eval("document.querySelector('[data-run-signal]').title")
        .await;
    assert_eq!(
        why,
        json!("The settings make no signal: see the line under the picture.")
    );
    server.shutdown().await.unwrap();
}

/// No script of any page enables or disables a control by hand: that
/// is `able`'s, called from the function that draws a panel. And none
/// asks the backend by itself: that is `lib/bench.js`'s.
#[test]
fn the_pages_scripts_enable_a_control_only_through_able() {
    let web = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web"));
    let mut scripts = Vec::new();
    let mut pages = Vec::new();
    for directory in [web.to_path_buf(), web.join("lib")] {
        for entry in fs::read_dir(&directory).unwrap() {
            let file = entry.unwrap().path();
            match file.extension().and_then(|extension| extension.to_str()) {
                Some("js") => scripts.push(file),
                Some("html") => pages.push(file),
                _ => {}
            }
        }
    }
    scripts.sort();
    pages.sort();
    assert!(
        scripts.len() >= 24 && pages.len() >= 8,
        "{scripts:?} {pages:?}"
    );
    for file in scripts {
        let name = file
            .strip_prefix(web)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let text = fs::read_to_string(&file).unwrap();
        for (number, line) in text.lines().enumerate() {
            assert!(
                name == "lib/able.js"
                    || !line.contains(".disabled =") && !line.contains("\"disabled\""),
                "web/{name}:{}: `{}` sets a control off by hand; say why through `able`",
                number + 1,
                line.trim()
            );
        }
        // And no request goes round the one helper.
        assert!(
            name == "lib/bench.js" || !text.contains("fetch("),
            "web/{name} fetches by itself; ask through lib/bench.js"
        );
    }
    // Every control that starts off says why until its panel is drawn.
    for file in pages {
        let page = fs::read_to_string(&file).unwrap();
        for line in page.lines().filter(|line| line.contains(" disabled")) {
            assert!(
                line.contains("title=\""),
                "{}: {}",
                file.display(),
                line.trim()
            );
        }
    }
}

/// The plan's page shows the production plan as the backend works it
/// out, with its pictures, and asks again when the project changes: a
/// plan on the page is never of an earlier circuit.
#[tokio::test]
async fn the_plan_page_shows_the_gates_the_steps_with_their_pictures_and_the_wires() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    fs::write(directory.join("circuit.json"), fixture("overdrive.json")).unwrap();
    for (file, from) in [
        ("board.json", "boards/placed/overdrive-125B-routed.json"),
        ("enclosure.json", "enclosures/overdrive-125B.json"),
    ] {
        fs::copy(format!("{fixtures}/{from}"), directory.join(file)).unwrap();
    }
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "overdrive" }),
    )
    .await
    .unwrap();
    let url = format!("http://127.0.0.1:{}/plan#token={}", info.port, info.token);
    let mut page = browser.open(&url, 900, 1000).await;
    page.wait_for("document.querySelectorAll('[data-gates] tr').length === 9")
        .await;
    let answer = client::get(&info, "/api/build?project=overdrive")
        .await
        .unwrap();
    let plan = &answer["plan"];

    // The head: not ready, with its word beside its lamp, and what the
    // plan was made from.
    assert_eq!(
        page.eval(
            "[document.querySelector('[data-ready]').dataset.lamp, \
              document.querySelector('[data-ready]').textContent, \
              document.querySelector('[data-project]').textContent]"
        )
        .await,
        json!(["bad", "not ready: 4 of 9 gates do not pass", "overdrive"])
    );
    let of = plan["of"].as_str().unwrap();
    assert_eq!(
        page.eval("document.querySelector('[data-of]').textContent")
            .await,
        format!("1 unit · plan {of}")
    );

    // Each gate as the backend says it: its state in a word beside its
    // lamp, what it found, and the command that shows it.
    let shown = page
        .eval(
            "[...document.querySelectorAll('[data-gates] tr')].map((row) => \
               [row.dataset.gate, row.querySelector('.lamp').dataset.lamp, \
                row.querySelector('.lamp').textContent, row.children[2].textContent, \
                row.querySelector('code').textContent])",
        )
        .await;
    let expected: Vec<serde_json::Value> = plan["gates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|gate| {
            let (lamp, word) = match gate["state"].as_str().unwrap() {
                "pass" => ("ok", "pass"),
                "fail" => ("bad", "fail"),
                _ => ("warn", "not known"),
            };
            json!([gate["name"], lamp, word, gate["said"], gate["command"]])
        })
        .collect();
    assert_eq!(shown, json!(expected));
    // The one made to fail here is the bill: no line is a real part.
    assert_eq!(
        page.eval(
            "document.querySelector('[data-gate=\"bill\"] .lamp').textContent + ': ' + \
             document.querySelector('[data-gate=\"bill\"]').children[2].textContent"
        )
        .await
        .as_str()
        .unwrap()
        .split(':')
        .next(),
        Some("fail")
    );

    // Every step, and under each that has parts on the board the
    // backend's picture of the board with them marked, put in as it is.
    let steps = plan["assembly"].as_array().unwrap();
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-steps] > li')].map((step) => \
               [step.querySelector('h3').textContent, \
                step.querySelectorAll('.plan-picture svg').length, \
                step.querySelectorAll('.plan-step-parts tr').length])"
        )
        .await,
        json!(
            steps
                .iter()
                .map(|step| json!([
                    step["title"],
                    u8::from(step["picture"] == true),
                    step["parts"].as_array().map_or(0, Vec::len)
                ]))
                .collect::<Vec<_>>()
        )
    );
    // A part is in one step only, by its reference with where it is.
    assert_eq!(
        page.eval(
            "[...document.querySelectorAll('[data-steps] tr[data-ref=\"R1\"]')].map((row) => \
               [...row.children].map((cell) => cell.textContent))"
        )
        .await,
        json!([["R1", "10k", "34.3, 51.4 mm"]])
    );
    // The picture is drawn, and as wide as its frame.
    assert_eq!(
        page.eval(
            "(() => { const s = document.querySelector('[data-step=\"1\"] .plan-picture svg')\
               .getBoundingClientRect(); return s.width > 200 && s.height > 200; })()"
        )
        .await,
        true
    );

    // The wires, each with its length, and their diagram.
    let wires = plan["wiring"].as_array().unwrap();
    assert_eq!(wires.len(), 12);
    assert_eq!(
        page.eval("document.querySelectorAll('[data-wires] > li').length")
            .await,
        12
    );
    let first = page
        .eval("document.querySelector('[data-wires] > li').textContent")
        .await;
    assert_eq!(
        first,
        "the socket 9V, its positive pole to the board's pad 9V: 9V · 120 mm"
    );
    assert_eq!(
        page.eval("document.querySelectorAll('[data-wiring-picture] svg').length")
            .await,
        1
    );
    // Nothing was run, and the sheet says so; nothing is logged.
    assert!(
        page.eval("document.querySelector('[data-tests]').textContent")
            .await
            .as_str()
            .unwrap()
            .contains("No figures: there is no run at rest of the circuit as it is"),
    );
    assert!(
        page.eval("document.querySelector('[data-units]').textContent")
            .await
            .as_str()
            .unwrap()
            .starts_with("No unit is logged"),
    );
    // A page takes its colours from the tokens: the lamp of a failing
    // gate is the colour of what is wrong.
    assert_eq!(
        page.eval(
            "(() => { const probe = document.createElement('i'); \
               probe.style.color = 'var(--bad)'; document.body.append(probe); \
               const bad = getComputedStyle(probe).color; probe.remove(); \
               return getComputedStyle(document.querySelector('[data-gate=\"bill\"]').children[2])\
                 .color === bad; })()"
        )
        .await,
        true
    );
    page.shot("plan-overdrive").await;

    // A resistor is changed: the page asks again, and the plan it shows
    // is of the circuit as it is now.
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "project": "overdrive",
                 "ops": [{ "op": "set", "ref": "R1", "field": "value", "value": "12k" }] }),
    )
    .await
    .unwrap();
    page.wait_for(
        "document.querySelector('[data-steps] tr[data-ref=\"R1\"]')?.children[1].textContent \
         === '12k'",
    )
    .await;
    let changed = client::get(&info, "/api/build?project=overdrive")
        .await
        .unwrap();
    let now = changed["plan"]["of"].as_str().unwrap();
    assert_ne!(now, of);
    page.wait_for(&format!(
        "document.querySelector('[data-of]').textContent === '1 unit · plan {now}'"
    ))
    .await;

    // A unit logged shows in the log, with what was read on it.
    client::post(
        &info,
        "/api/build/unit",
        &json!({ "project": "overdrive",
                 "unit": { "serial": "OD-0001", "built": "2027-01-31", "result": "pass",
                           "readings": { "vref": "4.48" } } }),
    )
    .await
    .unwrap();
    page.wait_for("document.querySelector('[data-units] tr[data-unit=\"OD-0001\"]') !== null")
        .await;
    assert_eq!(
        page.eval(
            "[...document.querySelector('[data-units] tr[data-unit=\"OD-0001\"]').children]\
               .map((cell) => cell.textContent)"
        )
        .await,
        json!(["OD-0001", "2027-01-31", "pass", "", "vref 4.48", ""])
    );
    server.shutdown().await.unwrap();
}

/// The live engine's module is built twice, once for browsers that do
/// its arithmetic two numbers at a time, and the page plays that one
/// where the browser takes it. It is the same sums in the same order:
/// the two give the same samples, to the last bit, for a made circuit
/// that clips. Were they not, which browser plays would change what is
/// heard.
#[tokio::test]
async fn the_analysis_pane_s_live_engine_gives_the_same_samples_built_either_way() {
    // It runs no simulation. It is with the tests that do because the
    // pages' code is built where they are run, and not in the job that
    // has no ngspice.
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 800).await;
    page.wait_for("window.daudioAnalysis !== undefined").await;
    let made = daudio_server::live::compile_stepping(
        &common::made::pedal(1),
        daudio_core::models::Library::generic(),
        48_000.0,
        Some(4),
    )
    .unwrap();
    let model: String = made
        .model
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let found = page.eval(&SAME_SAMPLES.replace("MODEL", &model)).await;
    // The browser the tests drive takes it.
    assert_eq!(found["taken"], true, "{found}");
    assert_eq!(found["another"], true, "{found}");
    assert_eq!(found["differ"], 0, "{found}");
    assert!(found["largest"].as_f64().unwrap() > 0.1, "{found}");
}

/// Plays a compiled circuit through both builds of the live engine, a
/// chord that swells for half a second, and counts the samples that are
/// not the same number.
const SAME_SAMPLES: &str = r"(async () => {
  const get = async (name) => new Uint8Array(await (await fetch(`/pkg/${name}`)).arrayBuffer());
  const [plain, paired] = [await get('daudio_live.wasm'), await get('daudio_live_paired.wasm')];
  const model = Uint8Array.from('MODEL'.match(/../g), (pair) => parseInt(pair, 16));
  const played = async (bytes) => {
    const engine = (await WebAssembly.instantiate(bytes, {})).instance.exports;
    engine.live_init();
    new Uint8Array(engine.memory.buffer, engine.live_model(model.length), model.length).set(model);
    if (engine.live_load() !== 0) throw new Error('the compiled circuit was not taken');
    engine.live_settle();
    const out = [];
    for (let block = 0; block < 188; block += 1) {
      const into = new Float64Array(engine.memory.buffer, engine.live_input(), 128);
      for (let i = 0; i < 128; i += 1) {
        const t = (block * 128 + i) / 48000;
        into[i] = 0.5 * Math.abs(Math.sin(2 * Math.PI * 3 * t))
          * (Math.sin(2 * Math.PI * 110 * t) + Math.sin(2 * Math.PI * 277.18 * t)) / 2;
      }
      engine.live_process(128);
      out.push(...new Float64Array(engine.memory.buffer, engine.live_output(), 128));
    }
    return out;
  };
  const taken = WebAssembly.validate(paired);
  const one = await played(plain);
  const other = taken ? await played(paired) : one;
  let differ = 0;
  let largest = 0;
  for (let i = 0; i < one.length; i += 1) {
    if (!Object.is(one[i], other[i])) differ += 1;
    largest = Math.max(largest, Math.abs(one[i]));
  }
  const another = plain.length !== paired.length || plain.some((byte, i) => byte !== paired[i]);
  return { taken, another, differ, largest };
})()";

/// A model slower than the sound has its signal's round worked out
/// ahead, by the page's own two scripts: the worker that makes it and
/// the worklet that plays it, each with the live engine's module. A
/// knob turned is heard after a fraction of what the round takes to
/// make, and from there what comes out of the worklet is, sample for
/// sample, what the model gives played without a break with the knob
/// turned at that place.
///
/// The worklet's script is loaded into the page with what a worklet's
/// scope has and its blocks are asked for here, so that the sound's
/// clock is the test's: thirteen blocks are heard for ten that are
/// made, whatever this computer takes to make them. What the two
/// scripts tell each other goes through the test, which is how it
/// knows what was made and where it went.
#[tokio::test]
async fn the_analysis_pane_s_round_worked_out_ahead_is_the_model_s_own_run_from_a_knob_turned() {
    // With the tests that run simulations, as the one above is.
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 800).await;
    page.wait_for("window.daudioAnalysis !== undefined").await;
    let made = daudio_server::live::compile_stepping(
        &common::made::pedal(1),
        daudio_core::models::Library::generic(),
        48_000.0,
        Some(2),
    )
    .unwrap();
    let model: String = made
        .model
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    // It takes what the computer takes: it is started, and waited for.
    page.eval(&format!(
        "{}.then((found) => {{ window.roundFound = found; }}, \
         (error) => {{ window.roundFound = {{ failed: [String(error?.stack ?? error)] }}; }}); true",
        ROUND_SAMPLES
            .replace("PACED", PACED)
            .replace("MODEL", &model)
    ))
    .await;
    page.wait_for_within("window.roundFound !== undefined", STEPPED_WITHIN)
        .await;
    let found = page.eval("window.roundFound").await;
    eprintln!("a round worked out ahead by the page's scripts: {found}");
    assert_eq!(found["failed"], json!([]), "{found}");
    let number = |name: &str| found[name].as_f64().unwrap();
    let length = number("length");
    // The knob: the model's own run from where it is heard, for a
    // whole round.
    assert_eq!(number("differ"), 0.0, "{found}");
    assert!(number("same") >= length, "{found}");
    // And heard after less than half of what the round takes to make,
    // about as late as was said. How late that is follows from what the
    // worker measured its blocks to take on this computer, which is
    // not the test's clock: where its blocks strayed so far that it
    // said the knob would take that long itself, it is only held to be
    // the model's own run. The delay itself is held with a clock of
    // samples in the engine's own tests (`crates/live/tests`).
    //
    // The sound's clock here follows the blocks as they are made, and
    // runs on by itself only so that a worker that waits for the
    // worklet is answered. A worker told of a knob waits for nothing,
    // so from the turn until it has made the side anew nothing is
    // heard by itself (`free` counts what was): on a computer that
    // left the worker waiting for its turn, the clock ran on while
    // nothing was made, past the place the worker then asked the
    // worklet to go over at, and the knob was heard a whole round
    // later. (Seen on the shared runners: 18229 samples after the
    // turn, 3200 of them so, where 5760 were said and a round is
    // 12007.) That was this test's clock and not the knob's delay.
    assert_eq!(number("free"), 0.0, "{found}");
    let after = number("after");
    if number("said") < 0.5 * 1.3 * length {
        // Sound before the round was whole, which takes 1.3 times its
        // length to make.
        assert!(number("first") < length, "{found}");
        assert!(after < 0.5 * 1.3 * length, "{found}");
        assert!((after - number("said")).abs() < 0.25 * length, "{found}");
    } else {
        eprintln!("the worker's blocks strayed too far for the delay to be held: {found}");
    }
    assert!(number("largest") > 0.001, "{found}");
    // And then it is the knobs as they are, and said to be.
    assert_eq!(found["togo"], json!(null), "{found}");
    server.shutdown().await.unwrap();
}

/// A model that is slow while it settles is not played round for ever.
/// By the page's own two scripts, the worker that makes the sound and
/// the worklet that plays it, with a model whose blocks take what the
/// test says (`PACED`):
///
/// One whose blocks take one and a half times what they last for their
/// first second, as the one before any sound did, and half of it from
/// then on, ends in time whichever way it began: it is taken to be
/// slower than the sound at once, by the block before any sound, and
/// its signal's round is worked out and played.
///
/// Then nothing is made any more, and nothing would say what a block
/// takes now: blocks nobody hears are timed, and when three seconds of
/// them have left time spare it is played in time again, and says so.
/// One that is slow for four seconds likewise.
///
/// What a block takes follows the signal, and one that is slower for a
/// second in every three is not played in time: it says why, with the
/// least and the most a second of its blocks took, and when its blocks
/// are timed again.
///
/// And one whose first blocks after such a wait take four times as
/// long, as a thread that did nothing for eight seconds and a new copy
/// of the model do, is played in time again all the same: the first
/// second after a wait is made and not counted.
#[tokio::test]
async fn the_analysis_pane_plays_a_model_in_time_again_that_was_slow_while_it_settled() {
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 800).await;
    page.wait_for("window.daudioAnalysis !== undefined").await;
    let made = daudio_server::live::compile_stepping(
        &common::made::pedal(1),
        daudio_core::models::Library::generic(),
        48_000.0,
        Some(2),
    )
    .unwrap();
    let model: String = made
        .model
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    page.eval(&format!(
        "{}.then((found) => {{ window.inTimeFound = found; }}, \
         (error) => {{ window.inTimeFound = {{ failed: [String(error?.stack ?? error)] }}; }}); true",
        IN_TIME_AGAIN
            .replace("PACED", PACED)
            .replace("MODEL", &model)
    ))
    .await;
    page.wait_for_within("window.inTimeFound !== undefined", STEPPED_WITHIN)
        .await;
    let found = page.eval("window.inTimeFound").await;
    eprintln!("a model that was slow while it settled: {found}");
    assert_eq!(found["failed"], json!([]), "{found}");

    // Slow for a second: whichever way it began, in time at the end,
    // with no round said and little waiting.
    let settled = &found["settled"];
    assert_eq!(settled["state"], "playing", "{found}");
    assert_eq!(settled["round"], json!(null), "{found}");
    let ahead = settled["ahead"].as_f64().unwrap();
    assert!(ahead > 0.0 && ahead < 0.5, "{found}");
    assert_eq!(settled["gaps"], 0, "{found}");

    // Slow for four: a round, said to be one while it was played, and
    // then the line anew and in time, with no round said.
    let longer = &found["longer"];
    assert_eq!(longer["rounds"], 1, "{found}");
    assert_eq!(longer["saidRound"], true, "{found}");
    assert_eq!(longer["anewAfter"], true, "{found}");
    assert_eq!(longer["state"], "playing", "{found}");
    assert_eq!(longer["round"], json!(null), "{found}");
    assert!(longer["ahead"].as_f64().unwrap() > 0.0, "{found}");

    // Slow for a second in every three: no three seconds in a row
    // leave time spare, so it stays on its round, and it says what its
    // seconds took, the least and the most, and for how long no block
    // is timed. What a block took is still said then, and is the last
    // that were timed.
    let swings = &found["swings"];
    assert_eq!(swings["rounds"], 1, "{found}");
    assert_eq!(swings["anewAfter"], false, "{found}");
    let said = |key: &str| swings["round"][key].as_f64().unwrap_or(f64::NAN);
    assert!((said("least") - 0.9).abs() < 0.01, "{found}");
    assert!((said("most") - 1.3).abs() < 0.01, "{found}");
    assert!(said("again") > 0.0 && said("again") <= 8.0, "{found}");
    assert!(swings["mean"].as_f64().unwrap() > 0.0, "{found}");
    assert!(swings["worst"].as_f64().unwrap() > 0.0, "{found}");

    // Sent to wait once, and its blocks slow at first when it is tried
    // again: that first second is not counted, and after three that
    // are it is played in time. Counted, each try would end in its own
    // first second.
    let cold = &found["cold"];
    assert_eq!(cold["rested"], true, "{found}");
    assert_eq!(cold["rounds"], 1, "{found}");
    assert_eq!(cold["anewAfter"], true, "{found}");
    assert_eq!(cold["state"], "playing", "{found}");
    assert_eq!(cold["round"], json!(null), "{found}");
    server.shutdown().await.unwrap();
}

/// Plays a compiled circuit with the page's worker and worklet, as a
/// model whose blocks take one and a half times what they last for so
/// many blocks and half of it after, and says what the worker did and
/// said: once slow for a second, once for four.
const IN_TIME_AGAIN: &str = r"(async () => {
  const RATE = 48000, BLOCK = 128, LENGTH = 12007, SCALE = 50;
  const LASTS = BLOCK / RATE * 1000, SECOND = Math.ceil(RATE / BLOCK);
  const wasm = new Uint8Array(await (await fetch('/pkg/daudio_live.wasm')).arrayBuffer());
  const model = Uint8Array.from('MODEL'.match(/../g), (pair) => parseInt(pair, 16));
  const input = Float32Array.from({ length: LENGTH }, (_, n) => {
    const turn = 2 * Math.PI * n / LENGTH;
    return 0.4 * Math.sin(3 * turn) * Math.sin(37 * turn) + 0.1 * Math.sin(151 * turn);
  });
  const controls = (() => {
    const plain = new WebAssembly.Instance(new WebAssembly.Module(wasm), {}).exports;
    plain.live_init();
    new Uint8Array(plain.memory.buffer, plain.live_model(model.length), model.length).set(model);
    if (plain.live_load() !== 0) throw new Error('the compiled circuit was not taken');
    return plain.live_controls();
  })();
  const positions = Array.from({ length: controls }, () => 0.5);

  // The worklet's script, with what a worklet's scope has.
  const failed = [];
  let Live = null;
  globalThis.sampleRate = RATE;
  globalThis.AudioWorkletProcessor = class {
    constructor() {
      this.port = { onmessage: null, postMessage: (message) => { if (message.failed) failed.push(message.failed); } };
    }
  };
  globalThis.registerProcessor = (name, made) => { Live = made; };
  await import('/lib/live-worklet.js');
  PACED

  // One playing: slow for so many blocks, until `over` says it is
  // over. The sound's clock is the test's: a block is heard for each
  // that is made, once the worklet has it; and where none came, one
  // more of a round, or of a line that holds as much as is to wait in
  // it, since the worker then makes no more until some is heard. So
  // the line never runs dry by this computer's doing.
  const plays = async (slow, over, takes = `(n) => (n < ${slow} ? 1.5 : 0.5) * ${LASTS}`) => {
    const worklet = new Live();
    const tell = (message) => worklet.port.onmessage({ data: message });
    const maker = paced(takes, 0);
    const seen = { rounds: 0, anews: 0, anewAfter: false, saidRound: false, rested: false, lines: 0, deepest: 0, stats: null };
    maker.onmessage = (event) => {
      if (event.data.failed) failed.push(event.data.failed);
      else {
        seen.stats = event.data;
        if (event.data.round) seen.saidRound = true;
        if (event.data.round?.again > 0) seen.rested = true;
        seen.deepest = Math.max(seen.deepest, event.data.ahead ?? 0);
      }
    };
    maker.onerror = (event) => failed.push(event.message ?? 'the worker stopped');
    const between = new MessageChannel();
    const waiting = [];
    between.port2.onmessage = (event) => waiting.push(event.data);
    let read = 0;
    const fed = { onmessage: null, postMessage: (message) => { if (message.read !== undefined) read = message.read; between.port2.postMessage(message); } };
    tell({ module: wasm.slice().buffer });
    tell({ model, positions });
    tell({ input, scale: SCALE, into: 1 });
    tell({ fed });
    tell({ playing: true });
    const took = 1.5 * LASTS * 1000;
    maker.postMessage({ module: wasm.slice().buffer, rate: RATE });
    maker.postMessage({ model, positions });
    maker.postMessage({ input, before: took, least: took });
    maker.postMessage({ port: between.port1 }, [between.port1]);
    maker.postMessage({ playing: true });
    const outputs = [[new Float32Array(BLOCK)]];
    // Whether a round is played; and of a line, how many samples the
    // worklet was given and how many are to wait in it.
    let round = false, sent = 0, depth = 0;
    const began = performance.now();
    while (!over(seen)) {
      if (failed.length > 0) break;
      if (performance.now() - began > 90000) {
        failed.push(`slow for ${slow} blocks: not over after a minute and a half: ${JSON.stringify({ ...seen, stats: seen.stats && { state: seen.stats.state, round: seen.stats.round, ahead: seen.stats.ahead, mean: seen.stats.mean } })}`);
        break;
      }
      await new Promise((done) => setTimeout(done, 0));
      let fresh = 0;
      for (const message of waiting.splice(0)) {
        if (message.round) {
          seen.rounds += 1;
          round = true;
        }
        if (message.anew !== undefined) {
          seen.anews += 1;
          if (seen.rounds > 0) seen.anewAfter = true;
          round = false;
          sent = 0;
          read = 0;
        }
        if (message.depth !== undefined) depth = message.depth;
        if (message.line) {
          seen.lines += 1;
          sent += BLOCK;
        }
        fed.onmessage({ data: message });
        if (message.line || message.samples) {
          fresh += 1;
          worklet.process([[]], outputs);
        }
      }
      if (fresh === 0 && (round || sent - read >= Math.max(depth, 3 * BLOCK))) worklet.process([[]], outputs);
    }
    maker.terminate();
    const stats = seen.stats ?? {};
    return { rounds: seen.rounds, anewAfter: seen.anewAfter, saidRound: seen.saidRound, rested: seen.rested, lines: seen.lines, deepest: seen.deepest,
             state: stats.state, round: stats.round ?? null, ahead: stats.ahead ?? null, gaps: stats.gaps ?? null, mean: stats.mean ?? null,
             worst: stats.worst ?? null };
  };
  // Five seconds of its blocks, and what it says after them.
  const settled = await plays(SECOND, (seen) => seen.lines >= 5 * SECOND && seen.stats?.state === 'playing' && seen.stats.ahead < 0.5);
  // Until it has been played round and is on the line anew, and says
  // that it plays with no round.
  const longer = failed.length > 0 ? null : await plays(4 * SECOND, (seen) => seen.anewAfter && seen.stats?.state === 'playing' && !seen.stats.round && seen.stats.ahead !== null);
  // One whose blocks follow the signal: two seconds of them in every
  // three take 0.9 of what they last and the third 1.3. Until it
  // says that its blocks are not timed for a while.
  const swings = failed.length > 0 ? null : await plays(0, (seen) => seen.stats?.round?.again > 0,
    `(n) => (n % ${3 * SECOND} < ${2 * SECOND} ? 0.9 : 1.3) * ${LASTS}`);
  // One that is slow for its first second, so that the first second
  // timed while its round plays sends it to wait, and whose blocks
  // take four times as long for 150 blocks whenever none was made for
  // two seconds, as a thread that did nothing and a new copy do; 0.9
  // of what they last otherwise. Until it is on the line anew.
  const cold = failed.length > 0 ? null : await plays(0, (seen) => seen.anewAfter && seen.stats?.state === 'playing' && !seen.stats.round && seen.stats.ahead !== null,
    `(() => { let last = 0, left = 0; return (n) => { const now = real(); if (last > 0 && now - last > 2000) left = 150; last = now;
      if (left > 0) { left -= 1; return 4 * ${LASTS}; } return (n < ${SECOND} ? 1.5 : 0.9) * ${LASTS}; }; })()`);
  return { failed, settled, longer, swings, cold };
})()";

/// For a page test's script: `paced(takes, measured)` starts the page's
/// own worker (`web/lib/live-maker.js`) with a model whose blocks take
/// what the test says, whatever this computer takes to make them:
/// `takes` is the source of a function from how many blocks were made
/// to the milliseconds the next takes, and the worker's clock is moved
/// on by that around each block of the engine's, heard or not. With
/// `measured` over nothing, so many blocks of the first's time were
/// measured before any is made. Nothing of the worker's script or of
/// the engine is changed: the worker is given a clock and an engine
/// that are wrapped.
const PACED: &str = r"const paced = (takes, measured) => new Worker(URL.createObjectURL(new Blob([`
  const Made = WebAssembly.Instance;
  const real = performance.now.bind(performance);
  const takes = ${takes};
  let ahead = 0, blocks = 0;
  performance.now = () => real() + ahead;
  WebAssembly.Instance = function (module, imports) {
    const exports = { ...new Made(module, imports).exports };
    for (const name of ['live_process', 'trial_process']) {
      const run = exports[name];
      exports[name] = (frames) => {
        const from = real();
        const done = run(frames);
        ahead += takes(blocks) - (real() - from);
        blocks += 1;
        return done;
      };
    }
    const anew = exports.pace_new;
    exports.pace_new = (lasts, least) => {
      anew(lasts, least);
      for (let n = 0; n < ${measured}; n += 1) exports.pace_took(takes(0) / 1000);
    };
    return { exports };
  };
  importScripts('${location.origin}/lib/live-maker.js');
`], { type: 'text/javascript' })));";

/// Plays a compiled circuit's round with the page's worker and worklet
/// as a model 1.3 times slower than the sound, and measured to be for
/// three seconds before (`PACED`), turns its last knob, and
/// counts the samples from where that is heard that are not what the
/// model gives played without a break.
const ROUND_SAMPLES: &str = r"(async () => {
  const RATE = 48000, BLOCK = 128, LENGTH = 12007, SCALE = 50, SHARE = 1.3, NONE = 2;
  const wasm = new Uint8Array(await (await fetch('/pkg/daudio_live.wasm')).arrayBuffer());
  const model = Uint8Array.from('MODEL'.match(/../g), (pair) => parseInt(pair, 16));
  const input = Float32Array.from({ length: LENGTH }, (_, n) => {
    const turn = 2 * Math.PI * n / LENGTH;
    return 0.4 * Math.sin(3 * turn) * Math.sin(37 * turn) + 0.1 * Math.sin(151 * turn);
  });
  // An engine of the test's own, for the model played without a break.
  const plain = (await WebAssembly.instantiate(wasm, {})).instance.exports;
  plain.live_init();
  new Uint8Array(plain.memory.buffer, plain.live_model(model.length), model.length).set(model);
  if (plain.live_load() !== 0) throw new Error('the compiled circuit was not taken');
  const positions = Array.from({ length: plain.live_controls() }, () => 0.5);
  positions.forEach((position, control) => plain.live_set_param(control, position));
  plain.live_settle();
  const through = (at) => {
    const into = new Float64Array(plain.memory.buffer, plain.live_input(), BLOCK);
    for (let i = 0; i < BLOCK; i += 1) into[i] = input[(at + i) % LENGTH];
    plain.live_process(BLOCK);
    return Float64Array.from(new Float64Array(plain.memory.buffer, plain.live_output(), BLOCK));
  };

  // The worklet's script, with what a worklet's scope has.
  const failed = [];
  let Live = null;
  globalThis.sampleRate = RATE;
  globalThis.AudioWorkletProcessor = class {
    constructor() {
      this.port = { onmessage: null, postMessage: (message) => { if (message.failed) failed.push(message.failed); } };
    }
  };
  globalThis.registerProcessor = (name, made) => { Live = made; };
  await import('/lib/live-worklet.js');
  const worklet = new Live();
  const tell = (message) => worklet.port.onmessage({ data: message });

  // The worker, and the way between the two, which goes through here.
  PACED
  const maker = paced(`() => ${SHARE * BLOCK / RATE * 1000}`, 3 * Math.ceil(RATE / BLOCK));
  // What the worker says of itself, four times a second by its own
  // clock, and how many times it has.
  let stats = null, spoke = 0;
  maker.onmessage = (event) => {
    if (event.data.failed) failed.push(event.data.failed);
    else {
      stats = event.data;
      spoke += 1;
    }
  };
  maker.onerror = (event) => failed.push(event.message ?? 'the worker stopped');
  const between = new MessageChannel();
  const waiting = [];
  between.port2.onmessage = (event) => waiting.push(event.data);
  let said = null;
  // What the worklet said last of where it is: it says other things too.
  const fed = { onmessage: null, postMessage: (message) => { if (message.on !== undefined) said = message; between.port2.postMessage(message); } };
  tell({ module: wasm.slice().buffer });
  tell({ model, positions });
  tell({ input, scale: SCALE, into: 1 });
  tell({ fed });
  tell({ playing: true });
  const took = SHARE * BLOCK / RATE * 1e6;
  maker.postMessage({ module: wasm.slice().buffer, rate: RATE });
  maker.postMessage({ model, positions });
  maker.postMessage({ input, before: took, least: took });
  maker.postMessage({ port: between.port1 }, [between.port1]);
  maker.postMessage({ playing: true });

  // What was made, in the order it was made: where in the round, and
  // for a round's block its side. And which block made what is at each
  // place of each side, as the worklet has it.
  const order = [];
  const who = [new Int32Array(LENGTH).fill(-1), new Int32Array(LENGTH).fill(-1)];
  let line = 0;
  let asked = null;
  // The side that is being made, and how many blocks of it since it
  // was begun; and whether the worker said that nothing more is made.
  let making = null;
  let still = false;
  const give = (message) => {
    if (message.line) {
      order.push({ side: NONE, at: line });
      line = (line + message.line.length) % LENGTH;
    }
    if (message.copy) {
      who[message.copy[1]].set(who[message.copy[0]]);
      making = { side: message.copy[1], blocks: 0 };
    }
    if (message.samples) {
      making ??= { side: message.side, blocks: 0 };
      making.blocks += 1;
      still = message.end < 0;
      order.push({ side: message.side, at: message.at });
      line = (message.at + message.samples.length) % LENGTH;
      for (let i = 0; i < message.samples.length; i += 1) who[message.side][(message.at + i) % LENGTH] = order.length - 1;
    }
    if (message.ask && message.ask.side >= 0) asked = message.ask;
    fed.onmessage({ data: message });
  };
  // What was heard: each sample's side, place, block and value; where
  // it went over; and how many blocks were asked for before the first.
  const played = [];
  const overs = [];
  let on = NONE, at = 0, blocks = 0, first = null;
  // The first block made after the knob was turned, and the first
  // sample heard of what was made from then on.
  let unturned = Infinity, knobHeard = null;
  // How many blocks were heard with none made for them (`run`), and
  // how many of those by the time the knob was first heard.
  let idle = 0, idleHeard = 0;
  const outputs = [[new Float32Array(BLOCK)]];
  const play = () => {
    said = null;
    worklet.process([[]], outputs);
    blocks += 1;
    const now = said ?? { on: NONE, at: 0 };
    if (now.on !== NONE) {
      if (on === NONE) first ??= blocks * BLOCK;
      const from = on === NONE ? (now.at + LENGTH - BLOCK % LENGTH) % LENGTH : at;
      const over = on !== NONE && now.on !== on ? (asked.from + LENGTH - from) % LENGTH : -1;
      for (let i = 0; i < BLOCK; i += 1) {
        const side = on === NONE || (over >= 0 && i >= over) ? now.on : on;
        const place = (from + i) % LENGTH;
        if (i === over) overs.push(played.length);
        if (knobHeard === null && who[side][place] >= unturned) [knobHeard, idleHeard] = [played.length, idle];
        played.push({ side, at: place, block: who[side][place], value: outputs[0][0][i] });
      }
    }
    on = now.on;
    at = now.at;
  };
  // The sound's clock: SHARE blocks are heard while each is made, and
  // then the block is there, one block after another however many the
  // worker made at a stretch; and where the worker has no more to make
  // (`done`), one is heard each time round, since it is told nothing
  // new unless the worklet plays. It
  // has no more to make when it said so, and when a side is as full as
  // it can be made without running over where it began: that side is
  // left as it is until it is heard, and then made only behind what
  // is heard. Where it does go on making, the next block is here
  // before this has been asked three times. A worker that was told of
  // a knob has something to make, whatever it made before: nothing
  // is heard by itself from the turn until it has made a side anew
  // (`making` is null from the turn until its first block of it).
  const rests = () => still || (making !== null && making.blocks >= Math.floor(LENGTH / BLOCK));
  const pause = () => new Promise((done) => setTimeout(done, 0));
  let owed = 0, quiet = 0;
  const run = async (what, done, until) => {
    const began = performance.now();
    while (!until()) {
      if (failed.length > 0) return;
      if (performance.now() - began > 60000) {
        failed.push(`${what}: not after a minute, with ${order.length} blocks made and ${played.length} samples heard`);
        return;
      }
      await pause();
      let fresh = 0;
      for (const message of waiting.splice(0)) {
        if (message.samples || message.line) {
          fresh += 1;
          owed += SHARE;
          while (owed >= 1) {
            play();
            owed -= 1;
          }
        }
        give(message);
      }
      quiet = fresh > 0 ? 0 : quiet + 1;
      if (fresh === 0 && done() && quiet >= 3) {
        idle += 1;
        play();
      }
    }
  };
  const whole = Math.ceil((2 * LENGTH) / BLOCK);
  await run('the round worked out', rests, () => order.length >= whole && stats?.round && stats.round.togo === null && stats.round.sounding);
  // Turned where what is heard is too near behind where the round's
  // making ended for the knob to be turned there, by the pace the test
  // sets: the model is put back for it. A worker whose blocks strayed
  // far on this computer may still turn it where the model is; either
  // way what is heard of it is held to be the model's own run.
  const lead = () => (line + LENGTH - at) % LENGTH;
  await run('near the end of what was made', () => true, () => lead() > 300 && lead() < 1000);
  const last = stats;
  await run('said again', () => true, () => stats !== last);
  const told = stats?.round ? stats.round.takes * RATE : null;
  const turned = played.length;
  const idleTurned = idle;
  const knob = positions.length - 1;
  positions[knob] = 0.15;
  still = false;
  making = null;
  unturned = order.length;
  maker.postMessage({ set: [[knob, 0.15]] });
  await run('the knob heard', rests, () => knobHeard !== null && played.length >= knobHeard + LENGTH + 2 * BLOCK);
  // What the worker says after that, not what it said last before: the
  // sound's clock here is many times faster than the worker's own.
  const spoken = spoke;
  await run('the knobs said to be as they are', rests, () => spoke > spoken && stats?.round && stats.round.togo === null);
  const togo = stats?.round ? stats.round.togo : 'no round';
  maker.terminate();
  if (failed.length > 0) return { failed };

  // The model played without a break: the blocks that were made up to
  // the one before where the knob is first heard, the knob turned, and
  // on.
  const over = knobHeard;
  const [before, began] = [played[over - 1], played[over]];
  if (began.block < 0 || before.block < 0 || order[began.block].at !== began.at || (order[before.block].at + BLOCK) % LENGTH !== began.at) {
    return { failed: [`the knob is first heard at ${began.at}, from block ${before.block} to block ${began.block}, and neither ends or begins there`] };
  }
  for (let block = 0; block <= before.block; block += 1) through(order[block].at);
  positions.forEach((position, control) => plain.live_set_param(control, position));
  let same = 0, differ = 0, largest = 0, block = began.block, index = over;
  run: for (;;) {
    const out = through(order[block].at);
    for (let i = 0; i < BLOCK; i += 1) {
      const heard = played[index];
      if (!heard || heard.block !== block || heard.side !== began.side) break run;
      if (!Object.is(heard.value, Math.fround(Math.fround(out[i]) * (1 / SCALE)))) differ += 1;
      largest = Math.max(largest, Math.abs(heard.value));
      same += 1;
      index += 1;
    }
    block += 1;
    if (block >= order.length || order[block].side !== began.side || order[block].at !== (order[block - 1].at + BLOCK) % LENGTH) break;
  }
  return { failed, length: LENGTH, first, after: over - turned, said: told, same, differ, largest, togo, made: order.length, overs: overs.length,
           free: (idleHeard - idleTurned) * BLOCK };
})()";

/// What the pane's own line says of a round, and of a play that
/// stopped without this pane stopping it.
///
/// The pane plays a made circuit with its own worker, whose blocks the
/// test says take a fifth longer than they last (`PACED`, in place of
/// the worker the page would start): every second of them is slower
/// than the sound, the signal's round is worked out ahead, and the
/// line the backend gives the pane says so with the least and the most
/// a second took.
///
/// Then live play is asked for another project, from outside: this
/// pane's play ends, and its lamp says that it stopped, not from this
/// pane, and what ended it. Played again and stopped from outside, it
/// says that a stop was asked somewhere else. Stopped from the pane,
/// it says `stopped` and no more.
#[tokio::test]
async fn the_analysis_pane_s_line_says_what_a_round_s_seconds_took_and_why_a_play_stopped() {
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    for name in ["made", "other"] {
        let project = store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
        fs::write(
            store.directory(&project).join("circuit.json"),
            common::made::pedal(2).to_json(),
        )
        .unwrap();
    }
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "made" }))
        .await
        .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 1100).await;
    page.wait_for(
        "window.daudioAnalysis?.source !== undefined && Boolean(window.daudioAnalysis?.live)",
    )
    .await;
    page.wait_for_within(
        "!document.querySelector('[data-play-live]').disabled",
        STEPPED_WITHIN,
    )
    .await;
    // The page's worker, with the test's clock around its blocks: each
    // takes a fifth longer than its 128 samples last at the pane's
    // 48 kHz, and was measured to before any sound.
    page.eval(&format!(
        "(() => {{ {PACED}
           const Real = window.Worker;
           window.Worker = function (url, options) {{
             return String(url).startsWith('blob:') ? new Real(url, options) : paced('() => 3.2', 0);
           }};
           return true; }})()"
    ))
    .await;
    let state = "window.daudioAnalysis.live.state()";
    let stats = "window.daudioAnalysis.live.stats()";
    let word = "window.daudioAnalysis.live.word()";

    page.click("[data-play-live]").await;
    page.wait_for_within(&format!("{stats}?.made === true"), STEPPED_WITHIN)
        .await;
    let figures = "/slower than the sound \\(a second of its blocks takes (from 1\\d\\d % to )?1\\d\\d % of what it lasts\\), so the signal's [0-9.]+ s are worked out ahead/";
    page.wait_for_within(
        &format!("{figures}.test({state}.told ?? '')"),
        WORKED_OUT_WITHIN,
    )
    .await;
    eprintln!(
        "a round whose every second is slower, in the pane's line: {}",
        page.eval(&format!("{state}.told")).await
    );

    // Another project's live play is asked for, from outside.
    client::post(
        &info,
        "/api/live",
        &json!({ "project": "other", "op": "start",
                 "signal": { "kind": "generator", "wave": "sine", "frequency": "1kHz" } }),
    )
    .await
    .unwrap();
    page.wait_for(&format!(
        "{word} === 'stopped, and not from this pane: live play was started for another project \
         (other) on this backend, which plays one thing live at a time'"
    ))
    .await;
    assert_eq!(
        page.eval("window.daudioAnalysis.live.lampKind()").await,
        "warn"
    );

    // Played again, and stopped from outside.
    page.click("[data-play-live]").await;
    page.wait_for_within(
        &format!("{state}.live?.playing === true && {stats}?.made === true"),
        STEPPED_WITHIN,
    )
    .await;
    client::post(
        &info,
        "/api/live",
        &json!({ "project": "made", "op": "stop" }),
    )
    .await
    .unwrap();
    page.wait_for(&format!(
        "{word} === 'stopped, and not from this pane: a stop was asked somewhere else: in another \
         pane, by the command daudio live stop, or by an agent'"
    ))
    .await;

    // Played again, and stopped here.
    page.click("[data-play-live]").await;
    page.wait_for_within(&format!("{state}.live?.playing === true"), STEPPED_WITHIN)
        .await;
    page.eval("window.daudioAnalysis.live.stop(); true").await;
    page.wait_for(&format!("{word} === 'stopped'")).await;

    // Played again, and stopped here while the pane is told once more
    // that it plays: the pane asks what plays whenever the backend
    // says something changed, and such an answer was on its way when
    // the stop was pressed soon after a play. The test holds the stop
    // back on its way to the backend and lets the other asking through,
    // so that the order is this one every time. It is this pane's own
    // stop all the same.
    page.eval(HELD_BACK).await;
    page.click("[data-play-live]").await;
    page.wait_for_within(&format!("{state}.live?.playing === true"), STEPPED_WITHIN)
        .await;
    page.eval("window.hold.stops = true; window.daudioAnalysis.live.stop(); true")
        .await;
    page.wait_for("window.hold.waiting.length === 1").await;
    page.eval("window.daudioAnalysis.live.refresh().then(() => true)")
        .await;
    assert_eq!(page.eval(&format!("{state}.live.playing")).await, true);
    page.eval("window.hold.stops = false; window.hold.release(); true")
        .await;
    page.wait_for(&format!("{state}.live?.playing === false"))
        .await;
    assert_eq!(page.eval(word).await, "stopped");

    // And the other way about: what plays was asked before the stop,
    // and the answer, that it plays, comes after the stop's own. It is
    // older than what the pane knows, and the pane does not take it
    // for the play having begun again.
    page.click("[data-play-live]").await;
    page.wait_for_within(&format!("{state}.live?.playing === true"), STEPPED_WITHIN)
        .await;
    page.eval(
        "window.hold.answers = 1; \
         window.late = window.daudioAnalysis.live.refresh().then(() => true); true",
    )
    .await;
    page.wait_for("window.hold.waiting.length === 1").await;
    page.eval("window.daudioAnalysis.live.stop().then(() => true)")
        .await;
    page.wait_for(&format!("{word} === 'stopped'")).await;
    page.eval("window.hold.release(); window.late").await;
    assert_eq!(page.eval(&format!("{state}.live.playing")).await, false);
    assert_eq!(page.eval(word).await, "stopped");
    server.shutdown().await.unwrap();
}

/// For a page test's script: what the pane asks of `/api/live` is held
/// back by the test. With `hold.stops`, a stop waits before it is sent;
/// `hold.answers` is how many of the next askings of what plays have
/// their answer wait before the pane is given it: the pane asks by
/// itself too, and those are not held. `hold.release()` lets go of all
/// that wait. Nothing of the pane's scripts is changed.
const HELD_BACK: &str = r"(() => {
  const real = window.fetch.bind(window);
  const hold = window.hold = {
    stops: false,
    answers: 0,
    waiting: [],
    release: () => { for (const go of hold.waiting.splice(0)) go(); },
  };
  const wait = () => new Promise((go) => hold.waiting.push(go));
  window.fetch = async (path, init) => {
    const live = /^\/api\/live(\?|$)/.test(String(path));
    if (live && hold.stops && init?.method === 'POST' && JSON.parse(init.body).op === 'stop') await wait();
    const held = live && hold.answers > 0 && init?.method === 'GET';
    if (held) hold.answers -= 1;
    const answer = await real(path, init);
    if (held) await wait();
    return answer;
  };
  return true;
})()";

/// Whether the live engine's module is built, from the crates as they
/// are now.
fn live_built() -> bool {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let built = root.join("web/pkg/daudio_live.wasm");
    let paired = root.join("web/pkg/daudio_live_paired.wasm");
    if !built.exists() || !paired.exists() {
        assert!(
            std::env::var("DAUDIO_PAGE_TESTS").as_deref() != Ok("required"),
            "DAUDIO_PAGE_TESTS=required, and web/pkg has no live engine: run tools/build-web.sh"
        );
        eprintln!("skipped: web/pkg has no live engine; run tools/build-web.sh");
        return false;
    }
    let changed = |path: &std::path::Path| fs::metadata(path).unwrap().modified().unwrap();
    let newest = ["crates/live/src", "crates/live-wasm/src"]
        .into_iter()
        .flat_map(|directory| fs::read_dir(root.join(directory)).unwrap())
        .map(|entry| changed(&entry.unwrap().path()))
        .max()
        .unwrap();
    assert!(
        changed(&built) >= newest && changed(&paired) >= newest,
        "web/pkg's live engine is older than its crate: run tools/build-web.sh"
    );
    true
}

/// A circuit that clips is played live in the pane: the booster, whose
/// transistor bends the sine, so that harmonics are in what goes out.
/// The pane says how often the model steps and why, what the solver of
/// the devices' equations takes, and lets the stepping be chosen; and
/// it holds the model's sine to ngspice's.
#[tokio::test]
async fn the_analysis_pane_plays_a_circuit_that_clips_live_and_its_stepping_is_chosen() {
    if !ngspice() || !dsp_for_pages() || !live_built() {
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
    let text = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/circuits/booster.json"
    ))
    .unwrap();
    fs::write(store.directory(&made).join("circuit.json"), &text).unwrap();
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
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 1100).await;
    page.wait_for(
        "window.daudioAnalysis?.source !== undefined && window.daudioAnalysis?.generator !== undefined \
         && Boolean(window.daudioAnalysis?.live) && Boolean(window.daudioAnalysis?.controls)",
    )
    .await;
    page.wait_for("!document.querySelector('[data-play-live]').disabled")
        .await;
    let state = "window.daudioAnalysis.live.state()";
    let over = "document.querySelector('[data-live-over]')";
    // Until something plays there is no stepping to choose, and the
    // control says so.
    assert_eq!(page.eval(&format!("{over}.disabled")).await, true);
    assert_eq!(
        page.eval(&format!("{over}.title")).await,
        "Nothing is played live: how often the model steps is chosen while it plays."
    );

    page.click("[data-play-live]").await;
    page.wait_for(&format!("{state}.state === 'playing'")).await;
    // It steps as often as is advised for it, and the advice is shown
    // in the backend's words.
    assert_eq!(page.eval(&format!("{state}.made.over")).await, 8);
    assert_eq!(page.eval(&format!("{state}.made.advised")).await, 8);
    let advice = page
        .eval("document.querySelector('[data-live-advice]').textContent")
        .await;
    assert!(
        advice
            .as_str()
            .unwrap()
            .starts_with("8 times a sample is advised: it has parts that bend a signal"),
        "{advice}"
    );
    assert_eq!(page.eval(&format!("{over}.disabled")).await, false);
    assert_eq!(page.eval(&format!("{over}.value")).await, "");
    // The transistor is listed with its model's figures and the part
    // the model is of.
    let taken = page
        .eval("[...document.querySelectorAll('[data-live-taken] li')].map((row) => row.textContent).find((row) => row.startsWith('Q1, '))")
        .await;
    let taken = taken.as_str().unwrap();
    assert!(
        taken.contains("BF 861.472184")
            && taken.contains("ISE 26.1 fA")
            && taken.contains("the model QN_SMALL_OF_Q1")
            && taken.contains("2N5088"),
        "{taken}"
    );

    // The sine comes out bent: its second harmonic is within 30 dB of
    // its fundamental, as ngspice has it for this circuit (8 dB at a
    // tenth of a volt), where a circuit that bent nothing would have
    // none.
    let level = |hertz: u32| format!("window.daudioAnalysis.live.levelAt({hertz})");
    page.wait_for(&format!(
        "{} !== null && {} > {} - 30",
        level(1000),
        level(2000),
        level(1000)
    ))
    .await;

    // What the solver takes is said, by the pane and by the backend.
    page.wait_for(&format!(
        "{state}.told.includes('the model steps 8 times a sample') \
         && {state}.told.includes(\"the devices' equations take\") \
         && {state}.told.includes('none of them without an answer')"
    ))
    .await;
    let asked = client::get(&info, "/api/live?project=booster")
        .await
        .unwrap();
    assert_eq!(asked["live"]["heard"]["over"], 8, "{asked}");
    assert!(
        asked["live"]["heard"]["solver"].as_f64().unwrap() >= 1.0,
        "{asked}"
    );
    eprintln!("live in the test browser, the booster: {}", asked["told"]);

    // The model's sine is held to ngspice's: three levels, and the
    // other ends of the knob and the switch.
    page.wait_for_within(&format!("Array.isArray({state}.held?.bent)"), HELD_WITHIN)
        .await;
    let held = page.eval(&format!("{state}.held")).await;
    assert_eq!(held["over"], 8, "{held}");
    assert_eq!(held["bent"].as_array().map(Vec::len), Some(6), "{held}");
    assert_eq!(held["meets"], true, "{held}");
    assert!(
        held["said"]
            .as_str()
            .unwrap()
            .contains("It meets the limit of 0.5 dB, which is ours, everywhere."),
        "{held}"
    );
    assert_eq!(
        page.eval("document.querySelectorAll('[data-live-held] li[data-bent]').length")
            .await,
        6
    );
    assert_eq!(
        page.eval("document.querySelector('[data-live-held-says]').dataset.meets")
            .await,
        "true"
    );

    // It meets the limit, so nothing is said to be outside it beside
    // what plays; and sixteen steps are there to be chosen.
    assert_eq!(
        page.eval("document.querySelector('[data-live-outside]').textContent")
            .await,
        ""
    );
    assert_eq!(
        page.eval(&format!(
            "[...{over}.options].map((one) => one.value).join(' ')"
        ))
        .await,
        " 1 2 4 8 16"
    );

    // Where a check does find it outside, the line is the check's
    // brief one and its title the whole list. The booster is not such
    // a circuit and one that is takes minutes to check, so the answer
    // the pane has is given it again with the two said in it, as the
    // backend gives them.
    let said = page
        .eval(&format!(
            r#"(async () => {{
              const fetched = window.fetch;
              const answer = {{ ...{state}.held, outside: 'The whole list: 1 V (3.53 dB at best, stepping 16 times).', outside_short: 'In brief: 3.53 dB.' }};
              window.fetch = async (...asked) => {{
                const url = typeof asked[0] === 'string' ? asked[0] : (asked[0]?.url ?? String(asked[0]));
                if (!url.includes('/api/live/check')) return fetched(...asked);
                return new Response(JSON.stringify(answer), {{ headers: {{ 'Content-Type': 'application/json' }} }});
              }};
              const line = document.querySelector('[data-live-outside]');
              try {{
                document.querySelector('[data-live-check]').click();
                for (let tries = 0; tries < 200 && line.textContent === ''; tries += 1) {{
                  await new Promise((done) => setTimeout(done, 25));
                }}
                return {{ line: line.textContent, title: line.title, said: window.daudioAnalysis.live.outsideSaid() }};
              }} finally {{
                window.fetch = fetched;
              }}
            }})()"#
        ))
        .await;
    assert_eq!(
        said,
        json!({
            "line": "In brief: 3.53 dB.",
            "title": "The whole list: 1 V (3.53 dB at best, stepping 16 times).",
            "said": "In brief: 3.53 dB.",
        })
    );

    // Four times a sample, chosen as a person chooses it: the same
    // signal is asked for again, and the model that plays steps so.
    page.eval(&format!(
        "(() => {{ const one = {over}; one.value = '4'; \
         one.dispatchEvent(new Event('change', {{ bubbles: true }})); return true; }})()"
    ))
    .await;
    // The model that steps eight times goes on playing meanwhile, and
    // in a browser on a computer with two cores and other tests on
    // them it takes most of what a block lasts (68 % was said there,
    // with blocks late): the change is waited for as long as that
    // leaves it, and what is held is that it comes.
    page.wait_for_within(
        &format!(
            "{state}.live?.asked?.over === 4 && {state}.made?.over === 4 && {state}.state === 'playing' \
             && {state}.told.includes('the model steps 4 times a sample')"
        ),
        STEPPED_WITHIN,
    )
    .await;
    // What four steps take beside the eight above, once the meters
    // have had a few seconds of them.
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    eprintln!(
        "live in the test browser, the booster at four steps: {}",
        page.eval(&format!("{state}.told")).await
    );
    let advice = page
        .eval("document.querySelector('[data-live-advice]').textContent")
        .await;
    assert!(
        advice
            .as_str()
            .unwrap()
            .starts_with("It steps 4 times a sample as asked. 8 times a sample is advised"),
        "{advice}"
    );
    assert_eq!(page.eval(&format!("{over}.value")).await, "4");
    page.shot("live-clipping").await;
    // And as advised again.
    page.eval(&format!(
        "(() => {{ const one = {over}; one.value = ''; \
         one.dispatchEvent(new Event('change', {{ bubbles: true }})); return true; }})()"
    ))
    .await;
    page.wait_for_within(
        &format!(
            "{state}.live?.asked?.over === undefined && {state}.made?.over === 8 && {state}.state === 'playing'"
        ),
        STEPPED_WITHIN,
    )
    .await;

    // A number of steps no model takes is refused in words.
    let refused = client::post(
        &info,
        "/api/live",
        &json!({ "project": "booster", "op": "start", "over": 3,
                 "signal": { "kind": "generator", "wave": "sine", "frequency": "1kHz" } }),
    )
    .await
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("a model steps 1, 2, 4, 8 or 16 times a sample, not 3"),
        "{refused:?}"
    );
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{state}.state === 'stopped'")).await;
    assert_eq!(page.eval(&format!("{over}.disabled")).await, true);
}

/// The source bar's main key plays through the circuit's live model
/// wherever one can be made, and says that it is the live model and how
/// far that is from ngspice: that it has not been held to it, until the
/// check has run. ngspice's render is the key beside it. Of a circuit no
/// live model can be made of, the main key says so with the reason, and
/// plays the render. Both circuits are made for this.
#[tokio::test]
async fn the_analysis_pane_s_main_key_plays_live_or_says_why_it_plays_the_render() {
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    for (name, circuit) in [
        ("stage", common::made::small()),
        ("follower", common::made::follower()),
    ] {
        let made = store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
        fs::write(
            store.directory(&made).join("circuit.json"),
            circuit.to_json(),
        )
        .unwrap();
    }
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "stage" }))
        .await
        .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 1100).await;
    let ready = "window.daudioAnalysis?.source !== undefined && window.daudioAnalysis?.generator !== undefined \
         && Boolean(window.daudioAnalysis?.live) && Boolean(window.daudioAnalysis?.controls) \
         && !document.querySelector('[data-play-live]').disabled";
    page.wait_for_within(ready, STEPPED_WITHIN).await;
    // The main key is the first, and the render is named beside it.
    assert_eq!(
        page.eval(
            "[...document.querySelector('[data-play-live]').parentElement.querySelectorAll('button')].slice(0, 2).map((key) => \
             [key.textContent, key.classList.contains('main'), Object.keys(key.dataset)[0]].join())"
        )
        .await,
        json!([
            "Play through the circuit,true,playLive",
            "Render with ngspice,false,playThrough"
        ])
    );
    let state = "window.daudioAnalysis.live.state()";
    let readout = "document.querySelector('[data-source-readout]').textContent";
    let doing = "document.querySelector('[data-source-state]').dataset.doing";

    page.click("[data-play-live]").await;
    page.wait_for_within(&format!("{state}.state === 'playing'"), STEPPED_WITHIN)
        .await;
    // Nothing was rendered for it, and what plays is said to be the
    // live model, not held to ngspice until the check has run.
    let play = client::get(&info, "/api/play?project=stage").await.unwrap();
    assert_eq!(play["sounds"].as_array().map(Vec::len), Some(0), "{play}");
    page.wait_for(&format!(
        "{readout}.startsWith(\"the circuit's live model: it \")"
    ))
    .await;
    page.wait_for_within(
        &format!(
            "{readout}.includes('the live model is within ') && {readout}.includes(' of ngspice')"
        ),
        HELD_WITHIN,
    )
    .await;
    page.shot("live-main").await;
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{state}.state === 'stopped'")).await;

    // A circuit with a MOSFET, which the live engine has no model for:
    // the same key says so, and what is heard is ngspice's render.
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "follower" }),
    )
    .await
    .unwrap();
    page.wait_for_within(
        &format!("document.body.innerText.startsWith('follower') && {ready}"),
        STEPPED_WITHIN,
    )
    .await;
    page.click("[data-play-live]").await;
    page.wait_for_within(&format!("{doing} === 'playing'"), HELD_WITHIN)
        .await;
    let said = page.eval(readout).await.as_str().unwrap().to_owned();
    assert!(
        said.starts_with("No live model can be made of this circuit (")
            && said.contains("MOSFET")
            && said.contains("): ngspice's render is played instead · ngspice's render"),
        "{said}"
    );
    assert_eq!(page.eval(&format!("{state}.state")).await, "stopped");
    let play = client::get(&info, "/api/play?project=follower")
        .await
        .unwrap();
    assert_eq!(play["sounds"].as_array().map(Vec::len), Some(2), "{play}");
}

/// How long a page test waits for a model that is slower than the sound
/// to have worked a round of its signal out: several times the round,
/// on a computer that is doing other things too.
const WORKED_OUT_WITHIN: std::time::Duration = std::time::Duration::from_secs(300);

/// A circuit whose model takes longer to make a block than the block
/// lasts is not played on the audio thread with every block late. It is
/// made ahead of it: what is heard is in time, and the pane says how
/// much later than the model made it; or, where the model is slower
/// than the sound, the signal's round is worked out ahead, and a knob
/// turned is said to be catching up until what is heard is the knob as
/// it is. The circuit is made for this, two pedals in a row, and is no
/// reference circuit.
#[tokio::test]
async fn the_analysis_pane_plays_a_model_too_slow_for_the_audio_thread_ahead_and_says_so() {
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "made", &Start::Empty)
        .unwrap();
    let circuit = common::made::pedal(2);
    fs::write(
        store.directory(&made).join("circuit.json"),
        circuit.to_json(),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "made" }))
        .await
        .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 1100).await;
    page.wait_for(
        "window.daudioAnalysis?.source !== undefined && window.daudioAnalysis?.generator !== undefined \
         && Boolean(window.daudioAnalysis?.live) && Boolean(window.daudioAnalysis?.controls)",
    )
    .await;
    page.wait_for_within(
        "!document.querySelector('[data-play-live]').disabled",
        STEPPED_WITHIN,
    )
    .await;
    let state = "window.daudioAnalysis.live.state()";
    let stats = "window.daudioAnalysis.live.stats()";
    let word = "window.daudioAnalysis.live.word()";
    let level = "window.daudioAnalysis.live.levelAt(1000)";

    page.click("[data-play-live]").await;
    // It is made ahead of the audio thread from the start, by what a
    // block took before any sound: no block of it is played late first.
    page.wait_for_within(&format!("{stats}?.made === true"), STEPPED_WITHIN)
        .await;
    assert_eq!(page.eval(&format!("{stats}.overruns ?? 0")).await, 0);
    // Until it has something to play it says that it is catching up,
    // and never that it plays.
    page.wait_for_within(
        &format!("{state}.state === 'playing' && {level} !== null && {level} > -80"),
        WORKED_OUT_WITHIN,
    )
    .await;
    // The backend is told twice a second, and says it in its own words.
    page.wait_for(&format!(
        "{state}.told.startsWith('playing ') && !{state}.told.includes('CATCHING UP')"
    ))
    .await;
    let said = page.eval(word).await.as_str().unwrap().to_owned();
    let told = page
        .eval(&format!("{state}.told"))
        .await
        .as_str()
        .unwrap()
        .to_owned();
    let round = page.eval(&format!("{stats}.round !== null")).await == true;
    eprintln!("a model too slow for the audio thread, in this browser:\n{said}\n{told}");
    assert!(
        !said.ends_with(" late") && !told.contains("overrun"),
        "{said}\n{told}"
    );
    if round {
        assert!(
            said.starts_with("playing live, worked out ahead: a knob turned is heard "),
            "{said}"
        );
        assert!(
            told.contains("slower than the sound")
                && told.contains("so the signal's ")
                && told.contains("what is heard is the knobs as they are"),
            "{told}"
        );
    } else {
        assert!(said.starts_with("playing live in time, "), "{said}");
        assert!(
            said.contains(" ms after the model made it") && told.contains("; in time, "),
            "{said}\n{told}"
        );
    }
    // Every step of it has an answer.
    assert_eq!(page.eval(&format!("{stats}.held")).await, 0);
    // What is made ahead is what the meters read: the source bar's and
    // the Live panel's are of the sound that is heard, not of nothing.
    page.wait_for("Number(document.querySelector('[data-meter]').dataset.rms) > 0.0005")
        .await;
    page.wait_for(
        "/^out: [0-9.]+ m?V rms, [0-9.]+ m?V peak$/.test(document.querySelector('[data-live-figures]').textContent) \
         && !document.querySelector('[data-live-figures]').textContent.startsWith('out: 0 V')",
    )
    .await;

    // The level, which is the last of its controls, turned down from
    // outside. Where the round is worked out ahead, what is heard is
    // said to be the knob as it was until it is the knob as it is.
    let before = page.eval(level).await.as_f64().unwrap();
    let last = circuit.controls.last().unwrap().reference.clone();
    page.eval("performance.clearResourceTimings(); true").await;
    client::post(
        &info,
        "/api/controls",
        &json!({ "project": "made", "op": "set", "ref": last, "setting": 0.2 }),
    )
    .await
    .unwrap();
    // The model steps eight times a sample, as often as any is advised
    // to, so its knob is turned as soon as the backend has said where
    // it stands, which makes no model.
    assert_eq!(page.eval(&format!("{state}.made.over")).await, 8);
    page.wait_for(
        "performance.getEntriesByType('resource').some((one) => one.name.includes('/api/live/stand'))",
    )
    .await;
    if round {
        // The pane asks the backend for the model as the knob stands,
        // while the backend holds the model to ngspice: when it hears
        // is the computer's time, not the page's.
        page.wait_for_within(
            &format!("{state}.state === 'catching up'"),
            WORKED_OUT_WITHIN,
        )
        .await;
        let said = page.eval(word).await.as_str().unwrap().to_owned();
        if said.starts_with("catching up") {
            assert!(
                said.contains("what is heard is the knobs as they were, and as they are in about "),
                "{said}"
            );
        }
        page.wait_for_within(&format!("{state}.state === 'playing'"), WORKED_OUT_WITHIN)
            .await;
    }
    page.wait_for_within(&format!("{level} < {}", before - 3.0), WORKED_OUT_WITHIN)
        .await;
    assert_eq!(page.eval(&format!("{stats}.held")).await, 0);
    page.shot("live-ahead").await;

    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{state}.state === 'stopped'")).await;
}

/// How long a page test waits for a model that plays to be changed for
/// one that steps another number of times.
const STEPPED_WITHIN: std::time::Duration = std::time::Duration::from_secs(120);

/// How long a page test waits for the pane to show a model held to
/// ngspice: what the circuit and the computer take, not the page.
const HELD_WITHIN: std::time::Duration = std::time::Duration::from_secs(600);

/// Three triodes and a tone stack in the page: the WebAssembly engine
/// plays the preamp stepping four times a sample in the test browser's
/// (muted) audio, each valve is listed with what its model's equations
/// are written with, and what the pane says of the time a block takes
/// is written out, whatever it is: nothing is asked of it here but that
/// it is said. Its split is found and refused, and a circuit whose
/// split is accepted is played split, with the pane saying so.
#[tokio::test]
async fn the_analysis_pane_plays_three_triodes_live_and_says_what_a_block_takes() {
    // With the tests of what a run shows: the job that has ngspice is
    // the one that builds the pages' WebAssembly.
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "preamp", &Start::Empty)
        .unwrap();
    let text = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/live/preamp.json"
    ))
    .unwrap();
    fs::write(store.directory(&made).join("circuit.json"), &text).unwrap();
    // And a circuit that a split parts cleanly, for what the pane says
    // of a split that is played: two JFET stages and two clippers.
    let chain = store
        .create(&ProjectPath::root(), "chain", &Start::Empty)
        .unwrap();
    let text = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/live/stages.json"
    ))
    .unwrap();
    fs::write(store.directory(&chain).join("circuit.json"), &text).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "preamp" }),
    )
    .await
    .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 1100).await;
    page.wait_for(
        "window.daudioAnalysis?.source !== undefined && window.daudioAnalysis?.generator !== undefined \
         && Boolean(window.daudioAnalysis?.live) && Boolean(window.daudioAnalysis?.controls)",
    )
    .await;
    page.wait_for("!document.querySelector('[data-play-live]').disabled")
        .await;
    let state = "window.daudioAnalysis.live.state()";
    page.click("[data-play-live]").await;
    page.wait_for(&format!("{state}.state === 'playing'")).await;
    // As advised it steps eight times, since its gain is judged to
    // 20 kHz with each knob at each end; four is chosen as a person
    // chooses it, which is what its figures and its split are of.
    assert_eq!(page.eval(&format!("{state}.made.over")).await, 8);
    page.eval(
        "(() => { const one = document.querySelector('[data-live-over]'); one.value = '4'; \
         one.dispatchEvent(new Event('change', { bubbles: true })); return true; })()",
    )
    .await;
    page.wait_for(&format!(
        "{state}.made?.over === 4 && {state}.state === 'playing'"
    ))
    .await;
    let taken = page
        .eval("[...document.querySelectorAll('[data-live-taken] li')].map((row) => row.textContent).find((row) => row.startsWith('V2a, '))")
        .await;
    let taken = taken.as_str().unwrap();
    assert!(
        taken.contains("TRIODE_12AX7 (ex 1.4, kg1 1060, kp 600, kvb 300, mu 100), part by part")
            && taken.contains("12AX7"),
        "{taken}"
    );
    page.wait_for(&format!(
        "{state}.told.includes('a block of 128 samples takes') \
         && {state}.told.includes('the model steps 4 times a sample') \
         && {state}.told.includes(\"the devices' equations take\")"
    ))
    .await;
    // A second and a half of it, so that what is said is of more than
    // its first blocks.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let asked = client::get(&info, "/api/live?project=preamp")
        .await
        .unwrap();
    assert_eq!(asked["live"]["heard"]["engine"], "wasm", "{asked}");
    assert_eq!(asked["live"]["heard"]["over"], 4, "{asked}");
    eprintln!("live in the test browser, the preamp: {}", asked["told"]);
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{state}.state === 'stopped'")).await;

    // Asked to be split and held to ngspice so, the preamp is not: its
    // split is found, and a harmonic of it is too far from ngspice's.
    let held = client::get_within(
        &info,
        "/api/live/check?project=preamp&over=4&split=true",
        std::time::Duration::from_secs(900),
    )
    .await
    .unwrap();
    assert_eq!(held["split"]["after"], json!([6, 3]), "{held}");
    assert_eq!(held["split"]["accepted"], false, "{held}");

    // The two stages and two clippers are: split and held to ngspice
    // so, they are played split and the pane says so, cut by cut.
    client::post(&info, "/api/project/select", &json!({ "project": "chain" }))
        .await
        .unwrap();
    let mut page = browser.open(&url, 1000, 1100).await;
    page.wait_for(
        "window.daudioAnalysis?.source !== undefined && window.daudioAnalysis?.generator !== undefined \
         && Boolean(window.daudioAnalysis?.live) && Boolean(window.daudioAnalysis?.controls)",
    )
    .await;
    page.wait_for("!document.querySelector('[data-play-live]').disabled")
        .await;
    // Played once as advised, whole: the pane holds a circuit to
    // ngspice the first time it plays it, and a check of the whole
    // forgets a split.
    page.click("[data-play-live]").await;
    page.wait_for(&format!("{state}.state === 'playing'")).await;
    page.wait_for_within(&format!("Array.isArray({state}.held?.held)"), HELD_WITHIN)
        .await;
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{state}.state === 'stopped'")).await;
    let held = client::get_within(
        &info,
        "/api/live/check?project=chain&over=4&split=true",
        std::time::Duration::from_secs(900),
    )
    .await
    .unwrap();
    assert_eq!(held["split"]["accepted"], true, "{held}");
    let cuts = held["split"]["cuts"].as_array().map_or(0, Vec::len);
    assert!(cuts > 1, "{held}");
    page.wait_for("!document.querySelector('[data-play-live]').disabled")
        .await;
    page.click("[data-play-live]").await;
    page.wait_for(&format!("{state}.state === 'playing'")).await;
    // The split was held stepping four times, and is played so.
    page.eval(
        "(() => { const one = document.querySelector('[data-live-over]'); one.value = '4'; \
         one.dispatchEvent(new Event('change', { bubbles: true })); return true; })()",
    )
    .await;
    page.wait_for(&format!(
        "{state}.state === 'playing' && ({state}.made.cut ?? []).length === {cuts}"
    ))
    .await;
    let rows = page
        .eval(
            "[...document.querySelectorAll('[data-live-taken] li')].map((row) => row.textContent)",
        )
        .await;
    let rows: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row.as_str())
        .collect();
    assert!(
        rows.iter()
            .any(|row| row.starts_with("this is the circuit split, each cut letting one side")),
        "{rows:?}"
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.starts_with("cut at the node "))
            .count(),
        cuts,
        "{rows:?}"
    );
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{state}.state === 'stopped'")).await;
}

/// Live play: one press of Live plays the generator through the tone
/// stack's live model in the test browser's (muted) audio, a knob
/// turned while it plays changes the spectrum of what is going out by
/// what the model says it should, and nothing is rendered for it. The
/// pane says how long a block takes, and how near ngspice the model is.
#[tokio::test]
async fn the_analysis_pane_plays_live_and_a_knob_turned_changes_the_spectrum_with_no_render() {
    // With the tests that need what tools/build-web.sh builds: the job
    // that has ngspice builds it.
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "tone", &Start::Empty)
        .unwrap();
    let text = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/live/tone-stack.json"
    ))
    .unwrap();
    fs::write(store.directory(&made).join("circuit.json"), &text).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "tone" }))
        .await
        .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 1100).await;
    page.wait_for(
        "window.daudioAnalysis?.source !== undefined && window.daudioAnalysis?.generator !== undefined \
         && Boolean(window.daudioAnalysis?.live) && Boolean(window.daudioAnalysis?.controls)",
    )
    .await;
    // A sine at 5 kHz, where the treble knob does most.
    page.eval(
        "(() => { const one = document.querySelector('[data-setting=\"frequency\"]'); one.value = '5kHz'; \
         one.dispatchEvent(new Event('input', { bubbles: true })); \
         one.dispatchEvent(new Event('change', { bubbles: true })); return true; })()",
    )
    .await;
    page.wait_for(
        "window.daudioAnalysis.generator.signal().frequency === '5kHz' \
         && !document.querySelector('[data-play-live]').disabled",
    )
    .await;
    let state = "window.daudioAnalysis.live.state()";
    let level = "window.daudioAnalysis.live.levelAt(5000)";

    page.click("[data-play-live]").await;
    page.wait_for(&format!("{state}.state === 'playing'")).await;
    page.wait_for(&format!("{level} !== null && {level} > -80"))
        .await;
    assert_eq!(
        page.eval("document.querySelector('[data-live]').hidden")
            .await,
        false
    );
    assert_eq!(
        page.eval("document.querySelector('[data-play-live]').getAttribute('aria-pressed')")
            .await,
        "true"
    );

    // What the model says the treble knob does at 5 kHz, from half to
    // its ends.
    let circuit: daudio_core::circuit::Circuit = serde_json::from_str(&text).unwrap();
    let live = daudio_server::live::compile(
        &circuit,
        daudio_core::models::Library::generic(),
        48_000.0,
        None,
        None,
    )
    .unwrap();
    let treble = live
        .controls
        .iter()
        .position(|control| control.reference == "RV1")
        .unwrap();
    let said = |turn: f64| {
        20.0 * daudio_server::live::response(&live.model, &[(treble, turn)], &[5000.0])[0].log10()
    };
    assert!(said(1.0) - said(0.5) > 3.0 && said(0.5) - said(0.0) > 3.0);

    // The level is read when it has stood still: a knob is followed
    // over some milliseconds, and the picture the level is read from is
    // of the last 8192 samples. Each reading is of a picture drawn anew
    // since the one before, a quarter of a second or more later: a
    // browser that is kept busy draws seldom, and two readings of one
    // picture agree whatever the sound is doing.
    async fn settled(page: &mut common::browser::Page<'_>, level: &str) -> f64 {
        let drawn = "window.daudioAnalysis.live.drawn()";
        let mut last = f64::NAN;
        for _ in 0..80 {
            let before = page.eval(drawn).await.as_f64().unwrap_or(0.0);
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            page.wait_for(&format!("{drawn} > {before} + 1")).await;
            let now = page.eval(level).await.as_f64().unwrap_or(f64::NAN);
            if (now - last).abs() < 0.02 {
                return now;
            }
            last = now;
        }
        panic!("the level never stood still: {last}");
    }
    let half = settled(&mut page, level).await;

    // Turned all the way up, with the keys, as a person does.
    page.click("[data-control='RV1'] .dial").await;
    page.press("End").await;
    page.wait_for(&format!("{level} > {}", half + 3.0)).await;
    let up = settled(&mut page, level).await;
    assert!(
        ((up - half) - (said(1.0) - said(0.5))).abs() < 0.5,
        "up by {} dB, and the model says {}",
        up - half,
        said(1.0) - said(0.5)
    );
    // And down, from outside, as a command does it.
    client::post(
        &info,
        "/api/controls",
        &json!({ "project": "tone", "op": "set", "ref": "RV1", "setting": 0.0 }),
    )
    .await
    .unwrap();
    page.wait_for(&format!("{level} < {}", half - 3.0)).await;
    let down = settled(&mut page, level).await;
    assert!(
        ((down - half) - (said(0.0) - said(0.5))).abs() < 0.5,
        "down by {} dB, and the model says {}",
        down - half,
        said(0.0) - said(0.5)
    );
    page.shot("live").await;

    // Nothing was rendered for any of it: no run, and no sound made.
    let runs = client::get(&info, "/api/sim/runs?project=tone")
        .await
        .unwrap();
    assert_eq!(runs["runs"].as_array().map(Vec::len), Some(0), "{runs}");
    let play = client::get(&info, "/api/play?project=tone").await.unwrap();
    assert_eq!(play["sounds"].as_array().map(Vec::len), Some(0), "{play}");

    // The time a block takes is said, by the pane and by the backend.
    page.wait_for(&format!(
        "{state}.told.includes('a block of 128 samples takes') && {state}.told.includes('before it started')"
    ))
    .await;
    let asked = client::get(&info, "/api/live?project=tone").await.unwrap();
    assert_eq!(asked["live"]["playing"], true, "{asked}");
    assert_eq!(asked["live"]["heard"]["engine"], "wasm", "{asked}");
    assert_eq!(asked["live"]["heard"]["rate"], 48_000.0, "{asked}");

    // And how near ngspice the model is: three knobs at five positions.
    if ngspice() {
        page.wait_for_within(&format!("Array.isArray({state}.held?.held)"), HELD_WITHIN)
            .await;
        let held = page.eval(&format!("{state}.held")).await;
        assert_eq!(held["held"].as_array().map(Vec::len), Some(15), "{held}");
        assert!(
            held["said"]
                .as_str()
                .unwrap()
                .contains("It meets the limit of 0.5 dB to 20 kHz, which is ours, everywhere."),
            "{held}"
        );
    }

    // What it said of its blocks after these seconds, for whoever reads
    // the test's output.
    let asked = client::get(&info, "/api/live?project=tone").await.unwrap();
    eprintln!("live in the test browser: {}", asked["told"]);

    // Stop stops it, and the pane draws nothing more.
    page.click("[data-source-stop]").await;
    page.wait_for(&format!("{state}.state === 'stopped' && {level} === null"))
        .await;

    // Started and stopped from outside, as the command does it.
    let started = client::post(
        &info,
        "/api/live",
        &json!({ "project": "tone", "op": "start",
                 "signal": { "kind": "generator", "wave": "sine", "frequency": "1kHz" } }),
    )
    .await
    .unwrap();
    assert_eq!(started["live"]["playing"], true, "{started}");
    page.wait_for(&format!("{state}.state === 'playing'")).await;
    client::post(
        &info,
        "/api/live",
        &json!({ "project": "tone", "op": "stop" }),
    )
    .await
    .unwrap();
    page.wait_for(&format!("{state}.state === 'stopped'")).await;

    // A circuit the live engine cannot play is refused in words.
    let refused = client::post(
        &info,
        "/api/live",
        &json!({ "project": "tone", "op": "start", "signal": { "kind": "sine", "frequency": "1kHz", "amplitude": "1V" } }),
    )
    .await
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("live play takes the generator, a sound of the library, a clip or this"),
        "{refused}"
    );
}

/// This computer's sound input through a circuit, in the pane: the
/// browser's stand-in for a microphone goes in with its level said, a
/// round trip is timed to the sample down a loop of a known length, the
/// limiter holds a loop that howls under full scale, and what went in
/// and came out is kept as two clips.
#[tokio::test]
async fn the_analysis_pane_plays_the_sound_input_times_its_round_trip_and_records_it() {
    // With the tests of what a run shows: the job that has ngspice is
    // the one that builds the pages' WebAssembly.
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "tone", &Start::Empty)
        .unwrap();
    let text = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/live/tone-stack.json"
    ))
    .unwrap();
    fs::write(store.directory(&made).join("circuit.json"), &text).unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "tone" }))
        .await
        .unwrap();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 1100).await;
    page.wait_for("Boolean(window.daudioAnalysis?.live)").await;
    let of = |name: &str| format!("document.querySelector('[data-live-in-{name}]')");
    page.wait_for(&format!("!{}.disabled", of("play"))).await;
    // Before anything plays, each control that cannot be used says why.
    assert_eq!(
        page.eval(&format!("{}.textContent", of("state"))).await,
        "no input is played"
    );
    for name in ["trip", "record"] {
        assert_eq!(page.eval(&format!("{}.disabled", of(name))).await, true);
        assert_eq!(
            page.eval(&format!("{}.title", of(name))).await,
            "Nothing is played live."
        );
    }

    page.click("[data-live-in-play]").await;
    let state = "window.daudioAnalysis.live.state()";
    page.wait_for(&format!("{state}.state === 'playing'")).await;
    assert_eq!(
        page.eval(&format!(
            "{state}.live.asked.input !== undefined && {state}.live.asked.signal === undefined"
        ))
        .await,
        true
    );
    // What its full scale stands for was not said, and that is said.
    let said = page
        .eval("document.querySelector('[data-live-says]').textContent")
        .await;
    assert!(
        said.as_str().unwrap().contains(
            "the sound input (its full scale is taken to be 1 V: nobody said what the \
             interface's is)"
        ),
        "{said}"
    );
    // The browser's stand-in beeps: its level is the engine's meter's,
    // in the backend's words.
    let says = format!("{}.textContent", of("says"));
    page.wait_for(&format!(
        "/in -?[0-9.]+ dBFS peak from .+, out (-?[0-9.]+ dBFS|silence) peak/.test({says})"
    ))
    .await;
    // The stand-in's beeps are short and far apart, and the pane asks its
    // meters twice a second: what it is told is the largest since it last
    // asked, so a beep between two askings is not missed. Held here with
    // readings given to the engine's own ear: loud, then quiet.
    assert_eq!(
        page.eval(
            "(() => { const player = window.daudioAnalysis.sound.engine; player.livePeaks(); \
               const hear = player.engine.node.port.onmessage; \
               hear({ data: { inPeak: 0.9, outPeak: 0.25 } }); \
               hear({ data: { inPeak: 0, outPeak: 0.125 } }); \
               hear({ data: { inPeak: null, outPeak: 0 } }); \
               return [player.livePeaks(), player.livePeaks()]; })()"
        )
        .await,
        json!([{ "inPeak": 0.9, "outPeak": 0.25 }, {}])
    );
    // (Its beep is at full scale, so it may be said to have clipped.)
    let word = page.eval(&format!("{}.textContent", of("state"))).await;
    assert!(
        word == "the input is played" || word == "the input clipped",
        "{word}"
    );
    // The browser's processing was asked off, and is.
    let processing = page
        .eval(
            "(() => { const got = window.daudioAnalysis.sound.engine.engine.heard.stream \
             .getAudioTracks()[0].getSettings(); return [got.echoCancellation, \
             got.noiseSuppression, got.autoGainControl].map((on) => on === true); })()",
        )
        .await;
    assert_eq!(processing, json!([false, false, false]));

    // A round trip with nothing from the output to the input: no figure.
    page.click("[data-live-in-trip]").await;
    page.wait_for(&format!("{says}.includes('no round trip was measured')"))
        .await;
    let none = page.eval(&says).await;
    assert!(
        none.as_str()
            .unwrap()
            .contains("the probe did not come back clearly (what was heard agrees with it by")
            && none
                .as_str()
                .unwrap()
                .contains("Is the sound output connected to the input, and loud enough?"),
        "{none}"
    );

    // A loop of 480 samples from what goes out back to what comes in,
    // four hundred times as loud: a cable, and a howl.
    let rate = page
        .eval(
            "(() => { const live = window.daudioAnalysis.sound.engine.engine; \
             const context = live.context; const delay = context.createDelay(1); \
             delay.delayTime.value = 480 / context.sampleRate; \
             const gain = context.createGain(); gain.gain.value = 400; \
             live.node.connect(delay); delay.connect(gain); gain.connect(live.node); \
             window.looped = [delay, gain]; return context.sampleRate; })()",
        )
        .await;
    assert_eq!(rate, 48000);
    // The input is over full scale and is said to have clipped; the
    // limiter holds what goes out, and says how many samples.
    page.wait_for(&format!(
        "{}.textContent === 'the input clipped'",
        of("state")
    ))
    .await;
    assert_eq!(
        page.eval(&format!("{}.dataset.lamp", of("state"))).await,
        "warn"
    );
    page.wait_for(&format!(
        "({state}.told ?? '').includes('held under full scale by the limiter')"
    ))
    .await;
    assert!(
        page.eval(&says)
            .await
            .as_str()
            .unwrap()
            .contains("THE INPUT CLIPPED")
    );

    // The round trip down that loop, to the sample: its 480 samples and
    // the one block of 128 a browser's graph takes to go round a cycle.
    page.click("[data-live-in-trip]").await;
    page.wait_for(&format!("/ round trip [0-9.]+ ms /.test({says})"))
        .await;
    let trip = page.eval(&says).await;
    let trip = trip.as_str().unwrap();
    assert!(
        trip.contains(
            "round trip 12.67 ms (608 samples), measured out of the sound output and back in"
        ),
        "{trip}"
    );
    assert!(
        trip.contains("the browser says of its delays, unmeasured: "),
        "{trip}"
    );

    // Recorded for a while, and kept as two clips of the project.
    page.click("[data-live-in-record]").await;
    page.wait_for(&format!(
        "{}.textContent === 'Keep the recording'",
        of("record")
    ))
    .await;
    assert_eq!(page.eval(&format!("{}.disabled", of("trip"))).await, true);
    assert_eq!(
        page.eval(&format!("{}.title", of("trip"))).await,
        "It is recording: the probe would be in it."
    );
    page.wait_for(&format!("({state}.told ?? '').includes('recording, ')"))
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    page.click("[data-live-in-record]").await;
    page.wait_for(&format!("{says}.includes('kept ')")).await;
    let kept = page.eval(&says).await;
    assert!(
        kept.as_str().unwrap().contains(
            "as audio/live-1-in.wav (what went in; full scale is 1.00 V) and \
             audio/live-1-out.wav (what came out, after the limiter; full scale is 4.00 V)"
        ),
        "{kept}"
    );
    let clip = |name: &str| {
        let bytes = fs::read(store.directory(&made).join("audio").join(name)).unwrap();
        daudio_dsp::wav::read(&bytes).unwrap()
    };
    let (went, came) = (clip("live-1-in.wav"), clip("live-1-out.wav"));
    assert_eq!((went.rate, came.rate), (48_000, 48_000));
    assert_eq!(went.channels[0].len(), came.channels[0].len());
    assert!(
        came.channels[0].len() > 24_000,
        "{}",
        came.channels[0].len()
    );
    let peak = |wav: &daudio_dsp::wav::Wav| {
        wav.channels[0]
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
    };
    // What came out howled, and never went over the limiter's ceiling,
    // 1 dB under full scale; what went in was far over it.
    #[allow(clippy::cast_possible_truncation)]
    let ceiling = daudio_live::CEILING as f32;
    assert!(peak(&came) <= ceiling + 1e-6, "{}", peak(&came));
    assert!(peak(&came) > 0.5 * ceiling, "{}", peak(&came));
    assert!(peak(&went) > 10.0, "{}", peak(&went));

    // Stopped, the input is let go.
    client::post(
        &info,
        "/api/live",
        &json!({ "project": "tone", "op": "stop" }),
    )
    .await
    .unwrap();
    page.wait_for(&format!(
        "{}.textContent === 'no input is played'",
        of("state")
    ))
    .await;
    page.wait_for("window.daudioAnalysis.sound.engine.engine?.heard == null")
        .await;
    drop(server);
}

/// The circuit pane shows the overdrive's enclosure.
const BOXED: &str = "document.querySelector('[data-project]').textContent === 'overdrive' \
    && window.daudioCanvas.view() === 'enclosure' \
    && document.querySelector('[data-scene] > [data-key]') !== null \
    && document.querySelector('[data-state]').textContent === ''";

/// The circuit pane shows the project with no box and no board, in the
/// view it was last looked at in: its schematic, or that it has no box.
const BARE: &str = "document.querySelector('[data-project]').textContent === 'bare' \
    && (document.querySelector('[data-scene] > [data-key]') !== null \
        || document.querySelector('[data-state]').textContent.includes(' yet'))";

/// What a pane shows or holds of a box under the name of the project
/// that has none, in whichever pane this is asked: nothing, if all is well.
const STRAYS: &str = "(() => { \
    const found = []; \
    const name = document.querySelector('[data-project]')?.textContent; \
    if (name !== 'booster') return found; \
    if (window.daudioCanvas) { \
      if ((window.daudioCanvas.solid()?.state().solids ?? 0) > 0) found.push('the circuit pane holds a solid'); \
      if (!document.querySelector('[data-solid-canvas]').hidden) found.push('the circuit pane shows a solid'); \
    } \
    if (window.daudioChassis) { \
      if ((window.daudioChassis.viewer()?.state().solids ?? 0) > 0) found.push('the chassis pane holds a solid'); \
      if (document.querySelectorAll('[data-things] tr').length > 0) found.push('the chassis pane lists things'); \
      if (document.querySelector('[data-faces]').childElementCount > 0) found.push('the chassis pane draws panels'); \
      if (document.querySelectorAll('[data-candidates] figure').length > 0) found.push('the chassis pane shows candidates'); \
    } \
    return found; })()";

/// Selects a project as a pane's click or a command does.
async fn select(info: &daudio_core::ServerInfo, project: &str) {
    client::post(info, "/api/project/select", &json!({ "project": project }))
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_of_one_projects_box_or_board_is_shown_for_the_next() {
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    // One project with a box and a board, and one with neither.
    let made = store
        .create(&ProjectPath::root(), "overdrive", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    fs::write(directory.join("circuit.json"), fixture("overdrive.json")).unwrap();
    for (from, to) in [
        ("enclosures/overdrive-125B.json", "enclosure.json"),
        ("boards/placed/overdrive-125B-routed.json", "board.json"),
    ] {
        let from = format!("{}/../../fixtures/{from}", env!("CARGO_MANIFEST_DIR"));
        fs::copy(from, directory.join(to)).unwrap();
    }
    let bare = store
        .create(&ProjectPath::root(), "bare", &Start::Empty)
        .unwrap();
    fs::write(
        store.directory(&bare).join("circuit.json"),
        fixture("booster.json"),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();

    // The circuit pane, with the shaded solid and with the drawing only.
    for no3d in ["", "&no3d"] {
        select(&info, "overdrive").await;
        let url = format!(
            "http://127.0.0.1:{}/circuit#token={}{no3d}",
            info.port, info.token
        );
        let mut page = browser.open(&url, 1300, 850).await;
        page.wait_for("document.querySelector('[data-scene] > [data-key]') !== null")
            .await;
        page.press("e").await;
        page.wait_for("window.daudioCanvas.view() === 'enclosure'")
            .await;
        if no3d.is_empty() {
            assert_eq!(page.eval("window.daudioCanvas.can3d()").await, true);
            page.wait_for("(window.daudioCanvas.shaded()?.solids ?? 0) > 0")
                .await;
        } else {
            page.wait_for(
                "document.querySelector('[data-scene] > [data-key^=\"part:\"]') !== null",
            )
            .await;
        }
        page.wait_for(BOXED).await;

        // The other project is selected, with the enclosure still the view.
        select(&info, "bare").await;
        page.wait_for(BARE).await;
        page.press("e").await;
        page.wait_for(
            "document.querySelector('[data-state]').textContent.includes('no enclosure yet')",
        )
        .await;
        let seen = page
            .eval(
                "(() => ({ \
                   project: document.querySelector('[data-project]').textContent, \
                   pieces: document.querySelectorAll('[data-scene] > [data-key]').length, \
                   solid_hidden: document.querySelector('[data-solid-canvas]').hidden, \
                   drawing: document.querySelector('[data-scene]').closest('svg').style.visibility, \
                   shown: window.daudioCanvas.shaded()?.solids ?? 0, \
                   held: window.daudioCanvas.solid()?.state().solids ?? 0, \
                   counts: document.querySelector('[data-count]').textContent, \
                   problems: document.querySelector('[data-problems]').textContent, \
                   problems_title: document.querySelector('[data-problems]').title, \
                 }))()",
            )
            .await;
        assert_eq!(
            seen,
            json!({
                "project": "bare", "pieces": 0, "solid_hidden": true, "drawing": "",
                "shown": 0, "held": 0, "counts": "", "problems": "", "problems_title": "",
            }),
            "with `{no3d}`"
        );

        // Back and forth once more, by the board: the first has one, and
        // the second is shown none of it.
        select(&info, "overdrive").await;
        page.wait_for(BOXED).await;
        page.press("b").await;
        page.wait_for("window.daudioCanvas.view() === 'board'")
            .await;
        page.wait_for("document.querySelector('[data-scene] > [data-key]') !== null")
            .await;
        page.wait_for("document.querySelector('[data-layers]').childElementCount > 0")
            .await;
        select(&info, "bare").await;
        page.wait_for(BARE).await;
        page.press("b").await;
        page.wait_for(
            "document.querySelector('[data-state]').textContent.includes('no board yet')",
        )
        .await;
        let seen = page
            .eval(
                "(() => ({ \
                   project: document.querySelector('[data-project]').textContent, \
                   pieces: document.querySelectorAll('[data-scene] > [data-key]').length, \
                   layers: document.querySelector('[data-layers]').childElementCount, \
                   counts: document.querySelector('[data-count]').textContent, \
                   problems: document.querySelector('[data-problems]').textContent, \
                   problems_title: document.querySelector('[data-problems]').title, \
                 }))()",
            )
            .await;
        assert_eq!(
            seen,
            json!({
                "project": "bare", "pieces": 0, "layers": 0,
                "counts": "", "problems": "", "problems_title": "",
            }),
            "with `{no3d}`"
        );
        // And the enclosure again, come to from the board.
        page.press("e").await;
        page.wait_for(
            "document.querySelector('[data-state]').textContent.includes('no enclosure yet')",
        )
        .await;
        assert_eq!(
            page.eval(
                "[document.querySelector('[data-solid-canvas]').hidden, \
                  document.querySelectorAll('[data-scene] > [data-key]').length, \
                  window.daudioCanvas.solid()?.state().solids ?? 0]"
            )
            .await,
            json!([true, 0, 0]),
            "with `{no3d}`"
        );
        // The first project's box is there again when it is selected: it
        // comes back in the view it was last looked at in, the board.
        select(&info, "overdrive").await;
        page.wait_for(
            "document.querySelector('[data-project]').textContent === 'overdrive' \
             && document.querySelector('[data-scene] > [data-key]') !== null",
        )
        .await;
        page.press("e").await;
        page.wait_for(BOXED).await;
        if no3d.is_empty() {
            page.wait_for("(window.daudioCanvas.shaded()?.solids ?? 0) > 0")
                .await;
        }
    }

    // The chassis pane: its solid, its panels, its list and what is picked.
    select(&info, "overdrive").await;
    let url = format!(
        "http://127.0.0.1:{}/chassis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1300, 850).await;
    page.wait_for("window.daudioChassis?.settled() && document.querySelectorAll('[data-things] tr').length > 0")
        .await;
    page.wait_for("(window.daudioChassis.viewer()?.state().solids ?? 0) > 0")
        .await;
    page.eval("document.querySelector('[data-things] tr').click()")
        .await;
    page.wait_for("window.daudioChassis.picked() !== null")
        .await;
    select(&info, "bare").await;
    page.wait_for("document.querySelector('[data-lamp]').textContent === 'no box yet'")
        .await;
    let seen = page
        .eval(
            "(() => ({ \
               project: document.querySelector('[data-project]').textContent, \
               things: document.querySelectorAll('[data-things] tr').length, \
               faces: document.querySelector('[data-faces]').childElementCount, \
               held: window.daudioChassis.viewer()?.state().solids ?? 0, \
               picked: window.daudioChassis.picked(), \
               name: document.querySelector('[data-thing-name]').textContent, \
             }))()",
        )
        .await;
    assert_eq!(
        seen,
        json!({
            "project": "bare", "things": 0, "faces": 0, "held": 0,
            "picked": null, "name": "Nothing is picked",
        })
    );
    drop(page);

    // The plan: the second project's own, with no line of the first's box.
    select(&info, "overdrive").await;
    let url = format!("http://127.0.0.1:{}/plan#token={}", info.port, info.token);
    let mut page = browser.open(&url, 1300, 850).await;
    page.wait_for("document.body.textContent.includes('125B')")
        .await;
    select(&info, "bare").await;
    page.wait_for("document.body.innerText.includes('the project has no enclosure')")
        .await;
    page.wait_for("!document.body.textContent.includes('125B')")
        .await;
}

/// The heat of a circuit made for this is marked the same wherever a
/// part is shown: one scale and one tag on the schematic, on the board
/// and beside the box, a legend that says the scale and what the
/// figures are for, what is near or over its rating said with a sign
/// and a word, what has no rating said so, what takes the heat away
/// shown, nothing old shown as current, and nothing moved by any of it.
#[tokio::test]
async fn the_heat_of_a_made_circuit_is_marked_the_same_in_every_view() {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "supply", &Start::Empty)
        .unwrap();
    let directory = store.directory(&made);
    fs::write(
        directory.join("circuit.json"),
        common::made::warm().to_json(),
    )
    .unwrap();
    fs::write(
        directory.join("heat.json"),
        r#"{"format": 1, "sinks": [{"name": "main", "devices": ["Q1"], "part": "HS-10"}]}"#,
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(
        &info,
        "/api/project/select",
        &json!({ "project": "supply" }),
    )
    .await
    .unwrap();
    for (path, body) in [
        (
            "/api/circuit/edit",
            json!({ "project": "supply", "ops": [{ "op": "tidy" }] }),
        ),
        (
            "/api/board/start",
            json!({ "project": "supply", "size": [80_000, 60_000] }),
        ),
        (
            "/api/board/edit",
            json!({ "project": "supply", "ops": [{ "op": "place_all" }] }),
        ),
        (
            "/api/enclosure/edit",
            json!({ "project": "supply", "ops": [
                { "op": "box", "name": "1590BB" },
                { "op": "material", "id": "AL-DIECAST", "finish": "powder" },
                { "op": "place_all" },
                { "op": "place", "what": "vent", "kind": "vent", "panel": "left",
                  "at": [60_000, 17_000], "size": [40_000, 12_000] } ] }),
        ),
    ] {
        client::post(&info, path, &body)
            .await
            .unwrap_or_else(|error| panic!("{path}: {error}"));
    }
    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1300, 850).await;
    page.wait_for("document.querySelector(\"[data-key='component:Q1']\") !== null")
        .await;

    // Where things are: the Heat button, the drawing's pane, and a part.
    const PLACES: &str = "JSON.stringify(['[data-heat]', '.sheet-area', \
        \"[data-key='component:Q1']\"].map((selector) => { \
        const box = document.querySelector(selector).getBoundingClientRect(); \
        return [box.left, box.top, box.width, box.height].map(Math.round); }))";
    // The same of what is laid out only: the button and the pane.
    const LAID: &str = "JSON.stringify(['[data-heat]', '.sheet-area'].map((selector) => { \
        const box = document.querySelector(selector).getBoundingClientRect(); \
        return [box.left, box.top, box.width, box.height].map(Math.round); }))";
    // Which pieces of the drawing, and which marks that are shown, have
    // any of their box behind the legend, once the view has been set.
    const UNDER: &str = "(async () => { \
        for (let frame = 0; frame < 4; frame += 1) await new Promise(requestAnimationFrame); \
        const legend = document.querySelector('[data-heat-legend]').getBoundingClientRect(); \
        return [...document.querySelectorAll('[data-canvas] [data-key]')].filter((piece) => { \
          if (getComputedStyle(piece).display === 'none') return false; \
          const box = piece.getBoundingClientRect(); \
          return box.width > 0 && box.height > 0 && box.top < legend.bottom - 0.5; \
        }).map((piece) => piece.dataset.key); })()";
    const LEGEND: &str = "document.querySelector('[data-heat-legend]').hidden ? null : \
        document.querySelector('[data-heat-legend]').textContent";
    // What a part's mark says: its classes and its lines.
    let mark = |reference: &str| {
        format!(
            "(() => {{ const mark = document.querySelector(\"[data-key='heat:{reference}']\"); \
             return mark === null ? null : {{ classes: mark.getAttribute('class'), \
             shown: getComputedStyle(mark).display !== 'none', \
             colour: getComputedStyle(mark).color, \
             edges: mark.querySelectorAll('.edge:not(.lead)').length, \
             brief: mark.querySelector('.tag.brief')?.textContent ?? null, \
             lines: [...(mark.querySelector('.tag.full') ?? mark).querySelectorAll('text')]\
             .map((line) => line.textContent) }}; }})()"
        )
    };

    // Nothing has run: the button is there all the same, and pressed it
    // says that no dissipation has been worked out. No part is marked.
    assert_eq!(
        page.eval("document.querySelector('[data-heat]').hidden")
            .await,
        false
    );
    // The view is set on a frame of its own, which is waited for.
    const SETTLED: &str = "window.daudioCanvas.view() === 'schematic' && \
        document.querySelector('[data-zoom]').textContent.endsWith('px/step')";
    page.wait_for(SETTLED).await;
    let bare = page.eval(PLACES).await;
    assert_eq!(page.eval(LEGEND).await, serde_json::Value::Null);
    page.click("[data-heat]").await;
    page.wait_for("document.querySelector('[data-heat-legend]').hidden === false")
        .await;
    let said = page.eval(LEGEND).await;
    assert!(
        said.as_str()
            .unwrap()
            .contains("No dissipation has been worked out: nothing has run at rest."),
        "{said}"
    );
    assert_eq!(page.eval(&mark("Q2")).await, serde_json::Value::Null);
    // The legend lies over the top of the pane and the drawing is fitted
    // under it: nothing is laid out anew, and nothing is behind it.
    let laid = page.eval(LAID).await;
    assert_eq!(page.eval(UNDER).await, json!([]));
    assert_eq!(page.eval(LAID).await, laid);
    page.shot("heat-none").await;

    // At rest: each part that dissipates has its mark.
    client::post(
        &info,
        "/api/sim/run",
        &json!({ "settings": { "name": "rest", "kind": "op" } }),
    )
    .await
    .unwrap();
    page.wait_for("document.querySelector(\"[data-key='heat:Q2']\") !== null")
        .await;
    assert_eq!(page.eval(LAID).await, laid, "the marks moved the button");
    assert_eq!(page.eval(UNDER).await, json!([]));
    assert_eq!(
        page.eval("document.querySelector('[data-heat-over]').textContent")
            .await,
        "▲2",
        "how many are over is on the button"
    );
    let schematic: Vec<(&str, serde_json::Value)> = {
        let mut found = Vec::new();
        for reference in ["Q1", "Q2", "R1", "R2", "R3", "R5", "R6"] {
            found.push((reference, page.eval(&mark(reference)).await));
        }
        found
    };
    let of = |reference: &str| {
        &schematic
            .iter()
            .find(|(known, _)| *known == reference)
            .unwrap()
            .1
    };
    // Over its rating: the last step's colour, and also a sign, a word
    // and a second outline.
    assert_eq!(of("Q2")["classes"], "heat sch b4 over");
    assert_eq!(of("Q2")["shown"], true);
    assert_eq!(of("Q2")["edges"], 2);
    let line = of("Q2")["lines"][0].as_str().unwrap();
    assert!(
        line.starts_with("▲ over 1.") && line.contains(" W · 1") && line.contains(" % of 1."),
        "{line}"
    );
    assert_eq!(of("R5")["classes"], "heat sch b4 over");
    assert!(
        of("R5")["lines"][0]
            .as_str()
            .unwrap()
            .ends_with(" % of 250 mW"),
        "the rating it is held to: {}",
        of("R5")
    );
    // Near it: a sign and a word of its own, and one outline.
    assert_eq!(of("R1")["classes"], "heat sch b3 warm");
    assert_eq!(of("R1")["edges"], 1);
    assert!(
        of("R1")["lines"][0]
            .as_str()
            .unwrap()
            .starts_with("△ near "),
        "{}",
        of("R1")
    );
    // Merely warm: no sign.
    let line = of("R2")["lines"][0].as_str().unwrap();
    assert!(of("R2")["classes"].as_str().unwrap().ends_with(" fine"));
    assert!(line.chars().next().unwrap().is_ascii_digit(), "{line}");
    assert!(line.contains(" % of "), "{line}");
    // What is neither near nor over has one line where there is room,
    // its watts and its share, and its whole tag is not shown; what is
    // near, over or without a rating has no such line.
    assert_eq!(of("R2")["brief"], line.split(" of ").next().unwrap());
    for reference in ["Q2", "R1", "R5", "R6"] {
        assert!(of(reference)["brief"].is_null(), "{reference}");
    }
    // Which judgement a mark is, is on its whole tag: R2 is cool in
    // room air by its rating and warmer than that as it is mounted.
    assert_eq!(
        of("R2")["lines"].as_array().unwrap().last().unwrap(),
        "judged as mounted in this box"
    );
    // On a heatsink: which, and its temperature of what it may reach.
    let line = of("Q1")["lines"][1].as_str().unwrap();
    assert!(
        line.starts_with("→ main · ") && line.ends_with(" °C of 150 °C"),
        "{line}"
    );
    // No part chosen: no rating, and that is said.
    assert_eq!(of("R6")["classes"], "heat sch unknown");
    let line = of("R6")["lines"][0].as_str().unwrap();
    assert!(
        line.starts_with("? ") && line.ends_with(" · no rating"),
        "{line}"
    );

    // The legend is folded until it is opened: the verdict beside its
    // heading, and under it one line with the scale, its signs and how
    // many parts have each.
    let folded = page.eval(LEGEND).await;
    let folded = folded.as_str().unwrap();
    for said in [
        "under 25 %",
        "over 100 %",
        "△ near 1",
        "▲ over 2",
        "? no rating 1",
        "More",
    ] {
        assert!(folded.contains(said), "`{said}` is not in: {folded}");
    }
    assert!(!folded.contains("run rest"), "{folded}");
    assert!(
        folded.contains("▲ over: R5 384 mW, 154 % of 250 mW"),
        "{folded}"
    );
    // The verdict starts in the heading's row, and every other piece in
    // one row under it.
    let apart = "(() => { const legend = document.querySelector('[data-heat-legend]'); \
        const top = (piece) => piece.getBoundingClientRect().top; \
        const rest = [...legend.children].filter((piece) => \
          piece.tagName !== 'H2' && !piece.matches('.verdict')).map(top); \
        return [Math.abs(top(legend.querySelector('h2')) - top(legend.querySelector('.verdict'))), \
          Math.max(...rest) - Math.min(...rest), \
          Math.min(...rest) - top(legend.querySelector('.verdict'))]; })()";
    let apart = page.eval(apart).await;
    assert!(
        apart[0].as_f64().unwrap() < 12.0,
        "the verdict is first: {apart}"
    );
    assert!(apart[1].as_f64().unwrap() < 12.0, "then one line: {apart}");
    assert!(
        apart[2].as_f64().unwrap() > 12.0,
        "under the verdict: {apart}"
    );
    page.shot("heat-folded").await;
    // Opened, it says what the scale is of, what the figures are for,
    // and what takes the heat away, each said to be an estimate. The
    // drawing is fitted under it again.
    page.click("[data-heat-legend] .fold").await;
    page.wait_for("document.querySelector('[data-heat-legend]').classList.contains('open')")
        .await;
    assert_eq!(page.eval(UNDER).await, json!([]));
    let legend = page.eval(LEGEND).await;
    let legend = legend.as_str().unwrap();
    for said in [
        "The colour is the share of what each part may dissipate as it is mounted.",
        "Less",
        "under 25 %",
        "25–50 %",
        "50–75 %",
        "75–100 %",
        "over 100 %",
        "△ near",
        "▲ over",
        "? no rating",
        "run rest",
        "at rest only: no signal is said",
        "supply 24V at 24 V",
        "air at 25 °C",
        "heatsink main · Q1 · ",
        "box AL-DIECAST, powder · ",
        "vents ",
        "estimate",
    ] {
        assert!(legend.contains(said), "`{said}` is not in: {legend}");
    }
    // The colour of a mark is its step's in the legend.
    assert_eq!(
        page.eval(
            "getComputedStyle(document.querySelector('[data-heat-legend] .scale li:last-child'))\
             .borderTopColor"
        )
        .await,
        of("Q2")["colour"]
    );
    page.shot("heat-schematic").await;

    // Taken off, the drawing is where it was before there was any heat
    // to show: the marks that came with the run moved nothing. Put back,
    // the button and the pane are where they were.
    page.click("[data-heat]").await;
    page.wait_for("document.querySelector('[data-heat-legend]').hidden")
        .await;
    assert_eq!(page.eval(&mark("Q2")).await["shown"], false);
    page.wait_for(&format!("{PLACES} === {}", json!(bare.as_str().unwrap())))
        .await;
    page.click("[data-heat]").await;
    page.wait_for("document.querySelector('[data-heat-legend]').hidden === false")
        .await;
    assert_eq!(page.eval(LAID).await, laid);
    assert_eq!(page.eval(UNDER).await, json!([]));

    // On the board each part has the same mark: its step, its state and
    // its lines.
    page.click("[data-view='board']").await;
    page.wait_for("document.querySelector(\"[data-key='heat:Q2'].pcb\") !== null")
        .await;
    for (reference, drawn) in &schematic {
        let board = page.eval(&mark(reference)).await;
        assert_eq!(
            board["classes"].as_str().unwrap(),
            drawn["classes"].as_str().unwrap().replace(" sch", " pcb"),
            "{reference}"
        );
        assert_eq!(board["lines"], drawn["lines"], "{reference}");
        assert_eq!(board["colour"], drawn["colour"], "{reference}");
        assert_eq!(board["edges"], drawn["edges"], "{reference}");
    }
    assert_eq!(page.eval(LEGEND).await, legend, "the legend is the same");
    assert_eq!(page.eval(UNDER).await, json!([]));
    page.shot("heat-board").await;

    // And beside the box, where the parts are inside it: the same again,
    // with what takes the heat away drawn where the design has it.
    page.click("[data-view='enclosure']").await;
    page.wait_for("document.querySelector(\"[data-key='heat:Q2'].box\") !== null")
        .await;
    // The heat leaves the shaded solid where it is; the drawing is what
    // is looked at here.
    if page.eval("window.daudioCanvas.can3d()").await == json!(true) {
        page.wait_for("window.daudioCanvas.shaded() !== null").await;
        page.press("3").await;
        page.wait_for("window.daudioCanvas.shaded() === null").await;
    }
    for (reference, drawn) in &schematic {
        let boxed = page.eval(&mark(reference)).await;
        // In the pane the list beside the box says these, and they are
        // not drawn a second time; a picture file has them.
        assert_eq!(
            boxed["classes"].as_str().unwrap(),
            format!(
                "{} listed",
                drawn["classes"].as_str().unwrap().replace(" sch", " box")
            ),
            "{reference}"
        );
        // Beside the box a mark is not on its part: it says whose it is.
        let mut lines = drawn["lines"].clone();
        lines[0] = json!(format!("{reference} {}", lines[0].as_str().unwrap()));
        assert_eq!(boxed["lines"], lines, "{reference}");
        assert_eq!(boxed["colour"], drawn["colour"], "{reference}");
    }
    assert_eq!(page.eval(LEGEND).await, legend);
    let text =
        |key: &str| format!("document.querySelector(\"[data-key='{key}']\")?.textContent ?? null");
    let panel = page.eval(&text("heat:panel:top")).await;
    assert!(
        panel
            .as_str()
            .unwrap()
            .contains(" °C, of 55 °C at most where it is touched: an estimate"),
        "a panel's outside, of what may be touched: {panel}"
    );
    let vents = page.eval(&text("heat:vents")).await;
    assert!(
        vents.as_str().unwrap().contains("to the room")
            && vents.as_str().unwrap().contains("an estimate of ours"),
        "{vents}"
    );
    let sink = page.eval(&text("heat:away:heatsink:main")).await;
    assert!(
        sink.as_str().unwrap().contains("10 K/W")
            && sink.as_str().unwrap().contains(" K → ")
            && sink.as_str().unwrap().contains("an estimate of ours"),
        "{sink}"
    );
    page.press("f").await;
    assert_eq!(page.eval(UNDER).await, json!([]));
    page.shot("heat-enclosure").await;
    // As a box, turned, the heat is on the panels that are seen.
    page.click("[data-solid]").await;
    page.wait_for("window.daudioCanvas.look().solid === true")
        .await;
    page.wait_for(
        "document.querySelector('[data-count]').textContent.includes('turned') && \
         document.querySelector(\"[data-key='heat:panel:top']\") !== null && \
         document.querySelector(\"[data-key='heat:panel:bottom']\") === null",
    )
    .await;
    page.press("f").await;
    assert_eq!(page.eval(UNDER).await, json!([]));
    page.shot("heat-enclosure-solid").await;
    page.click("[data-solid]").await;
    page.wait_for("window.daudioCanvas.look().solid === false")
        .await;

    // Nothing of the drawing is behind the legend after Fit, in a narrow
    // pane where the legend wraps to more lines and in a wide one,
    // folded and open, in every view. Which it is, is remembered.
    for (width, height) in [(620, 700), (1500, 900)] {
        page.resize(width, height).await;
        for view in ["schematic", "board", "enclosure"] {
            page.click(&format!("[data-view='{view}']")).await;
            page.wait_for(&format!(
                "window.daudioCanvas.view() === '{view}' && \
                 document.querySelector(\"[data-key='heat:Q2']\") !== null"
            ))
            .await;
            for open in [false, true] {
                page.wait_for(&format!(
                    "document.querySelector('[data-heat-legend]').classList.contains('open') \
                     === {}",
                    !open
                ))
                .await;
                page.click("[data-heat-legend] .fold").await;
                page.wait_for(&format!(
                    "document.querySelector('[data-heat-legend]').classList.contains('open') \
                     === {open}"
                ))
                .await;
                page.press("f").await;
                assert_eq!(
                    page.eval(UNDER).await,
                    json!([]),
                    "{view} at {width} px, the legend open: {open}"
                );
            }
            if width == 620 && view == "board" {
                page.shot("heat-board-narrow").await;
            }
        }
    }
    page.resize(1300, 850).await;
    page.reload().await;
    page.wait_for("document.querySelector('[data-heat-legend]').classList.contains('open')")
        .await;

    // The circuit changes: every figure is then what it was, said so on
    // each mark and in the legend, and none in a step's colour.
    page.click("[data-view='schematic']").await;
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "project": "supply", "ops": [
            { "op": "set", "ref": "R3", "field": "value", "value": "100" }] }),
    )
    .await
    .unwrap();
    page.wait_for("document.querySelector('[data-heat-legend] .stale') !== null")
        .await;
    page.wait_for("document.querySelector(\"[data-key='heat:Q2'].sch.stale\") !== null")
        .await;
    page.wait_for(SETTLED).await;
    let stale = page.eval(&mark("Q2")).await;
    assert_eq!(stale["classes"], "heat sch b4 over stale");
    assert_ne!(stale["colour"], of("Q2")["colour"]);
    assert!(
        stale["lines"][0]
            .as_str()
            .unwrap()
            .starts_with("▲ over was 1."),
        "{stale}"
    );
    let said = page.eval(LEGEND).await;
    assert!(
        said.as_str()
            .unwrap()
            .contains("Stale: the circuit has changed since the run rest"),
        "{said}"
    );
    assert_eq!(
        page.eval("document.querySelector('[data-heat-over]').className")
            .await,
        "over stale",
        "the count on the button is what it was, too"
    );
    assert_eq!(page.eval(LAID).await, laid);
    assert_eq!(page.eval(UNDER).await, json!([]));
    page.shot("heat-stale").await;
    server.shutdown().await.unwrap();
}

/// On a crowded sheet the heat's marks do not cover the drawing: a part
/// has one line beside it where there is room, never on another part,
/// another part's words or another tag; what is near, over or without
/// a rating has its whole tag; and the whole tag of any other comes
/// when it is pointed at or picked.
#[tokio::test]
async fn the_heat_of_sixty_parts_is_marked_without_covering_the_drawing() {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    let made = store
        .create(&ProjectPath::root(), "rows", &Start::Empty)
        .unwrap();
    let circuit = common::made::warm_rows(15);
    assert_eq!(circuit.components.len(), 63);
    fs::write(
        store.directory(&made).join("circuit.json"),
        circuit.to_json(),
    )
    .unwrap();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "rows" }))
        .await
        .unwrap();
    for (path, body) in [
        (
            "/api/circuit/edit",
            json!({ "project": "rows", "ops": [{ "op": "tidy" }] }),
        ),
        (
            "/api/board/start",
            json!({ "project": "rows", "size": [120_000, 90_000] }),
        ),
        (
            "/api/board/edit",
            json!({ "project": "rows", "ops": [{ "op": "place_all" }] }),
        ),
        (
            "/api/sim/run",
            json!({ "settings": { "name": "rest", "kind": "op" } }),
        ),
    ] {
        client::post(&info, path, &body)
            .await
            .unwrap_or_else(|error| panic!("{path}: {error}"));
    }
    let url = format!(
        "http://127.0.0.1:{}/circuit#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1100, 800).await;
    page.wait_for("document.querySelector(\"[data-key='component:Q1']\") !== null")
        .await;
    page.click("[data-heat]").await;
    page.wait_for("document.querySelector(\"[data-overlay] > .heat\") !== null")
        .await;
    // What the marks are, and which of what is shown of them lies on
    // something it should not: another tag, a part's symbol or pads, or
    // a part's name or value.
    const MARKS: &str = "(async () => { \
        for (let frame = 0; frame < 4; frame += 1) await new Promise(requestAnimationFrame); \
        const shown = (node) => getComputedStyle(node).display !== 'none'; \
        const box = (node) => node.getBoundingClientRect(); \
        const marks = [...document.querySelectorAll('[data-overlay] > .heat')]; \
        const tags = marks.flatMap((mark) => [...mark.querySelectorAll('.tag')].filter(shown) \
          .map((tag) => ({ of: mark.dataset.key.slice(5), box: box(tag.querySelector('.plate')) }))); \
        const lies = (a, b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1 \
          && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1; \
        const things = [...document.querySelectorAll( \
          \"[data-scene] [data-key^='component:'] .hit, [data-scene] [data-key^='component:'] text, \
           [data-scene] [data-key^='part:'] .pad, [data-scene] [data-key^='part:'] text\")] \
          .filter(shown).map((node) => ({ of: node.closest('[data-key]').dataset.key, box: box(node) })); \
        const on = []; \
        for (const [corner, name] of [['[data-sheet]', 'the title block'], ['[data-info]', 'the panel']]) { \
          const node = document.querySelector(corner); \
          if (node && !node.hidden) for (const tag of tags) \
            if (lies(tag.box, box(node))) on.push([tag.of, name]); \
        } \
        tags.forEach((tag, order) => { \
          for (const other of tags.slice(order + 1)) if (lies(tag.box, other.box)) on.push([tag.of, other.of]); \
          for (const thing of things) if (lies(tag.box, thing.box)) on.push([tag.of, thing.of]); \
        }); \
        const count = (selector) => marks.filter((mark) => \
          [...mark.querySelectorAll(selector)].some(shown)).length; \
        return { marks: marks.length, brief: count('.tag.brief'), full: count('.tag.full'), \
          bare: marks.filter((mark) => ![...mark.querySelectorAll('.tag')].some(shown)).length, \
          flagged: marks.filter((mark) => /warm|over|unknown/.test(mark.getAttribute('class'))).length, \
          on }; })()";
    for view in ["schematic", "board"] {
        page.click(&format!("[data-view='{view}']")).await;
        page.wait_for(&format!(
            "window.daudioCanvas.view() === '{view}' && \
             document.querySelector(\"[data-overlay] > .heat\") !== null"
        ))
        .await;
        page.press("f").await;
        let found = page.eval(MARKS).await;
        // Many parts are marked, and of each kind there are some.
        assert!(found["marks"].as_u64().unwrap() >= 20, "{view}: {found}");
        assert!(found["brief"].as_u64().unwrap() >= 5, "{view}: {found}");
        assert!(found["flagged"].as_u64().unwrap() >= 5, "{view}: {found}");
        // The whole tag is shown for what is near, over or without a
        // rating, and for nothing else until it is asked for.
        assert_eq!(found["full"], found["flagged"], "{view}: {found}");
        page.shot(&format!("heat-rows-{view}")).await;
        assert_eq!(found["on"], json!([]), "{view}: a tag lies on something");
    }
    // Picked, a part that had one line has its whole tag, and the line
    // gives way to it.
    page.click("[data-view='schematic']").await;
    page.wait_for("window.daudioCanvas.view() === 'schematic'")
        .await;
    let brief = "[...document.querySelectorAll('[data-overlay] > .heat')].find((mark) => \
        mark.querySelector('.tag.brief') !== null)";
    page.wait_for(&format!("{brief} !== undefined")).await;
    let reference = page.eval(&format!("{brief}.dataset.key.slice(5)")).await;
    let reference = reference.as_str().unwrap();
    let tags = format!(
        "(() => {{ const mark = document.querySelector(\"[data-key='heat:{reference}']\"); \
         const shown = (selector) => getComputedStyle(mark.querySelector(selector)).display !== 'none'; \
         return [mark.classList.contains('picked'), shown('.tag.brief'), shown('.tag.full'), \
           mark.querySelector('.tag.brief').textContent, \
           [...mark.querySelectorAll('.tag.full text')].map((line) => line.textContent)]; }})()"
    );
    let before = page.eval(&tags).await;
    assert_eq!(
        before.as_array().unwrap()[..3],
        [json!(false), json!(true), json!(false)]
    );
    // One line: the watts and the share, and no more.
    let line = before[3].as_str().unwrap();
    assert!(line.contains("W · ") && line.ends_with(" %"), "{line}");
    page.click(&format!("[data-key='component:{reference}'] .hit"))
        .await;
    page.wait_for(&format!(
        "document.querySelector(\"[data-key='heat:{reference}']\").classList.contains('picked')"
    ))
    .await;
    let picked = page.eval(&tags).await;
    assert_eq!(
        picked.as_array().unwrap()[..3],
        [json!(true), json!(false), json!(true)]
    );
    assert!(
        picked[4][0].as_str().unwrap().contains(" % of "),
        "the whole tag says of how many watts: {picked}"
    );
    // The panel of what is picked is in the pane's other corner: fitted
    // again, no tag is behind it or behind the title block.
    assert_eq!(
        page.eval("document.querySelector('[data-info]').hidden")
            .await,
        json!(false)
    );
    page.press("f").await;
    let found = page.eval(MARKS).await;
    let behind: Vec<&serde_json::Value> = found["on"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|on| on[1] == "the title block" || on[1] == "the panel")
        .collect();
    assert!(behind.is_empty(), "a tag is behind {behind:?}");
    page.shot("heat-rows-picked").await;
    server.shutdown().await.unwrap();
}

/// A step of the model the solver had no answer for keeps the last
/// one, and what is heard there is not the circuit. The pane says so
/// in the lamp's own line, as a warning, and not only as a count far
/// along the line under it: of a model played in time, of one worked
/// out ahead, and of one whose line already says something worse.
/// Nothing is said where every step had an answer.
///
/// The count is of a made circuit played by the page's engine: an
/// output stage of two beam tetrodes into a transformer and a
/// loudspeaker, driven far past cutoff by a square of 20 V, for a
/// quarter of a second (`common::made::output_stage`). Its plates move
/// by kilovolts within a step there. With Koren's tetrodes some steps
/// had no answer; with the ones that share the cathode's current
/// between plate and screen, which the app has had since 2 January
/// 2027, every step has one, and that is held: a count of none is
/// said as nothing, and the counts that are said are given.
#[tokio::test]
async fn the_analysis_pane_says_in_its_lamp_that_steps_had_no_answer() {
    if !ngspice() || !dsp_for_pages() || !live_built() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let url = format!(
        "http://127.0.0.1:{}/analysis#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 1000, 800).await;
    page.wait_for("window.daudioAnalysis !== undefined").await;
    let made = daudio_server::live::compile(
        &common::made::output_stage(),
        daudio_core::models::Library::generic(),
        48_000.0,
        None,
        None,
    )
    .unwrap();
    let model: String = made
        .model
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    page.eval(&format!(
        "(async () => {{
           const {{ kept }} = await import('/live.js');
           const wasm = await (await fetch('/pkg/daudio_live.wasm')).arrayBuffer();
           const engine = new WebAssembly.Instance(new WebAssembly.Module(wasm), {{}}).exports;
           const model = Uint8Array.from('{model}'.match(/../g), (pair) => parseInt(pair, 16));
           engine.live_init();
           new Uint8Array(engine.memory.buffer, engine.live_model(model.length), model.length).set(model);
           if (engine.live_load() !== 0) throw new Error('the compiled circuit was not taken');
           // A quarter of a second of a 220 Hz square of 20 V, a block
           // at a time, and how many steps had no answer.
           let lost = 0, peak = 0;
           for (let from = 0; from < 12000; from += 128) {{
             const input = new Float64Array(engine.memory.buffer, engine.live_input(), 128);
             for (let n = 0; n < 128; n += 1) input[n] = Math.sin(2 * Math.PI * 220 * (from + n) / 48000) < 0 ? -20 : 20;
             engine.live_process(128);
             lost += new Float64Array(engine.memory.buffer, engine.live_solved(), 4)[3];
             for (const volts of new Float64Array(engine.memory.buffer, engine.live_output(), 128)) peak = Math.max(peak, Math.abs(volts));
           }}
           return {{ lost, peak, words: [
             kept(['run', 'playing live', 'playing'], 0),
             kept(['run', 'playing live', 'playing'], undefined),
             kept(['run', 'playing live in time, 8 ms after the model made it', 'playing'], 1),
             kept(['run', 'playing live, worked out ahead: a knob turned is heard 41.5 s later', 'playing'], lost),
             kept(['bad', 'cannot keep up', 'cannot keep up'], 3),
           ] }};
         }})().then((found) => {{ window.keptFound = found; }},
                    (error) => {{ window.keptFound = {{ failed: String(error?.stack ?? error) }}; }}); true"
    ))
    .await;
    page.wait_for("window.keptFound !== undefined").await;
    let found = page.eval("window.keptFound").await;
    eprintln!("a made output stage driven past cutoff, in the test browser: {found}");
    assert_eq!(found["failed"], json!(null), "{found}");
    // It loses no step, and what comes out stays what such a stage
    // can give: tens of volts, not the plates' kilovolts.
    let lost = found["lost"].as_u64().unwrap();
    assert_eq!(lost, 0, "{found}");
    assert!(found["peak"].as_f64().unwrap() < 100.0, "{found}");
    let kept = "of the model had no answer and kept the last: what is heard there is not the \
                circuit";
    assert_eq!(
        found["words"],
        json!([
            ["run", "playing live", "playing"],
            ["run", "playing live", "playing"],
            [
                "warn",
                format!("playing live in time, 8 ms after the model made it · 1 step {kept}"),
                "playing"
            ],
            [
                "run",
                "playing live, worked out ahead: a knob turned is heard 41.5 s later",
                "playing"
            ],
            [
                "bad",
                format!("cannot keep up · 3 steps {kept}"),
                "cannot keep up"
            ],
        ]),
        "{found}"
    );
    server.shutdown().await.unwrap();
}

/// Heat on the enclosure reads as heat, on a design where nothing gets
/// warm as on one that runs hot: a verdict in words comes first, the
/// solid stays and its walls take the colour of the box's outside, and
/// the parts inside are in a list at the pane's text size, the most of
/// what they may take first. A panel has its temperature written on it
/// only where that says something. And a backend started again shows
/// what the kept run found, and does not say that nothing has run.
#[tokio::test]
async fn heat_on_the_enclosure_says_what_it_comes_to_and_keeps_the_solid() {
    if !ngspice() {
        return;
    }
    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let store = bench.store();
    for (name, circuit, sinks) in [
        ("cool", common::made::cool(), None),
        (
            "hot",
            common::made::warm(),
            Some(
                r#"{"format": 1, "sinks": [{"name": "main", "devices": ["Q1"], "part": "HS-10"}]}"#,
            ),
        ),
    ] {
        let made = store
            .create(&ProjectPath::root(), name, &Start::Empty)
            .unwrap();
        let directory = store.directory(&made);
        fs::write(directory.join("circuit.json"), circuit.to_json()).unwrap();
        if let Some(sinks) = sinks {
            fs::write(directory.join("heat.json"), sinks).unwrap();
        }
    }
    let mut server = bench.start_with_pages().await;
    let mut info = server.info().clone();
    for name in ["cool", "hot"] {
        client::post(&info, "/api/project/select", &json!({ "project": name }))
            .await
            .unwrap();
        for (path, body) in [
            (
                "/api/circuit/edit",
                json!({ "project": name, "ops": [{ "op": "tidy" }] }),
            ),
            (
                "/api/board/start",
                json!({ "project": name, "size": [60_000, 40_000] }),
            ),
            (
                "/api/board/edit",
                json!({ "project": name, "ops": [{ "op": "place_all" }] }),
            ),
            (
                "/api/enclosure/edit",
                json!({ "project": name, "ops": [
                    { "op": "box", "name": "1590BB" },
                    { "op": "material", "id": "AL-DIECAST", "finish": "powder" },
                    { "op": "place_all" },
                    { "op": "board", "at": [20_000, 20_000] } ] }),
            ),
            (
                "/api/sim/run",
                json!({ "settings": { "name": "rest", "kind": "op" } }),
            ),
        ] {
            client::post(&info, path, &body)
                .await
                .unwrap_or_else(|error| panic!("{name} {path}: {error}"));
        }
    }
    let url = |info: &daudio_core::ServerInfo| {
        format!(
            "http://127.0.0.1:{}/circuit#token={}",
            info.port, info.token
        )
    };
    let mut page = browser.open(&url(&info), 1300, 850).await;
    // What the legend's first line says, the list beside the box, the
    // solid, and the temperatures written on panels.
    const SEEN: &str = "(async () => { \
        for (let frame = 0; frame < 4; frame += 1) await new Promise(requestAnimationFrame); \
        const shown = (node) => node !== null && getComputedStyle(node).display !== 'none'; \
        const verdict = document.querySelector('[data-heat-legend] [data-verdict]'); \
        const list = document.querySelector('[data-heat-list]'); \
        const legend = document.querySelector('[data-heat-legend]'); \
        const solid = document.querySelector('[data-solid-canvas]'); \
        const box = (node) => { const b = node.getBoundingClientRect(); \
          return [b.left, b.top, b.right, b.bottom].map(Math.round); }; \
        return { \
          state: verdict?.dataset.verdict ?? null, \
          first: legend.children[1] === verdict, \
          lead: verdict?.querySelector('b').textContent ?? null, \
          figures: [...(verdict?.querySelectorAll('span') ?? [])].map((one) => one.textContent), \
          list: shown(list), \
          rows: [...list.querySelectorAll('.parts li')].map((row) => ({ ref: row.dataset.ref, \
            said: row.querySelector('.said').textContent, \
            bar: parseFloat(row.querySelector('.bar i').style.width), \
            colour: getComputedStyle(row.querySelector('.bar i')).backgroundColor })), \
          rest: list.querySelector('.rest')?.textContent ?? null, \
          away: [...list.querySelectorAll('[data-away]')].map((one) => one.dataset.away), \
          letters: [list, document.querySelector('.canvas-top')].map((node) => \
            parseFloat(getComputedStyle(node).fontSize)), \
          solid: shown(solid), \
          shaded: window.daudioCanvas.shaded(), \
          boxes: { list: box(list), legend: box(legend), solid: box(solid) }, \
          panels: [...document.querySelectorAll(\"[data-key^='heat:panel:'] .said\")] \
            .map((said) => said.textContent), \
          listed: [...document.querySelectorAll('[data-overlay] .heat.listed')].filter(shown).length, \
          board: shown(document.querySelector(\"[data-key='heat:board']\")), \
          spots: [...document.querySelectorAll(\"[data-key^='heat:at:']\")].filter(shown) \
            .map((spot) => spot.dataset.key.slice(8)), \
        }; })()";
    for name in ["cool", "hot"] {
        client::post(&info, "/api/project/select", &json!({ "project": name }))
            .await
            .unwrap();
        // The page is there before it is loaded again for the project.
        page.wait_for("document.querySelector(\"[data-view='enclosure']\") !== null")
            .await;
        page.reload().await;
        page.wait_for("document.querySelector(\"[data-view='enclosure']\") !== null")
            .await;
        page.click("[data-view='enclosure']").await;
        page.wait_for(
            "window.daudioCanvas.view() === 'enclosure' && window.daudioCanvas.shaded() !== null \
             && window.daudioCanvas.shaded().solids > 0",
        )
        .await;
        let before = page.eval(SEEN).await;
        assert_eq!(before["solid"], json!(true), "{name}: the solid is shown");
        assert_eq!(before["list"], json!(false));
        assert!(before["shaded"]["warm"].is_null(), "{name}: {before}");
        if page
            .eval("window.daudioCanvas.overlays().includes('heat')")
            .await
            != json!(true)
        {
            page.click("[data-heat]").await;
        }
        page.wait_for("document.querySelector('[data-heat-legend] [data-verdict]') !== null")
            .await;
        let seen = page.eval(SEEN).await;
        page.shot(&format!("heat-box-{name}-solid")).await;
        // Pressing Heat is no change of view: the solid is there, as it
        // was turned, with its walls in a colour of the scale.
        assert_eq!(seen["solid"], json!(true), "{name}: the solid stays");
        assert_eq!(seen["shaded"]["look"], before["shaded"]["look"], "{name}");
        assert_eq!(
            seen["shaded"]["solids"], before["shaded"]["solids"],
            "{name}"
        );
        let tint = seen["shaded"]["warm"].as_str().unwrap_or_default();
        // The verdict is the legend's first line after its heading.
        assert_eq!(seen["first"], json!(true), "{name}: {seen}");
        let lead = seen["lead"].as_str().unwrap();
        let figures: Vec<&str> = seen["figures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|figure| figure.as_str().unwrap())
            .collect();
        // The figures that matter, either way: the watts in the box, the
        // air inside against the room, the outside against what may be
        // touched, the hottest part and its share.
        assert_eq!(figures.len(), 4, "{name}: {figures:?}");
        assert!(figures[0].ends_with("W in the box"), "{figures:?}");
        assert!(
            figures[1].starts_with("air inside ") && figures[1].ends_with(" K over the room"),
            "{figures:?}"
        );
        assert!(
            figures[2].starts_with("outside ")
                && figures[2].ends_with(" of the 55 °C that may be touched"),
            "{figures:?}"
        );
        assert!(
            figures[3].starts_with("hottest ") && figures[3].contains(" % of "),
            "{figures:?}"
        );
        // The list: beside the solid and under the legend, covering
        // neither, at the pane's text size, the most of what a part may
        // take first.
        assert_eq!(seen["list"], json!(true), "{name}");
        let boxes = &seen["boxes"];
        assert!(
            boxes["solid"][2].as_i64() <= boxes["list"][0].as_i64(),
            "{boxes}"
        );
        assert!(
            boxes["solid"][1].as_i64() >= boxes["legend"][3].as_i64(),
            "{boxes}"
        );
        assert!(
            boxes["list"][1].as_i64() >= boxes["legend"][3].as_i64(),
            "{boxes}"
        );
        assert!(
            seen["letters"][0].as_f64() >= seen["letters"][1].as_f64(),
            "{name}: the list is no smaller than the pane's text: {}",
            seen["letters"]
        );
        let rows = seen["rows"].as_array().unwrap();
        assert!(!rows.is_empty() && rows.len() <= 8, "{name}: {rows:?}");
        let bars: Vec<f64> = rows
            .iter()
            .map(|row| row["bar"].as_f64().unwrap())
            .collect();
        assert!(bars.windows(2).all(|pair| pair[0] >= pair[1]), "{bars:?}");
        assert!(
            seen["away"].as_array().unwrap().contains(&json!("box")),
            "{name}: {seen}"
        );
        // What the list says, the drawing does not draw again.
        assert_eq!(seen["listed"], json!(0), "{name}");
        match name {
            "cool" => {
                assert_eq!(seen["state"], "fine");
                assert!(
                    lead.starts_with("All cool: nothing is near what it may take"),
                    "{lead}"
                );
                assert_eq!(figures[1], "air inside 25 °C, +0 K over the room");
                assert!(figures[3].starts_with("hottest R3 "), "{figures:?}");
                // The walls in the scale's first colour.
                assert_eq!(tint, "#5f8fc0");
                assert_eq!(rows[0]["ref"], "R3");
            }
            _ => {
                assert_eq!(seen["state"], "over");
                assert!(lead.starts_with("▲ over: "), "{lead}");
                assert!(
                    lead.contains("R5 384 mW, 154 % of 250 mW; Q2 1.70 W, "),
                    "{lead}"
                );
                assert!(lead.contains("△ near: "), "{lead}");
                assert!(!lead.contains("All cool"), "{lead}");
                assert_ne!(
                    tint, "#5f8fc0",
                    "a box that is warm is not in the first colour"
                );
                assert!(tint.starts_with('#'), "{tint}");
                // What is over is first in the list, its bar full and in
                // the last colour.
                assert_eq!(rows[0]["bar"].as_f64(), Some(100.0));
                assert_eq!(rows[0]["colour"], "rgb(240, 72, 62)");
                assert!(rows[0]["said"].as_str().unwrap().starts_with("▲ over "));
            }
        }
        // As its panels, flat: the same verdict and the same list. A
        // panel says its temperature where it is a degree or more off
        // the room's, and six panels at the room's say nothing.
        page.press("3").await;
        page.wait_for("window.daudioCanvas.shaded() === null").await;
        page.wait_for(
            "document.querySelector(\"[data-overlay] > [data-key^='heat:panel:']\") !== null",
        )
        .await;
        let flat = page.eval(SEEN).await;
        page.shot(&format!("heat-box-{name}-flat")).await;
        assert_eq!(flat["lead"], seen["lead"], "{name}");
        assert_eq!(flat["rows"], seen["rows"], "{name}");
        assert_eq!(flat["listed"], json!(0), "{name}");
        let panels: Vec<&str> = flat["panels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|panel| panel.as_str().unwrap())
            .collect();
        assert_eq!(panels.len(), 6, "{name}");
        if name == "cool" {
            assert!(panels.iter().all(|said| said.is_empty()), "{panels:?}");
        } else {
            assert!(
                panels.iter().all(|said| said.ends_with(" °C")),
                "{panels:?}"
            );
        }
        // Where the parts inside sit: the board's outline on the top,
        // seen through it, and each listed part that is on the board.
        assert_eq!(flat["board"], json!(true), "{name}");
        let spots = flat["spots"].as_array().unwrap();
        assert!(!spots.is_empty(), "{name}: {flat}");
        assert!(
            spots.contains(&json!(if name == "cool" { "R3" } else { "Q2" })),
            "{name}: {spots:?}"
        );
        // Back to the solid for the next.
        page.press("3").await;
        page.wait_for("window.daudioCanvas.shaded() !== null").await;
    }

    // A box with a finish and artwork of its own is still that box with
    // the heat on: the wash leaves its top, where the artwork is, near
    // the colour it had, and the walls at its sides take the heat's.
    let directory = store.directory(&path("cool"));
    let mut boxed: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(directory.join("enclosure.json")).unwrap())
            .unwrap();
    boxed["artwork"] = json!({
        "colour": "#8a2230",
        "ink": "#f4ead2",
        "marks": [
            { "id": "title", "panel": "top",
              "mark": { "kind": "text", "at": [47_000, 30_000], "text": "MADE", "height": 12_000 } },
            { "id": "bolt", "panel": "top", "colour": "#e8a23d",
              "mark": { "kind": "graphic", "at": [47_000, 85_000], "size": [16_000, 24_000],
                        "view": [0, 0, 24_000, 36_000],
                        "paths": ["M14 0 L2 20 H11 L8 36 L22 14 H13 Z"],
                        "source": "bolt.svg" } }
        ]
    });
    fs::write(
        directory.join("enclosure.json"),
        serde_json::to_string_pretty(&boxed).unwrap(),
    )
    .unwrap();
    client::post(&info, "/api/project/select", &json!({ "project": "cool" }))
        .await
        .unwrap();
    page.reload().await;
    page.wait_for(
        "window.daudioCanvas.view() === 'enclosure' && \
         (window.daudioCanvas.shaded()?.art ?? []).join() === 'top' && \
         window.daudioCanvas.shaded().warm !== null",
    )
    .await;
    // The colour at a place of the top that has no artwork on it, and
    // at a place of the wall under it.
    const PLACES: &str = "(() => { const r = document.querySelector('[data-solid-canvas]')\
        .getBoundingClientRect(); const at = (x, y) => window.daudioCanvas.solid()\
        .colourAt(r.x + r.width * x, r.y + r.height * y); \
        return { top: at(0.36, 0.42), wall: at(0.62, 0.68), art: window.daudioCanvas.shaded().art }; })()";
    let warm = page.eval(PLACES).await;
    page.shot("heat-box-painted-solid").await;
    // The same places with the wash taken off the solid, and nothing
    // else of the pane changed.
    page.eval("window.daudioCanvas.solid().warm(null)").await;
    page.wait_for(
        "window.daudioCanvas.shaded().warm === null && \
         window.daudioCanvas.shaded().art.join() === 'top'",
    )
    .await;
    let plain = page.eval(PLACES).await;
    page.click("[data-heat]").await;
    page.wait_for("document.querySelector('[data-heat-list]').hidden")
        .await;
    assert_eq!(warm["art"], json!(["top"]), "the artwork is laid on still");
    // Red and blue at a place: the box is painted red, and the scale's
    // first colour is a blue.
    let red_blue =
        |seen: &serde_json::Value| (seen[0].as_f64().unwrap(), seen[2].as_f64().unwrap());
    let (red, blue) = red_blue(&plain["wall"]);
    assert!(red > 2.0 * blue, "the wall is the box's red: {plain}");
    // With the heat on the walls at the sides take the heat's colour,
    let (red, blue) = red_blue(&warm["wall"]);
    assert!(blue >= red, "the wall has the heat's colour: {warm}");
    // and the top, where the artwork is, is still the red it is
    // painted, a little washed.
    let (red, blue) = red_blue(&warm["top"]);
    assert!(red > 1.4 * blue, "the top keeps its own colour: {warm}");
    assert_ne!(warm["top"], plain["top"], "and has a wash of the heat's");
    // Laid flat, the artwork is under a wash it shows through.
    page.click("[data-heat]").await;
    page.press("3").await;
    page.wait_for(
        "window.daudioCanvas.shaded() === null && \
         document.querySelector(\"[data-overlay] > [data-key='heat:panel:top'] .glow\") !== null && \
         document.querySelector(\"[data-scene] [data-key='art:title']\") !== null && \
         getComputedStyle(document.querySelector('[data-canvas]')).visibility !== 'hidden'",
    )
    .await;
    let wash = page
        .eval(
            "[parseFloat(getComputedStyle(document.querySelector(\
             \"[data-key='heat:panel:top'] .glow\")).fillOpacity), \
             ['art:title', 'art:bolt'].every((key) => { \
               const piece = document.querySelector(`[data-scene] [data-key='${key}']`); \
               return piece !== null && getComputedStyle(piece).display !== 'none'; }) \
               && document.querySelector(\"[data-scene] [data-key='art:bolt']\")\
               .getBoundingClientRect().width > 0]",
        )
        .await;
    assert!(wash[0].as_f64().unwrap() <= 0.2, "{wash}");
    assert_eq!(wash[1], json!(true), "the artwork is drawn: {wash}");
    page.shot("heat-box-painted-flat").await;
    page.press("3").await;

    // A backend started again has the run its cache kept: the heat is
    // shown from it, and is not said to be missing.
    server.shutdown().await.unwrap();
    // On a port of its own: the old one may be another's by now.
    server = bench.start_with_pages().await;
    info = server.info().clone();
    client::post(&info, "/api/project/select", &json!({ "project": "hot" }))
        .await
        .unwrap();
    page.eval(&format!("location.href = '{}'; true", url(&info)))
        .await;
    page.wait_for("document.querySelector('[data-heat-legend] [data-verdict]') !== null")
        .await;
    let again = page.eval(SEEN).await;
    assert_eq!(again["state"], "over", "{again}");
    assert!(
        !page
            .eval("document.querySelector('[data-heat-legend]').textContent")
            .await
            .as_str()
            .unwrap()
            .contains("No dissipation has been worked out"),
    );
    // Changed since, it is what the run found before: said so, and not
    // as what is.
    client::post(
        &info,
        "/api/circuit/edit",
        &json!({ "project": "hot", "ops": [
            { "op": "set", "ref": "R5", "field": "value", "value": "15k" } ] }),
    )
    .await
    .unwrap();
    page.wait_for("document.querySelector('[data-heat-legend].stale') !== null")
        .await;
    let stale = page
        .eval("document.querySelector('[data-heat-legend]').textContent")
        .await;
    let stale = stale.as_str().unwrap();
    assert!(
        stale.contains("Stale: the circuit has changed since the run"),
        "{stale}"
    );
    assert!(
        !stale.contains("No dissipation has been worked out"),
        "{stale}"
    );
    page.shot("heat-box-hot-stale").await;
    server.shutdown().await.unwrap();
}

/// A page test that gives up waiting says what the page showed, so
/// that a failure seen once on a shared runner can be read from its
/// log: what stood where the wait looked, the page's own lines with
/// their words, and the page's text. What the page said by itself is
/// kept too, and printed when a test fails.
#[tokio::test]
async fn a_page_test_that_gives_up_waiting_says_what_the_page_showed() {
    use futures_util::FutureExt as _;

    let Some(mut browser) = Browser::start().await else {
        return;
    };
    let bench = Bench::empty();
    let server = bench.start_with_pages().await;
    let info = server.info().clone();
    let url = format!(
        "http://127.0.0.1:{}/projects#token={}",
        info.port, info.token
    );
    let mut page = browser.open(&url, 600, 400).await;
    page.wait_for("document.body !== null").await;
    // A line of the test's own, which the page leaves as it is.
    page.eval(
        "(() => { const line = document.createElement('p'); \
         line.setAttribute('role', 'status'); line.dataset.mine = ''; \
         line.textContent = 'a line of the page'; document.body.append(line); \
         console.warn('said by the page', 7); return true; })()",
    )
    .await;
    let gave_up = std::panic::AssertUnwindSafe(page.wait_for_within(
        "document.querySelector('[data-mine]').textContent === 'another line'",
        std::time::Duration::ZERO,
    ))
    .catch_unwind()
    .await
    .expect_err("the wait gives up");
    let said = gave_up.downcast_ref::<String>().unwrap();
    for part in [
        "never true: `document.querySelector('[data-mine]').textContent === 'another line'`",
        "before its first `===` stands: \"a line of the page\"",
        "the page states: p[mine]: a line of the page\n",
        "the page shows, from its top: ",
    ] {
        assert!(said.contains(part), "no `{part}` in: {said}");
    }
    assert!(
        page.said()
            .contains(&"console.warning: said by the page 7".to_owned()),
        "{:?}",
        page.said()
    );
    server.shutdown().await.unwrap();
}
