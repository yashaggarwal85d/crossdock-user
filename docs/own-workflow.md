# Your own workflow

For tables that no load of the app can make by itself. You write what is special about them: a query, or how rows are changed. Reading, writing, creating databases and tables, memory, retries, resuming, limits, checks and the run graph come from the app.

First see whether options do: `filter`, `rename`, `calculate`, `query` and `mask` need no workflow ([Loads](loads.md)), and work inside the target is better done with [dbt](dbt.md).

Own workflows live in the folder `workflows/`, beside `.env` and the Makefile. `make build` builds them into the app, `make deploy` brings it to your machine. The folder `workflows/examples` is left out. Your workflows then stand on Start a run with source, targets, dates, nodes and wipe like any other load, and in plans under their name.

## With SQL

One file, `workflows/returns_by_day.sql`:

```sql
-- target: sales.returns_by_day
-- range_column: day
-- key: day
SELECT CAST(changed_at AS DATE) AS day, COUNT(*) AS returns, SUM(amount) AS refund
FROM shop.orders
WHERE status = 'returned'
GROUP BY CAST(changed_at AS DATE)
```

- `target` is needed. `range_column` is the column that dates are about: with it a range can be loaded and wiped. `key` tells rows apart, so that a large result can be read in parts.
- The query runs in the source, in its own SQL. A comment needs a line of its own.
- The name of the file is the name of the workflow. To keep running, end it with `_any__any__RT.sql`; to replace the table each time, call it `full_refresh_<name>_any__any__BT.sql`.

## With Rust

For what SQL cannot do. One folder, `workflows/orders_with_tax/mod.rs`:

```rust
use crossdock::prelude::*;

pub fn workflows() -> Vec<Own> {
    vec![Own::Rows("orders_with_tax_any__any__BT", &Orders)]
}

#[derive(Debug)]
struct Orders;

impl Transformation for Orders {
    // Which tables it makes, and from what.
    fn tables(&self) -> &str {
        r#"[{"target": "sales.orders_with_tax", "source": "shop.orders", "range_column": "changed_at", "key": ["id"]}]"#
    }

    // The rows come as an Arrow batch, some thousand at a time.
    fn rows(&self, _table: &str, orders: &RecordBatch) -> Result<RecordBatch, String> {
        let id: ArrayRef = Arc::new(values::<Int64Type>(orders, "id")?);
        let changed: ArrayRef = Arc::new(values::<TimestampMicrosecondType>(orders, "changed_at")?);
        let amount = values::<Float64Type>(orders, "amount")?;
        let tax: Float64Array = amount.iter().map(|a| Some(a? * 0.19)).collect();
        RecordBatch::try_from_iter([
            ("id", id), ("amount", Arc::new(amount) as ArrayRef), ("tax", Arc::new(tax)), ("changed_at", changed),
        ])
        .map_err(|e| e.to_string())
    }
}
```

- A workflow is called `<what>_any__any__BT`, or `…__RT` to keep running.
- One batch must not depend on another: they are worked on side by side and may be tried again.
- Return the column of `range_column`, or a range cannot be wiped.
- `values::<Type>(…)` takes a column as the type you need, whatever the source has.
- If every row of the source becomes exactly one row, say so with `fn keeps_every_row(&self, _table: &str) -> bool { true }`. Then **Suggest loads** can compare the numbers of rows; otherwise it only finds what is missing completely.
- Never write connections or passwords into a workflow, nor which databases it reads and fills. That is chosen on Start a run, for this workflow as for any other load.

## Examples to copy

`workflows/examples` has more of them, with invented databases: a shop, an airline and a workshop for aircraft. They are not built in. Copy one beside your own and change it: `cp -r workflows/examples/invoice_lines workflows/`. Each says in its first lines which tables it expects.

| Example | Reads from | Shows |
| --- | --- | --- |
| `returns_by_day.sql` | any SQL database | the smallest: one query, one table |
| `revenue_by_region.sql` | Postgres | a join of six tables, what was sold apart from what came back |
| `margin_by_product.sql` | SQL Server | each sale joined to the price that was valid on its day |
| `stock_and_sales.sql` | MySQL, MariaDB | running totals, joined to three tables |
| `full_refresh_team_costs.sql` | Oracle | a tree of any depth, added up for every head |
| `web_sessions.sql` | ClickHouse | single events grouped into visits |
| `orders_with_tax` | any | rows changed in Rust, two targets out of one source |
| `customer_overview` | Postgres | a join in SQL and the rules in Rust; the table is replaced each time |
| `invoice_lines` | any | one JSON document becomes many rows, and those that cannot be read are kept with the reason |
| `repairs` | Postgres | large: three tables that belong together, day by day or followed as they come, with orders that show up days late |
| `flights` | Oracle | large: one flight out of a dozen tables, with everything that its recorder wrote, by month or followed as they come |

`repairs` and `flights` use the engine for items (`OwnTables`) instead of `Transformation`. It is for things that are spread over many source tables: such a workflow says how one flight is found, read and put together, and the app does the rest: many at a time, again after a failure, only whole ones, and a comparison with the source at the end.

## Where the rows go

You choose the targets when you start the load: one or several, of any kind, for example ClickHouse, Iceberg, MySQL and Kafka at once. The app makes the tables, and compares every target with the source at the end. A few things depend on the database:

- **Kafka** only takes rows. It cannot be wiped, counted or compared, so a month that is loaded again is sent again. If a load is killed, the items it was working on are sent a second time. In `flights` such an item has another `flight_key`, and its row in `flight_info` always comes last: rows without one belong to a try that was broken off.
- **Files and Delta Lake** get at least one file for every item and table. Workflows that make many small items, such as `flights`, fill them with very many small files; Iceberg collects rows first.
- **The source** is what the queries of the workflow are written for. `flights` has queries in the SQL of Oracle, so it offers Oracle only. For another database somebody has to write these queries again; the rest stays as it is.

If you rename a workflow with tables of its own, say what it was called before in `former_name`: plans and commands with that name go on as before.

If something is wrong with a workflow, `make build` says where and stops; what is deployed stays as it is.
