CREATE TABLE kitchen_voids (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    bill_id uuid NOT NULL,
    table_label text,
    round integer NOT NULL,
    name text NOT NULL,
    quantity integer NOT NULL,
    note text NOT NULL DEFAULT '',
    created_at timestamptz NOT NULL DEFAULT now(),
    dismissed_at timestamptz
);

CREATE INDEX kitchen_voids_branch_dismissed_at ON kitchen_voids (branch_id, dismissed_at);

COMMENT ON TABLE kitchen_voids IS 'The kitchen may already be cooking what the waiter just removed; show the cook this cancellation until dismissed.';
