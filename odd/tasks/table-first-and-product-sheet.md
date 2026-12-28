# Table first and product sheet

Waiter must pick a table before adding products, and can switch tables.
Admin creates a product with family, name, description, ingredients, and which ingredients the waiter may remove.

## Specs

- S1. "para poder agregar producto, esté seleccionando la mesa. Es decir, que antes tiene que crear la mesa y después poder escoger productos para esa mesa"
- S2. "que tenga la opción de cambiarse de mesa"
- S3. "al crear productos, tenga una forma de agregarlo a un catálogo o grupo, con el nombre, la descripción y los ingredientes"
- S4. "una sección donde estén los ingredientes que se puedan quitar, de manera que el mesero tenga la propiedad de poder decir: \"Quítale esto, quítale lo otro\""

## Tasks

- T1 [S1, S2] inline — waiter floor: no product taps without a selected table; create table; switch between open tables. Commit: pending
- T2 [S3, S4] inline — product create API + admin form: family, name, description, ingredients, removable subset; waiter builder shows them. Commit: pending

## Log

- L1. User request (2026-12-28): "Necesito manejar el tema de la mesa, ya que sin querer el garzón se puede equivocar. Necesito que, para poder agregar producto, esté seleccionando la mesa. Es decir, que antes tiene que crear la mesa y después poder escoger productos para esa mesa, y que tenga la opción de cambiarse de mesa."
- L2. User request (2026-12-28): "También necesito que, al crear productos, tenga una forma de agregarlo a un catálogo o grupo, con el nombre, la descripción y los ingredientes. Y una sección donde estén los ingredientes que se puedan quitar, de manera que el mesero tenga la propiedad de poder decir: \"Quítale esto, quítale lo otro\"."
- L3. Evidence: seeded Huechuraba shows an accidental open bill "LuisMostrador" next to "Mostrador" — the mistake S1 prevents.
