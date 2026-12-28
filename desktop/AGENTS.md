# Thread desktop

Follow the [repository rules](../AGENTS.md). Run Cargo commands from `desktop/` so Rustup selects the pinned toolchain.

- Load the [Rune skill](../.agents/skills/rune/SKILL.md) before editing Rune code. Read the exact Rune revision in `Cargo.toml`, not the moving `dev` branch.
- Keep `Cargo.lock` checked in. Change the Rune revision and lockfile together on intentional upgrades. Any companion Rune crates must use the same URL and revision.
- Keep `src/main.rs` as the native entry point. See [ARCHITECTURE.md](ARCHITECTURE.md) for state, UI, and backend boundaries. Do not add empty modules or generic utility directories.
- Give interactive elements stable scoped keys, accessible names and roles, and keyboard support. Exercise the real view in `Runtime` tests and use headless JSON trees to check the a11y state and focusability.
- Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` before handing off. For UI changes, also render and inspect a PNG and its element tree. See [README.md](README.md) for the replay and release build commands.
