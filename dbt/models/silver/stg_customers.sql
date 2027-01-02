-- One row for each customer: the newest version that bronze has.
{{ config(materialized='incremental', unique_key='customer_id', incremental_strategy=('merge' if target.type == 'trino' else 'delete+insert')) }}

with versions as (
    select *, row_number() over (partition by id order by changed_at desc) as newest_first
    from {{ source('bronze', 'customers') }}
    where {{ new_rows('changed_at') }}
)

select id as customer_id, name as customer_name, country, changed_at
from versions
where newest_first = 1
