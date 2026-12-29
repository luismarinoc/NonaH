ALTER TABLE bills
    ADD COLUMN draft_round integer NOT NULL DEFAULT 1;

ALTER TABLE bill_lines
    ADD COLUMN round integer NOT NULL DEFAULT 1,
    ADD COLUMN sent_at timestamptz;

UPDATE bill_lines SET sent_at = created_at;

-- Every line that existed before this migration was already visible to the
-- kitchen, so its bill must draft into the next round. Leaving draft_round at 1
-- would let a new product merge into a line a cook may have already made.
UPDATE bills SET draft_round = 2
    WHERE EXISTS (SELECT 1 FROM bill_lines WHERE bill_lines.bill_id = bills.id);

DROP INDEX bill_lines_bill_product_price_note;

CREATE UNIQUE INDEX bill_lines_bill_product_price_note_round
    ON bill_lines (bill_id, product_id, unit_amount, note, round);

COMMENT ON COLUMN bills.draft_round IS 'Round number assigned to newly added draft lines; advances only after sending.';
COMMENT ON COLUMN bill_lines.round IS 'Round in which this line was added and sent to the kitchen.';
COMMENT ON COLUMN bill_lines.sent_at IS 'Time this line became visible to the kitchen; null while it is a draft.';
COMMENT ON COLUMN bill_lines.created_at IS 'Time the waiter first added this line; merging a draft preserves its original time.';
