ALTER TABLE bill_lines ADD COLUMN created_at timestamptz NOT NULL DEFAULT now();

COMMENT ON COLUMN bill_lines.created_at IS 'Moment the kitchen started waiting; merging quantity into an existing line keeps the original moment.';
