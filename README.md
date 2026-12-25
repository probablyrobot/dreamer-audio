# dreamer-audio

An analog electronics workbench for [Dreamer](https://github.com/probablyrobot/dreamer): design, simulate and listen to pedal, amp and hi-fi circuits.

This is early. The design is in [issue #1](https://github.com/probablyrobot/dreamer-audio/issues/1), and the work is cut into issues by milestone.

## Building

The Rust toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on first use.

```sh
cargo build --locked
cargo test --locked
```

## Running

The program is `daudio`. Its backend is one long-running process per projects repository, which every pane and the agent talk to:

```sh
daudio serve    # run the backend for ~/Devel/dreamer-audio-projects
daudio status   # is it running, on which port, for which projects repository
daudio stop     # stop it
```

`--projects DIR` (or `DAUDIO_PROJECTS`) names another projects repository.

The backend listens on loopback only, on a port it chooses, and keeps that port across restarts when it can. It writes the port and a token to a file only you can read, in `$DAUDIO_RUNTIME_DIR`, else `$XDG_RUNTIME_DIR/daudio`, else `~/.local/state/daudio/run`. Everything except the pages themselves needs the token, and requests from another origin are refused.

A development build (`cargo run -p daudio-cli -- serve`) serves the pages from the source tree's `web/`, so an edit shows on reload; a release build serves the copies built into it. `--web-dir DIR` overrides both.

## Layout

| Path | What it is |
| --- | --- |
| `crates/core` | Types shared by everything. No I/O. |
| `crates/server` | The backend every pane and the agent talk to. |
| `crates/cli` | The `daudio` program. |
| `crates/dsp` | Analysis; builds natively and for WebAssembly. |
| `web/` | The pages, served by the backend with no bundler. |

## License

Apache-2.0. See [LICENSE](LICENSE).
