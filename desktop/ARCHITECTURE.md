# Desktop architecture

`desktop/` is an independent Cargo application. It does not build, start, or require the Blood service. Without a backend origin the starter window is an appearance preview. With an origin, the native auth window restores credentials on startup. The debug readiness probe is available separately via `THREAD_READINESS_ONLY=1`.

## Code layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Enters the native Rune runtime. |
| `src/app.rs` | Rune `AppSpec`, window state, view, events and result polling. |
| `src/theme.rs` | Light and dark color tokens from [OpenCode desktop's bundled default theme](https://github.com/anomalyco/opencode/blob/33ecddcd3e16f4cea33eae5ad643f579475a2bb9/packages/desktop/apps/desktop/assets/theme.json). Thread uses the palette without importing OpenCode's theme runtime. |
| `src/lib.rs` | Exposes the UI-independent config and API modules to the application and integration test. |
| `src/config.rs` | Reads and validates the backend origin. No credential storage. |
| `src/api/client.rs` | Shared HTTP agent, request serialization, headers, deadlines, response limits and JSON decoding. |
| `src/api/error.rs` | Redacted request, network, timeout, HTTP, problem and malformed-response errors. |
| `src/controls.rs` | Shared button, field, switch and shell styling. Keep Thread on Rune's bundled Inter and use Phosphor for app icons. |
| `src/auth.rs` | Native authentication, authenticated shell, Profile and Security settings, and the single-flight account state machine. |
| `src/credentials.rs` | OS keyring adapter keyed by normalized backend origin. |
| `src/api/auth.rs` | Typed bearer authentication and session endpoints. |
| `src/api/workspaces.rs` | Typed workspace, membership and invitation HTTP contracts. |
| `src/workspaces.rs` | Workspace screens, forms, navigation state and worker job orchestration. |
| `src/api/boards.rs` | Typed board metadata, role, lifecycle, memberships, and star endpoints. |
| `src/boards.rs` | Board grid, canvas, settings, member picker, recovery view, and worker jobs. |
| `src/api/health.rs` | Typed `GET /readyz` contract. |
| `tests/readiness.rs` | Opt-in check against an explicit test service. |
| `tests/headless/` | Scripted Rune input for exercising the compiled application without a display. |

Split a feature into its own module once it has independent state or views. Feature modules own their UI and actions; app composition wires features together. Use Rune's native controls and semantic roles instead of treating visual elements as anonymous click targets.

## State and effects

Views read state and return an element tree. Handlers apply state changes between frames. Keep filesystem, network, and long-running work off the UI thread. The pinned Rune `examples/fetch` native branch uses `Latest` for replaceable reads. `AppSpec::setup` installs its waker. The debug action enters `Loading` and submits a cheap client clone to the shared Rune worker pool. `poll` consumes the typed result once and requests a redraw only when state changed. The control ignores repeat presses while a request is pending. Dropping `Latest` discards queued work and late results; it does not interrupt an already-running blocking call. Connection and overall deadlines bound the probe. No service thread, polling timer, or independent async runtime is started by the application.

`ureq` uses a shared connection pool and rustls with certificate verification. Its synchronous API fits Rune's worker model without the Tokio dependency of blocking reqwest. The client does not follow redirects, read proxy settings, persist cookies, or automatically retry requests. It serializes JSON with Serde, caps responses at 1 MiB, and retains the status rather than server-provided problem text. Typed endpoints should call the client from workers. `Latest` is not a mutation queue: dropping an answer would not undo a write. Keep transport diagnostics and credentials out of rendering code and logs. Do not couple the desktop client to Blood's internal modules, PostgreSQL, or `.env` configuration.

Auth jobs use the Rune worker pool with one operation at a time: the busy screen does not allow navigation or duplicate submission. Mutations never supersede another job. `poll` owns state transitions. A 401 ends authenticated state and attempts keyring deletion; a connection failure during restoration leaves the saved credential in place. An unavailable keyring is explicit and never causes a plaintext fallback. Token and application-owned password buffers are zeroized where practical; this does not guarantee erasure of HTTP or OS buffers.

Profile reads and saves use the authenticated account worker. Successful saves replace the shared public profile; failures leave the draft in the form. Security requires explicit confirmation before moving passwords into zeroizing worker buffers. A successful change clears the OS credential, resets account state and returns to sign-in, even if keyring deletion fails. An ambiguous outcome disables further changes in that session and offers local sign-out; it is never retried automatically.

Workspace jobs share the account’s single-flight worker. While a request is in flight, workspace navigation and submission are unavailable; no previous selection can complete after a newer selection. Results carry fresh roles, and switching clears the previous workspace’s forms and confirmation. An inaccessible workspace returns to the overview; a `401` follows the existing session cleanup path. Role-based UI is presentation, not authorization.

Board identity is separate from workspace identity. Board jobs run on the same account worker and suspend navigation until the result is applied. Switching away clears the board’s form and confirmation. On access loss the board job attempts to reload its parent’s public-to-members board overview without the stale board; if workspace membership was also lost, the app returns Home. Stars are refreshed through the backend’s authorized projection and cleared at sign-out.

Keep headless scenes deterministic and independent of the host theme, live services, and user files. Use stable keys for inputs and verify state transitions with `Runtime` tests or scripted input rather than relying only on screenshot comparisons.
