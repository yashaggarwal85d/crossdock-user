-- For ClickHouse: page views become visits. A visit ends when nothing was opened for 30 minutes,
-- which a window over the views of each visitor finds, and is joined to the campaign it came from.
--
-- shop.page_views (visitor UInt64, at DateTime, page String, campaign_id UInt32),
-- shop.campaigns (id UInt32, name String)
--
-- target: sales.web_sessions
-- range_column: began
-- key: visitor, began
SELECT
    v.visitor AS visitor,
    v.began AS began,
    v.ended AS ended,
    v.pages AS pages,
    v.first_page AS first_page,
    v.last_page AS last_page,
    c.name AS campaign
FROM (
    SELECT visitor, visit, min(at) AS began, max(at) AS ended, count() AS pages,
        argMin(page, at) AS first_page, argMax(page, at) AS last_page, argMin(campaign_id, at) AS campaign_id
    FROM (
        SELECT *, sum(is_new) OVER (PARTITION BY visitor ORDER BY at, page ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS visit
        FROM (
            SELECT visitor, at, page, campaign_id,
                at > lagInFrame(at, 1, toDateTime(0)) OVER (PARTITION BY visitor ORDER BY at, page ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) + INTERVAL 30 MINUTE AS is_new
            FROM shop.page_views
        )
    )
    GROUP BY visitor, visit
) v
LEFT JOIN shop.campaigns c ON c.id = v.campaign_id
