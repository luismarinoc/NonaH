ALTER TABLE bill_lines
    ADD COLUMN needs_kitchen boolean NOT NULL DEFAULT true;

UPDATE bill_lines bl
SET needs_kitchen = p.category <> 'Bebidas'
FROM products p
WHERE p.id = bl.product_id;

-- A family change can create two lines of the same product in one round with
-- different kitchen decisions; neither may absorb the other.
DROP INDEX bill_lines_bill_product_price_note_round;
CREATE UNIQUE INDEX bill_lines_bill_product_price_note_round
    ON bill_lines (bill_id, product_id, unit_amount, note, round, needs_kitchen);

COMMENT ON COLUMN bill_lines.needs_kitchen IS 'Kitchen decision when the waiter took this product, not a live read of its family.';
