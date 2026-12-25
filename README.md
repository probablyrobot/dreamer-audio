# dreamer-audio

An analog electronics workbench for [Dreamer](https://github.com/probablyrobot/dreamer): design, simulate and listen to pedal, amp and hi-fi circuits.

This is early. The design is in [issue #1](https://github.com/probablyrobot/dreamer-audio/issues/1), and the work is cut into issues by milestone.

## Building

The Rust toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on first use.

```sh
cargo build --locked
cargo test --locked
```

The program is `daudio`:

```sh
cargo run --locked -p daudio-cli -- --version
```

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
