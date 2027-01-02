-- For Postgres: what each region bought on each day by category, out of six tables, with what came
-- back apart from what was kept.
--
-- shop.orders (id, customer_id, status, changed_at), shop.order_items (order_id, line, product_id,
-- quantity, price), shop.products (id, name, category_id), shop.categories (id, name),
-- shop.customers (id, name, region_id), shop.regions (id, name)
--
-- target: sales.revenue_by_region
-- range_column: day
-- key: day, region, category
SELECT
    o.changed_at::date AS day,
    COALESCE(r.name, 'unknown') AS region,
    c.name AS category,
    COUNT(DISTINCT o.id) AS orders,
    COUNT(DISTINCT o.customer_id) AS customers,
    COALESCE(SUM(i.quantity * i.price) FILTER (WHERE o.status <> 'returned'), 0) AS revenue,
    COALESCE(SUM(i.quantity * i.price) FILTER (WHERE o.status = 'returned'), 0) AS refund
FROM shop.orders o
JOIN shop.order_items i ON i.order_id = o.id
JOIN shop.products p ON p.id = i.product_id
JOIN shop.categories c ON c.id = p.category_id
JOIN shop.customers u ON u.id = o.customer_id
LEFT JOIN shop.regions r ON r.id = u.region_id
GROUP BY 1, 2, 3
