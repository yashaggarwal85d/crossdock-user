-- For SQL Server: what was earned with each product on each day. A purchase price holds from its
-- day until the next one, so every sale is joined to the last price before it (CROSS APPLY).
--
-- shop.sales (id, product_id, sold_on, quantity, price), shop.products (id, name),
-- shop.purchase_prices (product_id, valid_from, price)
--
-- target: sales.margin_by_product
-- range_column: sold_on
-- key: sold_on, product_id
SELECT
    s.sold_on,
    s.product_id,
    MAX(p.name) AS product,
    SUM(s.quantity) AS sold,
    SUM(s.quantity * s.price) AS revenue,
    SUM(s.quantity * (s.price - c.price)) AS margin
FROM shop.sales s
JOIN shop.products p ON p.id = s.product_id
CROSS APPLY (
    SELECT TOP 1 h.price
    FROM shop.purchase_prices h
    WHERE h.product_id = s.product_id AND h.valid_from <= s.sold_on
    ORDER BY h.valid_from DESC
) c
GROUP BY s.sold_on, s.product_id
