-- Branch contact data the admin can edit next to its name, code, and timezone.
ALTER TABLE branches
    ADD COLUMN address text NOT NULL DEFAULT '',
    ADD COLUMN phone text NOT NULL DEFAULT '';
