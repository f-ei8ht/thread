# Blood backend

Follow the repository-wide rules in [../AGENTS.md](../AGENTS.md), including the ban on Git commands and the guidance for configuration, comments, and suggested commit messages.

- Run Blood commands from `backend/`. `package.blood` pins Blood 0.0.25; keep `package.lock` checked in and only regenerate it for intentional dependency changes.
- Before editing `.blood` files, load the [pinned Blood skill](../.agents/skills/blood/SKILL.md). Prefer the pinned compiler's `blood guide`, `blood guide std`, and `blood guide list` over examples from upstream `HEAD`.
- [ARCHITECTURE.md](ARCHITECTURE.md) is the source of truth for file placement and dependency direction. Keep `main.blood` as a thin entry point and put new code in its owning directory: `app/`, `config/`, `server/`, `database/`, `security/`, `migrations/`, or `modules/<feature>/`. No new root implementation files, placeholder modules, or generic utility directories.
- Keep unit tests beside their source as `*_tests.blood`. Put tests that exercise several components together in `tests/integration/`. Use explicit namespaces and keep declarations private unless another namespace needs them. Keep SQL and HTTP out of domain rules; wire dependencies in `app/`.
- Keep native libsodium bindings in `security/`. Install the development package before native builds and tests. Use `observability/` for structured logs. Never log raw URLs, request bodies, authentication headers, credentials, password hashes, token digests, or raw database errors.
- Run `blood --frozen test --skip-tag postgres` while editing. Run tests tagged `postgres` only against an isolated database, with `BLOOD_NO_VERDICT_CACHE=1`. Before handing off, run frozen check, lint, and both native build profiles. Keep the repeat-migration CI check strict: a rerun must report zero newly applied migrations. Do not expose the pre-alpha service publicly or enable Blood's unaudited TLS or cryptography for production. Read [SECURITY.md](SECURITY.md) before proposing authentication changes.

- Preserve Phase 08's lock order: verify or hash outside transactions; session issuance and password replacement lock the user row before writing sessions. Recheck the verified hash before issuing a session. Keep these concurrency checks in the PostgreSQL suite.

- Keep membership authoritative for workspace roles. Lock the workspace row before rechecking permissions and mutating membership or invitations. Do not weaken the one-owner index or deferred owner checks when adding workspace-scoped features.

- Board writes must take the parent workspace lock before rechecking membership and board permissions. Keep private-board recovery separate from any content access and preserve the deferred board-admin invariant.

## Upstream references (v0.0.25)

- [Release and toolchain downloads](https://github.com/anomalyco/blood/releases/tag/v0.0.25)
- [Blood agent skill](https://github.com/anomalyco/blood/tree/v0.0.25/skills/blood)
- [Language guide](https://github.com/anomalyco/blood/blob/v0.0.25/docs/guide/language.md) and [testing guide](https://github.com/anomalyco/blood/blob/v0.0.25/docs/guide/testing.md)
- [Packages, lockfiles, and capability grants](https://github.com/anomalyco/blood/blob/v0.0.25/docs/guide/packages.md)
- [HTTP API and server examples](https://github.com/anomalyco/blood/tree/v0.0.25/pkg/http)
