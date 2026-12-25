//! The pages, in a real browser without a window.

mod common;

use std::fs;

use common::browser::Browser;
use common::{Bench, connect, event_where, git, path};
use daudio_core::{Event, ProjectPath};
use daudio_server::projects::{Start, Versions};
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

    // A project made elsewhere appears without a reload.
    store
        .create(&ProjectPath::root(), "newcomer", &Start::Empty)
        .unwrap();
    page.wait_for(&format!("{ROWS} === 231")).await;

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
