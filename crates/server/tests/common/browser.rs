//! A headless browser for page tests, driven over the DevTools protocol.
//! It has its own profile in a temporary directory and opens no window.
//!
//! The browser is `DAUDIO_CHROME`, or a Chrome or Chromium found in the
//! usual places. Without one the page tests are skipped with a note,
//! unless `DAUDIO_PAGE_TESTS=required`, as it is in CI.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::Message;

use super::Socket;

fn program() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("DAUDIO_CHROME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(named));
    }
    let fixed = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ];
    let named = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
    ];
    let on_path = std::env::var_os("PATH").into_iter().flat_map(|path| {
        let directories: Vec<PathBuf> = std::env::split_paths(&path).collect();
        named
            .iter()
            .flat_map(move |name| {
                directories
                    .clone()
                    .into_iter()
                    .map(move |dir| dir.join(name))
            })
            .collect::<Vec<_>>()
    });
    fixed
        .iter()
        .map(PathBuf::from)
        .chain(on_path)
        .find(|candidate| candidate.is_file())
}

pub struct Browser {
    child: Child,
    socket: Socket,
    next_id: u64,
    /// What the pages said by themselves since the browser started,
    /// the newest last: their console, what was thrown and not caught,
    /// and what the browser logged of them, as a request that failed.
    /// A test that fails prints them.
    said: VecDeque<String>,
    _profile: TempDir,
}

/// How many lines of what the pages said are kept, and how long a line.
const SAID: usize = 40;
const SAID_LONG: usize = 400;

/// A line for what a page said by itself, out of an event of the
/// browser's; `None` for an event that is none of that.
fn said_by(event: &Value) -> Option<String> {
    let params = &event["params"];
    let line = match event["method"].as_str()? {
        "Runtime.consoleAPICalled" => {
            let words: Vec<String> = params["args"]
                .as_array()?
                .iter()
                .map(|one| match (&one["value"], &one["description"]) {
                    (Value::String(text), _) | (_, Value::String(text)) => text.clone(),
                    (Value::Null, _) => one["type"].as_str().unwrap_or("?").to_owned(),
                    (value, _) => value.to_string(),
                })
                .collect();
            format!(
                "console.{}: {}",
                params["type"].as_str().unwrap_or("log"),
                words.join(" ")
            )
        }
        "Runtime.exceptionThrown" => {
            let thrown = &params["exceptionDetails"];
            format!(
                "not caught: {} {}",
                thrown["text"].as_str().unwrap_or(""),
                thrown["exception"]["description"].as_str().unwrap_or("")
            )
        }
        "Log.entryAdded" => {
            let entry = &params["entry"];
            format!(
                "the browser, {}: {} {}",
                entry["level"].as_str().unwrap_or(""),
                entry["text"].as_str().unwrap_or(""),
                entry["url"].as_str().unwrap_or("")
            )
        }
        _ => return None,
    };
    Some(line.chars().take(SAID_LONG).collect())
}

/// One open page.
pub struct Page<'a> {
    browser: &'a mut Browser,
    session: String,
}

impl Browser {
    /// Starts the browser, or returns `None` where there is none and the
    /// page tests are not required.
    pub async fn start() -> Option<Self> {
        let Some(program) = program() else {
            let required = std::env::var("DAUDIO_PAGE_TESTS").is_ok_and(|v| v == "required");
            assert!(
                !required,
                "page tests are required, but no Chrome or Chromium was found"
            );
            eprintln!("skipped: no Chrome or Chromium for the page test (set DAUDIO_CHROME)");
            return None;
        };
        let profile = TempDir::new().unwrap();
        let mut command = Command::new(program);
        command
            .arg("--headless=new")
            .arg("--remote-debugging-port=0")
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-sync",
                // No graphics card is asked for, here or in CI: what a
                // page draws in three dimensions is drawn by the
                // processor (SwiftShader), the same everywhere.
                "--use-angle=swiftshader",
                "--enable-unsafe-swiftshader",
                "--ignore-gpu-blocklist",
                // A page that plays sound is never heard, and may play only
                // after a click, as in a pane.
                "--mute-audio",
                // A sound input that is no microphone: the browser's own
                // stand-in, given without asking anybody.
                "--use-fake-device-for-media-stream",
                "--use-fake-ui-for-media-stream",
                "--autoplay-policy=document-user-activation-required",
                // Nothing of the user's is asked for: no keychain, no store.
                "--use-mock-keychain",
                "--password-store=basic",
                "about:blank",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // A CI container has no user namespace for the sandbox.
        if std::env::var_os("CI").is_some() {
            command.arg("--no-sandbox");
        }
        let mut child = command.spawn().expect("the browser starts");

        // It says where it listens on its error stream.
        let stderr = child.stderr.take().unwrap();
        let (found, address) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(url) = line.strip_prefix("DevTools listening on ") {
                    let _ = found.send(url.trim().to_owned());
                }
            }
        });
        let Ok(url) = address.recv_timeout(Duration::from_secs(30)) else {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the browser did not say where it listens");
        };
        let (socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
        Some(Self {
            child,
            socket,
            next_id: 0,
            said: VecDeque::new(),
            _profile: profile,
        })
    }

    async fn call(&mut self, session: Option<&str>, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = json!(session);
        }
        self.socket
            .send(Message::Text(message.to_string().into()))
            .await
            .unwrap();
        loop {
            let wait = tokio::time::timeout(Duration::from_secs(30), self.socket.next());
            let Some(Ok(Message::Text(text))) = wait.await.expect("the browser answers") else {
                panic!("the browser closed the connection during {method}");
            };
            let answer: Value = serde_json::from_str(&text).unwrap();
            if answer["id"] == json!(id) {
                assert!(
                    answer.get("error").is_none(),
                    "{method}: {}",
                    answer["error"]
                );
                return answer["result"].clone();
            }
            if let Some(line) = said_by(&answer) {
                if self.said.len() == SAID {
                    self.said.pop_front();
                }
                self.said.push_back(line);
            }
        }
    }

    /// Opens `url` in a new page `width` by `height` CSS pixels.
    pub async fn open(&mut self, url: &str, width: u32, height: u32) -> Page<'_> {
        let target = self
            .call(None, "Target.createTarget", json!({ "url": "about:blank" }))
            .await;
        let attached = self
            .call(
                None,
                "Target.attachToTarget",
                json!({ "targetId": target["targetId"], "flatten": true }),
            )
            .await;
        let session = attached["sessionId"].as_str().unwrap().to_owned();
        let mut page = Page {
            browser: self,
            session,
        };
        page.call(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false }),
        )
        .await;
        page.call(
            "Emulation.setFocusEmulationEnabled",
            json!({ "enabled": true }),
        )
        .await;
        // What the page says by itself is kept for a test that fails.
        page.call("Runtime.enable", json!({})).await;
        page.call("Log.enable", json!({})).await;
        page.call("Page.navigate", json!({ "url": url })).await;
        page
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // A test that failed: what its pages said by themselves, which
        // is often why.
        if std::thread::panicking() && !self.said.is_empty() {
            eprintln!("what the pages said by themselves, the newest last:");
            for line in &self.said {
                eprintln!("  {line}");
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Page<'_> {
    async fn call(&mut self, method: &str, params: Value) -> Value {
        let session = self.session.clone();
        self.browser.call(Some(&session), method, params).await
    }

    /// The value of a JavaScript expression in the page. A promise is
    /// waited for; an exception fails the test.
    pub async fn eval(&mut self, expression: &str) -> Value {
        let result = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": expression, "awaitPromise": true, "returnByValue": true }),
            )
            .await;
        assert!(
            result.get("exceptionDetails").is_none(),
            "`{expression}` threw: {}",
            result["exceptionDetails"]
        );
        result["result"]["value"].clone()
    }

    /// Waits until the expression is true.
    pub async fn wait_for(&mut self, expression: &str) {
        self.wait_for_within(expression, Duration::from_secs(15))
            .await;
    }

    /// Waits so long for the expression to be true: for what the page
    /// shows of something whose time is not the page's, as a model held
    /// to ngspice, which takes what the circuit and the computer take.
    pub async fn wait_for_within(&mut self, expression: &str, within: Duration) {
        let started = Instant::now();
        loop {
            // The page may be between documents; that is not yet a failure.
            let result = self
                .call(
                    "Runtime.evaluate",
                    json!({ "expression": expression, "awaitPromise": true, "returnByValue": true }),
                )
                .await;
            if result["result"]["value"] == json!(true) {
                return;
            }
            if started.elapsed() > within {
                let shown = self.shown(expression).await;
                panic!("never true: `{expression}`\nlast answer: {result}\n{shown}");
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// What the pages said by themselves so far, the newest last.
    #[allow(dead_code)]
    pub fn said(&self) -> Vec<String> {
        self.browser.said.iter().cloned().collect()
    }

    /// What the page shows now, for a wait that gave up: what stands
    /// before the first `===` of what was waited for, which is most
    /// often the very thing that was not as expected; every line of
    /// the page that states something (a status, a lamp) with its
    /// words; and the page's text from its top.
    async fn shown(&mut self, expression: &str) -> String {
        let mut shown = String::new();
        if let Some((left, _)) = expression.split_once(" === ") {
            // It may be no expression by itself, and is left out then.
            let now = self
                .call(
                    "Runtime.evaluate",
                    json!({ "expression": left, "awaitPromise": true, "returnByValue": true }),
                )
                .await;
            if now.get("exceptionDetails").is_none() {
                shown.push_str(&format!(
                    "before its first `===` stands: {}\n",
                    now["result"].get("value").unwrap_or(&Value::Null)
                ));
            }
        }
        let lines = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": STATED, "returnByValue": true }),
            )
            .await;
        for line in lines["result"]["value"].as_array().into_iter().flatten() {
            shown.push_str(&format!(
                "the page states: {}\n",
                line.as_str().unwrap_or("")
            ));
        }
        let seen = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": "document.body ? document.body.innerText.slice(0, 1500) : ''",
                        "returnByValue": true }),
            )
            .await;
        shown.push_str(&format!(
            "the page shows, from its top: {}",
            seen["result"].get("value").unwrap_or(&Value::Null)
        ));
        shown
    }

    /// Presses and releases a key, as a keyboard does.
    pub async fn press(&mut self, key: &str) {
        let (code, number) = match key {
            "ArrowDown" => ("ArrowDown", 40),
            "ArrowUp" => ("ArrowUp", 38),
            "ArrowLeft" => ("ArrowLeft", 37),
            "ArrowRight" => ("ArrowRight", 39),
            "Enter" => ("Enter", 13),
            "Escape" => ("Escape", 27),
            "Home" => ("Home", 36),
            "End" => ("End", 35),
            "/" => ("Slash", 191),
            "f" => ("KeyF", 70),
            "s" => ("KeyS", 83),
            "b" => ("KeyB", 66),
            "x" => ("KeyX", 88),
            "c" => ("KeyC", 67),
            "e" => ("KeyE", 69),
            "h" => ("KeyH", 72),
            "o" => ("KeyO", 79),
            "v" => ("KeyV", 86),
            "r" => ("KeyR", 82),
            "g" => ("KeyG", 71),
            "l" => ("KeyL", 76),
            "k" => ("KeyK", 75),
            "1" => ("Digit1", 49),
            "3" => ("Digit3", 51),
            "[" => ("BracketLeft", 219),
            "]" => ("BracketRight", 221),
            other => panic!("no key `{other}` in the test keyboard"),
        };
        for kind in ["rawKeyDown", "keyUp"] {
            self.call(
                "Input.dispatchKeyEvent",
                json!({
                    "type": kind,
                    "key": key,
                    "code": code,
                    "windowsVirtualKeyCode": number,
                    "nativeVirtualKeyCode": number,
                }),
            )
            .await;
        }
    }

    /// Makes the page `width` by `height` CSS pixels.
    pub async fn resize(&mut self, width: u32, height: u32) {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false }),
        )
        .await;
        // Two frames: one lays the page out again, one draws what
        // watches its size.
        self.eval(
            "new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))",
        )
        .await;
    }

    /// A picture of the whole page, however long, where pictures are
    /// kept.
    pub async fn shot_whole(&mut self, name: &str) {
        let Some(directory) = std::env::var_os("DAUDIO_PAGE_SHOTS") else {
            return;
        };
        let shot = self
            .call(
                "Page.captureScreenshot",
                json!({ "format": "png", "captureBeyondViewport": true }),
            )
            .await;
        let file = PathBuf::from(directory).join(format!("{name}.png"));
        std::fs::write(file, base64(shot["data"].as_str().unwrap())).unwrap();
    }

    /// Types text into whatever has the focus.
    pub async fn type_text(&mut self, text: &str) {
        self.call("Input.insertText", json!({ "text": text })).await;
    }

    /// The middle of the first element matching the selector, once it
    /// has stopped moving: a page that is still laying itself out, or a
    /// canvas that sets its view on its next frame, has the element
    /// somewhere else a moment later, and a mouse sent to where it was
    /// misses it. Two frames apart it must be in the same place, and
    /// they are frames the browser really drew: a page sets its view on
    /// its next frame, and on a busy computer that frame can be long in
    /// coming. A timer standing in for it would find the element twice
    /// where it was, call it still, and send the mouse to a place the
    /// element leaves a moment later.
    async fn middle_of(&mut self, selector: &str, into_view: bool) -> Value {
        let quoted = serde_json::to_string(selector).unwrap();
        let scroll = if into_view {
            "e.scrollIntoView({ block: 'nearest' });"
        } else {
            ""
        };
        let expression = format!(
            "(async () => {{ const e = document.querySelector({quoted}); if (!e) return null; \
             {scroll} const frame = () => new Promise((done) => requestAnimationFrame(done)); \
             const at = () => {{ const r = e.getBoundingClientRect(); \
               return [r.x + r.width / 2, r.y + r.height / 2]; }}; \
             let was = at(); \
             for (let tries = 0; tries < 40; tries += 1) {{ \
               await frame(); await frame(); const now = at(); \
               if (now[0] === was[0] && now[1] === was[1]) return now; was = now; }} \
             return was; }})()"
        );
        let at = self.eval(&expression).await;
        assert!(at.is_array(), "nothing matches `{selector}`");
        at
    }

    /// Where the mouse goes to press the first element matching the
    /// selector, brought into view: for a press and a release with
    /// something between them (`mouse`).
    #[allow(dead_code)]
    pub async fn place_of(&mut self, selector: &str) -> [f64; 2] {
        let at = self.middle_of(selector, true).await;
        [at[0].as_f64().unwrap(), at[1].as_f64().unwrap()]
    }

    /// Clicks the middle of the first element matching the selector, with
    /// the mouse.
    pub async fn click(&mut self, selector: &str) {
        let at = self.middle_of(selector, true).await;
        for kind in ["mousePressed", "mouseReleased"] {
            self.call(
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": at[0], "y": at[1], "button": "left", "clickCount": 1 }),
            )
            .await;
        }
    }

    /// Presses the mouse's button at one place, moves it to another in a
    /// few steps and lets go: a drag, or a click where the two are one.
    pub async fn drag(&mut self, from: [f64; 2], to: [f64; 2]) {
        let event = |kind: &str, at: [f64; 2], held: u8| {
            json!({ "type": kind, "x": at[0], "y": at[1], "button": "left",
                    "buttons": held, "clickCount": 1 })
        };
        self.call("Input.dispatchMouseEvent", event("mousePressed", from, 1))
            .await;
        if from != to {
            for step in 1..=4 {
                let part = f64::from(step) / 4.0;
                let at = [
                    from[0] + (to[0] - from[0]) * part,
                    from[1] + (to[1] - from[1]) * part,
                ];
                self.call("Input.dispatchMouseEvent", event("mouseMoved", at, 1))
                    .await;
            }
        }
        self.call("Input.dispatchMouseEvent", event("mouseReleased", to, 0))
            .await;
    }

    /// Saves a picture of the page as `NAME.png` in the directory
    /// `DAUDIO_PAGE_SHOTS` names; does nothing when it is not set. For
    /// looking at what a test saw.
    pub async fn shot(&mut self, name: &str) {
        let Some(directory) = std::env::var_os("DAUDIO_PAGE_SHOTS") else {
            return;
        };
        let shot = self
            .call("Page.captureScreenshot", json!({ "format": "png" }))
            .await;
        let file = PathBuf::from(directory).join(format!("{name}.png"));
        std::fs::write(file, base64(shot["data"].as_str().unwrap())).unwrap();
    }

    /// Moves the mouse to the middle of the first element matching the
    /// selector.
    pub async fn hover(&mut self, selector: &str) {
        let at = self.middle_of(selector, false).await;
        self.call(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": at[0], "y": at[1] }),
        )
        .await;
    }

    /// Moves the mouse to a point on the first path matching the selector,
    /// `along` of the way down it: the middle of a wire's box need not be
    /// on the wire.
    pub async fn hover_on_path(&mut self, selector: &str, along: f64) {
        let quoted = serde_json::to_string(selector).unwrap();
        let at = self
            .eval(&format!(
                "(() => {{ const e = document.querySelector({quoted}); if (!e) return null; \
                 const p = e.getPointAtLength(e.getTotalLength() * {along}); \
                 const m = e.getScreenCTM(); \
                 return [p.x * m.a + p.y * m.c + m.e, p.x * m.b + p.y * m.d + m.f]; }})()"
            ))
            .await;
        assert!(at.is_array(), "nothing matches `{selector}`");
        self.call(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": at[0], "y": at[1] }),
        )
        .await;
    }

    pub async fn reload(&mut self) {
        self.call("Page.reload", json!({})).await;
    }

    /// Runs a script in every document this page loads from now on,
    /// before any script of the document's own.
    #[allow(dead_code)]
    pub async fn before_load(&mut self, script: &str) {
        // The page's own part of the protocol has to be on for this.
        self.call("Page.enable", json!({})).await;
        self.call(
            "Page.addScriptToEvaluateOnNewDocument",
            json!({ "source": script }),
        )
        .await;
    }

    /// One thing a mouse does: `mousePressed`, `mouseMoved` or
    /// `mouseReleased` at a place, with the left button held or not.
    #[allow(dead_code)]
    pub async fn mouse(&mut self, kind: &str, at: [f64; 2], held: bool) {
        self.call(
            "Input.dispatchMouseEvent",
            json!({ "type": kind, "x": at[0], "y": at[1], "button": "left",
                    "buttons": u8::from(held), "clickCount": 1 }),
        )
        .await;
    }
}

/// Decodes standard base64, which is how the browser sends a picture.
fn base64(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for symbol in text.bytes() {
        let value = match symbol {
            b'A'..=b'Z' => symbol - b'A',
            b'a'..=b'z' => symbol - b'a' + 26,
            b'0'..=b'9' => symbol - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    bytes
}

/// Every line of a page that states something and is not empty: what
/// has the role of a status or an alert, a lamp, or a line a pane
/// calls its state. Each with the names it is found by and its words.
const STATED: &str = r"[...document.querySelectorAll('[role=status], [role=alert], .lamp, [data-state]')]
  .filter((one) => one.textContent.trim() !== '')
  .map((one) => `${one.tagName.toLowerCase()}[${Object.keys(one.dataset).join(',')}]${one.dataset.lamp ? ` (${one.dataset.lamp})` : ''}: ${one.textContent.trim().slice(0, 300)}`)";
