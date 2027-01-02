-- What was sold on each day in each country.
select
    cast(o.ordered_at as date) as day,
    c.country,
    count(*) as orders,
    sum(o.amount) as revenue
from {{ ref('stg_orders') }} o
left join {{ ref('stg_customers') }} c on c.customer_id = o.customer_id
where o.status <> 'CANCELLED'
group by 1, 2
