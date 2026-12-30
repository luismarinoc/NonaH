# Design polish, without touching the palette

User, verbatim: «Necesito sin cambiar los colores. Los colores que estás usando me gustan, pero el diseño. Necesito que me hagas un plan en qué pudiéramos mejorar usando el "skill" que usé antes. Toma en cuenta que si no me gusta, quiero ir a la versión anterior.»

The skill (`design-taste-frontend`) assumes React, Tailwind, Framer Motion and shadcn/ui. NonaH is Rust plus hand-written HTML, CSS and JS. This plan takes only what survives that translation, and never the palette: brand indigo, vermilion and the stone background stay exactly as they are, and so does what every colour means (vermilion = urgent, green = done).

## Specs

- S27. Keep every colour and every colour meaning unchanged.
- S28. Each stage is one commit on its own branch, so any stage can be removed alone.
- S29. No new dependency, no build step, no framework.
- S30. Nothing may slow a cheap tablet or shrink what a cook reads from two metres away.

## Stages

- D0 [done, commit apart; fixed a blank summary it caused: append() returns nothing] Touch feedback, loading skeletons, column-aligned figures.
- D1 [done] Type scale: one ladder of sizes and weights instead of ad-hoc rems; tighter tracking on headings; body capped near 65 characters. Hierarchy by weight, not by size alone.
- D2 [done, corners only] Spacing rhythm: a single 4/8 px scale for padding, gaps and radii. Today radii run 0.4, 0.5, 0.6, 0.75, 1, 2.5 rem.
- D3 [done] Fewer boxes: the branch card holds three boxed trios inside a box inside a box. Separate with one-pixel rules and space, as the skill's "anti-card overuse" asks. Same for the day screen.
- D4 [done for empty states; inline errors left out on purpose] Empty and error states: composed empty states that say what to do next, and inline errors next to the field instead of one line at the top.
- D5 [done] Layout: the admin start and the sell screen stop being centred stacks; asymmetric split, content left, figures right. Mobile collapses to one column.
- D6 Motion, minimal: 150 ms fade-and-rise when a list arrives, staggered by CSS delay. No perpetual animation, no spring library.

## Rejected from the skill, with the reason

- Perpetual micro-animations and spring physics: battery and CPU on a kitchen tablet.
- Banning cards in the kitchen: the comanda card is what a cook reads across the room.
- Desaturated accents and no strong orange: that orange is the brand and it marks what is urgent.
- Geist/Satoshi, shadcn, Framer Motion, bento grids: new dependencies and a rewrite.
- Fake names and messy demo numbers: this app shows real sales.

## Going back

The work lives on `design/polish`, one commit per stage, with `feature/waiter-bill` untouched. Going back to today's look is one command, and removing a single stage is one revert.

## Phone, after the user saw it

User, verbatim: «en el mobil se ve súper mal» and «y la pantalla de garzón también ajustar». D5 added columns that nothing undid below 900 px. Now every one of them collapses to a single column, and the sell screen puts the table and its total above the menu, one product per row, with the pickup notice capped at a third of the screen.
