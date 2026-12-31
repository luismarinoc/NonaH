# Production hardening: the deploy guide and the response headers

Two findings of the read-only security audit of https://nonah.tbema.net on
2026-12-30, the two that cost the least and protect the most. The rest of that
backlog stays deferred.

## Specs

S1. The deploy guide must never tell the operator to point
`TEST_DATABASE_URL` at the production database. `PUBLICAR.md` step 5 says
`TEST_DATABASE_URL=PEGÁ_ACÁ_LA_MISMA_DIRECCIÓN` right under the production
`DATABASE_URL`. `reset_database` TRUNCATEs every business table, so running the
suite against that environment wipes the restaurant's data. Production needs no
test database at all: the variable belongs only to a developer machine.

S2. The guide must also name every variable `main.rs` requires. Following it
literally today fails with «configuration error» because `APP_URL` and
`SESSION_SECRET` are missing.

S3. Every response carries the headers the audit found absent. The screens are
served from the same origin, with no inline script, no inline style and no
external resource, so the policy can be strict:
- `Content-Security-Policy: default-src 'self'; img-src 'self' data:;
  object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors
  'none'`
- `X-Content-Type-Options: nosniff`
- `Referrer-Policy: same-origin`

S4. `frame-ancestors 'none'` is the point of S3, not a detail: without it the
waiter screen can be embedded in another page and a tap meant for something
else lands on «cerrar cuenta».

S5. HSTS is sent only when the app is published over HTTPS, which the app knows
from `APP_URL`. Local work over `http://127.0.0.1:8080` never receives it. The
value is `max-age=2592000`: thirty days, renewed on every visit, without
subdomains.

S6. The existing `cache-control: no-cache` behaviour does not change. A tablet
that keeps the screen open for days must still revalidate `app.js`.

## Tasks

| ID | Specs | Route | Commit |
| --- | --- | --- | --- |
| T1 | S1, S2 | PUBLICAR.md stops pointing the suite at production | f20ec5b |
| T2 | S3, S4, S5, S6 | The response headers, in the revalidate layer | 9362ff3, + HSTS commit |

## Log

L1. The audit of 2026-12-30 reported seven findings. Luis deferred all of them:
«en algún momento los vamos a ver, pero hoy no».

L2. On 2026-12-31, after stage 1 of supplies was committed, the assistant
offered these two as the best return for their size and Luis answered
«continua». The other five findings stay open and untouched: bootstrap
credentials in the panel, rate limiting by username instead of IP,
unauthenticated /health and the logout cookie without Secure.

L3. Found before writing: `index.html` and `kitchen.html` load only
`/app.css`, `/app.js`, `/kitchen.css`, `/kitchen.js` and the manifest, all
same-origin. Zero inline scripts, zero `style="` in markup or in the scripts,
zero external URLs. This is what makes a strict `default-src 'self'` safe here.

L4. The first version (9362ff3) sent no HSTS at all, because the hand-off told
the worker not to. The independent verification caught it: S5 asks for it over
HTTPS. That commit message says the proxy is the place for the header; it no
longer holds, the app sends it. The old S5 also claimed that a browser obeys
the header received over plain HTTP; browsers ignore it there.

L5. Checked in headless Chrome: the front page renders the same with and
without the policy, with no violation in the console. The screens behind the
login were only reviewed in the code.
