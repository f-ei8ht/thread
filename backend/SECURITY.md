# Backend security

## Deployment boundaries

- Blood HTTP and the development PostgreSQL connection bind to loopback. The development configuration does not enable TLS. Do not expose either service directly or use this configuration with real credentials.
- Nginx is the public proxy design, with Let's Encrypt certificates managed by Certbot. Keep Blood reachable only from the proxy on loopback or an isolated private network. Do not log credential-bearing headers, cookies, or bodies at the proxy.
- Accept only configured public hosts. At the public edge, discard client-supplied `Forwarded` and `X-Forwarded-*` values and set only the metadata the backend needs from the trusted connection. Do not trust forwarded values from direct requests. Set `Secure` on production session cookies regardless of the private HTTP hop. Verify over public HTTPS that the browser receives the cookie flags and does not send the cookie over HTTP.
- Nginx does not secure PostgreSQL. Keep it off the public network and use least-privilege database roles. A remote database requires independently verified TLS with certificate and hostname validation. Blood 0.0.25's built-in cryptography and TLS are unaudited and are not for production use. The PostgreSQL client uses Blood's cryptography for SCRAM even without TLS; a private connection does not change that.
- Load PostgreSQL credentials from the environment. Keep the development `.env` out of version control, and use separate least-privilege database roles in production rather than the Compose bootstrap role.

## Authentication boundaries

Registration hashes passwords with system libsodium before inserting the user. It uses Argon2id v1.3 with 2 operations and 64 MiB of memory (libsodium's interactive parameters). Libsodium supplies a random salt and produces the encoded hash; the database stores that string, not the password. Password verification and rehash detection exist internally but are not exposed over HTTP. Rehash detection does not perform a rehash. Only pass trusted database hashes to verification because an encoded hash carries its own work parameters.

Registration allows 10 attempts per process per fixed 60-second window, including invalid submissions. It does not trust client or proxy headers for identity. A single non-queuing permit bounds concurrent password hashing; the HTTP handler still performs hashing synchronously. This process-wide limit is not a substitute for production abuse controls: callers share a quota, counters reset on restart, and each replica has its own quota. `409` discloses that an email is registered. Review enumeration risk and add edge protections before public deployment.

Blood links with `-lsodium` and refuses to start the HTTP listener if `sodium_init` or the encoded-buffer size check fails. The private C bindings borrow buffers only for the duration of a call. `sodium_memzero` clears fixed temporary password-hash buffers; it cannot clear copies in managed strings, HTTP receive buffers, registers, or driver allocations. Native traps may prevent deferred cleanup. Do not claim guaranteed erasure of submitted passwords.

Account registration does not issue a token. Internal token primitives use libsodium `randombytes_buf` for 32 bytes and `crypto_hash_sha256` for the digest. Libsodium's random buffer API does not report a recoverable RNG failure. If token issuance is added, do not substitute a noncryptographic RNG. PostgreSQL UUIDs are identifiers, not session secrets. Session rows store digests only; active lookup enforces expiry and revocation.

Browser sessions require `HttpOnly`, `Secure`, and `SameSite=Lax` cookies and CSRF protection on cookie-authenticated mutations. `http.Cookie.get` returns the first matching cookie and does not validate token shape or reject duplicates. Reject ambiguous credentials before authentication. Bound password hashing work and enforce login rate limits before accepting credentials.

## Logging

Application request logs contain route patterns and generated request IDs, not raw URLs, headers, or bodies. Readiness returns a generic 503 without database diagnostics. Do not log credentials, password hashes, token digests, or raw PostgreSQL errors. The development database uses terse errors and disables bind-parameter logging. Keep equivalent protections on databases that handle credentials.

References: [Blood crypto](https://github.com/anomalyco/blood/blob/v0.0.25/std/crypto/README.md), [random service](https://github.com/anomalyco/blood/blob/v0.0.25/std/rand.blood), [HTTP](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/http/README.md), [PostgreSQL client](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/pg/README.md).
