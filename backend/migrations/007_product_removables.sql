ALTER TABLE products
    ADD COLUMN removables text NOT NULL DEFAULT '',
    ADD COLUMN choices text NOT NULL DEFAULT '';
