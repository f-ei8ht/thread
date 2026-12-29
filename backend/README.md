# Thread backend

A local development HTTP service in [Blood](https://blood-lang.org/). `GET /health` checks that the process can answer requests; it does not check any external services.

## Quick start

Install Blood from the [official releases](https://github.com/anomalyco/blood/releases/tag/v0.0.25) and make sure `blood` is on your `PATH`. If you already have a newer Blood installer, run `blood toolchain install 0.0.25`. Native builds require Clang 16+ on Linux or the Xcode Command Line Tools on Apple Silicon. Install libsodium before building or running tests: `sudo apt-get install libsodium-dev` on Debian/Ubuntu, `sudo pacman -S libsodium` on Arch/Manjaro, or `brew install libsodium` on macOS. Blood links against the system library (`-lsodium`); deployment needs the matching runtime library. If the linker cannot find a Homebrew installation, set `LIBRARY_PATH` to `$(brew --prefix libsodium)/lib`. CI installs `libsodium-dev`.

From the project root, copy `.env.example` to `.env` and fill in a local `POSTGRES_PASSWORD`. Keep `.env` out of version control. Set `POSTGRES_USER`, `POSTGRES_DB`, and `POSTGRES_PASSWORD`. Compose publishes PostgreSQL on `127.0.0.1:5432`, so stop any other local instance using that port before starting Compose.

```sh
docker compose -f compose.dev.yaml up -d --wait
set -a
. ./.env
set +a
cd backend
blood --version
blood pkg fetch
blood run -- migrate
blood run
```

Compose runs only PostgreSQL, using the pinned `postgres:19.0-trixie` image and a named volume at `/var/lib/postgresql`. Blood runs natively and reads those same three variables from the shell. It connects to `127.0.0.1` without TLS for local development. Compose reads `.env` for interpolation but does not export it to the native process. Use shell-safe quoting in `.env` since the command above sources it.

Run `docker compose -f compose.dev.yaml down` from the project root to stop and remove the container while retaining the volume. Adding `-v` deletes the data. Credentials in `.env` apply when PostgreSQL initializes a fresh volume, not when it opens an existing one. Do not attach an older PostgreSQL major version's volume to this setup.

`blood run -- migrate` applies the `thread` schema, users and sessions tables. Apply migrations before using registration. If no migrations are pending, the command reports `Applied 0 migration(s)`.

In another terminal:

```sh
curl --fail --silent --show-error http://127.0.0.1:8080/health
# {"status":"ok"}
```

The server binds only to `127.0.0.1`; the default port is `8080`. Override it with `PORT=9090 blood run`. No port variable is needed for the default setup. Stop the server with Ctrl-C. Blood is pre-alpha; this setup is for local development, not production deployment. It does not enable TLS.

## HTTP contract

Health routes are unversioned. `POST /api/v1/validate` is a stateless diagnostic that decodes a JSON object with a `message` string and returns `{"status":"ok"}` without echoing or persisting the input.

```sh
curl -i http://127.0.0.1:8080/api/v1/validate \
  -H 'Content-Type: application/json' \
  --data '{"message":"hello"}'
```

Router misses (`404`), wrong methods (`405`, with `Allow`), and invalid JSON or a wrong JSON shape (`422`) use `application/problem+json`. Blood itself may answer errors detected before routing, such as `413` for an oversized body, using its own response format.

CORS is off unless `CORS_ORIGIN` is set. For browser development, run `CORS_ORIGIN=http://localhost:3000 blood run`. Use one exact serialized origin (scheme and host, non-default port if needed, no trailing slash). The v1 CORS policy permits `POST` with `Content-Type`, no credentials. CORS limits cross-origin browser reads; it is not authentication.

The HTTP server caps decoded request bodies at 64 KiB and uses native deadlines: 15 seconds to receive the request, 5 seconds between reads after the first byte, and 10 seconds to write a response. These are connection I/O limits, not handler execution deadlines.

## Register a local test account

Use fake credentials on the loopback server after applying migrations:

```sh
curl -i http://127.0.0.1:8080/api/v1/auth/register \
  -H 'Content-Type: application/json' \
  --data '{"email":"fixture@example.test","password":"local test fixture password","display_name":"Fixture"}'
```

`201 Created` returns `id`, normalized `email`, trimmed `display_name`, `email_verified: false`, and UTC `created_at`. It does not return a password hash or issue a session. The password must contain 15 to 128 Unicode code points (up to 512 UTF-8 bytes), with no trimming, normalization, or truncation. Display names must be 1 to 80 characters after trimming, without control characters. Email addresses use an ASCII dot-atom local part and a DNS-style domain, with a 254-byte total limit. Both parts are lowercased for identity and uniqueness.

Errors use `application/problem+json`: `422` for invalid input, `409` for duplicate email, `429` with `Retry-After` for admission limits, `503` for unavailable dependencies, and `500` for unexpected failures. Login and sessions are not exposed over HTTP.

## Logs and request IDs

Logs are JSON lines on stderr. `LOG_LEVEL` accepts `debug`, `info`, `warn`, or `error` and defaults to `info`. Set `LOG_LEVEL=debug` to include successful PostgreSQL probe timings. Failed probes, startup errors, and clean shutdown are logged without credentials or SQL details.

Requests that reach application middleware receive a server-generated `X-Request-ID`. The matching `http.request` log includes the method, route pattern, status, and handler duration in milliseconds. Logs omit raw paths, query strings, headers, and bodies. These events can be aggregated into request counts, latency, and error rates without a separate metrics endpoint. Parser-level rejections happen before middleware and do not get a request ID.

## Verify and build

From `backend/`, with dependencies already fetched:

```sh
blood --frozen test --skip-tag postgres
blood --frozen check
blood --frozen lint
```

Source lives in responsibility-based directories (`app/`, `config/`, `server/`, `database/`, `migrations/`, and `modules/`). Unit and repository tests live beside their code; cross-component tests live in `tests/integration/`. Choose a build profile; both write the same executable under the ignored `build/` directory:

```sh
mkdir -p build
blood --frozen build --dev -o build/thread-backend
# Or build an optimized release executable:
blood --frozen build --release -o build/thread-backend
```

Run the binary with `./build/thread-backend`. The release profile changes how the binary is built; it does not make this localhost-only setup production-ready.

`--frozen` uses the existing lockfile and package cache without fetching. Keep `package.blood` and `package.lock` together; run `blood pkg lock` when intentionally changing dependencies. Offline tests exercise routing, configuration and logging in-process. For PostgreSQL tests, export the database settings for a disposable Compose instance with its own empty volume. From `backend/`, run `blood --frozen run -- migrate`, then `BLOOD_NO_VERDICT_CACHE=1 blood --frozen test --tag postgres`. The suite writes fixture users and sessions, so never point it at a database you want to keep. Coverage includes parameter binding, constraints, rollback, concurrent duplicate account creation, expiry and revocation. To smoke-test the release binary, run `python3 tests/integration/release_smoke.py build/thread-backend` from `backend/` while the disposable database is up. `blood lint --fix --dry-run` previews lint fixes; this release does not expose a standalone `blood fmt` command. See [ARCHITECTURE.md](ARCHITECTURE.md) for module boundaries and database design.

## CI and security

[Backend CI](../.github/workflows/backend.yml) installs Blood 0.0.25, checks frozen dependencies, builds both profiles, and uses a fresh PostgreSQL 19 volume. It checks that rerunning migrations is a no-op. See [SECURITY.md](SECURITY.md) for security boundaries and deployment requirements.

## Agent skill

The official Blood 0.0.25 skill is included at [`.agents/skills/blood/`](../.agents/skills/blood/SKILL.md). Agents that discover project skills can load it from the checkout; no separate installation is needed. If your agent does not discover it, open `SKILL.md` directly. See [AGENTS.md](AGENTS.md) for version-matched references.
