ALTER TABLE bill_lines ADD COLUMN pickup_since timestamptz;

COMMENT ON COLUMN bill_lines.pickup_since IS 'Moment the kitchen finished the line; null once the waiter delivered it. Only meaningful while ready.';
