-- Supplies are a company catalogue; quantities and movements belong to branches.
CREATE TABLE supplies (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies (id),
    name text NOT NULL CHECK (length(btrim(name)) BETWEEN 1 AND 80),
    unit text NOT NULL CHECK (length(btrim(unit)) BETWEEN 1 AND 40),
    kind text NOT NULL CHECK (kind IN ('countable', 'by_hand')),
    critical boolean NOT NULL DEFAULT false,
    minimum numeric(16,3),
    CHECK ((critical AND minimum IS NOT NULL AND minimum >= 0) OR (NOT critical AND minimum IS NULL)),
    UNIQUE (id, company_id)
);
CREATE UNIQUE INDEX supplies_company_name_key ON supplies (company_id, lower(name));

-- The signed delta is the ledger; stock is SUM(delta), never stored on a supply.
-- A count later records the observed stock and the previous stock alongside
-- their difference in this same ledger. Sale movements will use negative deltas.
CREATE TABLE supply_movements (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    supply_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind IN ('purchase', 'sale', 'count')),
    delta numeric(16,3) NOT NULL,
    occurred_on date NOT NULL,
    unit_cost integer,
    previous_quantity numeric(16,3),
    counted_quantity numeric(16,3),
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (supply_id, company_id) REFERENCES supplies (id, company_id),
    FOREIGN KEY (branch_id, company_id) REFERENCES branches (id, company_id),
    CHECK (unit_cost IS NULL OR unit_cost >= 0),
    CHECK ((kind = 'purchase' AND delta > 0 AND previous_quantity IS NULL AND counted_quantity IS NULL)
        OR (kind = 'sale' AND delta <= 0 AND unit_cost IS NULL AND previous_quantity IS NULL AND counted_quantity IS NULL)
        OR (kind = 'count' AND unit_cost IS NULL AND previous_quantity IS NOT NULL
            AND counted_quantity IS NOT NULL AND counted_quantity >= 0
            AND delta = counted_quantity - previous_quantity))
);
CREATE INDEX supply_movements_stock ON supply_movements (company_id, branch_id, supply_id);
