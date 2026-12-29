-- Lines of the family that never reaches the kitchen were entered before that
-- rule existed, so they are still waiting for a send that will never come:
-- they would keep a table from closing and keep the send button lit for work
-- nobody has to do. Settle them with the moment they were taken.
UPDATE bill_lines
SET sent_at = bill_lines.created_at
FROM products
WHERE products.id = bill_lines.product_id
  AND products.category = 'Bebidas'
  AND bill_lines.sent_at IS NULL;
