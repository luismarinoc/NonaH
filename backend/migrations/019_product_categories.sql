-- Categories become rows of their own, so they can be created, renamed and
-- listed without a product. Products keep the name; the foreign key carries a
-- rename to every product. `needs_kitchen` belongs to the category, so
-- renaming the drinks does not send them to the kitchen.
CREATE TABLE product_categories (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES companies(id),
    name text NOT NULL,
    sort integer NOT NULL,
    needs_kitchen boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, name)
);
CREATE UNIQUE INDEX product_categories_name_key ON product_categories (company_id, lower(name));

INSERT INTO product_categories (id, company_id, name, sort, needs_kitchen)
SELECT DISTINCT ON (company_id, lower(category))
       gen_random_uuid(), company_id, category, category_sort, category <> 'Bebidas'
FROM products
ORDER BY company_id, lower(category), category_sort, category;

UPDATE products p SET category = c.name
FROM product_categories c
WHERE c.company_id = p.company_id AND lower(c.name) = lower(p.category) AND c.name <> p.category;

ALTER TABLE products
    ADD CONSTRAINT products_category_fkey FOREIGN KEY (company_id, category)
    REFERENCES product_categories (company_id, name) ON UPDATE CASCADE;

-- A deleted product keeps its row for past sales, but not its name.
ALTER TABLE products DROP CONSTRAINT products_company_id_name_key;
CREATE UNIQUE INDEX products_active_name_key ON products (company_id, name) WHERE status = 'active';
