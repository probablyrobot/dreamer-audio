//! `daudio sounds`: the library is listed without the backend, changed
//! through it, and a sound is fetched from an address only with its
//! licence, by this command's own process, from a stand-in on this
//! computer. No test asks the web for anything.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tempfile::TempDir;

struct Home {
    dir: TempDir,
}

impl Home {
    /// A projects repository with one project, the overdrive.
    fn new() -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
        };
        home.run(&["projects", "init"]).unwrap();
        home.run(&["projects", "new", "overdrive"]).unwrap();
        let fixture = format!(
            "{}/../../fixtures/circuits/overdrive.json",
            env!("CARGO_MANIFEST_DIR")
        );
        fs::copy(
            fixture,
            home.repository().join("projects/overdrive/circuit.json"),
        )
        .unwrap();
        home
    }

    fn repository(&self) -> PathBuf {
        self.dir.path().join("Devel/dreamer-audio-projects")
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_daudio"));
        command
            .env("HOME", self.dir.path())
            .env("DAUDIO_CONFIG_DIR", self.dir.path().join("config"))
            .env("DAUDIO_RUNTIME_DIR", self.dir.path().join("run"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("DAUDIO_PROJECTS")
            .env_remove("XDG_CONFIG_HOME");
        command
    }

    fn run(&self, arguments: &[&str]) -> Result<String, String> {
        let output = self.command().args(arguments).output().unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
        if output.status.success() {
            Ok(text(&output.stdout))
        } else {
            Err(text(&output.stderr))
        }
    }

    /// A file to add, outside the projects repository.
    fn file(&self, name: &str, bytes: &[u8]) -> String {
        let file = self.dir.path().join(name);
        fs::write(&file, bytes).unwrap();
        file.to_string_lossy().into_owned()
    }

    /// Runs `check` with a backend running, and stops it whatever happens.
    fn with_backend(&self, check: impl FnOnce()) {
        let mut serve = self
            .command()
            .arg("serve")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let ready = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            self.run(&["status"]).is_ok()
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert!(ready, "the backend did not start");
            check();
        }));
        let _ = self.run(&["stop"]);
        serve.wait().unwrap();
        result.unwrap();
    }

    /// Calls tools of `daudio mcp`, one after the other.
    fn tools(&self, calls: &[(&str, Value)]) -> Vec<Result<String, String>> {
        let mut child = self
            .command()
            .arg("mcp")
            .current_dir(self.repository())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut request = |id: usize, method: &str, params: Value| -> Value {
            writeln!(
                stdin,
                "{}",
                json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
            )
            .unwrap();
            stdin.flush().unwrap();
            let mut line = String::new();
            stdout.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line}"))
        };
        request(
            0,
            "initialize",
            json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": { "name": "test", "version": "0" } }),
        );
        let answers = calls
            .iter()
            .enumerate()
            .map(|(id, (name, arguments))| {
                let answer = request(
                    id + 1,
                    "tools/call",
                    json!({ "name": name, "arguments": arguments }),
                );
                let result = &answer["result"];
                let text = result["content"][0]["text"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{answer}"))
                    .to_owned();
                if result["isError"] == true {
                    Err(text)
                } else {
                    Ok(text)
                }
            })
            .collect();
        drop(stdin);
        assert!(child.wait().unwrap().success());
        answers
    }
}

/// A second of a decaying note, as a 16-bit WAV of one channel.
fn note(frequency: f64, peak: f64) -> Vec<u8> {
    let rate = 48_000_u32;
    let samples: Vec<i16> = (0..rate)
        .map(|n| {
            let t = f64::from(n) / f64::from(rate);
            (32767.0 * peak * (std::f64::consts::TAU * frequency * t).sin() * (-3.0 * t).exp())
                as i16
        })
        .collect();
    let data = samples.len() as u32 * 2;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2_u16.to_le_bytes());
    out.extend(16_u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for sample in samples {
        out.extend(sample.to_le_bytes());
    }
    out
}

/// A stand-in for a site that has sounds: it answers on this computer
/// and keeps the head of every request it got.
struct Site {
    port: u16,
    asked: Arc<Mutex<Vec<String>>>,
    /// Whether `/grand.wav` has become another file.
    changed: Arc<AtomicBool>,
}

impl Site {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let changed = Arc::new(AtomicBool::new(false));
        let (seen, other) = (asked.clone(), changed.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    head.push_str(&line);
                }
                let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                seen.lock().unwrap().push(head);
                let (status, extra, body): (u16, String, Vec<u8>) = match path.as_str() {
                    "/grand.wav" if other.load(Ordering::SeqCst) => {
                        (200, String::new(), note(220.0, 0.7))
                    }
                    "/grand.wav" => (200, String::new(), note(220.0, 0.8)),
                    "/moved.wav" => (302, "Location: /grand.wav\r\n".to_owned(), Vec::new()),
                    "/away.wav" => (
                        302,
                        "Location: http://sounds.example/piano.wav\r\n".to_owned(),
                        Vec::new(),
                    ),
                    "/page.wav" => (
                        200,
                        String::new(),
                        b"<html>a page about a piano</html>".to_vec(),
                    ),
                    _ => (404, String::new(), b"nothing here".to_vec()),
                };
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Self {
            port,
            asked,
            changed,
        }
    }

    fn address(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

/// Whether there is an ngspice to run.
fn ngspice() -> bool {
    let found = Command::new("ngspice").arg("--version").output().is_ok();
    if !found {
        assert!(
            std::env::var("DAUDIO_SIM_TESTS").as_deref() != Ok("required"),
            "DAUDIO_SIM_TESTS=required, and there is no ngspice"
        );
        eprintln!("skipped: there is no ngspice");
    }
    found
}

const PIANO: [&str; 8] = [
    "--instrument",
    "piano",
    "--capture",
    "line",
    "--licence",
    "CC-BY-4.0",
    "--by",
    "A Player",
];

#[test]
fn the_starter_set_is_listed_without_the_backend_and_changes_need_it() {
    let home = Home::new();
    let listed = home.run(&["sounds"]).unwrap();
    assert_eq!(listed.lines().count(), 12, "{listed}");
    assert!(listed.lines().all(|line| line.contains("made")), "{listed}");
    let guitars = home
        .run(&["sounds", "list", "chords", "--instrument", "guitar"])
        .unwrap();
    let names: Vec<&str> = guitars
        .lines()
        .map(|line| line.split("  ").next().unwrap())
        .collect();
    assert_eq!(names, ["guitar-single-chords", "guitar-humbucker-chords"]);
    let shown = home.run(&["sounds", "show", "bass-di"]).unwrap();
    assert!(
        shown.contains("synthesized") && shown.contains("pickup"),
        "{shown}"
    );
    let none = home.run(&["sounds", "show", "theremin"]).unwrap_err();
    assert!(none.contains("there is no sound `theremin`"), "{none}");

    let file = home.file("riff.wav", &note(110.0, 0.5));
    // The licence is asked for before the backend is.
    let refused = home
        .run(&[
            "sounds",
            "add",
            &file,
            "--instrument",
            "guitar",
            "--capture",
            "di",
            "--licence",
            "unknown",
        ])
        .unwrap_err();
    assert!(
        refused.contains("this sound is not kept: its licence is not known"),
        "{refused}"
    );
    let refused = home
        .run(&[
            "sounds",
            "add",
            &file,
            "--instrument",
            "guitar",
            "--capture",
            "di",
            "--licence",
            "own",
        ])
        .unwrap_err();
    assert!(refused.contains("the backend is not running"), "{refused}");
    let refused = home.run(&["sounds", "remove", "theremin"]).unwrap_err();
    assert!(
        refused.contains("there is no sound `theremin`"),
        "{refused}"
    );
}

#[test]
fn a_sound_is_added_fetched_with_its_licence_played_lost_and_fetched_again() {
    let home = Home::new();
    let site = Site::start();
    let kept = home.repository().join("sounds");
    home.with_backend(|| {
        // A guitar, straight in, from a file.
        let file = home.file("Take 3.wav", &note(110.0, 0.5));
        let added = home
            .run(&[
                "sounds",
                "add",
                &file,
                "--name",
                "my-strat",
                "--instrument",
                "guitar",
                "--capture",
                "di",
                "--licence",
                "own",
                "--full-scale",
                "400mV",
            ])
            .unwrap();
        assert!(added.starts_with("added my-strat  guitar, di"), "{added}");
        assert!(
            added.contains("note: the source behind it is a pickup"),
            "{added}"
        );

        // Without a licence nothing is fetched: the site is not asked.
        let address = site.address("/grand.wav");
        let refused = home
            .run(&[
                "sounds",
                "fetch",
                &address,
                "--instrument",
                "piano",
                "--capture",
                "line",
                "--licence",
                "unknown",
            ])
            .unwrap_err();
        assert!(
            refused.contains("this sound is not kept: its licence is not known"),
            "{refused}"
        );
        let refused = home
            .run(&[
                "sounds",
                "fetch",
                &address,
                "--instrument",
                "piano",
                "--capture",
                "line",
                "--licence",
                "CC-BY-4.0",
            ])
            .unwrap_err();
        assert!(
            refused.contains("CC-BY-4.0 wants whoever made the sound named"),
            "{refused}"
        );
        // Nor from an address that is not one to ask.
        for (wrong, said) in [
            ("http://sounds.example/piano.wav", "is plain http"),
            ("file:///etc/passwd", "is not an address"),
        ] {
            let refused = home
                .run(&[&["sounds", "fetch", wrong][..], &PIANO].concat())
                .unwrap_err();
            assert!(refused.contains(said), "{refused}");
        }
        assert_eq!(site.asked().len(), 0, "{:?}", site.asked());

        // With one it is, and its record says where from, when and what.
        let added = home
            .run(&[&["sounds", "fetch", &address][..], &PIANO].concat())
            .unwrap();
        assert!(added.starts_with("added grand  piano, line"), "{added}");
        let shown: Value =
            serde_json::from_str(&home.run(&["sounds", "show", "grand", "--json"]).unwrap())
                .unwrap();
        assert_eq!(shown["from"], address.as_str());
        assert_eq!(shown["licence"], "CC-BY-4.0");
        assert_eq!(shown["by"], "A Player");
        assert_eq!(shown["source"]["kind"], "line");
        assert_eq!(shown["hash"].as_str().unwrap().len(), 64);
        assert_eq!(shown["added"].as_str().unwrap().len(), 10);
        assert_eq!(fs::read(kept.join("grand.wav")).unwrap(), note(220.0, 0.8));
        // The request carried nothing but itself.
        let asked = site.asked();
        assert_eq!(asked.len(), 1);
        let head = asked[0].to_lowercase();
        assert!(head.starts_with("get /grand.wav "), "{head}");
        for name in ["authorization", "cookie", "x-api-key", "referer"] {
            assert!(!head.contains(name), "{head}");
        }
        let home_name = home.dir.path().to_string_lossy().to_lowercase();
        assert!(!head.contains(&home_name), "{head}");

        // What is not sound is not kept, and a redirect away from here
        // is not followed; one within the site is.
        for (path, said) in [
            ("/page.wav", "neither a WAV nor a FLAC file"),
            ("/absent.wav", "answered 404"),
            ("/away.wav", "redirects where a sound is not fetched from"),
        ] {
            let refused = home
                .run(
                    &[
                        &["sounds", "fetch", &site.address(path), "--name", "other"][..],
                        &PIANO,
                    ]
                    .concat(),
                )
                .unwrap_err();
            assert!(refused.contains(said), "{path}: {refused}");
        }
        home.run(
            &[
                &[
                    "sounds",
                    "fetch",
                    &site.address("/moved.wav"),
                    "--name",
                    "moved",
                ][..],
                &PIANO,
            ]
            .concat(),
        )
        .unwrap();
        assert!(home.run(&["sounds", "show", "other"]).is_err());
        let held = home.repository().join(".cache/fetched");
        assert!(!held.exists() || fs::read_dir(&held).unwrap().next().is_none());

        // The tools say the same as the commands.
        let said = home.tools(&[
            ("sounds_list", json!({ "instrument": "piano" })),
            ("sounds_show", json!({ "name": "my-strat" })),
            (
                "sounds_add",
                json!({ "file": file, "instrument": "guitar", "capture": "di", "licence": "" }),
            ),
            (
                "sounds_copy",
                json!({ "project": "overdrive", "name": "my-strat" }),
            ),
        ]);
        assert_eq!(
            said[0].as_deref().unwrap().trim_end(),
            home.run(&["sounds", "list", "--instrument", "piano"])
                .unwrap()
        );
        assert_eq!(
            said[1].as_deref().unwrap().trim_end(),
            home.run(&["sounds", "show", "my-strat"]).unwrap()
        );
        assert!(
            said[2]
                .as_ref()
                .unwrap_err()
                .contains("its licence is not known"),
            "{:?}",
            said[2]
        );
        assert_eq!(
            said[3].as_deref().unwrap(),
            "overdrive: audio/my-strat.wav\n"
        );
        assert!(
            home.repository()
                .join("projects/overdrive/audio/my-strat.wav")
                .is_file()
        );

        // Each plays through the overdrive.
        if ngspice() {
            for name in ["my-strat", "grand", "guitar-single-notes"] {
                let settings = json!({ "name": name, "kind": "render", "time": "0.3s",
                    "signal": { "kind": "sound", "name": name } })
                .to_string();
                let said = home
                    .run(&[
                        "sim",
                        "--project",
                        "overdrive",
                        "run",
                        "--settings",
                        &settings,
                    ])
                    .unwrap();
                assert!(said.contains(&format!("the sound `{name}`")), "{said}");
            }
            let heard = home
                .run(&["play", "--project", "overdrive", "list"])
                .unwrap();
            assert!(heard.contains("of the sound grand,"), "{heard}");
        }

        // The file is lost, as on another computer that has the records
        // and not the files: it is fetched again and is the same.
        fs::remove_file(kept.join("grand.wav")).unwrap();
        let listed = home.run(&["sounds", "list", "grand"]).unwrap();
        assert!(
            listed
                .lines()
                .next()
                .unwrap()
                .contains("its file is not here"),
            "{listed}"
        );
        let back = home.run(&["sounds", "get", "grand"]).unwrap();
        assert!(back.contains("its file is back"), "{back}");
        assert_eq!(fs::read(kept.join("grand.wav")).unwrap(), note(220.0, 0.8));
        let refused = home.run(&["sounds", "get", "grand"]).unwrap_err();
        assert!(refused.contains("is here already"), "{refused}");
        // What is there now is another file: not kept.
        fs::remove_file(kept.join("grand.wav")).unwrap();
        site.changed.store(true, Ordering::SeqCst);
        let refused = home.run(&["sounds", "get", "grand"]).unwrap_err();
        assert!(
            refused.contains("is not the file its record was made from"),
            "{refused}"
        );
        assert!(!kept.join("grand.wav").exists());
        // One that was added from a file is asked for as a file.
        fs::remove_file(kept.join("my-strat.wav")).unwrap();
        let refused = home.run(&["sounds", "get", "my-strat"]).unwrap_err();
        assert!(
            refused.contains("give that file with `--file`"),
            "{refused}"
        );
        home.run(&["sounds", "get", "my-strat", "--file", &file])
            .unwrap();

        // What the generator makes is kept as a sound; a sound is removed
        // to the trash.
        let made = home
            .run(&[
                "sounds",
                "make",
                "low-e",
                r#"{"kind": "generator", "wave": "pluck", "note": "E2", "level": "200mV"}"#,
                "--time",
                "1s",
            ])
            .unwrap();
        assert!(made.starts_with("added low-e  test, made"), "{made}");
        // Called something else: its record and its file, by the command
        // and by the tool.
        assert_eq!(
            home.run(&["sounds", "rename", "low-e", "low-e-pluck"])
                .unwrap(),
            "low-e is now low-e-pluck (sounds/low-e-pluck.wav)"
        );
        assert!(kept.join("low-e-pluck.wav").is_file());
        assert!(!kept.join("low-e.wav").exists());
        assert!(home.run(&["sounds", "show", "low-e"]).is_err());
        let told = home.tools(&[(
            "sounds_rename",
            json!({ "name": "low-e-pluck", "to": "low-e" }),
        )]);
        assert_eq!(
            told[0].as_deref().map(str::trim_end),
            Ok("low-e-pluck is now low-e (sounds/low-e.wav)")
        );
        let refused = home
            .run(&["sounds", "rename", "piano", "grand"])
            .unwrap_err();
        assert!(refused.contains("comes with the app"), "{refused}");
        let removed = home.run(&["sounds", "remove", "my-strat"]).unwrap();
        assert!(removed.starts_with("removed my-strat"), "{removed}");
        assert!(!kept.join("my-strat.wav").exists());
        assert_eq!(
            fs::read_dir(home.repository().join(".trash/sounds"))
                .unwrap()
                .count(),
            2
        );
    });
}
