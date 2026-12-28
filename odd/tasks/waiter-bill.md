# Waiter bill and day total

Objective: a waiter closes a bill; the day report shows quantities sold and the total. No collection.
Branch: feature/waiter-bill
Delivery: ask-on-risk. Forecast about 700 authored lines. Runner: `cargo test --manifest-path backend/Cargo.toml --test bills -- --test-threads=1`

## Specs

S1. "lo único que necesito es que el garzón o el mesero pueda sacar la cuenta fácil y que quede registrada para que al final del día se sepa cuántas cosas se vendieron y cuál es el total."
Check: a waiter in the active branch adds lines and closes the bill in one step. The day report for that branch lists quantities per product and the total of closed bills.

S2. "Pero esta aplicación no va a interactuar con el tema de cobranza."
Check: no payment, terminal, or collection endpoint. Closing a bill does not record a payment.

S3. "Si acaso, podemos poner que no dé número de operación que se generó en el transform."
Check: an optional short operation number can be stored on the closed bill. It is a reference only.

S4. "No podemos guardar el nombre de la tarjeta ni nada."
Check: a 13–19 digit number is rejected and not stored. The schema has no card columns.

S5. "Hazte cargo de las pruebas y todo, porque yo no sé probar."
Check: the parent runs the suite and reports the observed result. The user is not asked to run it.

## Tasks

- T1 S1 S2 S4 parent done — RED: `cargo test --test bills -- --test-threads=1` failed 0 passed, 3 failed, before the routes existed.
- T2 S1 S2 S3 S4 parent done — Bills, server prices, close, cancel, day report, operation-number rejection.
- T3 S5 parent done — GREEN: bills 3 passed, 0 failed, 6.53s. Identity regression 12 passed, 0 failed, 19.44s.
- T4 S1 S5 parent done — Waiter screen at `/`. `cargo test --test waiter_screen -- --test-threads=1`: 2 passed, 0 failed, 2.12s. Bills still 4 passed.
- T5 S1 S5 parent done — Admin setup screen. `cargo test --test waiter_screen -- --test-threads=1`: 4 passed, 0 failed, 3.92s. Identity 12 passed, 19.32s.
- T6 S1 S3 S5 parent done — Second table after close. Bills 5 passed, 9.94s. Waiter screen 5 passed, 3.90s.
- T7 S1 S2 S5 parent done — Several open tables stay separate. Bills 6 passed, 12.74s. Waiter screen 7 passed, 4.03s.
- T8 S1 S2 S5 parent done — Repeat adds quantity, one unit can be removed, logout revokes the session. Bills 7 passed, 14.51s. Identity 12 passed, 19.46s. Waiter screen 7 passed, 4.01s.
- T9 S1 S2 S5 parent done — Author can void a closed bill; it leaves the day total. Another waiter cannot. Bills 10 passed, 22.03s.
- T10 S1 parent in_progress — Optional line note, shown as text. Worker on feature/line-notes.
- T11 S1 parent in_progress — Kitchen list of open lines for the active branch. Worker on feature/kitchen.

## Log

L1. "continua"
L2. 2026-12-28. Continues the agreed next slice after identity. "transform" means Transbank. The day total is the sum of closed bills, not money confirmed by a terminal.
L3. 2026-12-28. RED: 0 passed, 3 failed. GREEN: bills 3 passed in 6.53s; identity 12 passed in 19.44s.
