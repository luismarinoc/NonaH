-- A terminal operation number identifies one payment, so it cannot belong to
-- two live bills of the same branch. Cancelled bills release their number;
-- reopened bills already cleared it. The index also stops two waiters from
-- saving the same number at the same moment.
--
-- If older data already repeats a number, nothing is rewritten: the index is
-- skipped with a warning and the server-side check still blocks new repeats.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM bills
        WHERE operation_number IS NOT NULL AND status <> 'cancelled'
        GROUP BY branch_id, operation_number
        HAVING count(*) > 1
    ) THEN
        RAISE WARNING 'bills_operation_number_unique skipped: existing repeated operation numbers';
    ELSE
        CREATE UNIQUE INDEX bills_operation_number_unique
            ON bills (branch_id, operation_number)
            WHERE operation_number IS NOT NULL AND status <> 'cancelled';
    END IF;
END
$$;
