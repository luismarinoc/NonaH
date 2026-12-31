# Production hardening, part 2: what the app tells a stranger

Findings 5 and 6 of the audit of 2026-12-30, both small and both about what an
unauthenticated request can learn or keep. Finding 4 is not here: it needs a
decision first (see the Log).

## Specs

S1. `/health` answers an unauthenticated request with
`{"status":"ok","env":"production"}` (`lib.rs:210`). It must keep answering
without a session, because the container healthcheck (`Dockerfile:45`) uses it to
know the app is alive, but it must stop naming the environment: that is free
reconnaissance and the healthcheck never reads it.

S2. The logout cookie is written as
`nonah_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0` (`lib.rs:3511`),
without `Secure`, while the login cookie adds it over HTTPS (`lib.rs:5198`,
`lib.rs:5203`). A cookie set without `Secure` can be overwritten over plain
HTTP, so logout must reuse the very same condition the login already uses, not
a second copy of the rule.

S3. Nothing else about the session changes: `HttpOnly`, `SameSite=Lax`,
`Path=/` and `Max-Age=0` stay exactly as they are, and local work over
`http://127.0.0.1:8080` must keep logging out normally.

## Tasks

| ID | Specs | Route | Commit |
| --- | --- | --- | --- |
| T1 | S1 | /health stops naming the environment | 7c34bf3 |
| T2 | S2, S3 | The logout cookie follows the login rule | 7c34bf3 |

## Log

L1. Luis, on 2026-12-31, after the first two findings were handed off:
«Continúa con el resto de cosas que faltan.»

L2. Verified in the code of today, not taken from the audit report: `/health`
still returns `env`, and line 3511 still has no `Secure`.

L3. Finding 4 (login attempts are counted by username, not by IP) is **not**
in this document. It needs a decision Luis has not been asked yet: the app sits
behind a proxy, so the client address only arrives in a forwarded header, and
trusting that header without knowing exactly which proxy sets it lets an
attacker forge the address and evade the limit entirely. Done wrong it is worse
than today. It will be proposed separately.

L4. Finding 3 (the bootstrap user and password sitting in plain text in the
Dokploy panel) is not code: only Luis can clear those two variables from the
panel. The admin already exists, and `main.rs` does not overwrite an existing
user, so removing them changes nothing about logging in.
