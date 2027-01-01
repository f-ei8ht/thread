# Thread desktop

The native Thread client is a standalone Rust package built with [Anomaly's Rune UI framework][rune]. With `THREAD_BACKEND_URL` configured, Thread opens its native sign-in and registration flow, restores saved sessions, and provides Home, Settings and Sessions. Without an origin it opens the standalone appearance preview.

## Run locally

Install [Rustup](https://rustup.rs/) and the native linker for your platform. Open a terminal in `desktop/` and run:

```sh
cargo run --locked
```

Rustup selects Rust 1.99.1 from `rust-toolchain.toml`. The first run downloads and builds the pinned dependencies. The separate `rune` CLI is not needed. All Rune dependencies stay on `076336d798f29f4258988f2a9bd72dbf4d6f8373`. The HTTP client uses `ureq` with rustls, Serde and `serde_json`. Install a C compiler and CMake for the bundled native TLS dependency.

- Linux: install the system C toolchain and the Wayland and XKB runtime libraries. On Debian/Ubuntu: `sudo apt install build-essential cmake pkg-config libdbus-1-dev libwayland-client0 libxkbcommon0 libxkbcommon-x11-0`. For software Vulkan, add `libvulkan1 mesa-vulkan-drivers`. See [Rune's Linux notes][linux].
- macOS: install Xcode Command Line Tools (`xcode-select --install`).
- Windows: use the MSVC Rust host and install Visual Studio Build Tools with the Desktop development with C++ workload.

For editor completion, install or enable rust-analyzer and open `desktop/` as the Rust workspace. If the editor is open at the repo root and does not detect the client, link `desktop/Cargo.toml` in its rust-analyzer settings.

## Optional local backend check

From the repository root, follow the [Blood prerequisites](../backend/README.md#quick-start), including Blood 0.0.25 and libsodium. Docker Compose runs PostgreSQL only. Copy `.env.example` to `.env` if needed, set a disposable database password, and keep `.env` private. Use a fresh local test database on `127.0.0.1:5432`.

```sh
docker compose -f compose.dev.yaml up -d --wait
set -a; . ./.env; set +a
cd backend
blood pkg fetch
blood --frozen run -- migrate
blood --frozen run
```

In another terminal, from `desktop/`:

```sh
THREAD_BACKEND_URL=http://127.0.0.1:8080 cargo run --locked
```

Create a local account, then sign in. On Linux, persistence requires an unlocked Secret Service keyring in the desktop session. Linux Secret Service was exercised locally; macOS Keychain and Windows Credential Manager are configured but not verified. If saving fails, Thread asks whether to continue in memory. No token is stored in a file. To use the old debug probe, also set `THREAD_READINESS_ONLY=1` and press **Check backend** to request `GET /readyz`. A `200` with `{"status":"ok"}` means ready. A `503` problem means Blood answered but is not ready. A connection failure is distinct from a timeout or unexpected response. Check again manually after restarting a service. No background polling occurs. Stop Blood with Ctrl-C and run `docker compose -f compose.dev.yaml down` from the repository root when done.

The environment variable must be an origin, optionally ending in `/`, without credentials, path, query or fragment. HTTP is accepted only for explicit numeric loopback IPs; use `127.0.0.1`, not a DNS name. Other origins require HTTPS with normal certificate validation. No remote service is configured or verified. Each request has a 3-second connect and 8-second total timeout. The desktop never needs database credentials or the backend `.env`. The readiness control is omitted in release builds, but authentication is available in both profiles. Sessions lists at most 50 active sessions. Local-only sign-out cannot revoke an unreachable server session. Public deployment remains deferred; see the backend security notes.

## Check changes

From `desktop/`:

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
cargo build --locked --release
```

The release command builds a local executable, not an installer. The GitHub desktop workflow runs independently of the backend and checks builds and headless behavior on Linux.

Default tests use local HTTP fixtures, including a delayed response while Rune handles input. Run the opt-in live check separately:

```sh
THREAD_BACKEND_URL=http://127.0.0.1:8080 THREAD_EXPECT_READINESS=ready \
  cargo test --locked --test readiness -- --ignored
```

Use `offline` with Blood stopped, `unavailable` with Blood running but the disposable database stopped, and `ready` again after each restart. `timeout` is for a controlled nonresponding fixture. Start Blood with a healthy database first; it checks PostgreSQL on startup.

## Verify without a display

```sh
cargo run --locked -- --snap target/thread-light.png --tree target/thread-light.json --settle
cargo run --locked -- --scene dark --snap target/thread-dark.png --tree target/thread-dark.json --settle
cargo run --locked -- --script tests/headless/appearance.json --at 1 --tree target/thread-replay.json --settle
python3 tests/headless/verify.py target
```

Leave `THREAD_BACKEND_URL` unset for these standalone checks. The final command uses Python 3 to check the generated artifacts. Inspect both screenshots and the JSON `elements` and `accessibility` entries. The replay clicks the appearance switch, so its final accessible state should match the dark scene. Headless flags work in debug builds; the release binary does not include the CLI tooling by default. For native input or window changes, also run `cargo run --locked` in a graphical session.

## Phase 07 status

| Milestone | Status |
| --- | --- |
| 07.2 Credential storage | Linux Secret Service save, load, backend isolation, and deletion tested. Missing service tested in the app. macOS and Windows not verified. |
| 07.3 Design | Dark native controls, centered inputs, password eyes and pointer cursors implemented. |
| 07.4–07.5 Registration and login | Implemented and exercised through scripted Rune input against Blood. |
| 07.6 Restoration | Keyring restore and recovery after a backend outage exercised against Blood. |
| 07.7 Shell | Home, Settings and Sessions implemented; inspected headless. |
| 07.8 Session management | Single logout, revoking another session and logout-all exercised against Blood. |
| 07.9 End-to-end | Closed for local Linux development based on scripted runs against Blood and the Linux keyring round trip. A native manual walkthrough, a real locked keyring, and a real deletion failure remain unverified follow-ups. |

## Phase 08: Profile and Security

Open **Profile** to edit your display name, see your initials, and view your email, verification status and member-since date. A successful save updates the sidebar and Home. Open **Security** to change your password. Confirm before submitting; success signs you out everywhere and removes the local saved credential. If the result is unknown, sign out locally and try signing in with the new password before attempting another change. **Sessions** remains a separate page.

The Linux headless check uses fake credentials and a disposable live backend. Run from `desktop/` after building the debug app. Set `THREAD_BACKEND_URL` to the disposable backend, using an origin not used by another Thread instance. Run `dbus-run-session -- python3 tests/headless/profile_security.py` for the memory-only path on a session bus without a secret service. To verify OS credential restore and deletion, run `THREAD_PHASE08_KEYRING=1 python3 tests/headless/profile_security.py` in an unlocked Linux desktop session with that origin unused. Captures are `target/phase08-profile.png`, `target/phase08-security.png`, and `target/phase08-changed.png`, with matching JSON trees. These exercise the Rune app, not native window input.

Profile photos, email changes and verification, account deletion, and password recovery are deferred.

## Phase 09: Workspaces

**Home** shows the workspaces you belong to. Create a workspace explicitly or accept an invitation; registration does not create one. Use the sidebar to switch workspaces. Each workspace has an overview, members, and settings. Owners and admins manage invitations from Members; sign-in accounts see their incoming invitations separately. Use **Settings** inside a workspace to edit it, leave, or delete it as your role permits. Board access is managed inside the workspace. There are no lists or cards yet.

For scripted workspace verification, build the debug app, set `THREAD_BACKEND_URL` to a disposable local backend, and run `dbus-run-session -- python3 tests/headless/workspaces.py` from `desktop/`. The replay uses fake accounts, real API requests, and the memory-only session path. PNGs and matching accessibility trees go to `target/phase09-*`. A headless replay is not a native desktop input check. For hands-on testing, launch `cargo run --locked` without Rune replay flags; `--window-script` suppresses real pointer input.

Run `cargo test --locked --test credentials -- --ignored` in an unlocked Linux desktop session for the opt-in keyring round trip. The test uses synthetic credentials under two fixture origins and removes its entry when done.

## Phase 10: Boards

Open a workspace to browse active boards, create a board, or switch to the archive. New boards are private by default. Choose one of five built-in colors. The canvas offers navigation, stars and explicit membership; board admins can change settings or manage access. Workspace managers can use **Private board recovery** to archive, restore, or permanently delete an otherwise inaccessible board without seeing its name or content. Deletion requires archiving first. No lists or cards are created in this phase.

To exercise the Rune board workflows, build the debug app and run `dbus-run-session -- python3 tests/headless/boards.py` against a disposable `THREAD_BACKEND_URL`. Screenshots and accessibility trees are saved to `target/phase10-*`. For manual native testing, launch without replay flags.

## Icons

Thread’s app mark is drawn in `assets/icons/thread-mark.svg.inc`. Run `python3 assets/icons/app/build.py` with ImageMagick 7 to regenerate the standalone SVG, PNG master, Linux sizes, Windows ICO, and macOS ICNS. The native app loads the embedded 256 px PNG at startup.

For Linux packaging, install `assets/icons/app/thread-desktop.desktop` into `share/applications` and each `linux/<size>.png` as `share/icons/hicolor/<size>x<size>/apps/thread-desktop.png`. Make `thread-desktop` available on the launcher’s `PATH`. Wayland compositors can look up the icon through the desktop entry matching the app ID. Use `thread.ico` for the packaged Windows executable and `thread.icns` for the macOS app bundle.

Use [Phosphor Bold SVGs](https://github.com/phosphor-icons/core/tree/main/assets/bold) for UI glyphs. `rune::Icon` takes the raw SVG children, not the outer `<svg>` tag: use `view: 256.0`, keep `currentColor`, and tint through `rune::icon(&ICON, 18.0).color(...)`. Bundle only used glyphs and the MIT license in `assets/icons/phosphor/`. Give icon-only controls an accessible name and keyboard support.

| Surface | Asset plan |
| --- | --- |
| Login and sign-up | Light Thread mark; Bold `eye` and `eye-slash`. Security settings retain the existing Regular pair until that screen is updated. |
| Window, app menu, taskbar, and dock | Dark Thread mark only, with Linux PNG sizes, Windows ICO, and macOS ICNS generated from the same artwork. |
| Sidebar | Add Bold `house`, `squares-four`, `kanban`, `star`, `user-circle`, `shield`, `devices`, and `sign-out` as the corresponding screens are updated. Keep visible labels. |
| Workspace and board actions | Add Bold glyphs when a control needs one: `plus`, `arrow-left`, `arrow-clockwise`, `dots-three`, `archive`, and `user-plus`. Keep explicit labels for destructive actions. |
| Workspace badges and tray | Prefer initial tiles for workspace badges. No tray icon is needed unless Thread adds a tray feature. |

[OpenCode Rune desktop](https://github.com/anomalyco/opencode-rune/tree/dev/apps/desktop) separates platform app assets from UI artwork and uses separate project badges. Thread follows that separation, but uses raw Phosphor Bold SVGs instead of OpenCode’s icon font.

## Work on the client

Read [AGENTS.md](AGENTS.md) and [ARCHITECTURE.md](ARCHITECTURE.md). The [Rune skill](../.agents/skills/rune/SKILL.md) is included in the shared project skills directory. For the pinned upstream APIs, start with [Hello][hello], [native fetch][fetch], the [examples index][examples], the [core README][core], and the [upstream skill][skill]. When updating Rune, update the pin in `Cargo.toml`, `Cargo.lock`, and the upstream links below together, then repeat the checks.

[rune]: https://github.com/anomalyco/rune
[hello]: https://github.com/anomalyco/rune/tree/076336d798f29f4258988f2a9bd72dbf4d6f8373/examples/hello
[fetch]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/examples/fetch/src/lib.rs
[examples]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/examples/README.md
[core]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/crates/rune/README.md
[linux]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/crates/rune/README.md#linux-system-packages
[skill]: https://github.com/anomalyco/rune/blob/076336d798f29f4258988f2a9bd72dbf4d6f8373/skills/rune/SKILL.md
