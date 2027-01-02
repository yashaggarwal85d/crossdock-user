-- What customers sent back on each day. The simplest kind of workflow: one query, one table.
-- For any SQL database with a table shop.orders (id, status, amount, changed_at).
--
-- target: sales.returns_by_day
-- range_column: day
-- key: day
SELECT CAST(changed_at AS DATE) AS day, COUNT(*) AS returns, SUM(amount) AS refund
FROM shop.orders
WHERE status = 'returned'
GROUP BY CAST(changed_at AS DATE)
