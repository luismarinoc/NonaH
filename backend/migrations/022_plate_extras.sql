-- An extra is a complement of a plate, not a product standing on its own. Which
-- categories hold extras belongs to the category, like needs_kitchen, so
-- renaming "Extras" changes nothing.
ALTER TABLE product_categories ADD COLUMN is_extra boolean NOT NULL DEFAULT false;

UPDATE product_categories SET is_extra = true WHERE lower(name) = 'extras';

-- The plate an extra hangs from. Removing the plate removes its extras: a
-- cheese without its burger is neither cooked nor charged.
ALTER TABLE bill_lines ADD COLUMN parent_line_id uuid
    REFERENCES bill_lines(id) ON DELETE CASCADE;

CREATE INDEX bill_lines_parent_key ON bill_lines (parent_line_id) WHERE parent_line_id IS NOT NULL;

-- The merge key gains the plate: the same extra on two different burgers is two
-- lines, not one. NULLS NOT DISTINCT keeps ordinary plates merging as before,
-- where the plate column is null on both sides.
DROP INDEX bill_lines_bill_product_price_note_round;
CREATE UNIQUE INDEX bill_lines_bill_product_price_note_round
    ON bill_lines (bill_id, product_id, unit_amount, note, round, needs_kitchen, parent_line_id)
    NULLS NOT DISTINCT;
