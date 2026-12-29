//! `daudio enclosure art generate`: pictures for a box from an image
//! model, kept as candidates. No test asks a real provider and none
//! needs a key: each provider is a stand-in on this computer that
//! answers with the files of `fixtures/images/` and keeps what it was
//! sent. The box is one made up here, and none of the program's own.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use serde_json::{Value, json};
use tempfile::TempDir;

/// Keys made for the tests: no provider knows them.
const OPENAI_KEY: &str = "test-openai-key-91c4e07ab3";
const BFL_KEY: &str = "test-bfl-key-2d6f8a15c9";

fn fixture_bytes(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../../fixtures/images/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn fixture(name: &str) -> String {
    String::from_utf8(fixture_bytes(&format!("{name}.json"))).unwrap()
}

/// What a stand-in was sent.
#[derive(Debug, Clone)]
struct Sent {
    method: String,
    path: String,
    /// The `Authorization` header, and the `x-key` one.
    bearer: Option<String>,
    key: Option<String>,
    body: Value,
}

/// A stand-in for a provider: an HTTP server on this computer.
struct Provider {
    port: u16,
    sent: Arc<Mutex<Vec<Sent>>>,
}

type Answer = (u16, Vec<u8>);

impl Provider {
    /// Answers each request with what `answer` gives for it and for its
    /// own address: a status and a body.
    fn start(answer: impl Fn(&Sent, &str, usize) -> Answer + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let sent = Arc::new(Mutex::new(Vec::new()));
        let seen = sent.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    continue;
                }
                let mut words = first.split(' ');
                let method = words.next().unwrap_or_default().to_owned();
                let path = words.next().unwrap_or_default().to_owned();
                let (mut length, mut key, mut bearer) = (0, None, None);
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':') {
                        match name.to_lowercase().as_str() {
                            "content-length" => length = value.trim().parse().unwrap_or(0),
                            "x-key" => key = Some(value.trim().to_owned()),
                            "authorization" => bearer = Some(value.trim().to_owned()),
                            _ => {}
                        }
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                let request = Sent {
                    method,
                    path,
                    bearer,
                    key,
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                };
                let before = seen.lock().unwrap().len();
                let (status, bytes) = answer(&request, &base, before);
                seen.lock().unwrap().push(request);
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: \
                     {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&bytes);
            }
        });
        Self { port, sent }
    }

    /// OpenAI as its documentation has it: as many pictures as asked
    /// for, in base64.
    fn openai() -> Self {
        Self::start(|sent, _, _| {
            if !matches!(
                sent.path.as_str(),
                "/v1/images/generations" | "/v1/images/edits"
            ) {
                return (404, b"{}".to_vec());
            }
            let picture =
                base64::engine::general_purpose::STANDARD.encode(fixture_bytes("picture.png"));
            let mut answer: Value = serde_json::from_str(&fixture("openai-made")).unwrap();
            let one = json!({ "b64_json": picture });
            let count = sent.body["n"].as_u64().unwrap_or(1) as usize;
            answer["data"] = Value::Array(vec![one; count]);
            (200, answer.to_string().into_bytes())
        })
    }

    /// Black Forest Labs as its documentation has it: a task for each
    /// request, pending the first time it is asked after and ready the
    /// next, and the picture at the address the task gives.
    fn bfl() -> Self {
        let asked = Mutex::new(0);
        Self::start(move |sent, base, _| {
            let said = |name: &str| fixture(name).replace("BASE", base).into_bytes();
            match (sent.method.as_str(), sent.path.as_str()) {
                ("POST", "/v1/flux-3.1-image" | "/v1/flux-3-image") => (200, said("bfl-submitted")),
                ("GET", path) if path.starts_with("/v1/get_result?id=") => {
                    let mut asked = asked.lock().unwrap();
                    *asked += 1;
                    if *asked == 1 {
                        (200, said("bfl-pending"))
                    } else {
                        (200, said("bfl-ready"))
                    }
                }
                ("GET", path) if path.starts_with("/delivery/") => {
                    (200, fixture_bytes("picture.png"))
                }
                _ => (404, b"{}".to_vec()),
            }
        })
    }

    /// A provider that answers everything with one status and one file.
    fn saying(status: u16, name: &'static str) -> Self {
        Self::start(move |_, base, _| (status, fixture(name).replace("BASE", base).into_bytes()))
    }

    fn address(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }
}

struct Home {
    dir: TempDir,
    /// What is in the environment besides the usual.
    with: Vec<(&'static str, String)>,
}

/// What a command printed, and whether it succeeded.
struct Ran {
    ok: bool,
    out: String,
    err: String,
}

/// What a tool answered: whether it was an error, its words, and how
/// many pictures came with them.
struct Told {
    error: bool,
    text: String,
    pictures: usize,
}

impl Home {
    /// A projects repository with one project, `heron`, whose box is an
    /// extrusion of a size made up here with three controls, a switch
    /// and a lamp on its top.
    fn new() -> Self {
        let home = Self {
            dir: TempDir::new().unwrap(),
            with: Vec::new(),
        };
        for arguments in [
            &["projects", "init"][..],
            &["projects", "new", "heron"],
            &[
                "enclosure",
                "shape",
                "extrusion",
                "110x80x42",
                "--thickness",
                "2",
            ],
            &[
                "enclosure",
                "material",
                "AL-EXTRUDED",
                "--finish",
                "anodised",
            ],
            &[
                "enclosure",
                "place",
                "depth",
                "top",
                "25,28",
                "--kind",
                "control",
            ],
            &[
                "enclosure",
                "place",
                "tone",
                "top",
                "55,28",
                "--kind",
                "control",
            ],
            &[
                "enclosure",
                "place",
                "level",
                "top",
                "85,28",
                "--kind",
                "control",
            ],
            &[
                "enclosure",
                "place",
                "mode",
                "top",
                "55,60",
                "--kind",
                "switch",
            ],
            &["enclosure", "place", "on", "top", "85,60", "--kind", "lamp"],
            &[
                "enclosure",
                "art",
                "brief",
                "--said",
                "a grey heron standing in reeds at dusk",
                "--dominant",
                "blue",
            ],
        ] {
            let ran = home.on(arguments);
            assert!(ran.ok, "{arguments:?}: {}", ran.err);
        }
        home
    }

    fn with(mut self, name: &'static str, value: &str) -> Self {
        self.with.push((name, value.to_owned()));
        self
    }

    fn project(&self) -> PathBuf {
        self.dir
            .path()
            .join("Devel/dreamer-audio-projects/projects/heron")
    }

    fn kept(&self) -> String {
        fs::read_to_string(self.project().join("enclosure.json")).unwrap()
    }

    /// The pictures in the project's `art/`.
    fn pictures(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.project().join("art"))
            .map(|entries| {
                entries
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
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
        // Never the user's own keys, and never a real provider.
        for name in [
            "OPENAI_API_KEY",
            "BFL_API_KEY",
            "DAUDIO_OPENAI_URL",
            "DAUDIO_BFL_URL",
        ] {
            command.env_remove(name);
        }
        for (name, value) in &self.with {
            command.env(name, value);
        }
        command
    }

    fn run(&self, arguments: &[&str]) -> Ran {
        let output = self.command().args(arguments).output().unwrap();
        Ran {
            ok: output.status.success(),
            out: String::from_utf8_lossy(&output.stdout).into_owned(),
            err: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    /// A command on the home's one project: no backend is running to
    /// say which is selected.
    fn on(&self, arguments: &[&str]) -> Ran {
        if arguments[0] == "projects" {
            return self.run(arguments);
        }
        let mut all = arguments.to_vec();
        all.extend(["--project", "heron"]);
        self.run(&all)
    }

    /// Asks `daudio mcp` for its tools and calls some: the names of the
    /// tools, what each call said, and everything that was printed.
    fn tools(&self, calls: &[(&str, Value)]) -> (Vec<String>, Vec<Told>, String) {
        let mut child = self
            .command()
            .arg("mcp")
            .current_dir(self.dir.path().join("Devel/dreamer-audio-projects"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut all = String::new();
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
            all.push_str(&line);
            serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line}"))
        };
        request(
            0,
            "initialize",
            json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": { "name": "test", "version": "0" } }),
        );
        let listed = request(1, "tools/list", json!({}));
        let names = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect();
        let answers = calls
            .iter()
            .enumerate()
            .map(|(id, (name, arguments))| {
                let mut arguments = arguments.clone();
                arguments["project"] = json!("heron");
                let answer = request(
                    id + 2,
                    "tools/call",
                    json!({ "name": name, "arguments": arguments }),
                );
                let Some(content) = answer["result"]["content"].as_array() else {
                    return Told {
                        error: true,
                        text: answer["error"]["message"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                        pictures: 0,
                    };
                };
                Told {
                    error: answer["result"]["isError"] == true,
                    text: content
                        .iter()
                        .filter_map(|part| part["text"].as_str())
                        .collect::<Vec<_>>()
                        .join(""),
                    pictures: content
                        .iter()
                        .filter(|part| part["type"] == "image")
                        .count(),
                }
            })
            .collect();
        drop(stdin);
        let mut err = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        assert!(child.wait().unwrap().success());
        all.push_str(&err);
        (names, answers, all)
    }
}

const NO_KEY: &str = "daudio: no image model can be asked: put a key in OPENAI_API_KEY (OpenAI) \
    or BFL_API_KEY (Black Forest Labs), in the environment `daudio` is started from. Nothing \
    was sent\n";

#[test]
fn without_a_key_every_command_says_so_and_nothing_is_sent() {
    let openai = Provider::openai();
    let bfl = Provider::bfl();
    let home = Home::new()
        .with("DAUDIO_OPENAI_URL", &openai.address())
        .with("DAUDIO_BFL_URL", &bfl.address());
    let before = home.kept();
    for arguments in [
        &["enclosure", "art", "generate", "top"][..],
        &["enclosure", "art", "generate", "top", "--dry"],
        &["enclosure", "art", "generate", "top", "--by", "openai"],
        &["enclosure", "art", "generate", "top", "--by", "bfl"],
        &["enclosure", "art", "generate", "top", "--by", "both"],
        &["enclosure", "art", "generate", "--wrap", "--json"],
        &["enclosure", "art", "generate", "top", "--prompt", "a heron"],
    ] {
        let ran = home.on(arguments);
        assert!(!ran.ok, "{arguments:?}");
        assert_eq!(ran.out, "", "{arguments:?}");
        assert_eq!(ran.err, NO_KEY, "{arguments:?}");
    }
    // An empty key is no key.
    let empty = Home::new().with("OPENAI_API_KEY", "  ");
    assert_eq!(
        empty.on(&["enclosure", "art", "generate", "top"]).err,
        NO_KEY
    );

    // What needs no provider still answers, and says who is not asked.
    let models = home.on(&["enclosure", "art", "models"]);
    assert!(models.ok, "{}", models.err);
    for line in [
        "openai (OpenAI): no key in OPENAI_API_KEY: it is not asked",
        "bfl (Black Forest Labs): no key in BFL_API_KEY: it is not asked",
        "who is asked while --by says nothing: nobody: no provider has a key",
    ] {
        assert!(models.out.contains(line), "{line}\n{}", models.out);
    }
    let listed = home.on(&["enclosure", "art", "candidates"]);
    assert_eq!(
        listed.out,
        "heron:\nno candidate is kept: `daudio enclosure art generate` asks an image model for \
         one\n"
    );

    // The agent is not offered what would only fail; what reads and
    // chooses among the candidates there are is still there.
    let (names, said, _) = home.tools(&[
        (
            "enclosure_art_generate",
            json!({ "panel": "top", "send": true }),
        ),
        ("enclosure_art_candidates", json!({})),
    ]);
    assert!(!names.iter().any(|name| name == "enclosure_art_generate"));
    for name in [
        "enclosure_art_candidates",
        "enclosure_art_choose",
        "enclosure_art_discard",
    ] {
        assert!(names.iter().any(|known| known == name), "{name}");
    }
    assert!(said[0].error);
    assert_eq!(said[0].text, "there is no tool `enclosure_art_generate`");
    assert!(!said[1].error, "{}", said[1].text);

    // The doctor says so, and not as something to fix.
    let doctor = home.run(&["doctor"]);
    let line = doctor
        .out
        .lines()
        .find(|line| line.starts_with("image models"))
        .unwrap_or_else(|| panic!("{}", doctor.out));
    assert!(
        line.contains("no provider has a key") && line.contains("OPENAI_API_KEY or BFL_API_KEY"),
        "{line}"
    );

    // One provider with a key, the other without: the other is said to
    // be absent and is never asked.
    let one = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("DAUDIO_OPENAI_URL", &openai.address())
        .with("DAUDIO_BFL_URL", &bfl.address());
    let ran = one.on(&["enclosure", "art", "generate", "top", "--by", "bfl"]);
    assert!(!ran.ok);
    assert_eq!(
        ran.err,
        "daudio: Black Forest Labs has no key and is not asked: put one in BFL_API_KEY, or ask \
         openai. Nothing was sent to it\n"
    );
    let ran = one.on(&[
        "enclosure",
        "art",
        "generate",
        "top",
        "--by",
        "both",
        "--dry",
    ]);
    assert!(ran.ok, "{}", ran.err);
    assert!(
        ran.out.contains(
            "Black Forest Labs has no key and is not asked: put one in BFL_API_KEY, or ask \
             openai. Nothing was sent to it"
        ),
        "{}",
        ran.out
    );

    assert!(openai.sent().is_empty());
    assert!(bfl.sent().is_empty());
    assert_eq!(home.kept(), before);
    assert!(home.pictures().is_empty());
}

#[test]
fn each_provider_makes_pictures_that_are_kept_as_candidates_and_one_is_chosen() {
    let openai = Provider::openai();
    let bfl = Provider::bfl();
    let home = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("BFL_API_KEY", BFL_KEY)
        .with("DAUDIO_OPENAI_URL", &openai.address())
        .with("DAUDIO_BFL_URL", &bfl.address());
    let before = home.kept();

    // What would go where, with nothing sent.
    let dry = home.on(&[
        "enclosure",
        "art",
        "generate",
        "top",
        "--by",
        "both",
        "--dry",
    ]);
    assert!(dry.ok, "{}", dry.err);
    for part in [
        "heron: nothing was sent. What would be:",
        "gpt-image-2.6-flare: 1 picture of 1312 by 960 pixels, 303 to an inch on the top",
        "flux-3.1-image: 1 picture of 1300 by 945 pixels, 300 to an inch on the top",
        "with the key from OPENAI_API_KEY: the prompt, the model's name (gpt-image-2.6-flare) \
         and the size asked for. Nothing else of the project goes with it",
        "with the key from BFL_API_KEY",
        "a grey heron standing in reeds at dusk. The colour that takes most of the picture: \
         blue.",
        "The face is the top of an extrusion of 2 mm wall with end panels, 110 by 80 by 42 mm, \
         anodised",
        "- a place 15 mm across for a control's knob, its middle 23 % across from the left and \
         35 % down from the top",
    ] {
        assert!(dry.out.contains(part), "{part}\n{}", dry.out);
    }
    assert!(openai.sent().is_empty() && bfl.sent().is_empty());
    assert_eq!(home.kept(), before);

    // With both keys and nobody named, the first is asked, and only it.
    let ran = home.on(&["enclosure", "art", "generate", "top", "--json"]);
    assert!(ran.ok, "{}", ran.err);
    let answer: Value = serde_json::from_str(&ran.out).unwrap();
    assert_eq!(answer["candidates"], json!(["g1"]));
    assert_eq!(answer["sent"], true);
    // Said before anything went anywhere.
    assert!(ran.err.starts_with("heron: asking now.\n"), "{}", ran.err);
    assert!(ran.err.contains("what goes to OpenAI"), "{}", ran.err);
    assert!(bfl.sent().is_empty());
    let sent = openai.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].path, "/v1/images/generations");
    assert_eq!(
        sent[0].bearer.as_deref(),
        Some(format!("Bearer {OPENAI_KEY}").as_str())
    );
    let prompt = answer["prompt"].as_str().unwrap();
    assert_eq!(
        sent[0].body,
        json!({ "model": "gpt-image-2.6-flare", "prompt": prompt, "size": "1312x960", "n": 1,
                "output_format": "png" })
    );

    // Both, two of each: Black Forest Labs is asked once for each
    // picture, asked after its task where the answer says, and the
    // picture is fetched without the key.
    let ran = home.on(&[
        "enclosure",
        "art",
        "generate",
        "top",
        "--by",
        "both",
        "--count",
        "2",
        "--prompt",
        "reeds and water, nothing else",
    ]);
    assert!(ran.ok, "{}", ran.err);
    assert!(
        ran.out
            .contains("kept as the candidate g2 for the top, by openai (gpt-image-2.6-flare)")
            && ran
                .out
                .contains("kept as the candidate g5 for the top, by bfl (flux-3.1-image)"),
        "{}",
        ran.out
    );
    let sent = openai.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].body["n"], 2);
    assert!(
        sent[1].body["prompt"]
            .as_str()
            .unwrap()
            .contains("reeds and water, nothing else")
    );
    let sent = bfl.sent();
    let made: Vec<&Sent> = sent.iter().filter(|one| one.method == "POST").collect();
    assert_eq!(made.len(), 2);
    for one in &made {
        assert_eq!(one.path, "/v1/flux-3.1-image");
        assert_eq!(one.key.as_deref(), Some(BFL_KEY));
        assert_eq!(one.body["width"], 1300);
        assert_eq!(one.body["height"], 945);
        assert_eq!(one.body["output_format"], "png");
        assert_eq!(one.body["prompt"], openai.sent()[1].body["prompt"]);
    }
    let asked: Vec<&Sent> = sent
        .iter()
        .filter(|one| one.path.starts_with("/v1/get_result"))
        .collect();
    assert!(asked.len() >= 2);
    assert!(asked.iter().all(|one| one.key.as_deref() == Some(BFL_KEY)));
    let fetched: Vec<&Sent> = sent
        .iter()
        .filter(|one| one.path.starts_with("/delivery/"))
        .collect();
    assert_eq!(fetched.len(), 2);
    assert!(
        fetched
            .iter()
            .all(|one| one.key.is_none() && one.bearer.is_none())
    );

    // Kept: five candidates, the pictures in the project's art/, and
    // nothing on the box yet.
    let kept: Value = serde_json::from_str(&home.kept()).unwrap();
    let candidates = kept["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 5);
    assert_eq!(candidates[0]["by"], "openai");
    assert_eq!(candidates[0]["model"], "gpt-image-2.6-flare");
    assert_eq!(candidates[0]["prompt"], prompt);
    assert_eq!(candidates[0]["sides"][0]["panel"], "top");
    assert_eq!(candidates[0]["sides"][0]["pixels"], json!([440, 320]));
    assert_eq!(candidates[4]["by"], "bfl");
    assert!(
        kept["artwork"]["marks"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    // The stand-ins make one picture: it is kept once.
    assert_eq!(home.pictures().len(), 1);
    let listed = home.on(&["enclosure", "art", "candidates"]);
    assert!(
        listed
            .out
            .contains("g1: for the top, by openai (gpt-image-2.6-flare), ")
            && listed
                .out
                .contains("; 440 by 320 pixels, 102 to an inch on the top"),
        "{}",
        listed.out
    );

    // Looked at, on its panel and on the box as it would stand.
    let png = home.dir.path().join("g4.png");
    let shaded = home.dir.path().join("g4-box.png");
    let looked = home.on(&[
        "enclosure",
        "art",
        "candidate",
        "g4",
        "--png",
        png.to_str().unwrap(),
    ]);
    assert!(looked.ok, "{}", looked.err);
    assert!(
        looked
            .out
            .contains("the candidate g4, by bfl (flux-3.1-image), on the top"),
        "{}",
        looked.out
    );
    let looked = home.on(&[
        "enclosure",
        "art",
        "candidate",
        "g4",
        "--shaded",
        "--png",
        shaded.to_str().unwrap(),
    ]);
    assert!(looked.ok, "{}", looked.err);
    for file in [&png, &shaded] {
        assert!(fs::read(file).unwrap().starts_with(b"\x89PNG"));
    }
    // Looking keeps nothing.
    assert_eq!(serde_json::from_str::<Value>(&home.kept()).unwrap(), kept);

    // Chosen: it is the picture of its panel, and held to the checks.
    let chosen = home.on(&["enclosure", "art", "choose", "g4"]);
    assert!(chosen.ok, "{}", chosen.err);
    assert_eq!(
        chosen.out,
        "heron: the candidate g4, by bfl (flux-3.1-image), is now the picture of the top; \
         choosing it back takes it off again\n"
    );
    let now: Value = serde_json::from_str(&home.kept()).unwrap();
    let mark = &now["artwork"]["marks"][0];
    assert_eq!(mark["id"], "generated-top");
    assert_eq!(mark["mark"]["kind"], "image");
    assert_eq!(mark["mark"]["file"], candidates[3]["sides"][0]["file"]);
    let check = home.on(&["enclosure"]);
    assert!(
        format!("{}{}", check.out, check.err).contains(
            "the image `generated-top` comes to 102 pixels to an inch at full size: under"
        ),
        "{}{}",
        check.out,
        check.err
    );
    assert!(
        home.on(&["enclosure", "art", "candidates"])
            .out
            .contains("g4 (chosen): ")
    );
    // Back, and the box is as it was; the candidates stay.
    let back = home.on(&["enclosure", "art", "choose", "g4", "--back"]);
    assert!(back.ok, "{}", back.err);
    assert_eq!(serde_json::from_str::<Value>(&home.kept()).unwrap(), kept);
    let gone = home.on(&["enclosure", "art", "discard", "g2", "g3"]);
    assert!(gone.ok, "{}", gone.err);
    let now: Value = serde_json::from_str(&home.kept()).unwrap();
    assert_eq!(now["candidates"].as_array().unwrap().len(), 3);

    // The tools give what the commands give. Without `send` nothing is
    // sent and what would be is said; with it, the pictures come back.
    let sent_before = (openai.sent().len(), bfl.sent().len());
    let (names, said, _) = home.tools(&[
        (
            "enclosure_art_generate",
            json!({ "panel": "top", "by": "openai" }),
        ),
        ("enclosure_art_candidates", json!({})),
    ]);
    assert!(names.iter().any(|name| name == "enclosure_art_generate"));
    assert!(!said[0].error, "{}", said[0].text);
    assert!(
        said[0]
            .text
            .starts_with("heron: nothing was sent. What would be:")
            && said[0].text.contains("what goes to OpenAI")
            && said[0].pictures == 0,
        "{}",
        said[0].text
    );
    assert_eq!((openai.sent().len(), bfl.sent().len()), sent_before);
    assert!(
        said[1].text.contains("g5: for the top, by bfl"),
        "{}",
        said[1].text
    );
    let (_, said, _) = home.tools(&[
        (
            "enclosure_art_generate",
            json!({ "panel": "top", "by": "openai", "send": true }),
        ),
        (
            "enclosure_art_candidates",
            json!({ "id": "g6", "shaded": true }),
        ),
        ("enclosure_art_choose", json!({ "id": "g6" })),
        ("enclosure_art_choose", json!({ "id": "g6", "back": true })),
        ("enclosure_art_discard", json!({ "ids": ["g6"] })),
    ]);
    for one in &said {
        assert!(!one.error, "{}", one.text);
    }
    assert!(
        said[0]
            .text
            .contains("kept as the candidate g6 for the top, by openai")
            && said[0].text.contains("What was sent:")
            && said[0].pictures == 1,
        "{}",
        said[0].text
    );
    assert_eq!(said[1].pictures, 1);
    assert!(said[2].text.contains(
        "the candidate g6, by openai (gpt-image-2.6-flare), is now the picture of the top"
    ));
    assert_eq!(said[2].pictures, 1);
    assert_eq!(openai.sent().len(), sent_before.0 + 1);
}

#[test]
fn a_wrap_is_one_picture_cut_into_one_for_each_panel() {
    let bfl = Provider::bfl();
    let home = Home::new()
        .with("BFL_API_KEY", BFL_KEY)
        .with("DAUDIO_BFL_URL", &bfl.address());
    let ran = home.on(&["enclosure", "art", "generate", "--wrap", "top,front,back"]);
    assert!(ran.ok, "{}", ran.err);
    // The sheet is 110 by 80 + 2 × 42 mm.
    let made: Vec<Sent> = bfl
        .sent()
        .into_iter()
        .filter(|one| one.method == "POST")
        .collect();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].body["width"], 1300);
    assert_eq!(made[0].body["height"], 1938);
    assert!(
        made[0].body["prompt"]
            .as_str()
            .unwrap()
            .contains("unfolded flat"),
        "{}",
        made[0].body["prompt"]
    );
    let kept: Value = serde_json::from_str(&home.kept()).unwrap();
    let sides = kept["candidates"][0]["sides"].as_array().unwrap();
    assert_eq!(
        sides
            .iter()
            .map(|side| side["panel"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["top", "front", "back"]
    );
    // Each panel's cut is a picture of its own, at the panel's
    // proportions: 110 by 80 and 110 by 42.
    let pixels = |at: usize| {
        [
            sides[at]["pixels"][0].as_f64().unwrap(),
            sides[at]["pixels"][1].as_f64().unwrap(),
        ]
    };
    assert!(
        (pixels(0)[0] / pixels(0)[1] - 110.0 / 80.0).abs() < 0.02,
        "{:?}",
        pixels(0)
    );
    assert!(
        (pixels(1)[0] / pixels(1)[1] - 110.0 / 42.0).abs() < 0.05,
        "{:?}",
        pixels(1)
    );
    assert_eq!(home.pictures().len(), 3);
    // Chosen, it is on each of them.
    let chosen = home.on(&["enclosure", "art", "choose", "g1"]);
    assert!(chosen.ok, "{}", chosen.err);
    let now: Value = serde_json::from_str(&home.kept()).unwrap();
    let marks: Vec<&str> = now["artwork"]["marks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mark| mark["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        marks,
        ["generated-top", "generated-front", "generated-back"]
    );
}

#[test]
fn a_providers_failure_is_told_in_its_words_and_the_project_is_as_it_was() {
    let cases: [(&str, u16, &str, &str); 6] = [
        (
            "openai",
            400,
            "openai-blocked",
            "daudio: OpenAI answered 400: its moderation blocked the request, at the input, for \
             violence: change the prompt or the reference picture; asking again unchanged fails \
             again. In its words: \"Your request was rejected by the safety system.\"\n",
        ),
        (
            "openai",
            401,
            "openai-key",
            "daudio: OpenAI answered 401: its key was not accepted: check OPENAI_API_KEY. In its \
             words: \"Incorrect API key provided.\"\n",
        ),
        (
            "openai",
            429,
            "openai-limit",
            "daudio: OpenAI answered 429: a limit was reached: wait and ask again, or see the \
             limits of the key with the provider. In its words: \"Rate limit reached for images \
             per minute.\"\n",
        ),
        (
            "bfl",
            422,
            "bfl-invalid",
            "daudio: Black Forest Labs answered 422: it did not take the request. In its words: \
             \"width: Input should be greater than or equal to 177\"\n",
        ),
        (
            "bfl",
            402,
            "bfl-credit",
            "daudio: Black Forest Labs answered 402: the account has no credit left: add credit \
             with the provider. In its words: \"Insufficient credits.\"\n",
        ),
        (
            "bfl",
            200,
            "bfl-moderated",
            "daudio: Black Forest Labs' answer is not in the form that is read here: it has no \
             `polling_url`\n",
        ),
    ];
    for (by, status, file, said) in cases {
        let provider = Provider::saying(status, file);
        let home = Home::new()
            .with("OPENAI_API_KEY", OPENAI_KEY)
            .with("BFL_API_KEY", BFL_KEY)
            .with("DAUDIO_OPENAI_URL", &provider.address())
            .with("DAUDIO_BFL_URL", &provider.address());
        let before = home.kept();
        let ran = home.on(&["enclosure", "art", "generate", "top", "--by", by]);
        assert!(!ran.ok, "{file}");
        assert_eq!(ran.out, "", "{file}");
        let last = ran
            .err
            .split_inclusive('\n')
            .next_back()
            .unwrap_or_default();
        assert_eq!(last, said, "{file}");
        assert_eq!(home.kept(), before, "{file}");
        assert!(home.pictures().is_empty(), "{file}");
        // Asked once: a refusal is not asked again.
        assert_eq!(provider.sent().len(), 1, "{file}");
    }

    // A prompt Black Forest Labs' moderation rejects is said when its
    // task is asked after.
    let moderated = Provider::start(|sent, base, _| {
        let name = if sent.method == "POST" {
            "bfl-submitted"
        } else {
            "bfl-moderated"
        };
        (200, fixture(name).replace("BASE", base).into_bytes())
    });
    let home = Home::new()
        .with("BFL_API_KEY", BFL_KEY)
        .with("DAUDIO_BFL_URL", &moderated.address());
    let before = home.kept();
    let ran = home.on(&["enclosure", "art", "generate", "top"]);
    assert!(!ran.ok);
    let last = ran.err.lines().next_back().unwrap_or_default();
    assert_eq!(
        last,
        "daudio: Black Forest Labs refused the request: \"Request Moderated\" (Violence). Its \
         moderation flagged the prompt or the reference picture: change the words; asking again \
         unchanged fails again"
    );
    assert_eq!(home.kept(), before);

    // One provider fails and the other answers: what was made is kept,
    // and the failure is said.
    let openai = Provider::openai();
    let failing = Provider::saying(402, "bfl-credit");
    let home = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("BFL_API_KEY", BFL_KEY)
        .with("DAUDIO_OPENAI_URL", &openai.address())
        .with("DAUDIO_BFL_URL", &failing.address());
    let ran = home.on(&["enclosure", "art", "generate", "top", "--by", "both"]);
    assert!(ran.ok, "{}", ran.err);
    assert!(
        ran.out
            .contains("kept as the candidate g1 for the top, by openai")
            && ran
                .out
                .contains("note: Black Forest Labs answered 402: the account has no credit left"),
        "{}",
        ran.out
    );

    // Nobody there: said, and nothing is changed.
    let closed = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port())
    };
    let home = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("DAUDIO_OPENAI_URL", &closed);
    let before = home.kept();
    let ran = home.on(&["enclosure", "art", "generate", "top"]);
    assert!(!ran.ok);
    assert_eq!(
        ran.err.lines().next_back().unwrap_or_default(),
        "daudio: OpenAI could not be reached: nothing was sent"
    );
    assert_eq!(home.kept(), before);

    // An address a task gives that is not the provider's own is not
    // asked: the key goes nowhere else.
    let elsewhere = Provider::start(|_, _, _| {
        (
            200,
            fixture("bfl-submitted")
                .replace("BASE", "http://127.0.0.1:9")
                .into_bytes(),
        )
    });
    let home = Home::new()
        .with("BFL_API_KEY", BFL_KEY)
        .with("DAUDIO_BFL_URL", &elsewhere.address());
    let ran = home.on(&["enclosure", "art", "generate", "top"]);
    assert!(!ran.ok);
    assert_eq!(
        ran.err.lines().next_back().unwrap_or_default(),
        "daudio: Black Forest Labs gave an address for the task that is not one of its own, and \
         it was not asked: that is not the form read here"
    );
    assert_eq!(elsewhere.sent().len(), 1);
}

#[test]
fn what_is_asked_is_refused_before_anything_is_sent_where_it_cannot_be() {
    let openai = Provider::openai();
    let home = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("DAUDIO_OPENAI_URL", &openai.address());
    for (arguments, said) in [
        (
            &["enclosure", "art", "generate", "lid"][..],
            "daudio: the box has no panel `lid`; it has: top, bottom, front, back, left, right",
        ),
        (
            &["enclosure", "art", "generate", "top", "--count", "9"],
            "daudio: from 1 to 4 pictures are asked of a provider at once, a limit of ours",
        ),
        (
            &["enclosure", "art", "generate", "top", "--ppi", "5000"],
            "daudio: a picture is asked for at 50 to 600 pixels to an inch",
        ),
        (
            &[
                "enclosure",
                "art",
                "generate",
                "top",
                "--like",
                "/nowhere/sketch.png",
            ],
            "daudio: /nowhere/sketch.png cannot be read",
        ),
    ] {
        let ran = home.on(arguments);
        assert!(!ran.ok, "{arguments:?}");
        assert!(ran.err.starts_with(said), "{arguments:?}: {}", ran.err);
    }
    // A stand-in is on this computer, or it is not taken.
    let away = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("DAUDIO_OPENAI_URL", "http://example.com:80");
    let ran = away.on(&["enclosure", "art", "generate", "top"]);
    assert_eq!(
        ran.err,
        "daudio: DAUDIO_OPENAI_URL is for a stand-in on this computer, as http://127.0.0.1:PORT, \
         and is not that\n"
    );
    assert!(openai.sent().is_empty());

    // A reference picture the user names goes beside the prompt, to the
    // address that takes one, and its name is kept with the candidate.
    let like = home.dir.path().join("sketch.png");
    fs::write(&like, fixture_bytes("picture.png")).unwrap();
    let ran = home.on(&[
        "enclosure",
        "art",
        "generate",
        "top",
        "--like",
        like.to_str().unwrap(),
    ]);
    assert!(ran.ok, "{}", ran.err);
    assert!(
        ran.err.contains("the prompt and the picture sketch.png"),
        "{}",
        ran.err
    );
    let sent = openai.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].path, "/v1/images/edits");
    assert!(
        sent[0].body["images"][0]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,iVBOR")
    );
    let kept: Value = serde_json::from_str(&home.kept()).unwrap();
    assert_eq!(kept["candidates"][0]["like"], "sketch.png");
}

#[test]
fn the_settings_say_who_is_asked_and_with_which_model() {
    let openai = Provider::openai();
    let bfl = Provider::bfl();
    let home = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("BFL_API_KEY", BFL_KEY)
        .with("DAUDIO_OPENAI_URL", &openai.address())
        .with("DAUDIO_BFL_URL", &bfl.address());
    let settings = home.dir.path().join("config/settings.toml");
    let had = fs::read_to_string(&settings).unwrap_or_default();
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        format!("{had}\n[images]\nprovider = \"bfl\"\nbfl_model = \"flux-3-image\"\n"),
    )
    .unwrap();
    let ran = home.on(&["enclosure", "art", "generate", "top"]);
    assert!(ran.ok, "{}", ran.err);
    assert!(openai.sent().is_empty());
    let sent = bfl.sent();
    assert_eq!(sent[0].path, "/v1/flux-3-image");
    assert_eq!(sent[0].body["grounding"], false);
    let models = home.on(&["enclosure", "art", "models"]);
    assert!(
        models.out.contains("  flux-3-image (the one asked): ")
            && models
                .out
                .contains("who is asked while --by says nothing: bfl, as the settings say"),
        "{}",
        models.out
    );
    // --by is over the settings.
    let ran = home.on(&[
        "enclosure",
        "art",
        "generate",
        "top",
        "--by",
        "openai",
        "--dry",
    ]);
    assert!(
        ran.out.contains("gpt-image-2.6-flare: 1 picture"),
        "{}",
        ran.out
    );

    // A model that is not known is said with the ones that are, and
    // nothing is sent.
    fs::write(
        &settings,
        format!("{had}\n[images]\nopenai_model = \"dall-e-9\"\n"),
    )
    .unwrap();
    let before = openai.sent().len();
    let ran = home.on(&["enclosure", "art", "generate", "top", "--by", "openai"]);
    assert!(!ran.ok);
    assert!(
        ran.err.starts_with("daudio: in the settings' [images]: ")
            && ran.err.contains("dall-e-9")
            && ran.err.contains("gpt-image-2.6-sunburst"),
        "{}",
        ran.err
    );
    assert_eq!(openai.sent().len(), before);
}

#[test]
fn a_key_appears_in_no_output_and_in_no_file() {
    // A provider that says the key back, as a careless one might.
    let echoing = Provider::start(|sent, _, _| {
        let key = sent
            .bearer
            .clone()
            .or_else(|| sent.key.clone())
            .unwrap_or_default();
        (
            401,
            json!({ "error": { "message": format!("Incorrect API key provided: {key}"),
                    "code": "invalid_api_key" },
                    "detail": format!("bad key {key}") })
            .to_string()
            .into_bytes(),
        )
    });
    let openai = Provider::openai();
    let bfl = Provider::bfl();
    let mut all = String::new();
    let home = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("BFL_API_KEY", BFL_KEY)
        .with("DAUDIO_OPENAI_URL", &openai.address())
        .with("DAUDIO_BFL_URL", &bfl.address());
    for arguments in [
        &[
            "enclosure",
            "art",
            "generate",
            "top",
            "--by",
            "both",
            "--json",
        ][..],
        &[
            "enclosure",
            "art",
            "generate",
            "top",
            "--by",
            "both",
            "--dry",
        ],
        &["enclosure", "art", "models"],
        &["enclosure", "art", "candidates", "--json"],
        &["enclosure", "--json"],
        &["doctor"],
    ] {
        let ran = home.on(arguments);
        all.push_str(&ran.out);
        all.push_str(&ran.err);
    }
    let (_, said, printed) = home.tools(&[
        (
            "enclosure_art_generate",
            json!({ "panel": "top", "by": "both" }),
        ),
        (
            "enclosure_art_generate",
            json!({ "panel": "top", "by": "both", "send": true }),
        ),
    ]);
    all.push_str(&printed);
    all.extend(said.iter().map(|one| one.text.clone()));
    let refused = Home::new()
        .with("OPENAI_API_KEY", OPENAI_KEY)
        .with("BFL_API_KEY", BFL_KEY)
        .with("DAUDIO_OPENAI_URL", &echoing.address())
        .with("DAUDIO_BFL_URL", &echoing.address());
    for by in ["openai", "bfl"] {
        let ran = refused.on(&["enclosure", "art", "generate", "top", "--by", by]);
        assert!(!ran.ok);
        assert!(ran.err.contains("(the key)"), "{}", ran.err);
        all.push_str(&ran.out);
        all.push_str(&ran.err);
    }
    assert!(all.contains("OPENAI_API_KEY") && all.contains("BFL_API_KEY"));
    for key in [OPENAI_KEY, BFL_KEY] {
        assert!(!all.contains(key), "a key was printed");
    }
    // In no file of either home: the project, the settings, anything.
    fn files(directory: &std::path::Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path, found);
            } else {
                found.push(path);
            }
        }
    }
    for one in [&home, &refused] {
        let mut found = Vec::new();
        files(one.dir.path(), &mut found);
        assert!(found.len() > 3);
        for file in found {
            let bytes = fs::read(&file).unwrap();
            for key in [OPENAI_KEY, BFL_KEY] {
                assert!(
                    !bytes.windows(key.len()).any(|part| part == key.as_bytes()),
                    "a key is in {}",
                    file.display()
                );
            }
        }
    }
    // Each key went to its own provider and to nobody else.
    assert!(openai.sent().iter().all(|one| one.key.is_none()));
    assert!(bfl.sent().iter().all(|one| one.bearer.is_none()));
}
