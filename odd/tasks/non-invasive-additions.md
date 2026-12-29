# Additions that do not touch what already works

Objective: add the spec features that respect the three live invariants — a bill total is the sum of `quantity × unit_amount` of its lines, a line belongs to one bill, and the day report is the sum of closed bills.
Branch: feature/waiter-bill
Runner: `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`

## Specs

- S1. "Aplica lo que no afecta a lo que tengo ahora. Hablo de funcionalidad."
- S2. RF-030 "Reportes por período" and RF-031 "Ventas por producto/vendedor/categoría/canal/medio": the admin reads a date range of a branch, with totals by day, by product, by waiter, and by channel (eat here or take away). Payment medium stays out: the user dropped payment methods.
- S3. RF-033 "Exportaciones y supervisión ampliada": the same range downloads as CSV, one row per sold line, so it opens in a spreadsheet.
- S4. RF-011 "Pantalla KDS y tiempos" and RF-012 "Pantalla de turnos y alertas de demora": the kitchen screen shows how long each line has waited and marks the late ones. The waiting time is per line, from `bill_lines.created_at`; merging quantity into an existing line keeps the original moment. Shifts stay out of scope: only the delay warning is built.
- S5. RF-054 "Copias de seguridad y restauración probada": a script dumps the `nonah` database and restores it into a scratch database to prove the dump is readable. It never writes to `nonah` or to the Homebrew cluster on 5432.

## Tasks

- T1 [S2, S3] inline — `GET /api/v1/branches/{id}/period` and its CSV export, plus the admin screen that picks a range. Commit: e9bd481. RED: 2 new bills tests failed with 404 (missing route), 38 passed; GREEN: focused bills 40/40 and waiter_screen 16/16; full suite bills 40/40, identity 13/13, kitchen 2/2, waiter_screen 16/16. Branch access matches `/day`: waiter 403, missing/disabled branch 404, platform admin may read any active branch. Parent hardening on review: a branch code reaching the `Content-Disposition` header is reduced to a file-name shape instead of being parsed and unwrapped, and a field that starts like a spreadsheet formula is quoted with a leading apostrophe; both pinned by `the_export_neutralizes_spreadsheet_formulas_and_an_odd_branch_code`. Parent-observed full suite: bills 41, identity 13, kitchen 2, waiter_screen 16.
- T2 [S4] inline — waiting time per line from `bill_lines.created_at` (merges preserve the original timestamp), with a warning at 15 minutes on the kitchen screen. Commit: a3dc947. RED: focused kitchen 1/3 passed; new waiting-time test failed because `minutes_waiting` was missing, and screen asset test failed because `minutes_waiting` was absent from JS. GREEN: focused kitchen 3/3; full suite bills 41/41, identity 13/13, kitchen 3/3, waiter_screen 16/16.
- T3 [S5] inline — `scripts/backup.sh` with a restore check and the README section. Verified against the live cluster: two runs restored every business table with equal row counts, `NONAH_BACKUP_KEEP=1` left one dump, and afterwards the cluster still listed only `nonah` and `nonah_test`. Commit: 7d90e7b
- T4 [S1] parent — report what was left out and why: printing (needs the physical printer), QR menu (opens a public route), customers and barcodes (no stated need yet). Commit: n/a

## Log

- L1. User request (2026-12-29): "¿Cuál de ellos se puede implementar sin cambiar lo que tengo ahora? Hablo de funcionalidad." then "Aplica lo que no afecta a lo que tengo ahora."
- L2. Baseline: commit 2671d89, every suite green (identity 13, kitchen 2, waiter_screen 15, bills green). RDD is off.
- L3. Correction (2026-12-29): S4 first said the times would come from `bills.created_at` with no new column. That measures when the table opened, not when the kitchen started waiting for a line added an hour later, so T2 adds `bill_lines.created_at` in migration 014. The column is additive, defaults to `now()`, and no existing query reads it.
- L4. Out of scope by earlier decisions: mixed payments (RF-017) and terminal integration (RF-038). Anything that changes a line price, the close flow, or the ownership of a line (combos, discounts, split bills, tips, inventory, SII) is excluded by S1.
- L5. Evidence (2026-12-29): with the dev server on 8080 and the real Huechuraba data, `GET /branches/{id}/period?from=2026-12-01&to=2026-12-31` answered 22 closed bills over two days, and the export answered `text/csv; charset=utf-8` with `filename="ventas-Huechuraba-2026-12-01-2026-12-31.csv"`. A Maestro Chromium flow logged in as admin, opened Huechuraba, entered Ventas por período and read the four breakdowns on screen. The kitchen waiting time was not checked live because no table was open; it is covered by the three kitchen tests, including a line aged 20 minutes.
