ALTER TABLE bill_lines
    ADD COLUMN note text NOT NULL DEFAULT '' CHECK (char_length(note) <= 80);

DROP INDEX bill_lines_bill_product_price;

CREATE UNIQUE INDEX bill_lines_bill_product_price_note
    ON bill_lines (bill_id, product_id, unit_amount, note);
