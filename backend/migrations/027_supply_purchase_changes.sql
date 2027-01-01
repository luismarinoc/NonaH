-- A purchase can be corrected or deleted. Its movements always say what is
-- true now; what it said before each change, and who changed it, stays here.
ALTER TABLE supply_purchases ADD COLUMN deleted_at timestamptz;

CREATE TABLE supply_purchase_changes (
    id uuid PRIMARY KEY,
    purchase_id uuid NOT NULL REFERENCES supply_purchases (id),
    action text NOT NULL CHECK (action IN ('edit', 'delete')),
    before jsonb NOT NULL,
    changed_by uuid NOT NULL REFERENCES users (id),
    changed_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX supply_purchase_changes_history ON supply_purchase_changes (purchase_id, changed_at DESC);
