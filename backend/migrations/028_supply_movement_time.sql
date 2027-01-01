-- A movement waits for its supply to be free. Stamped when its transaction began,
-- a purchase that waited for a count would look older than that count. Stamped
-- when it is written, the order of the ledger is the order things happened.
ALTER TABLE supply_movements ALTER COLUMN created_at SET DEFAULT clock_timestamp();
