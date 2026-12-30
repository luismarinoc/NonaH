# The supervisor sees the branch, and touches nothing

The role already exists in `STAFF_ROLES` and can be assigned, but grants nothing: a supervisor sees exactly what a waiter sees, which is only their own tables.

## Specs

- S1. User, chosen from the offered options: «Ver todo de su sucursal, sin tocar. Mesas, cocina y ventas del día de su sucursal. No toca carta, usuarios ni precios.»
- S2. Open tables: a supervisor sees every open table of their active branch, from every waiter, as the platform admin already does.
- S3. Kitchen: a supervisor may watch the kitchen screen of their active branch. Marking a line ready, finishing a whole comanda and dismissing a void stay with the cook: 403 for a supervisor.
- S4. The day: a supervisor sees the branch's closed bills of the day, not only their own.
- S5. Nothing else changes. A supervisor still cannot touch the menu, categories, prices, users, branches, or any company-level screen, and cannot reopen or close another waiter's table beyond what a waiter already can.
- S6. A waiter's view is unchanged: still only their own tables.

## Tasks

- T1 [S2, S3, S4, S6] parent — `branch_role` helper; `open_bills`, `todays_bills` and the kitchen watcher read it. RED first on every endpoint, for supervisor and for waiter.
- T2 [S3, S5] parent — refuse every kitchen action and every company-level route for a supervisor, proven by test.
- T3 [S1] parent — independent verification, because this changes who may see sales (risk item 2, security).

## Log

- L1. User, verbatim, choosing from the offered options: «Ver todo de su sucursal, sin tocar» — «Mesas, cocina y ventas del día de su sucursal. No toca carta, usuarios ni precios.»
