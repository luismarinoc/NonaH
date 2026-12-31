# Live table timer

An open table shows how long it has been open, and the figure moves on its own.
Three screens carry it: admin, waiter, kitchen.

## Specs

S1. A table that has not been closed shows the time running on its card, as a
stopwatch that advances once per second. Luis: «Las tarjetas tienen tiempo,
tanto administrador como gasto. Si no se ha cerrado ese tiempo, quiero ver que
transcurre. Quiero visualizar qué está transcurriendo.»

S2. The three screens carry it: admin, waiter and kitchen. Luis: «y cocina
tambien».

S3. The counter advances every second, read as a stopwatch: `1:12:43` becoming
`1:12:44`. Under an hour it reads `12:43`. Chosen by Luis over a figure that
changes once per minute.

S4. In admin, the open table keeps its opening time and gains the running
figure beside it: `desde 21:40 · 1:12:43`. Chosen by Luis over replacing the
opening time.

S5. The elapsed time comes from the server, never from the device clock. The
API already returns whole minutes (`minutes_open`, `minutes_waiting`) and the
opening time as text (`"21:40"`), neither of which carries seconds. A tablet
with a wrong clock must not show a wrong figure.

S6. A closed or cancelled table does not run. The closed card keeps saying how
long it lasted (`lasted(duration_minutes)`), unchanged.

S7. The late warning keeps working as it does today: the waiter card gets the
`late` band past the branch threshold (`branch_late_minutes`, migration 021),
and the kitchen keeps counting `comandas demoradas`. The running figure does
not replace that band; it sits with it.

S8. The counter stops when its screen is not visible and resumes on return, so
a tablet left open all night does not burn a timer per table forever.

## Tasks

| ID | Specs | Route | Commit |
| --- | --- | --- | --- |
| T1 | S1, S5 | API returns server-measured seconds for open bills and kitchen lines | |
| T2 | S1, S3, S7, S8 | Waiter screen: the table card runs | |
| T3 | S1, S2, S3, S7, S8 | Kitchen screen: the comanda runs | |
| T4 | S1, S3, S4, S6, S8 | Admin screen: opening time plus the running figure | |

## Log

L1. Luis: «Las tarjetas tienen tiempo, tanto administrador como gasto. Si no se
ha cerrado ese tiempo, quiero ver que transcurre. Quiero visualizar qué está
transcurriendo.»

L2. Luis: «y cocina tambien».

L3. Asked how fast the counter should advance. Luis chose the per-second
stopwatch over the figure that changes once per minute.

L4. Asked what to do with `desde 21:40` on the admin card. Luis chose to show
both the opening time and the running figure.

L5. Found before writing any code: the waiter card already draws
`waitLabel(item.minutes_open)` (`app.js` ~2690) and the kitchen already counts
`minutes_waiting`, but both only change when the screen refreshes. The admin
card shows `"desde " + bill.opened_at` (`app.js:1600`) and no elapsed figure at
all. `lasted(minutes)` (`app.js:4`) formats a closed table and stays as it is.
