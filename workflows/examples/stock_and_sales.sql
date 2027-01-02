-- For MySQL and MariaDB: the stock of each product in each warehouse after every day on which it
-- changed, as a running total of all movements, with the supplier and what is worth ordering.
--
-- shop.movements (id, warehouse_id, product_id, moved_on, quantity: more than 0 comes in),
-- shop.warehouses (id, city), shop.products (id, name, supplier_id, reorder_below),
-- shop.suppliers (id, name)
--
-- target: sales.stock_and_sales
-- range_column: moved_on
-- key: moved_on, warehouse_id, product_id
SELECT
    d.moved_on,
    d.warehouse_id,
    w.city,
    d.product_id,
    p.name AS product,
    s.name AS supplier,
    d.came_in,
    d.went_out,
    d.stock,
    CASE WHEN d.stock < p.reorder_below THEN 'yes' ELSE 'no' END AS reorder
FROM (
    SELECT
        moved_on,
        warehouse_id,
        product_id,
        SUM(GREATEST(quantity, 0)) AS came_in,
        SUM(GREATEST(-quantity, 0)) AS went_out,
        SUM(SUM(quantity)) OVER (PARTITION BY warehouse_id, product_id ORDER BY moved_on) AS stock
    FROM shop.movements
    GROUP BY moved_on, warehouse_id, product_id
) d
JOIN shop.warehouses w ON w.id = d.warehouse_id
JOIN shop.products p ON p.id = d.product_id
LEFT JOIN shop.suppliers s ON s.id = p.supplier_id
