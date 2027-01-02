-- One row for each order: the newest version that bronze has.
{{ config(materialized='incremental', unique_key='order_id', incremental_strategy=('merge' if target.type == 'trino' else 'delete+insert')) }}

with versions as (
    select *, row_number() over (partition by id order by changed_at desc) as newest_first
    from {{ source('bronze', 'orders') }}
    where {{ new_rows('changed_at') }}
)

select
    id as order_id,
    customer_id,
    upper(trim(status)) as status,
    cast(amount as decimal(18, 2)) as amount,
    ordered_at,
    changed_at
from versions
where newest_first = 1
