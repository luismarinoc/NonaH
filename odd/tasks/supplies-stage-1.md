# Supplies, stage 1: what is bought, counted and left

A supply is what the branch buys, counts and runs out of: bread, vienesas,
patties, drinks. It is not an ingredient measured in grams. Stage 1 holds the
supplies, what came in, what was counted, and what is left. Nothing is deducted
from a sale yet: that is stage 2.

## Specs

S1. Luis: «cuando hablan de inventario, creo que lo que más quieren llevar son
los insumos. Por ejemplo, pan, la salchicha, las bebidas, Coca-Cola, los
jugos». A supply is counted by the unit it is bought in, never in grams of a
recipe.

S2. Two kinds of supply, treated differently, and the kind is a property of the
supply:
- **Countable**: bread, vienesas, patties, cheese slices, drinks, bags of
  chips. Stage 2 will deduct these from a sale, one for one.
- **By hand**: mayonnaise, ketchup, tomato, avocado, lettuce. These are never
  deducted from a sale. What came in and what was counted are the only truths;
  the difference is what was used.

S3. The supplies Luis listed, as the starting set: pan de completo, pan de
hamburguesa, vienesas, medallones de carne, pollo, queso en láminas, bebidas
(one per format and flavour), papas congeladas por bolsa.

S4. Stock belongs to a branch, never to the company. Each branch buys, counts
and runs out on its own.

S5. A purchase adds to the stock of one branch: supply, quantity, date, and
optionally what it cost. The cost is what stage 4 will use to price a product;
stage 1 only stores it.

S6. A count replaces the stock of a supply with the number a person saw, and
keeps what it replaced. Luis chose a daily count at closing, by someone on the
team. Only the supplies marked as critical are expected daily; the rest are
counted weekly. Counting everything every night is the reason these systems are
abandoned.

S7. A critical supply is one that stops the branch if it runs out, and only a
critical supply is expected in the daily count. Confirmed by Luis: pan de
completo, pan de hamburguesa, vienesas and medallones de carne. Pollo, queso,
bebidas and papas are counted weekly: they limit what can be sold but do not
stop service.

S8. Stock is never negative in the sense of blocking anything. Stage 1 shows
what is left and what is below its minimum; it never refuses a sale, now or in
any later stage. Luis's floor must keep selling at 21:00 on a Saturday whatever
the stock says.

S9. The screens are for the owner and the branch, not for the waiter. Nothing
in the selling flow changes in this stage.

S10. Luis: «Yo tengo que ser un mantenedor de insumos. Yo coloco el nombre y ya.
Solo es para agregar eso y listo.» Adding one asks only for its name, and the
system proposes none. Unit, quantity, warning and deletion are under «Editar». A
supply with purchases or counts is not deleted.

S12. Luis: «si mi inventario tiene 10 y yo hago una compra y meto 3, ya tengo que
tener 13 [...] En las compras tiene que salir un listado de los productos que
aparecen ahí. Yo decidí: "De este compro tanto".» Stock is what there was plus what was bought.

S13. Luis: «un buscador que escriba. Si yo quiero pan de hamburguesa, yo escribo
"pan" y filtra. Yo lo coloco, digo la cantidad que compré y voy haciendo como una
lista de mercado. Y al final digo: "Compra lista". Y lo compré y lo registro en
una hora, se guarda el historial de quién lo compró». A list is recorded whole or
not at all, once, with its time and its user, and the history shows both.

S14. Luis: «necesito ahora después la de inventario, que tiene que hacer el cierre
del día. Y esa también tiene que ser fácil.» «Inventario» asks for one supply at a
time, saves the whole count once with its time and user, and leaves alone what was
not counted.

S15. Luis: «También necesito que las compras puedan ser editadas y borradas. Una
pantalla completa, como todo un profesional.» A recorded purchase is corrected or
deleted as a whole; a count made after it keeps its quantity; what it said before,
who changed it and when stay in `supply_purchase_changes`.

S11. Quantities are read and typed as in Chile: a comma for decimals, a point
for thousands. The date of a purchase is the day of the device, never the
universal one, which at night is already tomorrow.

## Tasks

| ID | Specs | Route | Commit |
| --- | --- | --- | --- |
| T1 | S1-S5 | Supplies and purchases: model, migration, API | 177d4ac |
| T2 | S6, S7 | Counts and the history they replace | ee7cdbf |
| T3 | S4, S8, S9 | The branch screen: what is left, what is below minimum | c06178d |
| T4 | S10-S13 | Supplies by name, purchases as a market list with history, correcting and deleting | same commit as this line |
| T5 | S14 | Inventory closing with history | same commit as this line |
| T6 | S15 | Edit and delete purchases, two-column screen | same commit as this line |

## Log

L1. Luis: «Necesito que analicemos si podemos agregar una sección de
inventario. Pero necesito analizar si es factible tener inventario para este
tipo de negocio.» The business is hamburgers and completos.

L2. Asked what the inventory should solve. Luis chose all four: not running
out, cost and margin per product, detecting waste, and knowing what to buy.

L3. Asked who would count and how often. Luis chose someone on the team, at
closing, every day.

L4. Luis corrected the framing, and the correction stands: «No sé si me
equivoco, pero creo que no es llevar los ingredientes. Podemos sugerir, por lo
menos para saber cuánto se consume según la receta. Pero cuando hablan de
inventario, creo que lo que más quieren llevar son los insumos.» Recipes in
grams are out; supplies in whole units are in. For by-hand supplies a suggested
consumption may later be shown, always marked as an estimate.

L5. Luis confirmed the starting list of supplies unchanged.

L7. Luis: «Sigue con la propuesta», accepting the four critical supplies as
proposed and authorising stage 1 to be built.

L6. Found in the existing model before planning: `bill_lines` already records
product, quantity, branch and date for every sale, which is the consumption
history stage 2 needs. `products.removables` and `products.choices` are free
text, so no ingredient structure exists to reuse. Extras are already their own
line with their own product, so an extra portion is already countable.

L8. Luis, on 2026-12-31: «El tema de inventario no lo entiendo. Los insumos son
pocos. Aparece una lista de insumos y está vacía; no sé dónde llenar los
insumos. No estás ayudándome mucho. Necesito que tengas un rol profesional y que
me ayudes a cubrir las partes que yo desconozco.» The form to create a supply was
the last of six sections, under five empty ones. What the owner does not know is
ours to propose, not a blank field to fill in.

L9. A first version of T4 with a long checklist was refused the same day: «No,
está muy mal y muy grande.» It also was shown over invented data, and he took it
for a new system: «no entiendo por qué no veo mi sesión anterior». Show him his
own data.

L10. The second version offered suggested names: «Está mal. Tú no me puedes dar
los temas.» They are gone, and so are the unit and the quantity from the form.
The screen no longer splits supplies into nightly and weekly; the branch still
answers `daily-count`. The price of a purchase stays in the API, off the screen.

L11. One box per supply was refused with 36 of them: «La ventana de compra está
horrible. Tiene que ser dinámica y rápida.» S13 replaces it.

L13. A field alone was half of it: «si yo no me lo sé, tener la lista de los
productos. Así como un combo [...] Que yo presione un clic y aparece un listado,
pero yo lo puedo escribir y van saliendo.» The field opens the whole list.

L12. Sales do not deduct supplies yet, so a closing reads the difference as what
was used. Stage 2 has to change those words.

## Stages after this one

2. Link a product to the countable supplies it consumes, and deduct on close.
3. Suggested consumption for by-hand supplies, compared against the count.
4. Purchase price and cost per product.
- L14: independent review of T6 (by reading, no database) found three defects, each
  reproduced by a test and fixed: a deleted purchase sent again was reported as
  saved; PUT and DELETE skipped the header POST requires (now every unsafe method);
  a purchase that waited for a count looked older than it (migration 028).
- L15: Luis, over a screenshot of the supplies to count: «Me gustó mucho cómo consigo
  los productos en el inventario. Me gustaría tener lo mismo en la parte de compras,
  que yo solo escoja el producto y agregue los valores que compré.» The dropdown of
  L13 is replaced by the same buttons and search the inventory uses.
- L16: Luis: «Necesito que los [insumos] que están ahora creados, los que están ahora,
  porque borré algunos, los pases a productivo.» Migration 029 carries the 19 names
  of that moment, without quantities and without touching what production has.
