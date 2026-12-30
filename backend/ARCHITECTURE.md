# Thread backend architecture

Thread is one Blood executable serving JSON over HTTP. PostgreSQL is its only durable store. The application binds to localhost. Registration writes to the users repository, and login issues database-backed sessions. `GET` and `PATCH /api/v1/users/me` consume sessions, and protected auth routes list and revoke them or change the account password. `/health` is process liveness; `/readyz` probes the database.

## Layout and boundaries

| File | Responsibility |
| --- | --- |
| `package.blood`, `package.lock` | Single package, compiler pin, entry point, dependency versions and capability grants |
| `main.blood` | Entry point; delegates to `backend.app.run` |
| `app/app.blood` | Composition root: load config, choose command, own the pool lifetime, start the server |
| `config/` | HTTP and database environment settings and validation |
| `server/` | Route registration, request policy, readiness adapter, listener and graceful shutdown |
| `database/` | PostgreSQL operations and migration execution; no HTTP or feature dependency |
| `observability/` | JSON event encoding and severity filtering through Blood's standard logger sink (`Stdio`) |
| `security/` | Native libsodium bindings and password and token primitives |
| `migrations/` | Ordered SQL migration definitions registered with Blood's native migrator |
| `modules/workspaces/` | Workspace routes, role checks, transaction boundaries, and invitation lifecycle |
| `modules/boards/` | Board routing, content visibility, lifecycle recovery, memberships, and personal stars |
| `modules/health/` | Liveness result, independent of HTTP and PostgreSQL |
| `modules/users/` | Identity models, parameterized user and credential queries, and the protected current-user route |
| `modules/auth/` | Registration, credential verification, login admission, token issuance, request authentication and session management |
| `tests/integration/` | Socket-free HTTP contract tests, tagged live PostgreSQL tests, and release smoke test |
| `blood-lint.json` | Native lint with public naming conventions enabled |
| `build/` | Ignored build output |
| `SECURITY.md` | Security boundaries and deployment requirements |

Direct dependencies are `http` and `sql.pg`. Live database tests use `@tag("postgres")` and require a disposable instance.

`main` provides the native libsodium binding and delegates to `app`, which composes `config`, `security`, `server`, `database`, `migrations`, and the authentication routes. HTTP routes may call feature code or infrastructure for endpoints such as readiness; neither database infrastructure nor domain logic calls back into HTTP or application composition. Feature-specific queries belong with the feature, not in `database/`.

This is one package with `src: "."`. Directories organize files; their explicit `namespace` declarations and qualified references define module boundaries. Keep declarations `priv` unless another namespace needs them. Keep unit and repository tests in `*_tests.blood` beside the implementation and cross-component tests in `tests/integration/`. Blood discovers both and excludes them from normal builds.

Add `modules/<feature>/` only when implementing that feature, with a namespace such as `backend.boards`. Start with only the files the feature needs. Separate handlers, business rules, validation, and queries when they have distinct responsibilities. Do not add empty modules, generic `utils`/`shared` folders, repository abstractions, extra packages, or workspaces just to fit a template.

## HTTP boundary

`app/app.blood` composes the derived `Api.Http.App` with authentication, current-user and readiness routes. The outer HTTP policy turns unmatched routes into problem JSON (preserving `Allow`) and applies CORS on `/api/v1/` except on login, session management, and the current-user route. Authentication routes explicitly decode JSON so parsing failures return a generic problem without credential values. `POST /api/v1/validate` exercises the derived API without persistence.

Keep reactor-level limits in `http_limits()`. Parser, framing and transport failures can happen before the app layer and are not normalized there. There is no handler execution timeout. `server/request_log.blood` wraps the app policy and readiness layers, assigns a server-generated request ID, and logs the response and elapsed time. It records only registered route patterns, not raw URLs, credentials, or payloads. Database monitoring covers readiness probe duration and failures, not arbitrary query timings or pool gauges. Request metrics are derived from log events; the backend does not start a metrics service.

## Deployment boundary

Local development runs Blood natively on loopback and PostgreSQL in Compose, published only on loopback. Clients connect directly to Blood; no proxy or TLS configuration is required. Public deployment is deferred. See [SECURITY.md](SECURITY.md) for the public-launch gates.

## Registration

`modules/auth/routes.blood` owns HTTP decoding, admission and response mapping. `validation.blood` defines accepted input. `service.blood` hashes the password under a bounded permit, releases the permit, then inserts the user through `modules/users/`. PostgreSQL's unique constraint arbitrates duplicate normalized emails. The response includes public identity fields only. Registration does not create a session.

## Login and session issuance

`modules/auth/login_routes.blood` enforces the transport boundaries, validates input and maps service outcomes to HTTP responses. `login_limits.blood` keeps bounded account counters shared by both endpoints, in addition to one process-wide login quota. Forwarded headers never select a rate-limit bucket. `login.blood` queries credentials once, verifies under the same password permit used by registration, and uses a startup-generated dummy hash on a miss. After releasing the permit it creates a session in a short transaction that locks the user row and rechecks the hash it verified. It returns only the public identity, an opaque base64url token, and the stored expiry. The browser route puts the credential in a cookie and returns a separate session-bound CSRF tag in JSON. The native route returns the credential in JSON without a CSRF tag. Neither login handler authenticates subsequent requests.

## Protected routes

`modules/auth/middleware.blood` decodes one credential, hashes the raw bytes through libsodium, and resolves an unexpired, unrevoked session with an existing user. It then calls the route's Blood `ProtectedHandler` service with a typed `SessionIdentity` containing only the user ID, session ID and transport. Blood's `http.Request` has no application context slot, so the identity is passed explicitly to the handler rather than stored in the request, encoded in a header, or kept in shared state.

Routes opt in by providing their handler and calling `with_session`. `modules/users/routes.blood` registers `GET` and `PATCH /api/v1/users/me`. The handler reads or updates only the authenticated user. PATCH accepts only the display name and writes `updated_at` along with it. Public routes bypass the guard. Authentication does not grant permission to access workspace resources. Session verification is read-only and does not change `last_seen_at` or expiration.

## Session management

`modules/auth/session_routes.blood` opts into the shared guard for listing and revocation. For a cookie-authenticated mutation, the guard checks the exact configured origin and verifies a session-bound CSRF tag with libsodium before calling `ProtectedHandler`. Bearer requests bypass only that browser-specific check, not session verification. Raw tokens and CSRF material are not passed to the handler.

Handlers use the authenticated user ID for every query. The list reads only the fields needed to render up to 50 active sessions. Current-session logout uses the trusted session ID; targeted revocation requires an owned, active UUID. Logout-all is one user-scoped `UPDATE`. PostgreSQL rechecks conditional single-session updates under concurrent writes, so just one competing targeted revocation succeeds. Revocation blocks future authentication, but does not cancel requests that already passed the guard.

## Password changes

`modules/auth/password_change.blood` verifies the current password and hashes its replacement under the shared non-queuing password-work permit. No PostgreSQL transaction is open during this work. The replacement transaction conditionally updates the verified hash, then revokes every unrevoked session for that user. If sign-in gets the user lock first, its newly inserted session is included in revocation. If the password change gets the lock first, a login that verified the old hash cannot insert a session. A competing change using the same old hash cannot commit a second replacement. No schema change is needed.

## Identity persistence

`migrations/versions.blood` registers `2` (`create_users`) and `3` (`create_sessions`) with the existing migrator. The tables use PostgreSQL UUID defaults and live in the `thread` schema. `users` keeps the Argon2id password hash separate from ordinary identity results. Identity keys use trimmed, ASCII-lowercased email with bytewise uniqueness; the database rejects non-printable or non-ASCII canonical addresses, addresses without exactly one `@` and a nonempty part on both sides, and canonical values over 254 bytes. This is a persistence policy, not complete registration validation. It does not fold provider aliases or support internationalized email addresses.

`sessions` keeps only a unique 32-byte token digest, never the raw credential. Deleting a user cascades to their sessions. Session creation sets a 720-hour absolute lifetime; lookup excludes revoked or expired rows, and revocation is scoped to the owning user. Session repository operations remain private. Login calls session creation, the HTTP guard calls active lookup, and session routes call owner-scoped listing and revocation. There is no session cleanup worker.

## Workspaces

Migration 4 adds `workspaces`, `workspace_members`, and `workspace_invitations`. Membership is the only owner source. Its composite primary key prevents duplicate membership, a partial unique index prevents multiple owners, and deferred constraint triggers prohibit a surviving workspace without an owner. Creation inserts the workspace and owner in one transaction. Transfer demotes the old owner before promoting the recipient, in the same transaction. Deleting a workspace cascades to its memberships and invitations; user foreign keys restrict account deletion (not yet supported).

Workspace authorization reads roles from PostgreSQL. Mutations take the workspace row lock before re-reading the actor role, then perform owner-scoped operations. Invitation acceptance takes that same lock before validating the pending grant, intended recipient and inviter’s current role. It marks the invitation and inserts the member atomically. The pending-invitation index prevents duplicates; resending after expiry converts the expired pending record to revoked before inserting its replacement. The inbox omits expired invitations and grants no longer backed by an authorized inviter. There is no email delivery or cleanup worker.

## Boards

Migration 5 adds boards, explicit board memberships and personal stars. Composite foreign keys bind each membership/star to both the board’s workspace and the user’s workspace membership. The application takes the workspace row lock before rechecking board access and writing any board state. This orders workspace removal, role changes, archival, and deletion with board mutations. Reads authorize against the current workspace and board membership, including stars and counts. Recovery is a distinct authority, not a content role.

Creation inserts the board and its creator’s admin membership in one transaction. Deferred database checks reject a surviving board without an explicit admin. Workspace member removal and leave block if they would remove the last administrator of any board, including archived boards. Deleting a workspace cascades through boards, board members and stars. Removing a private-board member or making a board private discards stars that no longer have access. Restoring an archived board keeps its accessible stars and memberships. There are no list or card tables.

## PostgreSQL

The app uses a bounded [`sql.pg`](https://github.com/anomalyco/blood/tree/v0.0.25/pkg/sql/pg) pool. The adapter exposes parameterized queries, transaction scopes and typed `sql.Error` values. The migration runner uses [`sql.migrate`](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/sql/migrate.blood) and takes a transaction-scoped advisory lock to serialize changes to the migration ledger. Reapplying the same migrations is a no-op. See [SECURITY.md](SECURITY.md) for transport requirements.
