# Thread desktop

Follow the [repository rules](../AGENTS.md). Run Cargo commands from `desktop/` so Rustup selects the pinned toolchain.

- Load the [Rune skill](../.agents/skills/rune/SKILL.md) before editing Rune code. Read the exact Rune revision in `Cargo.toml`, not the moving `dev` branch.
- Keep `Cargo.lock` checked in. Change the Rune revision and lockfile together on intentional upgrades. Any companion Rune crates must use the same URL and revision.
- Keep `src/main.rs` as the native entry point. See [ARCHITECTURE.md](ARCHITECTURE.md) for state, UI, and backend boundaries. Do not add empty modules or generic utility directories.
- Keep backend origins in `src/config.rs` and HTTP contracts in `src/api/`. Never run blocking I/O in a view, handler, `setup`, or `poll`. Use `rune::Latest` with results applied in `poll`. Auth mutations are single-flight and must never be superseded. Run OS keyring operations on the worker, not the UI thread; never add a plaintext fallback. Never log credentials, raw response bodies, or transport diagnostics.
- Reuse `src/controls.rs` for account settings and preserve Thread's Inter font. Never automatically retry a password change with an unknown result.
- Show field validation next to the field after submission or blur. Use dismissible toasts for operation results, not for input hints or field corrections. Keep password-only signup and password change aligned with the server's 8 to 128 Unicode character policy; do not enforce signup rules on login.
- Use Phosphor Bold and raw SVG markup for desktop UI icons. Vendor only the glyphs we use under `assets/icons/phosphor/` with their license. Embed the SVG children in `rune::Icon` with the matching viewBox size and `currentColor` for tinting. Do not use icon fonts, remote SVGs at runtime, or raster UI glyphs. Keep legacy Regular glyphs until the screens that use them are updated.
- Follow OpenCode Rune's separation of UI glyphs, app artwork, and project badges, without copying its brand. Keep the dark Thread mark for native window, launcher, and taskbar assets; use the light mark only inside the desktop UI. Regenerate platform assets from SVG with `assets/icons/app/build.py`. See the [icon inventory](README.md#icons).
- Keep workspace calls in the account’s single-flight worker, clear selected workspace data on loss of access, and keep role checks on the backend. Launch without replay flags for an interactive native handoff.
- Keep board selection separate from workspace selection. Do not render private recovery IDs as navigable boards or let UI permissions substitute for server checks.
- Keep default tests and headless scenes independent of live services. Run the ignored readiness test only against an explicitly configured local test backend.
- Use `Cursor::Pointer` on enabled buttons, icon buttons, and switches. Give interactive elements stable scoped keys, accessible names and roles, and keyboard support. Exercise the real view in `Runtime` tests and use headless JSON trees to check the a11y state and focusability.
- Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` before handing off. For UI changes, also render and inspect a PNG and its element tree. See [README.md](README.md) for the replay and release build commands.
