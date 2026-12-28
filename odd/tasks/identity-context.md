# Identity and exclusive branch context

Objective: first build slice — a new local Postgres cluster and a secure first-party identity with one active branch.
Branch: feature/identity-context
Delivery: ask-on-risk. Forecast about 900–1400 authored lines. Runner: `cargo test --manifest-path backend/Cargo.toml`

## Specs

S1. "necesito que el PostgreSQL sea nuevo para este proyecto"
Check: a second cluster, own data directory, port 5433. The Homebrew cluster on 5432 is not used and its databases are not modified.

S2. "No ocupemos Google, pero necesito que el acceso sea seguro. Y en general, la app tiene que ser segura."
Check: no Google login. Argon2id password hashes, opaque HttpOnly session cookie, no user enumeration, failed-login lockout, forced password change, server-side authorization, audit of login and branch switch.

S3. "No podemos guardar el nombre de la tarjeta ni nada." "Pero esta aplicación no va a interactuar con el tema de cobranza."
Check: schema has no cardholder, PAN, expiry, or CVV column. No payment-processor client.

S4. "Si ya estás, empieza a construir. Por favor, valida todo y trabaja como todo un profesional."
Check: automated tests against the new Postgres, observed RED then GREEN for the rules below. README states how to run them.

S5. Assumption, accepted when building was authorized after the proposed first cut: this slice is identity, membership, and exclusive operational context. The waiter bill is the next feature, not this one.
Check: one active branch per user; switch is atomic; previous session cannot write; a user cannot operate another company's branch by sending its id.

## Tasks

- T1 S1 parent done — New Postgres cluster on 5433, outside the repo. Do not touch port 5432. Commit 52e2c61. Verified `nonah` and `nonah_test` on 5433; 5432 still has only digipro and engram_cloud.
- T2 S2 S3 S4 parent done — Backend skeleton, required env, `/health`, secret gitignore.
- T3 S2 S3 parent done — Identity schema, login, session, password change, lockout. RED: login returned 404. GREEN: identity tests passed.
- T4 S2 S5 parent done — Companies, assignments, exclusive context, switch, revocation, cross-tenant denial. Covered by the same 11 tests.
- T5 S4 parent done — README with run and test commands, no secrets. `.env.example` was blocked by the secret-path guard; the variable names live in the README instead.

## Log

L1. "Si ya estás, empieza a construir. Por favor, valida todo y trabaja como todo un profesional."
L2. 2026-12-28. Prior constraints kept: new Postgres; no Google; no card data; no collection integration; local Mac is the test environment; Dokploy is production only and is not deployed in this slice.
L3. Next feature after this one: waiter bill, registered sale, end-of-day quantities and total. Optional Transbank operation number as a short reference, never card data.
L4. 2026-12-28. RED observed: 10 identity tests failed with 404 against the empty router; health passed. GREEN: `cargo test --manifest-path backend/Cargo.toml --test identity -- --test-threads=1` — 11 passed, 0 failed, 16.65s.
L5. 2026-12-28. Independent verifier failed S2 and S5: a revoked membership could still ping, and a conflicting branch_id was accepted. Fixed both. Rerun: 12 passed, 0 failed, 19.02s. The verifier could not execute the suite itself because TEST_DATABASE_URL is only in the gitignored .env.
