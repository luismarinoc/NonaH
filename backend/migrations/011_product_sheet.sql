-- Product sheet: a short description and the full ingredient list. Removable
-- ingredients stay in `removables` and must be part of `ingredients`.
ALTER TABLE products
    ADD COLUMN description text NOT NULL DEFAULT '',
    ADD COLUMN ingredients text NOT NULL DEFAULT '';

-- Products that already list removable ingredients start with those as their
-- ingredient list; nothing else changes.
UPDATE products SET ingredients = removables WHERE ingredients = '' AND removables <> '';
