CREATE TABLE products (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies (id),
    name text NOT NULL,
    status text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disabled')),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id, name)
);

CREATE TABLE branch_prices (
    product_id uuid NOT NULL REFERENCES products (id),
    branch_id uuid NOT NULL,
    company_id uuid NOT NULL,
    amount integer NOT NULL CHECK (amount >= 0),
    PRIMARY KEY (product_id, branch_id),
    FOREIGN KEY (branch_id, company_id) REFERENCES branches (id, company_id)
);

CREATE TABLE bills (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    branch_id uuid NOT NULL,
    created_by uuid NOT NULL REFERENCES users (id),
    table_label text,
    status text NOT NULL CHECK (status IN ('open', 'closed', 'cancelled')),
    operation_number text,
    closed_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (branch_id, company_id) REFERENCES branches (id, company_id)
);

CREATE TABLE bill_lines (
    id uuid PRIMARY KEY,
    bill_id uuid NOT NULL REFERENCES bills (id),
    product_id uuid NOT NULL REFERENCES products (id),
    name text NOT NULL,
    quantity integer NOT NULL CHECK (quantity > 0),
    unit_amount integer NOT NULL CHECK (unit_amount >= 0)
);

CREATE INDEX bills_day ON bills (company_id, branch_id, status, closed_at);
