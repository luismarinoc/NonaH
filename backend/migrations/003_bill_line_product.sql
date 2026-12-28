WITH ranked AS (
    SELECT id,
           row_number() OVER (PARTITION BY bill_id, product_id, unit_amount ORDER BY id) AS n,
           sum(quantity) OVER (PARTITION BY bill_id, product_id, unit_amount) AS total_quantity
    FROM bill_lines
)
UPDATE bill_lines AS kept
SET quantity = ranked.total_quantity
FROM ranked
WHERE kept.id = ranked.id
  AND ranked.n = 1
  AND ranked.total_quantity <> kept.quantity;

DELETE FROM bill_lines AS extra
USING (
    SELECT id
    FROM (
        SELECT id,
               row_number() OVER (PARTITION BY bill_id, product_id, unit_amount ORDER BY id) AS n
        FROM bill_lines
    ) AS ranked
    WHERE n > 1
) AS duplicate
WHERE extra.id = duplicate.id;

DROP INDEX IF EXISTS bill_lines_bill_product;

CREATE UNIQUE INDEX IF NOT EXISTS bill_lines_bill_product_price
    ON bill_lines (bill_id, product_id, unit_amount);
