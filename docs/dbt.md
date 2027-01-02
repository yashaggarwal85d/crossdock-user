# Silver and gold with dbt

Loads fill the bronze tables: rows as they are in the source. [dbt](https://docs.getdbt.com) builds the others inside the database, from SQL files that you write: **silver** is cleaned, one row for each key; **gold** answers questions. dbt knows the order, tests the result and documents it. The app runs it after the loads, gives it the login, and shows its models, tests and lineage.

## Set it up

Your project is the folder `dbt/`, beside `.env`. It comes with a small one that makes `silver` and `gold` out of the tables `bronze.orders` and `bronze.customers`: put your own models in place of those, or delete the folder if you don't use dbt.

The program dbt is in the image, with its adapters for Trino and ClickHouse: nothing has to be installed, on servers neither. `make build` puts your folder into the image, and `make deploy` brings it to the server. For a project that is somewhere else, say where in `DBT_PROJECT`.

The login is that of a connection you have: ClickHouse, or for Iceberg one of Trino:

```bash
CONNECTION_TRINO__LAKE='trino://etl@trino.example.com:8443/lake?schema_name=silver&password=env:TRINO_PW'
```

There is no `profiles.yml`: the app writes it itself and keeps the password out of files. `crossdock check dbt` tries it.

## A model

`dbt/models/silver/stg_orders.sql`:

```sql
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
```

ClickHouse knows no `merge`: there dbt deletes the changed rows and inserts them again. A project for one database names only its own way.

`new_rows` is a small macro of the example: the range that the plan gives, or without one everything newer than the table has. The tests stand in `silver.yml`:

```yaml
models:
  - name: stg_orders
    columns:
      - name: order_id
        data_tests: [not_null, unique]
```

## How it stays fresh

Put it into the plan, after the loads:

```yaml
  - load: silver and gold
    workflow: dbt
    after: [bronze]
    options:
      target: trino:lake           # Iceberg through Trino; clickhouse:dw works too
      select: "@stg_orders"         # this model, all that is made of it, and what that needs; leave it out for all
      start_date: "{yesterday}"    # the models take only rows of this range
      end_date: "{today}"
      only_new: true               # ends at once if the loads brought nothing new
```

Mark the bronze load as `critical: true`: if it fails, dbt does not start and the old silver and gold stay as they are.

`incremental` models only work on the new rows, so this takes minutes and not hours. `full_refresh: true` builds them from nothing. Two dbt runs in the same database wait for each other. A failed test fails the step, and the page Data shows which one.

To build by hand: **Data → Silver and gold → Build now**.
