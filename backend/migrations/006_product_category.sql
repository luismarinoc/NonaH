ALTER TABLE products
    ADD COLUMN category text NOT NULL DEFAULT 'Otros',
    ADD COLUMN category_sort integer NOT NULL DEFAULT 99;
