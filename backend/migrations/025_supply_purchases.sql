-- One shopping trip: who recorded it and when. Its lines are the purchase
-- movements, so the ledger stays the only place where stock is written.
CREATE TABLE supply_purchases (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    created_by uuid REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (branch_id, company_id) REFERENCES branches (id, company_id)
);
CREATE INDEX supply_purchases_history ON supply_purchases (branch_id, created_at DESC);

ALTER TABLE supply_movements ADD COLUMN purchase_id uuid REFERENCES supply_purchases (id);
CREATE INDEX supply_movements_purchase ON supply_movements (purchase_id) WHERE purchase_id IS NOT NULL;

-- Purchases recorded before this keep their time; nobody noted who made them.
INSERT INTO supply_purchases (id, company_id, branch_id, created_at)
SELECT id, company_id, branch_id, created_at FROM supply_movements WHERE kind = 'purchase';
UPDATE supply_movements SET purchase_id = id WHERE kind = 'purchase';
