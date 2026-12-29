-- One menu and one price for every branch of the company. The price moves to
-- the product; each product takes the price of the first branch (by creation)
-- that priced it. branch_prices keeps its rows untouched and is no longer read.
ALTER TABLE products ADD COLUMN price integer CHECK (price >= 0);

UPDATE products p
SET price = (
    SELECT bp.amount
    FROM branch_prices bp
    JOIN branches b ON b.id = bp.branch_id
    WHERE bp.product_id = p.id
    ORDER BY b.created_at, b.id
    LIMIT 1
)
WHERE p.price IS NULL;
