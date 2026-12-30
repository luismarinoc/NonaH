# An extra belongs to a plate, and travels with it

Today an extra is just another product. In the kitchen it is sorted by name, so "Extra queso" can land three rows away from the burger it belongs to, and nothing in the data says which burger that is.

## Specs

- S1. User, verbatim: «Los extras son como complementos de la hamburguesa o el completo. Entonces, no lo cambies como se pide, pero la orden del cocinero sí debería estar junta.»
- S2. User, verbatim: «La persona, si pide extra, que se vaya en la misma orden de la hamburguesa, dependiendo qué es, porque los extras están asociados a un plato como la hamburguesa o el completo.»
- S3. The waiter adds an extra from the plate itself: tapping a line already on the bill offers "Agregar extra" with the extras of the menu. Chosen by the user from the offered options.
- S4. The kitchen shows the extra under its plate, indented, and the plate carries one "Listo" that finishes it with its extras. Chosen by the user from the offered options.
- S5. What counts as an extra belongs to the category, like `needs_kitchen` for drinks, so renaming "Extras" changes nothing.
- S6. Removing a plate removes its extras with it.
- S7. An extra added after its plate was already sent travels in the new round and names the plate it belongs to.
- S8. Money does not change: every extra stays its own line, with its own price, on the bill and in every report.

## Tasks

- T1 [S5, S6] parent — migration: `product_categories.is_extra`, `bill_lines.parent_line_id` with `ON DELETE CASCADE`. RED first.
- T2 [S3, S8] parent — API: adding a line may name its parent; removing a plate removes its extras; the bill answer carries the tree.
- T3 [S3] parent — waiter screen: "Agregar extra" on a plate, extras listed under it.
- T4 [S4, S7] parent — kitchen screen: the extra under its plate, one "Listo" for both.
- T5 parent — independent verification: money must not move, and an extra must never be charged twice or lost.

## Log

- L1. User, verbatim: «Hay algo que me acabo de dar cuenta que está mal. Los extras son como complementos de la hamburguesa o el completo. Entonces, no lo cambies como se pide, pero la orden del cocinero sí debería estar junta. No sé si me entiende. Antes de cambiar, dime qué piensas.»
- L2. User, verbatim: «Retomemos el tema. ¿Qué es lo que yo necesito? La persona, si pide extra, que se vaya en la misma orden de la hamburguesa, dependiendo qué es, porque los extras están asociados a un plato como la hamburguesa o el completo.»
- L3. Decided by the assistant and told to the user: the extra mark lives on the category; removing a plate removes its extras; an extra added after the plate was sent travels in the new round naming its plate.
