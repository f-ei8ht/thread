# Backend security capability assessment

Reviewed Blood 0.0.25 on Linux with the package lock used by Thread. **Verified** means the API, upstream source, or a local behavior was checked as specified below. It does not mean independently audited or approved for production.

| Capability | Status | Evidence and limitation |
| --- | --- | --- |
| OS-backed random bytes | Verified API and Linux source | `std.sys.Random.bytes` with `Random.Live` uses the operating system's `getentropy` and exposes errors. Fixed/test layers and general-purpose PRNGs are not a source of session secrets. |
| Password hashing | Available; production use unverified | The installed compiler exposes `std.crypto.argon2id` and `pbkdf2_hmac_sha256`. Upstream documents Argon2 RFC vectors but explicitly says its crypto is unaudited. No vetted password-hashing integration is selected for Thread. |
| SHA-256 and HMAC | Verified API availability; production assurance unverified | `std.crypto.sha256` and `hmac_sha256` are present. Local PostgreSQL SCRAM authentication works through the first-party client. This is an interoperability check, not a cryptographic audit. |
| Constant-time comparison | Verified API availability; compiled timing behavior unverified | `std.crypto.ct_eq` is present and the first-party PostgreSQL client uses it for SCRAM. Thread has not independently validated a security-sensitive comparison end to end. |
| HTTP and PostgreSQL TLS | Available upstream; unsupported in Thread's current runtime configuration | The pinned HTTP package and PostgreSQL adapter offer TLS paths; Thread uses plain HTTP on loopback and disables database TLS on a loopback-only client connection. Upstream TLS is unaudited. SCRAM still uses unaudited crypto when TLS is disabled. |
| Parameterized SQL | Verified locally | The integration test binds a string with SQL-like content and checks it round-trips as data. It also checks transactions and constraint failure. Do not interpolate untrusted values or identifiers into SQL. |
| HTTP resource limits | Verified locally in part | The release smoke verifies the 64 KiB body cap. The earlier live smoke verified the 5 s stalled-body deadline. Native config also sets a 15 s request receive deadline and a 10 s write deadline; write saturation and handler execution deadlines are not verified. |
| Session token generation | Building blocks available; session design unverified | An OS-backed random API exists, but no session implementation, storage, expiry, cookie policy or token encoding has been reviewed. Request IDs are process-local correlation IDs, not secrets. |
| Dependency integrity and runtime | Artifact and lock verification checked; runtime safety unverified | The pinned installer verified release checksums; frozen checks used `package.lock`. Upstream warns that the ownership checker has known gaps. HTTP traps can still exit the process. This is not a runtime or supply-chain audit. |

Configuration requires explicit PostgreSQL credentials from the environment. The development `.env` is ignored. Do not log it or commit it. Compose creates a development bootstrap role with elevated privileges; do not copy those privileges into production. Request logs use route patterns and generated request IDs, not raw URLs, headers, or bodies. The smoke test checks that sensitive input does not appear in logs. Readiness returns a generic 503 without database diagnostics. Environment variables remain visible to sufficiently privileged local processes.

Before real-user authentication, select and review vetted password hashing and a supported TLS deployment path. Review secure random failure handling, cookie/session settings, rate limits, and least-privilege database roles before accepting real credentials. Do not implement new cryptography in Blood as a workaround.

References: [pinned crypto notes](https://github.com/anomalyco/blood/blob/v0.0.25/std/crypto/README.md), [random service](https://github.com/anomalyco/blood/blob/v0.0.25/std/rand.blood), [HTTP and TLS notes](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/http/README.md), [PostgreSQL client](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/pg/README.md).
