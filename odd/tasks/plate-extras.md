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
- T3 [S3, done] parent — waiter screen: "Agregar extra" on a plate, extras listed under it.
- T4 [S4, S7, done] parent — kitchen screen: the extra under its plate, one "Listo" for both.
- T5 parent — independent verification: money must not move, and an extra must never be charged twice or lost.

## Log

- L1. User, verbatim: «Hay algo que me acabo de dar cuenta que está mal. Los extras son como complementos de la hamburguesa o el completo. Entonces, no lo cambies como se pide, pero la orden del cocinero sí debería estar junta. No sé si me entiende. Antes de cambiar, dime qué piensas.»
- L2. User, verbatim: «Retomemos el tema. ¿Qué es lo que yo necesito? La persona, si pide extra, que se vaya en la misma orden de la hamburguesa, dependiendo qué es, porque los extras están asociados a un plato como la hamburguesa o el completo.»
- L3. Decided by the assistant and told to the user: the extra mark lives on the category; removing a plate removes its extras; an extra added after the plate was sent travels in the new round naming its plate.
- S9. User, verbatim: «Necesito que solo sea una marca. Quita la palabra "demora". No quiero un texto o algo que simbolice eso. Solo quiero la marca.» The late band is a colour and nothing else, thinner, with a name only for screen readers.
- S10. User, verbatim: «Necesito otra marca. Puede ser un puntico en la parte de arriba, dentro, que me indique que no ha sido enviado a la cocina.» One small dot on the table card, from `unsent` on `/api/v1/bills/open`.
- S11. User, verbatim: «en los productos que no tienen el botón Agregar y que se agregan apenas los presionas, aparezca un mensaje [...] Algo pequeño que diga: "Se adicionó algo".» A short toast naming the product.
- S12. User, verbatim: «cuando le agrego los extras, no quedan asociados al producto. Aparece como un ítem solo.» The kitchen now draws the extra under its plate; the plate's "Listo" finishes both.
- S13. User, on seeing one table twice in the kitchen, then choosing from the offered options: each send stays its own comanda, with its own wait, as before.
- L4. A `const note` inside the builder handler shadowed the textarea of the same name and froze "Agregar" in the temporal dead zone. Found in the browser, fixed, pinned by a test.
- L5. Independent review of cda26bc..192cfa9 found four real defects, all fixed with a RED test first: (1) `set_line_quantity` and `set_line_note` matched twin lines without `parent_line_id`, so taking one plate's extra away removed the other plate's charge; (2) the cascade deleted sent extras with no `record_kitchen_void`, now announced by `void_extras_of`; (3) an extra could be created with no plate, charged and invisible, now refused; (4) `is_extra` could not be set from the category screen, now a checkbox. Its fifth finding is fixed too: an extra for a plate already cooked, or sent in an earlier round, now stands on its own comanda line naming the plate it completes (`parent_name`).

