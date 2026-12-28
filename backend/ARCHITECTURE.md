# Thread backend architecture

Thread is one Blood executable serving JSON over HTTP. PostgreSQL is its only durable store. The application binds to localhost and has no product features. `/health` is process liveness; `/readyz` probes the database.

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
| `migrations/` | Ordered SQL migration definitions registered with Blood's native migrator |
| `modules/health/` | Liveness result, independent of HTTP and PostgreSQL |
| `tests/integration/` | Socket-free HTTP contract tests, tagged live PostgreSQL tests, and release smoke test |
| `blood-lint.json` | Native lint with public naming conventions enabled |
| `build/` | Ignored build output |
| `SECURITY.md` | Capability evidence, security limits and authentication prerequisites |

The milestone audit kept the dependency direction and single executable intact. Direct dependencies are `http` and `sql.pg`; the manifest grants support their pinned dependency graph. Offline tests use Blood's test kit, while live database tests use `@tag("postgres")` and must target a disposable instance. The release smoke exercises the real listener and native PostgreSQL pool.

`main` depends on `app`, which composes `config`, `server`, `database`, and `migrations`. HTTP routes may call feature code or infrastructure for endpoints such as readiness; neither database infrastructure nor domain logic calls back into HTTP or application composition. Feature-specific queries belong with the feature, not in `database/`.

This is one package with `src: "."`. Directories organize files; their explicit `namespace` declarations and qualified references define module boundaries. Keep declarations `priv` unless another namespace needs them. Use `*_tests.blood` beside implementation for unit tests and `tests/integration/` for tests that exercise components together. Blood discovers both and excludes them from normal builds.

Add `modules/<feature>/` only when implementing that feature, with a namespace such as `backend.boards`. Start with only the files the feature needs. Separate handlers, business rules, validation, and queries when they have distinct responsibilities. Do not add empty modules, generic `utils`/`shared` folders, repository abstractions, extra packages, or workspaces just to fit a template.

## What we adopted from Blood

The [v0.0.25 TodoBackend](https://github.com/anomalyco/blood/tree/v0.0.25/bench/everyday/todobackend) wires HTTP, typed `sql.Db` queries and a live database layer at the entry point; it uses SQLite for that benchmark, which Thread will not copy. Thread uses the pinned [HTTP package's typed service and loopback example](https://github.com/anomalyco/blood/tree/v0.0.25/pkg/http). We use native Blood build, lint and test commands and keep configuration in the process environment rather than adding a config loader. Startup logs go to stderr; no logging package is needed yet.

## HTTP boundary

`app/app.blood` provides the derived `Api.Http.App` wrapped by one `http.App` policy layer. That layer forwards route registration, turns unmatched routes into native problem JSON (preserving `Allow`), and uses Blood's CORS helpers on `/api/v1/`. The body decoder in `@derive(http.Api)` produces native JSON problems for malformed input. `POST /api/v1/validate` exercises this boundary without business logic or persistence.

Keep reactor-level limits in `http_limits()`. Parser, framing and transport failures can happen before the app layer and are not normalized there. There is no handler execution timeout. `server/request_log.blood` wraps the app policy and readiness layers, assigns a server-generated request ID, and logs the response and elapsed time. It records only registered route patterns, not raw URLs, credentials, or payloads. Database monitoring covers readiness probe duration and failures, not arbitrary query timings or pool gauges. Request metrics are derived from log events; the backend does not start a metrics service.

## PostgreSQL feasibility (Blood 0.0.25)

- A temporary standalone probe resolved, checked and built first-party `sql.pg` with Blood 0.0.25, opened its pool against a disposable PostgreSQL 17 container, and read `42` via a bound `$1` parameter. The container was removed. The probe used loopback, SCRAM and no TLS; it does not establish production transport security.
- The pinned [`pg`](https://github.com/anomalyco/blood/tree/v0.0.25/pkg/pg) client exposes connection lifecycle, parameterized `exec`/`query`, transactions, savepoints and typed errors with SQLSTATE. [`sql.pg`](https://github.com/anomalyco/blood/tree/v0.0.25/pkg/sql/pg) adds bounded pooling, transaction integration and SQLSTATE-to-`sql.Error` mapping. The pinned [`sql.migrate`](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/sql/migrate.blood) is a library API, not a migration CLI verified here.
- The app uses first-party `sql.pg` and a bounded pool. The PostgreSQL 19 Compose smoke test verified startup, `/readyz`, and persistence across container recreation. The initial migration and repeat execution now pass locally in both build profiles. An earlier build tried to reapply an already recorded migration; its cause was not isolated. CI keeps a strict repeat-migration check so the regression cannot pass unnoticed.
- Pool limits, transaction rollback and migration application still need live project tests before adding feature persistence. Blood's crypto and TLS are unaudited; SCRAM uses that crypto even with TLS disabled. Do not deploy this setup or send real credentials over it. No production auth or TLS strategy is selected.
