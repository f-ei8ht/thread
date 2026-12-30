# Thread desktop

Follow the [repository rules](../AGENTS.md). Run Cargo commands from `desktop/` so Rustup selects the pinned toolchain.

- Load the [Rune skill](../.agents/skills/rune/SKILL.md) before editing Rune code. Read the exact Rune revision in `Cargo.toml`, not the moving `dev` branch.
- Keep `Cargo.lock` checked in. Change the Rune revision and lockfile together on intentional upgrades. Any companion Rune crates must use the same URL and revision.
- Keep `src/main.rs` as the native entry point. See [ARCHITECTURE.md](ARCHITECTURE.md) for state, UI, and backend boundaries. Do not add empty modules or generic utility directories.
- Keep backend origins in `src/config.rs` and HTTP contracts in `src/api/`. Never run blocking I/O in a view, handler, `setup`, or `poll`. Use `rune::Latest` with results applied in `poll`. Auth mutations are single-flight and must never be superseded. Run OS keyring operations on the worker, not the UI thread; never add a plaintext fallback. Never log credentials, raw response bodies, or transport diagnostics.
- Reuse `src/controls.rs` for account settings and preserve Thread's Inter font and Phosphor icons. Never automatically retry a password change with an unknown result.
- Keep workspace calls in the account’s single-flight worker, clear selected workspace data on loss of access, and keep role checks on the backend. Launch without replay flags for an interactive native handoff.
- Keep board selection separate from workspace selection. Do not render private recovery IDs as navigable boards or let UI permissions substitute for server checks.
- Keep default tests and headless scenes independent of live services. Run the ignored readiness test only against an explicitly configured local test backend.
- Use `Cursor::Pointer` on enabled buttons, icon buttons, and switches. Give interactive elements stable scoped keys, accessible names and roles, and keyboard support. Exercise the real view in `Runtime` tests and use headless JSON trees to check the a11y state and focusability.
- Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` before handing off. For UI changes, also render and inspect a PNG and its element tree. See [README.md](README.md) for the replay and release build commands.
