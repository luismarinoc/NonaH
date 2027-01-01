# Access history per user

A button in Usuarios that shows, for one person, when they entered, from where,
when they left and when somebody got the password wrong. Administrator only.

## Specs

S1. «si yo me voy a la sección de usuario, tiene que aparecer un botón de
historial»: each person in Usuarios has a `Historial` button.

S2. «ahí veo si se equivocó de clave»: every failed entry with that username is
listed. A password shorter than 12 characters counts too: until today it was
refused without leaving a trace. It still does not count towards the lock. The screen shows the latest 100 entries and
attempts, and says so; older ones stay in the database.

S3. «de dónde entró»: each entry and each failure shows the IP address and the
device. The IP is the last one in `X-Forwarded-For`, the one our own proxy
writes; anything before it can be invented by the visitor.

S4. «a qué hora se salió»: each entry says how it ended: the person left, the
session was closed, it expired, or it is still open.

S5. «Solo para el administrador.»: only the platform administrator reads it. A
company administrator, a waiter and a supervisor are refused by the server.

## Tasks

| ID | Specs | Route | Commit |
| --- | --- | --- | --- |
| T1 | S1-S5 | Migration 024, login and logout events, endpoint and screen | same commit as this file |

## Log

L5. The independent check found that the exit was written down even when closing
the session had failed. It is now recorded only by the request that ended it.

L1. Luis, on 2026-12-31: «Necesito tener un historial también de acceso y de
dónde entra. Es decir, que si yo me voy a la sección de usuario, tiene que
aparecer un botón de historial y ahí veo si se equivocó de clave, de dónde
entró, a qué hora se salió. ¿Se entiende?Solo para el administrador.»

L2. The domain resolves straight to the server, not to Cloudflare's network, so
the only proxy in front is the one of Dokploy. If Cloudflare's proxy is ever
turned on, S3 would show Cloudflare's address and must be revisited.

L3. No city or map: turning an IP into a place needs an external service, and
that would send it the addresses of the staff.

L4. Entries from before this change have no IP or device, and an old exit
cannot be told apart from a session closed for another reason.
