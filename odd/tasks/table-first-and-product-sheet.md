# Table first and product sheet

Waiter must pick a table before adding products, and can switch tables.
Admin creates a product with family, name, description, ingredients, and which ingredients the waiter may remove.

## Specs

- S1. "para poder agregar producto, esté seleccionando la mesa. Es decir, que antes tiene que crear la mesa y después poder escoger productos para esa mesa"
- S2. "que tenga la opción de cambiarse de mesa"
- S3. "al crear productos, tenga una forma de agregarlo a un catálogo o grupo, con el nombre, la descripción y los ingredientes"
- S4. "una sección donde estén los ingredientes que se puedan quitar, de manera que el mesero tenga la propiedad de poder decir: \"Quítale esto, quítale lo otro\""
- S5. "si una mesa fue cerrada, se pueda reabrir, pero que el administrador se la vuelva a abrir"
- S6. "El número de operación que tiene que aparecer cuando le diga \"cerrar cuenta\". Espera el número y le da a \"OK\" si lo va a colocar. No es obligatorio."
- S7. "que el administrador pueda ver todos los movimientos que realiza cada garzón: que se anula, que si saca, que cerró la cuenta, que aperturó la cuenta"
- S8. "El mesero puede aperturar una cuenta que ya cerró, pero en un lapso de 10 minutos. Si después de 10 minutos no le dio la opción de anular el cierre, no lo puede hacer. Tiene que hablar con el administrador."
- S9. "si por error le di Ok y no lo grabó, que tenga la habilidad de poder ir a la mesa y agregarle ese número de operación"
- S10. "las mesas se muestren en orden de llegada. El mostrador, obviamente, va a estar de primerito"
- S11. "que visualmente se vean separadas las mesas de los grupos de comida"
- S12. "Cuando selecciono una mesa, tiene que desaparecer lo que sale cuando presiono el botón \"Día\"."
- S13. Día: "un resumen así de cuántas mesas, la totalidad por mesa, más ordenaditos los productos"

## Tasks

- T1 [S1, S2] inline — waiter floor: no product taps without a selected table; create table; switch between open tables; opening a new table hides the catalog. Commit: 946a592
- T2 [S3, S4] inline — product create API + admin form: family, name, description, ingredients, removable subset; waiter builder shows them. Commits: 6578a44, 05325b5
- T3 [S5, S6, S8, S9] inline — close dialog with optional number; add a missing number later; waiter reopens within 10 min, then admin only; history kept. Commits: 920a804, 92fd02f, + UI commit
- T6 [S10, S11, S12] inline — counter first then arrival order with minutes; tables and menu in separate zones; selecting a table hides Día. Commit: with T3 UI
- T5 [S13] inline — waiter Día: closed and open totals, closed tables with time, items, number, reopen; products by quantity. Commit: with T3 UI
- T4 [S7] inline — every table action (open, add, remove, close, cancel, reopen, number) goes to audit_events; admin reads today per waiter in Ahora en el local. Commit: see git log (feat: log every table action)

## Log

- L1. User request (2026-12-28): "Necesito manejar el tema de la mesa, ya que sin querer el garzón se puede equivocar. Necesito que, para poder agregar producto, esté seleccionando la mesa. Es decir, que antes tiene que crear la mesa y después poder escoger productos para esa mesa, y que tenga la opción de cambiarse de mesa."
- L2. User request (2026-12-28): "También necesito que, al crear productos, tenga una forma de agregarlo a un catálogo o grupo, con el nombre, la descripción y los ingredientes. Y una sección donde estén los ingredientes que se puedan quitar, de manera que el mesero tenga la propiedad de poder decir: \"Quítale esto, quítale lo otro\"."
- L3. Evidence: seeded Huechuraba shows an accidental open bill "LuisMostrador" next to "Mostrador" — the mistake S1 prevents.
- L4. User correction (2026-12-28): "Cuando yo estoy creando una mesa y no le he dado a abrir, el hecho de darle \"Nuevo\" hace que desaparezcan los botones de los productos, porque sin querer estás seleccionando productos. Tengo que darle \"Abrir mesa\" para poder seleccionar productos o escoger una mesa distinta."
- L5. User request (2026-12-28): "Necesito tener la facultad de que, si una mesa fue cerrada, se pueda reabrir, pero que el administrador se la vuelva a abrir. Y lo otro: cuando una mesa se vaya a cerrar, que pregunte si está seguro de cerrarla y que pida código de operación. Ese código, que lo guarde con eso. Ese código de operación puede ser la referencia de Trustval, que es cuando hacen el pago, para tener relación de \"ticket\" con la mesa."
- L6. Evidence: Maestro web flow passed for T1 (lock without table, new table hides catalog, duplicate name reuses table, switch to Mesa 2). Cache-Control no-cache added after Chromium served a stale app.js.
- L7. User decision (2026-12-28) via question: code mandatory unless cash; reopen keeps old code as history. Superseded by L8 for the mandatory part.
- L8. User correction (2026-12-28): "El número de operación que tiene que aparecer cuando le diga \"cerrar cuenta\". Espera el número y le da a \"OK\" si lo va a colocar. No es obligatorio." Payment method dropped.
- L9. Evidence: /bills/today returned 500 once OpenBill gained minutes_open; fixed with its own row (92fd02f). Shared waiter account on two devices invalidates the other session on branch switch; UI now explains it in Spanish and returns to login. Browser tests now use waiter `prueba`.
- L10. Evidence: Maestro admin flow showed Movimientos for waiter prueba (Abrió, Agregó, Sacó, Cerró Total $32.500 · Op. 3344, Anuló). Actions before this change were not logged.
