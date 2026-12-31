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

## Tasks

| ID | Specs | Route | Commit |
| --- | --- | --- | --- |
| T1 | S1-S5 | Supplies and purchases: model, migration, API | 177d4ac |
| T2 | S6, S7 | Counts and the history they replace | ee7cdbf |
| T3 | S4, S8, S9 | The branch screen: what is left, what is below minimum | c06178d |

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

## Stages after this one

2. Link a product to the countable supplies it consumes, and deduct on close.
3. Suggested consumption for by-hand supplies, compared against the count.
4. Purchase price and cost per product.
