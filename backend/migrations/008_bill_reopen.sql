-- Each reopening keeps what the bill had when it was closed, so a second charge
-- gets its own operation number without losing the first one.
CREATE TABLE bill_reopenings (
    id uuid PRIMARY KEY,
    bill_id uuid NOT NULL REFERENCES bills (id),
    reopened_by uuid NOT NULL REFERENCES users (id),
    reopened_at timestamptz NOT NULL DEFAULT now(),
    previous_operation_number text,
    previous_closed_at timestamptz
);

CREATE INDEX bill_reopenings_bill ON bill_reopenings (bill_id, reopened_at);
