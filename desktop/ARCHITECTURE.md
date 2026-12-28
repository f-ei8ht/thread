# Desktop architecture

`desktop/` is an independent Cargo application. It does not build, start, or require the Blood service. The starter window has a light appearance and an in-memory dark appearance switch; it does not persist preferences or represent a backend connection.

## Code layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Enters the native Rune runtime. |
| `src/app.rs` | Composes the app specification, owns window state, and builds the starter view. Tests live beside the code they exercise. |
| `tests/headless/` | Scripted Rune input for exercising the compiled application without a display. |

Split a feature into its own module once it has independent state or views. Feature modules own their UI and actions; app composition wires features together. Use Rune's native controls and semantic roles instead of treating visual elements as anonymous click targets.

## State and effects

Views read state and return an element tree. Handlers apply state changes between frames. Keep filesystem, network, and long-running work off the UI thread. When networking is needed, add a desktop API client behind an explicit configuration boundary and return typed results to the owning feature through messages. Keep transport types and credentials out of rendering code and logs. Do not couple the desktop client to Blood's internal modules, PostgreSQL, or `.env` configuration.

Keep headless scenes deterministic and independent of the host theme, live services, and user files. Use stable keys for inputs and verify state transitions with `Runtime` tests or scripted input rather than relying only on screenshot comparisons.
