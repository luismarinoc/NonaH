-- One inventory closing: who counted and when. Its lines are the count
-- movements, which already keep what there was and what was found.
CREATE TABLE supply_closings (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    created_by uuid NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (branch_id, company_id) REFERENCES branches (id, company_id)
);
CREATE INDEX supply_closings_history ON supply_closings (branch_id, created_at DESC);

ALTER TABLE supply_movements ADD COLUMN closing_id uuid REFERENCES supply_closings (id);
CREATE INDEX supply_movements_closing ON supply_movements (closing_id) WHERE closing_id IS NOT NULL;
