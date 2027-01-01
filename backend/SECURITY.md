# Backend security

## Local-only development

- Run Blood natively on loopback and PostgreSQL through Docker Compose with its port published only on loopback. Neither connection uses TLS here. Use disposable credentials. Nginx, trusted-proxy support, and public deployment are deferred; do not publish either listener.
- Forwarded addresses are ignored. The old `AUTH_TRUST_PROXY=true` setting is rejected at startup because it did not verify the immediate peer. Unset it or leave it `false` for local development.
- Load PostgreSQL credentials from the environment and keep the development `.env` out of version control. The pinned PostgreSQL client uses Blood's cryptography for SCRAM even without TLS; loopback does not make this implementation production-ready.

## Authentication boundaries

Registration hashes passwords with system libsodium before inserting the user. It uses Argon2id v1.3 with 2 operations and 64 MiB of memory (libsodium's interactive parameters). Libsodium supplies a random salt and produces the encoded hash; the database stores that string, not the password. Login verifies using the stored hash, never a client-supplied hash. Before invoking libsodium, verification rejects stored hashes that request more than 64 MiB, two passes, or one lane, or that use a different algorithm or version. This keeps corrupt or imported hashes within the same work budget as registration. Unknown accounts use a valid hash generated at startup at the same Argon2id cost as new registrations; unknown email and wrong password return the same `401`. This reduces timing differences but does not guarantee constant response times across database lookups or hash parameters. Login checks stored hash metadata with libsodium's rehash detector but does not rewrite passwords.

Registration allows 10 attempts per process per fixed 60-second window, including invalid submissions. It does not trust client or proxy headers for identity. A single non-queuing permit bounds concurrent password hashing; the HTTP handler still performs hashing synchronously. This process-wide limit is not a substitute for production abuse controls: callers share a quota, counters reset on restart, and each replica has its own quota. `409` discloses that an email is registered. Review enumeration risk and add edge protections before public deployment.

Blood links with `-lsodium` and refuses to start the HTTP listener if `sodium_init` or the encoded-buffer size check fails. The private C bindings borrow buffers only for the duration of a call. `sodium_memzero` clears fixed temporary password-hash buffers; it cannot clear copies in managed strings, HTTP receive buffers, registers, or driver allocations. Native traps may prevent deferred cleanup. Do not claim guaranteed erasure of submitted passwords.

Registration does not issue a token. Login generates 32 bytes with libsodium `randombytes_buf` and stores only their SHA-256 digest. HTTP carries the bytes as 43 characters of unpadded base64url. Libsodium's random buffer API does not report a recoverable RNG failure. PostgreSQL UUIDs are identifiers, not session secrets. Sessions expire after 720 hours. The request guard uses a read-only lookup that requires an unexpired, unrevoked session and an existing user. `GET /api/v1/users/me` is the first route that uses this guard. Reads neither update `last_seen_at` nor extend expiration.

Login permits 8 attempts per normalized account and 30 per process per fixed 60-second window shared across both login endpoints. The process quota also counts malformed input after transport checks. The account counter holds at most 1,024 keys and fails closed for new keys until the window resets. Registration and login reject missing or repeated `Content-Type` fields and require JSON. Login and registration share one non-queuing password-work permit. Counters reset on process restart, are not shared across replicas, and can deny service to users sharing an address or to targeted accounts. This is not edge abuse protection.

### Login transports

- Browser login requires a matching configured `AUTH_BROWSER_ORIGIN` and a JSON body. The host-only cookie has `HttpOnly`, `Secure`, `SameSite=Lax`, `Path=/`, and the database expiry rounded down to whole seconds. Only explicit loopback HTTP development may disable `Secure`.
- Native login returns the bearer credential in JSON and rejects browser `Origin` and `Sec-Fetch-Site` headers. Login, session management, and the protected profile route do not opt into CORS. The local smoke test sends cookies explicitly; it does not verify browser behavior.

### Protected requests and CSRF

The guard accepts only the canonical issued token. It rejects repeated authorization fields, repeated `thread_session` cookies (including across separate cookie fields), and requests that present both transports. It does not choose one credential over another. The authenticated context records the transport, without retaining the token or digest.

`GET` and `HEAD` on profile and session listing are read-only. For cookie-authenticated mutations, the guard requires one exact configured `Origin` and one `X-Thread-CSRF` header carrying the `csrf_token` from browser login. That token is an unpadded base64url HMAC-SHA256 tag from libsodium, keyed by the random session secret over a fixed versioned CSRF label. Verification uses libsodium's MAC verifier. The tag is not the stored digest and cannot authenticate requests; it is not persisted in PostgreSQL. Missing, duplicate, invalid or other-session CSRF inputs fail closed. Secure cookies, same-origin routing and CORS restrictions still apply. Do not infer the allowed origin from `Host` or forwarded headers. Bearer-only calls do not require a browser origin and cannot fall back to cookies.

Successful revocation of the current cookie session clears `thread_session` with the same host-only scope, path and security flags. Revocation of another session leaves the current cookie intact. Owner checks are in the database operations, and foreign session IDs are indistinguishable from absent targets. Logout-all applies to rows visible to its update; it does not block future sign-ins or cancel requests already authenticated.

## Password changes

Password changes require an authenticated session and the current password. The endpoint allows five attempts per authenticated account per fixed 60-second process-local window, using a separate bounded counter from login. Invalid bodies count toward this limit. The same password-work permit used by login and registration bounds Argon2id verification and hashing. Both happen outside database transactions. The hash update and all-session revocation commit together; login rechecks the verified hash under the same user row lock before issuing a session. Requests that already authenticated are not cancelled. A `204` means the current session was revoked too, and cookie clients receive a clearing cookie. Do not retry automatically if the outcome is unknown.

## Workspace authorization and invitation privacy

A session identifies the actor, not their workspace role. The service uses membership-scoped reads and rechecks roles under the workspace row lock for mutations. The same lock serializes ownership transfer, member removal, and invitation responses. Never treat a hidden Rune control as authorization. Workspace and invitation routes are non-CORS and use the existing CSRF policy for cookie mutations.

Invitation creation does not return account existence, recipient details, or an invitation ID. Valid requests for unknown addresses, existing members, and duplicate pending invites receive the same acknowledgement. Authorized workspace managers can see role-filtered pending invitations by display name, not email. Therefore a manager can still infer that a request created a pending record by comparing counts; this is not strong protection against enumeration by an authorized manager. Keep this feature local-only until invitation abuse and privacy are reviewed. Invite quotas are bounded and process-local; they are not a replacement for edge controls.

## Board authorization

| Actor | Read metadata, canvas and explicit members | Star active boards | Edit board or manage memberships | Archive, restore, delete archived board |
| --- | --- | --- | --- | --- |
| Explicit board admin with workspace membership | Yes | Yes | Yes, while active | Yes |
| Explicit board member with workspace membership | Yes | Yes | No | No, unless also a workspace manager |
| Workspace member without an explicit role | Workspace-visible only | Workspace-visible only | No | No |
| Workspace owner/admin without an explicit role | Workspace-visible only | Workspace-visible only | No | Yes, as recovery |
| Outsider | No | No | No | No |

Workspace recovery exposes only opaque IDs and archived state for private boards the manager cannot read. It permits archive, restore and archive-first deletion without returning board content, names, membership or stars. It cannot grant anyone board access. Do not use recovery authority to authorize future list or card access. Removing or leaving as the last board administrator is blocked until another administrator is in place or the board is archived and deleted. Workspace deletion by the owner deletes its boards as well.

## Logging

Application request logs contain route patterns and generated request IDs, not raw URLs, headers, or bodies. Readiness returns a generic 503 without database diagnostics. Do not log credentials, CSRF tags, password hashes, token digests, or raw PostgreSQL errors. The development database uses terse errors and disables bind-parameter logging. Keep equivalent protections on databases that handle credentials.

## Public-launch gates

- Verify public HTTPS, certificate validation and renewal, and browser cookie and CSRF behavior over the deployed origin. If deploying behind Nginx, establish and test immediate-peer trust and prevent spoofed forwarded metadata before using it for client identity. Keep Blood and PostgreSQL private.
- Verify production PostgreSQL transport and authentication independently. Remote connections require verified encryption with certificate and hostname validation. Do not rely on Blood 0.0.25's unaudited TLS or cryptography for production. Use separate least-privilege roles and a tested backup and restore process.
- Revisit the local-development minimum of 8 characters for new passwords. [NIST SP 800-63B-4](https://pages.nist.gov/800-63-4/sp800-63b.html#passwords) requires 15 for password-only authentication and allows 8 when passwords are used with MFA. Add a common or compromised password blocklist before public deployment.
- Add email verification and password recovery. Review registration's `409` enumeration risk and add public abuse controls; the local process quotas and dummy password verification are not production defenses.
- Define and test retention and bounded cleanup for expired and revoked sessions before public traffic. These rows cannot authenticate but accumulate in persistent databases. For local development, use a disposable database and reset it when fixtures are no longer needed.

References: [Blood crypto](https://github.com/anomalyco/blood/blob/v0.0.25/std/crypto/README.md), [random service](https://github.com/anomalyco/blood/blob/v0.0.25/std/rand.blood), [HTTP](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/http/README.md), [PostgreSQL client](https://github.com/anomalyco/blood/blob/v0.0.25/pkg/pg/README.md).
