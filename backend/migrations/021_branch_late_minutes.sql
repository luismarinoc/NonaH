ALTER TABLE branches ADD COLUMN late_minutes integer NOT NULL DEFAULT 90
    CHECK (late_minutes BETWEEN 1 AND 1440);

COMMENT ON COLUMN branches.late_minutes IS 'How long a table or a comanda may wait before the screens mark it. Ninety minutes unless the branch says otherwise.';
