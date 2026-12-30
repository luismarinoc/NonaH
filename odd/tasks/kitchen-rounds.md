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

- T7 [S6] worker — backend: the fixed family constant settles drinks at add, kitchen reads exclude them, and removal, note correction and cancellation write no drink notice; bill and day totals remain intact. RED: `drinks_are_settled_on_add_and_close_without_a_send_and_count_in_the_day` failed on the unsent current line (0/1). GREEN focused bills 49/49 and kitchen 17/17; full `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`: bills 49/49, identity 13/13, kitchen 17/17, waiter_screen 21/21. The send-button screen behavior belongs to the separate screen task. Commit: 48128a3
- T8 [S7] worker — raising sent food merges only the extra units into the current draft round; exempt drinks raise in place, while sent food still lowers with its notice. RED: `increasing_sent_food_only_sends_the_extra_units_in_the_next_round` received 409 `LINE_ALREADY_SENT` instead of 200 (0/1). GREEN focused bills 49/49 and kitchen 17/17; full `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`: bills 49/49, identity 13/13, kitchen 17/17, waiter_screen 21/21. Backend no longer returns `LINE_ALREADY_SENT`; the separate screen task owns its client handling. Commit: 48128a3

- L11. Independent verification of S6 and S7 (2026-12-29) found two defects in `48128a3`:
  1. S7: `set_line_quantity` compares the requested quantity against the sent line alone, so a second raise adds the difference again. Sent 2, then 3, then 4 leaves five units on the bill and the customer is charged for a plate nobody ordered. The committed test asserted that accumulation, so the test encoded the defect and changes with it. Decision: the requested quantity is the total of that product, price and note in the bill. Extra units go to the draft; a reduction takes the draft first and only then the sent line, with its notice.
  2. S6: the exemption is read from `products.category` in every statement, so moving a product between families rewrites the past. A dish moved into Bebidas loses its cancellation notice and stays a draft nobody can send; a drink moved out appears in the kitchen without ever being sent. The parent raised this risk before the user chose the fixed family rule. Decision, which keeps that rule: the family still decides, but it is decided when the waiter takes the product. `bill_lines` carries its own mark and no query joins `products` to learn it again.

## Tasks, third round

- T9 [S6, S7] worker — freeze the exemption on the line and make a raise mean the total, not an increment. RED kitchen 16/20 (four failures: repeated raise overcharged, draft-first reduction overcharged, moving food into Bebidas hid its sent work, moving a drink out exposed its settled line). GREEN focused kitchen 20/20 and bills 49/49; full `cargo test --manifest-path backend/Cargo.toml -- --test-threads=1`: bills 49/49, identity 13/13, kitchen 20/20, waiter_screen 21/21. Corrected `raising_a_sent_line_twice_merges_into_one_draft` because its expected three draft units encoded the overcharge; it now asserts two draft units and four total. `KITCHEN_EXEMPT_CATEGORY` is used only in the `add_line` product-category query. Commit: 981f7fc
- L12. Parent review of T9 found that the screen sent one row's count while the server now reads the product total: with 2 sent and 2 draft, "+" on the sent row asked for 3 and removed a unit. The bill now reports `needs_kitchen` per line and the quantity controls show and send the product total. L11 overstated the old defect: tapping "+" added one unit correctly; the overcharge needed a typed quantity, or a repeated request, on a sent line that already had a draft.
## Fourth round of requirements (2026-12-29)

- S8. "Como administrador, obviamente puedo ver cómo está trabajando la sucursal, pero también quiero poder cambiarme a una cocina y ver cómo está trabajando."
  Check: the branch menu has "Cocina", the kitchen screen lets the admin switch branch, and it is read only: marking ready and dismissing notices stay with the cook.
- S9. "si el usuario entra a la raíz de la URL, pero es el usuario de cocina, que se vaya a la página de cocina. Si el usuario es administrador, que se vaya a la página de administración. Si el usuario es gasón, que se vaya a pedirle que sucursal le."
  Check: `/` sends each user to their screen after login. A waiter picks the branch on entering; a reload during the shift keeps the chosen one.

## Tasks, fourth round

- T10 [S4, S7] parent — withdrawing cooked units leaves no notice, and unfinished units are withdrawn before cooked ones. RED: the uncooked second round stayed and the cooked unit went first.
- T11 [S8] parent — `GET /api/v1/kitchen/lines` and `/voids` accept `branch_id` from the platform admin only. RED: 403 instead of 200.
- T12 [S9] parent — the root routes by role; the kitchen screen resolves the session first. RED: missing in the served scripts.

- S10. "Cuando se agrega un nuevo producto, tienes como nombre "Familia". Eso deberíamos poner otro nombre, no sé. Y lo otro, que no se escriba. Y debería haber también un mantenedor de grupo de familia."
  Check: the product sheet picks "Categoría" from a list; "Categorías" creates, renames and deletes empty ones.
- S11. "En los productos no tengo forma de eliminar el producto a sí mismo. Solo los administradores pueden eliminar productos."
  Check: "Eliminar" replaces "Ocultar" on the menu, only an admin can do it, past sales stay, and the name can be used again.
- S12. "Necesito que cuando se cree la mesa, sugieras el nombre de la mesa."
  Check: the form opens with the first free "Mesa N" of the branch ("Para llevar N" for takeaway); typing another name wins.
- S13. "en carta, el menú es igual para todos; debería estar fuera de la sucursal. Las categorías también deberían estar fuera. El personal: me gustaría que ahí apareciera solo el personal de Huechuraba o de la sucursal que corresponda."
  Check: Carta and Categorías open from the company start screen; the branch menu keeps Personal, Ahora en el local, Cocina, Ventas por período and Datos de la sucursal; Personal shows and creates people of the open branch only.
- S14. "en Sucursal solo quiero que aparezca Nueva sucursal, ya que arriba aparecen todas las sucursales y yo, al darle clic, me voy a la sucursal."
  Check: Sucursales on the start screen holds only Nueva sucursal; the cards open each branch, and if the figures cannot be read the names take their place.
- S15. "Cuando entro a Personal, solo quiero visualizar el personal, quién es quién. Porque hay una sección donde está por usuario, ahí es donde yo puedo hacer los cambios y todo. Aquí no quiero hacer nada, solo visualizar el personal."
  Check: Personal lists name and role of the open branch, with no form or button; Cortar acceso, which lived only there, is in Usuarios and asks before cutting. This replaces the "creates people" part of S13.
- S16. "El botón Nueva sucursal, necesito que diga Sucursal. Y ese botón es para la mantención de las sucursales, cambiar los nombres de las sucursales y crear adentro las sucursales." and "El botón Datos de la sucursal ya no lo quiero."
  Check: the start screen button reads Sucursal and opens a screen that renames and creates branches; the branch menu has no Datos de la sucursal; address, phone and time zone, edited only there, open from Más datos in the new screen; a rename keeps them.
- S17. "en la sección de usuario, poder cambiar la clave del usuario por si se le olvidó al usuario la clave. Que el administrador solo pueda cambiar la clave."
  Check: Cambiar clave in Usuarios sets a temporary password that the person replaces on entry; it closes their sessions and lifts the lock left by failed tries; anyone but the administrator gets 403 and a refusal changes nothing.
- S18. "Necesito poder eliminar las sucursales."
  Check: Eliminar in the Sucursal screen asks once more and removes the branch from every list; with open tables it is refused (409 `BRANCH_HAS_OPEN_BILLS`) and nothing changes; its sales stay stored and its name can be used again.
- T21 [S18] parent — reuses `POST /api/v1/branches/{id}/disable`. RED: 200 with an open table.
- T20 [S17] parent — `POST /api/v1/users/{id}/password`, audited as `auth.password_reset`. RED: 404 on the route and the missing button.
- T19 [S16] parent — RED: the old button and menu entry.
- T18 [S15] parent — RED: Personal offering a form.
- T17 [S14] parent — RED: the branch names repeated in `companyHome`.
- T16 [S13] parent — `GET /api/v1/companies/{id}/products` and `POST /api/v1/companies/{id}/prices` serve the menu without a branch; the branch routes stay. RED: 405 and the missing company buttons.
- T15 [S12] parent — the server suggests, because a waiter cannot see colleagues' tables.
- T14 [S11] parent — the hidden row stays for its sales; the unique name now covers active products only (migration 019).
- T13 [S10] parent — migration 019 gives categories their own table. The kitchen exemption moves from the name to the category, so renaming "Bebidas" does not send drinks to the kitchen. "Otros" is fixed.

- L14. Independent verification of T9 found that lowering a line the cook had marked ready still wrote an ANULADO. Decision: the rule of L7.3 applies to every withdrawal, only unfinished work is announced. `removed_sent_units_become_branch_scoped_dismissible_kitchen_notices` encoded the old behavior by marking the line ready first, so it changed. Correcting the note of a cooked line still announces it, because that dish has to be made again. Not a defect: a drink taken in two rounds is two rows, each with its own quantity on screen and in the server; the product total only applies to kitchen lines.
- L13. Live check in the browser against a scratch database (2026-12-29): a drink-only table shows no send button; sent 2 plus two "+" gives 2 sent, 2 draft, $10.000; lowering to 1 drops the drafts first and leaves one ANULADO unit; the kitchen shows both rounds in columns and no drink. The send button is now hidden instead of dimmed (S6), commit f99c82f.
- L15 (review of T20): a login that had already checked the old password could still open a session after the reset. `login` now inserts the session only while the checked hash is still current; `a_login_caught_by_a_password_change_does_not_get_in` failed first (200) and passes.
- L16 (review of T21): a table being opened during the deletion, or a closed bill reopened after it, left an open bill in a deleted branch. `open_bill` and `reopen_bill` now read the branch under `FOR SHARE`; `a_table_caught_by_the_branch_deletion_is_not_opened` and `a_deleted_branch_cannot_reopen_a_closed_bill` failed first and pass.
- L17. User: «¿Para qué sale un botón que dice "Cambiar nombre" y no lo puedo cambiar?» The button was off until the name was edited. Now it always answers: it selects the name and turns into "Guardar nombre" (branches and categories). `the_rename_button_always_answers` failed first; checked in the browser against a scratch database.
- L18. User: «donde dice "Toda la empresa", que no salga nada […] Donde dice "Sucursales", elimina esa etiqueta y el botón "Sucursal", súbelo. Quiero que esos 4 botones estén juntos. Es más, necesito que sean 2 y 2.» Both headings removed; the four buttons are one 2×2 grid (`.home-menu`). Test failed first; checked in the browser against a scratch database.
- L19. User: «donde dice "movimientos de hoy", no debería ser "movimientos de hoy", sino "movimientos de la fecha que se escoja".» `GET /branches/{id}/events` takes `date` (today without it); the heading and list follow the chosen day; "bill.send" reads "Envió a cocina". Tests failed first; full suite green (129).
- L20. User asked for 7 or 8 test orders in Independencia: 8 bills named "Prueba mesa N" / "Prueba llevar N" were loaded in the real database on 2026-12-29, 6 closed ($105.700) and 2 open. Remove when the user asks.
- L21. User: «Necesito que todas las cocinas se vean en este mismo formato, ya que la de Huechuraba se ve con otros colores.» It was not the branch: comandas over 15 minutes turned dark red. They now keep one look; the minutes and the "demoradas" count stay.
- L22. User: «Lo único que necesito es que el botón de listo se note más. Y no hablo de agrandar las letras, sino que cambie los colores para que se vea bien.» "Listo" is filled green, same size. Kitchen tests failed first, then 26 green; seen in the browser.

## Kitchen order and pickup notice (2026-12-29)

- S19. "darle una lógica parecida al cocinero, porque si no, el cocinero no va a saber en qué orden". Chosen: longest wait first, numbered 1, 2, 3 in each zone.
- S20. "separar lo que es la comida del local y la comida para llevar". Chosen: two zones on screen at once, "En el local" and "Para llevar".
- S21. "Cuando le dé "listo", necesito que el garzón se entere de otra forma. De qué mesa y qué producto. Solo la mesa, no hay que dar demasiada información." Chosen: one row per table with its products, on every "Listo", a short sound, and it stays until "Entregado".

- S22. «Necesito tener también un botón que diga "Todo", porque tiene un botón individual que dice "Listo", pero necesito un botón que no esté en el mismo lugar, que se le pueda dar todo. Como que toda la orden está lista.»

- T22 [S19, S20] parent — kitchen zones and numbers, screen only.
- T23 [S21] parent — migration 020 `bill_lines.pickup_since`, `GET /api/v1/bills/ready`, `POST /api/v1/bills/{id}/delivered`, notice on the waiter screen.
- L23. User, verbatim: «Así como hicimos con el orden de las mesas y ciertas reglas que le dimos a la mesa para el garzón, necesito también darle una lógica parecida al cocinero, porque si no, el cocinero no va a saber en qué orden. Igual necesito separar lo que es la comida del local y la comida para llevar. Ayúdame a plantear algo elegante y profesional. Cuando le dé "listo", necesito que el garzón se entere de otra forma. De qué mesa y qué producto. Solo la mesa, no hay que dar demasiada información.» The four proposed options were chosen by the user.
- T24 [S22] parent — `POST /api/v1/kitchen/ready` with the lines the cook saw; "Todo" at the foot of a comanda with two or more products.
- S23. «Necesito que cuando pase 1 hora y 30 minutos tenga una marca, una sutil marca, pero que el cocinero se dé cuenta de que ya lleva un tiempo.» Then, on seeing an amber edge: «No me gustó el cambio. Necesito que lo hagas tal cual como en la mesa en el garzón. Necesito la misma marca. Lo mismo, que aparece el tiempo, el orden, todo eso.» So the kitchen wears the waiter's own band ("+1 H 30"), border and hour-shaped wait.
- S24. «Necesito que este tiempo sea por sucursal y que sea parametrizable, es decir, que se pueda cambiar, pero que sea un dato de sucursal. Puede estar en donde están los nombres de las sucursales. Igual tiene el dato de hora y media.» Default 90 minutes, edited in "Más datos".
- T25 [S23] parent — `LATE_MINUTES`, `waitLabel` and `.comanda.late` in the kitchen screen, matching `app.js`/`app.css`. RED first, 31 kitchen tests green, seen in the browser at 95, 500 and 40 minutes.
- T26 [S24] parent — migration 021 `branches.late_minutes`, `GET /api/v1/branch-settings`, the field in "Más datos", both screens reading it.
- S25. «Cuando le doy salir de cocina, no se va al "login" principal. No quiero tener dos "login", quiero tener uno solo.» The kitchen page lost its own login and password forms; it sends the cook to "/", which already routes a cook to the kitchen.
- T27 [S25] parent — `toFrontDoor()` in `kitchen.js`. RED first, 32 kitchen tests green, seen in the browser entering and leaving.
- S26. «Necesito que los importes siempre estén del lado derecho. Tanto en la pantalla de administrador como en la pantalla de gaucho [garzón]. Siempre tienen que estar del lado derecho. Alineación.»
- T28 [S26] parent — right-aligned amounts in `app.css`: boards, branch trios, period tables, table cards, menu cards and ticket lines. RED first, full suite green, seen in the browser on both screens.
