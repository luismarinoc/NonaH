-- The supplies Nonnas Grill chose, carried to production once. Names already
-- there stay as they are, quantities are not copied, and an installation
-- without this company, or with it in doubt, is left alone.
INSERT INTO supplies (id, company_id, name, unit, kind)
SELECT gen_random_uuid(), home.id, list.name, list.unit, list.kind
FROM (
    SELECT id FROM companies
    WHERE (name ~* 'non+a.*grill' OR (SELECT count(*) FROM companies) = 1)
      AND (SELECT count(*) FROM companies WHERE name ~* 'non+a.*grill') <= 1
) AS home
CROSS JOIN (VALUES
    ('Agua con gas', 'unidades', 'countable'),
    ('Agua sin gas', 'unidades', 'countable'),
    ('Carne de hamburguesa', 'unidades', 'countable'),
    ('Coca-Cola', 'unidades', 'countable'),
    ('Coca-Cola Zero', 'unidades', 'countable'),
    ('Fanta', 'unidades', 'countable'),
    ('Frescolita', 'unidades', 'countable'),
    ('Huevos', 'unidades', 'countable'),
    ('Kempiña', 'unidades', 'countable'),
    ('Ketchup', 'unidades', 'by_hand'),
    ('Lechuga', 'unidades', 'by_hand'),
    ('Malta', 'unidades', 'countable'),
    ('Mayonesa', 'unidades', 'by_hand'),
    ('Pan de completo', 'unidades', 'countable'),
    ('Pan de hamburguesa', 'unidades', 'countable'),
    ('Papelón', 'unidades', 'countable'),
    ('Salchichas', 'unidades', 'countable'),
    ('Sprite', 'unidades', 'countable'),
    ('Tequeños', 'bolsas', 'by_hand')
) AS list (name, unit, kind)
ON CONFLICT (company_id, lower(name)) DO NOTHING;
