# Thread backend architecture

Thread is one Blood executable serving JSON over HTTP. PostgreSQL is its only durable store. The application binds to localhost. Registration writes to the users repository; session persistence is not exposed over HTTP. `/health` is process liveness; `/readyz` probes the database.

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
| `modules/health/` | Liveness result, independent of HTTP and PostgreSQL |
| `modules/users/` | Identity models and parameterized user and credential queries |
| `modules/auth/` | Registration routes, validation and account creation; session persistence |
| `tests/integration/` | Socket-free HTTP contract tests, tagged live PostgreSQL tests, and release smoke test |
| `blood-lint.json` | Native lint with public naming conventions enabled |
| `build/` | Ignored build output |
| `SECURITY.md` | Security boundaries and deployment requirements |

Direct dependencies are `http` and `sql.pg`. Live database tests use `@tag("postgres")` and require a disposable instance.

`main` provides the native libsodium binding and delegates to `app`, which composes `config`, `security`, `server`, `database`, `migrations`, and the registration routes. HTTP routes may call feature code or infrastructure for endpoints such as readiness; neither database infrastructure nor domain logic calls back into HTTP or application composition. Feature-specific queries belong with the feature, not in `database/`.

This is one package with `src: "."`. Directories organize files; their explicit `namespace` declarations and qualified references define module boundaries. Keep declarations `priv` unless another namespace needs them. Keep unit and repository tests in `*_tests.blood` beside the implementation and cross-component tests in `tests/integration/`. Blood discovers both and excludes them from normal builds.

Add `modules/<feature>/` only when implementing that feature, with a namespace such as `backend.boards`. Start with only the files the feature needs. Separate handlers, business rules, validation, and queries when they have distinct responsibilities. Do not add empty modules, generic `utils`/`shared` folders, repository abstractions, extra packages, or workspaces just to fit a template.

## HTTP boundary

`app/app.blood` composes the derived `Api.Http.App` with registration and readiness routes. The outer HTTP policy turns unmatched routes into problem JSON (preserving `Allow`) and applies CORS on `/api/v1/`. Registration explicitly decodes its JSON body so parsing failures return a generic problem without credential values. `POST /api/v1/validate` exercises the derived API without persistence.

Keep reactor-level limits in `http_limits()`. Parser, framing and transport failures can happen before the app layer and are not normalized there. There is no handler execution timeout. `server/request_log.blood` wraps the app policy and readiness layers, assigns a server-generated request ID, and logs the response and elapsed time. It records only registered route patterns, not raw URLs, credentials, or payloads. Database monitoring covers readiness probe duration and failures, not arbitrary query timings or pool gauges. Request metrics are derived from log events; the backend does not start a metrics service.

## Deployment boundary

Local development runs Blood natively on loopback and PostgreSQL in Compose. The production design routes public HTTPS through Nginx, which forwards private HTTP to Blood. Certbot manages the Let's Encrypt certificates. PostgreSQL is reachable only by the backend, not by public clients or Nginx. Scope future WebSocket upgrade handling to the routes that need it. See [SECURITY.md](SECURITY.md) for proxy trust, cookie and database transport requirements.

## Registration

`modules/auth/routes.blood` owns HTTP decoding, admission and response mapping. `validation.blood` defines accepted input. `service.blood` hashes the password under a bounded permit, releases the permit, then inserts the user through `modules/users/`. PostgreSQL's unique constraint arbitrates duplicate normalized emails. The response includes public identity fields only. Registration does not create a session.

## Identity persistence

`migrations/versions.blood` registers `2` (`create_users`) and `3` (`create_sessions`) with the existing migrator. The tables use PostgreSQL UUID defaults and live in the `thread` schema. `users` keeps the Argon2id password hash separate from ordinary identity results. Identity keys use trimmed, ASCII-lowercased email with bytewise uniqueness; the database rejects non-printable or non-ASCII canonical addresses, addresses without exactly one `@` and a nonempty part on both sides, and canonical values over 254 bytes. This is a persistence policy, not complete registration validation. It does not fold provider aliases or support internationalized email addresses.

`sessions` keeps only a unique 32-byte token digest, never the raw credential. Deleting a user cascades to their sessions. Session creation sets a 720-hour absolute lifetime; lookup excludes revoked or expired rows, and revocation is scoped to the owning user. Session repository operations remain private; the registration service calls only user creation.

## PostgreSQL

The app uses a bounded [`sql.pg`](https://github.com/anomalyco/blood/tree/v0.0.25/pkg/sql/pg) pool. The adapter exposes parameterized queries, transaction scopes and typed `sql.Error` values. The migration runner uses [`sql.migrate`](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/sql/migrate.blood) and takes a transaction-scoped advisory lock to serialize changes to the migration ledger. Reapplying the same migrations is a no-op. See [SECURITY.md](SECURITY.md) for transport requirements.
