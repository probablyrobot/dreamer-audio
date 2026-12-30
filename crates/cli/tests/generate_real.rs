//! One picture from each real image provider that has a key. This costs
//! money and needs the network, so it is off unless asked for twice
//! over, and it is never run in CI:
//!
//! ```sh
//! DAUDIO_REAL_IMAGE_TESTS=1 cargo test --locked -p daudio-cli --test generate_real -- --ignored
//! ```
//!
//! A provider without a key in the environment is left out. Everything
//! is in a temporary home; the pictures stay there and go with it.

use std::process::Command;

use tempfile::TempDir;

#[test]
#[ignore = "asks real providers, which charge for it: see the top of the file"]
fn a_real_provider_makes_a_picture_for_a_box_made_up_here() {
    if std::env::var("DAUDIO_REAL_IMAGE_TESTS").as_deref() != Ok("1") {
        eprintln!("not asked for: DAUDIO_REAL_IMAGE_TESTS=1 turns it on");
        return;
    }
    let dir = TempDir::new().unwrap();
    let run = |arguments: &[&str]| -> (bool, String, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_daudio"))
            .args(arguments)
            .env("HOME", dir.path())
            .env("DAUDIO_CONFIG_DIR", dir.path().join("config"))
            .env("DAUDIO_RUNTIME_DIR", dir.path().join("run"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("DAUDIO_PROJECTS")
            .env_remove("XDG_CONFIG_HOME")
            // The real providers, and nothing in their place.
            .env_remove("DAUDIO_OPENAI_URL")
            .env_remove("DAUDIO_BFL_URL")
            .output()
            .unwrap();
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    for arguments in [
        &["projects", "init"][..],
        &["projects", "new", "tin"],
        &[
            "enclosure",
            "shape",
            "extrusion",
            "96x64x30",
            "--thickness",
            "2",
            "--project",
            "tin",
        ],
        &[
            "enclosure",
            "place",
            "rate",
            "top",
            "30,32",
            "--kind",
            "control",
            "--project",
            "tin",
        ],
    ] {
        let (ok, _, err) = run(arguments);
        assert!(ok, "{arguments:?}: {err}");
    }
    let mut asked = 0;
    for (name, variable) in [("openai", "OPENAI_API_KEY"), ("bfl", "BFL_API_KEY")] {
        if std::env::var(variable).is_ok_and(|key| !key.trim().is_empty()) {
            // The smallest picture either makes, to cost the least.
            let (ok, out, err) = run(&[
                "enclosure",
                "art",
                "generate",
                "top",
                "--by",
                name,
                "--ppi",
                "50",
                "--prompt",
                "plain diagonal stripes in two blues",
                "--project",
                "tin",
            ]);
            assert!(ok, "{name}: {err}");
            assert!(out.contains(&format!("for the top, by {name}")), "{out}");
            asked += 1;
        } else {
            eprintln!("{name} is left out: {variable} is not set");
        }
    }
    let (ok, out, err) = run(&["enclosure", "art", "candidates", "--project", "tin"]);
    assert!(ok, "{err}");
    assert_eq!(
        out.lines().filter(|line| line.starts_with('g')).count(),
        asked
    );
}
