# Comandas: the waiter decides when the kitchen sees the order

Objective: products stop reaching the kitchen as the waiter taps them. A table always has a draft round; "Enviar a cocina" closes it and opens the next one. The kitchen only ever sees sent work.
Branch: feature/waiter-bill
Runner: `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1` (never two cargo test runs at once; they share `nonah_test`)

## Specs

- S1. "Yo abro la mesa siendo el garzón y empiezo a agregar productos. Pero tiene que haber un botón donde diga \"orden completada\" o algo así, porque a la primera que genere un producto le va a llegar al cocinero y estaría mal, porque a lo mejor la persona cambia de opinión, no he terminado de generar la orden."
  Check: a line the waiter adds is a draft and never appears in `GET /api/v1/kitchen/lines`. It appears only after the waiter sends it.
- S2. A second round is separate work, not more units of the first. Adding the same product after a send creates a new line in the new round; the kitchen sees only the new units.
  Check: one unit cooked at 20:00 and one more added at 20:30 make the kitchen see `1 ×`, never `2 ×`.
- S3. User decision (2026-12-29), on closing a table with draft lines: "Bloquear y ofrecer enviarlos o sacarlos".
  Check: `POST /api/v1/bills/{id}/close` answers 409 `UNSENT_LINES` while a draft line exists, and the screen offers to send them or to remove them.
- S4. User decision (2026-12-29), on removing a line that was already sent: "Avisar en la pantalla de cocina".
  Check: the kitchen screen shows the removed line struck through as `ANULADO` until a cook dismisses it. The removal itself keeps working as today and the bill total never includes it.
- S5. The delay clock measures what the kitchen is waiting for: it starts when the line is sent, not when the waiter typed it. This replaces the `bill_lines.created_at` rule of `odd/tasks/non-invasive-additions.md` S4.
  Check: a line drafted 40 minutes ago and sent 2 minutes ago reports 2 minutes and is not late.

## Tasks

- T1 [S1, S2, S5] worker — model and API: migration with `round` and `sent_at`, merge only inside the draft round, `POST /api/v1/bills/{id}/send`, kitchen reads sent and not ready, `minutes_waiting` from `sent_at`. RED: bills send returned 405 instead of 409; kitchen exposed a 40-minute draft. GREEN: focused bills 44/44 and kitchen 3/3; full `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`: bills 44/44, identity 13/13, kitchen 3/3, waiter_screen 16/16. Parent corrections on review: the migration left bills that already had lines on `draft_round` 1, so a new product would have merged into a line a cook may already have made (now backfilled to 2), and `remove_line` took the unit from the oldest line instead of the draft (now ordered by `(sent_at IS NOT NULL), round DESC, ...`, pinned by `removing_a_unit_takes_it_from_the_draft_before_the_sent_round`). Parent-observed suite after both: bills 45, identity 13, kitchen 3, waiter_screen 16. Commit: 54be302
- T2 [S3, S4] worker — close guard with 409 `UNSENT_LINES`, void notices for removed sent lines, and the kitchen routes that read and dismiss them. RED: draft close returned 200 instead of 409; kitchen void list returned 404 instead of 200. GREEN focused: bills 46/46, kitchen 5/5. Full `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`: bills 46/46, identity 13/13, kitchen 5/5, waiter_screen 16/16. The `admin_sees_an_existing_local_and_a_waiter_cannot_read_its_day` fixture now sends its draft before the setup close. Commit: 19f3399
- T3 [S1, S3] worker — waiter screen: draft lines marked as not sent, the counted "Enviar a cocina" button, and the blocked close offering to send or remove. RED focused waiter_screen: 16 passed, 3 failed (missing draft mark and close actions; API fixture initially lacked a waiter context). GREEN focused: 19/19; full `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`: bills 46/46, identity 13/13, kitchen 5/5, waiter_screen 19/19. Limitation: when removing every draft leaves an empty bill, the existing API rejects close with 409 `EMPTY_BILL`; the remove-and-close path works when a sent line remains. No API change authorized for T3. Commit: ed1857a
- T4 [S4, S5] worker — kitchen screen: lines grouped by bill and round with one send-based waiting clock and per-line Listo; ANULADO notices precede comandas and can be dismissed. RED focused kitchen: 6 passed, 2 failed (served script missing voids route; served CSS missing cancellation treatment). GREEN focused: 8/8; full `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`: bills 46/46, identity 13/13, kitchen 8/8, waiter_screen 20/20. Commit: a4ca408
- T6 [S2, S3, S4] worker — close the four holes the verifier found: a sent-note correction returns to draft with one kitchen notice, the closing UPDATE rejects drafts independently of its pre-check, cancellation notifies only unready sent lines, and cooks cannot mark drafts ready. RED: kitchen 8 passed, 3 failed (missing sent-note draft, cancellation notice and draft-ready rejection); bills 47 passed, 1 failed (missing closing UPDATE guard). GREEN focused: kitchen 11/11, bills 48/48; direct closing-statement test 1/1. Full `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`: bills 48/48, identity 13/13, kitchen 11/11, waiter_screen 20/20. Commit: 8757815
- T5 parent — independent verification: this changes line identity and the merge that the whole waiter flow depends on. Commit: n/a

## Log

- L1. User request (2026-12-29): "Vamos a entender la cocina de las órdenes. Explícamela." then "Sí, pero entiéndeme. Yo abro la mesa siendo el garzón y empiezo a agregar productos. Pero tiene que haber un botón donde diga \"orden completada\" o algo así, porque a la primera que genere un producto le va a llegar al cocinero y estaría mal, porque a lo mejor la persona cambia de opinión, no he terminado de generar la orden. Actúa como un experto y dime qué sería lo mejor."
- L2. Defect found while explaining the current flow: `add_line` merges with `ON CONFLICT ... DO UPDATE SET quantity = quantity + EXCLUDED.quantity, ready = false`, so adding one unit to an already cooked line puts the whole quantity back in the kitchen queue. The kitchen reads `2 ×` and cooks two. The round model removes the case instead of patching it.
- L3. The approved fix for the delay clock (keep the original timestamp on merge) is absorbed by S5: the clock starts at the send, so there is nothing left to patch in `bill_lines.created_at`.
- L4. Rejected alternative: keeping one line per product with sent and pending counters. It spreads partial states across every screen; the round keeps each line in exactly one state.
- L7. Independent verification (2026-12-29) found four real holes, all fixed in T6:
  1. S2: changing the note of a sent line merged it into a twin of the same round and reset `ready`, so units a cook had already made went back in the queue. Decision: a note change on a sent line is a correction, so the line returns to the draft round (`sent_at` null, `round` = `draft_round`) and leaves a cancellation notice for the units it withdraws from the sent round. The waiter sends it again. Inside the draft round nothing is ready, so no cooked unit can be resurrected.
  2. S3: the close guard read the lines outside the statement that closes the bill, so a product added in between could end up on a closed bill. Decision: the closing `UPDATE` itself requires that no draft line exists, and no affected row re-reads and answers `UNSENT_LINES`.
  3. S4: cancelling a whole table hid sent lines from the kitchen without a notice. Decision: cancelling writes one notice per sent line that was not ready.
  4. `mark_line_ready` did not require `sent_at`, so a cook holding a line id could mark a draft ready and hide it after the send. Decision: it only ever marks a sent line.
  Not a defect: `/cancel` has no draft guard on purpose. Cancelling discards the table and counts nothing, and it is the way out the waiter screen points to when a table ends up with no products.
- L8. The verifier could not execute the suite: `TEST_DATABASE_URL` lives only in the gitignored `.env` and its sandbox has none. Its findings are code-derived and were confirmed by the parent with failing tests before the fix.
- L6. Editing migration 015 after it had run against `nonah_test` broke the sqlx checksum and every bills test failed inside `migrate`. The test database was dropped and recreated. Also: `cargo test | grep` reports grep's exit code, so a failing suite can look like a pass; use `set -o pipefail` and read `PIPESTATUS`.
- L5. Risk item 3: this changes the unique key of `bill_lines` and the merge that every waiter action depends on. T5 is mandatory.
- L9. Second independent verification (2026-12-29) on `8757815` confirmed the note correction, its single notice, the cancellation notices and the unchanged ready answer, and found one defect the fix had introduced: mapping every zero-row close to `UNSENT_LINES`. A concurrent close or cancel would have told the waiter to send products that were not there. `close_refusal` now re-reads the bill and answers the truth: unsent draft, cancelled, or already closed (the idempotent summary). Its non-draft branches are only reachable through a real race, so they carry no deterministic test; the draft branch is covered by `closing_statement_rejects_a_draft_and_leaves_the_bill_open`.
- L10. The concurrency guarantee of the close guard rests on `add_line` holding the bill row with `SELECT ... FOR UPDATE`: the closing `UPDATE` waits for that lock and Postgres re-evaluates its condition against the committed row, where the new draft is visible. That argument now lives as a comment next to the statement.

## Second round of requirements (2026-12-29)

- S6. "si en la mesa piden solo bebida, eso no tiene que pasar por cocina. Es decir, que no tiene que salir el botón de enviar a cocina"
  User decision, asked and answered: the rule is fixed by family, "Bebidas nunca pasa por cocina". The risk was stated before deciding: a prepared drink living in that family (a fresh juice, a coffee) would never reach the kitchen and nobody would make it. The family name therefore lives in exactly one constant, so changing the rule is one line.
  Check: a table holding only drinks has nothing to send, the send button stays off, and the close is not blocked. A drink never appears in the kitchen and never produces a cancellation notice.
- S7. "a pesar de que se envió a cocina, poder modificar. Si yo actualizo lo de la mesa, que cocina vea la actualización"
  Check: raising the quantity of a line the kitchen already has no longer answers an error. The extra units become a draft in the current round, which the waiter sends; the kitchen sees them as a later round and never re-reads the units it already made.

## Tasks, second round

- T7 [S6] worker — a line of the exempt family is born already settled and never reaches the kitchen or its notices. Commit: pending
- T8 [S7] worker — raising a sent line moves the extra units into the draft round instead of refusing. Commit: pending
