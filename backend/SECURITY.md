# Backend security

## Deployment boundaries

- Blood HTTP and the development PostgreSQL connection bind to loopback. The development configuration does not enable TLS. Do not expose either service directly or use this configuration with real credentials.
- Nginx is the intended public HTTPS terminator. Keep the Blood listener private and do not log credential-bearing headers, cookies, or bodies at the proxy. Nginx does not secure the separate PostgreSQL connection.
- Blood 0.0.25's built-in cryptography and TLS are unaudited and are not for production use. The PostgreSQL client uses Blood's cryptography for SCRAM even without TLS. Review the database transport and authentication before deployment.
- Load PostgreSQL credentials from the environment. Keep the development `.env` out of version control, and use separate least-privilege database roles in production rather than the Compose bootstrap role.

## Authentication boundaries

Thread has user and session repositories but no authentication endpoints. The repositories accept an encoded Argon2id password hash and a 32-byte session token digest, not raw credentials. User lookups do not return password hashes; credential lookup is separate. Expiry and revocation are enforced by the session lookup query.

Use libsodium for Argon2id hash and verification (`crypto_pwhash_str_alg`, `crypto_pwhash_str_verify`), token hashing (`crypto_hash_sha256`), and constant-time comparison where required (`sodium_memcmp` with a fixed public length). The backend does not yet link libsodium. Generate opaque session secrets with `std.sys.Random.Live`; fail closed on errors or a wrong-length result. PostgreSQL UUIDs are identifiers, not session secrets.

Browser sessions require `HttpOnly`, `Secure`, and `SameSite=Lax` cookies and CSRF protection on cookie-authenticated mutations. `http.Cookie.get` returns the first matching cookie and does not validate token shape or reject duplicates. Reject ambiguous credentials before authentication. Bound password hashing work and enforce login rate limits before accepting credentials.

## Logging

Application request logs contain route patterns and generated request IDs, not raw URLs, headers, or bodies. Readiness returns a generic 503 without database diagnostics. Do not log credentials, password hashes, token digests, or raw PostgreSQL errors. The development database uses terse errors and disables bind-parameter logging. Keep equivalent protections on databases that handle credentials.

References: [Blood crypto](https://github.com/anomalyco/blood/blob/v0.0.25/std/crypto/README.md), [random service](https://github.com/anomalyco/blood/blob/v0.0.25/std/rand.blood), [HTTP](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/http/README.md), [PostgreSQL client](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/pg/README.md).
