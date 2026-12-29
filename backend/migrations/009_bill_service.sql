-- Whether the order is eaten at the table or packed to go. One mark per order;
-- the kitchen reads it to plate or to pack.
ALTER TABLE bills
    ADD COLUMN service text NOT NULL DEFAULT 'dine_in' CHECK (service IN ('dine_in', 'takeaway'));
