# Thread desktop

The native Thread client is a standalone Rust package built with [Anomaly's Rune UI framework][rune]. The starter window has a light/dark appearance preview. It does not connect to the backend yet and requires no credentials, environment variables, or database.

## Run locally

Install [Rustup](https://rustup.rs/) and the native linker for your platform. Open a terminal in `desktop/` and run:

```sh
cargo run --locked
```

Rustup selects Rust 1.99.1 from `rust-toolchain.toml`. The first run downloads and builds the pinned dependencies. The separate `rune` CLI is not needed.

- Linux: install the system C toolchain and the Wayland and XKB runtime libraries. On Debian/Ubuntu: `sudo apt install build-essential libwayland-client0 libxkbcommon0 libxkbcommon-x11-0`. For software Vulkan, add `libvulkan1 mesa-vulkan-drivers`. See [Rune's Linux notes][linux].
- macOS: install Xcode Command Line Tools (`xcode-select --install`).
- Windows: use the MSVC Rust host and install Visual Studio Build Tools with the Desktop development with C++ workload.

For editor completion, install or enable rust-analyzer and open `desktop/` as the Rust workspace. If the editor is open at the repo root and does not detect the client, link `desktop/Cargo.toml` in its rust-analyzer settings.

## Check changes

From `desktop/`:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

The release command builds a local executable, not an installer. The GitHub desktop workflow runs independently of the backend and checks builds and headless behavior on Linux.

## Verify without a display

```sh
cargo run --locked -- --snap target/thread-light.png --tree target/thread-light.json --settle
cargo run --locked -- --scene dark --snap target/thread-dark.png --tree target/thread-dark.json --settle
cargo run --locked -- --script tests/headless/appearance.json --at 1 --tree target/thread-replay.json --settle
python3 tests/headless/verify.py target
```

The final command uses Python 3 to check the generated artifacts. Inspect both screenshots and the JSON `elements` and `accessibility` entries. The replay clicks the appearance switch, so its final accessible state should match the dark scene. Headless flags work in debug builds; the release binary does not include the CLI tooling by default. For native input or window changes, also run `cargo run --locked` in a graphical session.

## Work on the client

Read [AGENTS.md](AGENTS.md) and [ARCHITECTURE.md](ARCHITECTURE.md). The [Rune skill](../.agents/skills/rune/SKILL.md) is included in the shared project skills directory. For the pinned upstream APIs, start with [Hello][hello], the [examples index][examples], the [core README][core], and the [upstream skill][skill]. When updating Rune, update the pin in `Cargo.toml`, `Cargo.lock`, and the upstream links below together, then repeat the checks.

[rune]: https://github.com/anomalyco/rune
[hello]: https://github.com/anomalyco/rune/tree/076336d798f29f4258988f2a9bd72dbf4d6f8373/examples/hello
[examples]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/examples/README.md
[core]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/crates/rune/README.md
[linux]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/crates/rune/README.md#linux-system-packages
[skill]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/skills/rune/SKILL.md
