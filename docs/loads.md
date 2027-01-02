# Loads

**Start a run** asks a few questions and fills in the rest. Everything below can also be written into a [load plan](plans.md) or sent by a script. **Test this load** says beforehand whether it will work: see [Test first](#test-first).

| Workflow | What it does |
| --- | --- |
| `full_refresh` | Replaces whole tables. People see the old rows until the new ones are complete. |
| `append` | Adds rows: only what is missing, or a range that is wiped first, or all. See [Which rows](#which-rows-an-append-takes). |
| `sync` | Compares source and target and writes only what is different: new and changed rows are written, rows that are gone are removed. |
| `history` | Keeps every version of a row, with the time from which and to which it was valid. |
| `snapshot` | Keeps the whole table as it is on each day. |
| `append` or `full_refresh`, always running | Looks for new rows again and again, or copies a small table every few minutes. |
| `cdc` | Follows every insert, update and delete. See [Change capture](change-capture.md). |
| your own | What you have put into `workflows/`. See [Your own workflow](own-workflow.md). |
| `dbt`, `upkeep` | See [dbt](dbt.md) and [Iceberg upkeep](iceberg-upkeep.md). |

## Test first

**Test this load** tries everything the load needs, in some seconds and without touching your tables:

- both databases answer, and the login may do what the load does there: read the source, create, write, replace and wipe in the target. For this it writes a few rows into a small table of its own named `xd_test_…` and removes it again;
- there is room: memory and CPU where the load will run, sessions of the source, files and disk;
- columns fit, names are allowed, the change log is switched on for a change capture.

Each point has a ✓, a warning or the reason why the load would fail. Below it are the expected **time**, the **rows and bytes a second**, sample rows and what will be created. The time comes from the last runs of the same load if there are any, otherwise from a sample that was really read and written, so take it as a rough number.

A load that goes into a plan is tested first. You can still add one that would fail, for example because its table is created tomorrow. What changes after the test cannot be known: the load then fails and says what happened.

## The parts of a load

```yaml
workflow: append
options:
  source: oracle:shop
  target: clickhouse:dw,iceberg:lake         # several at once: the source is read only once
  tables: ["orders:SALES.ORDERS:CREATED_AT"] # name in the target : table : time column
  start_date: "2026-01-01"
  end_date: "2026-02-01"                     # up to, without this day
  wipe: true                                 # removes just this range from the targets first
```

- The short form is `target:SCHEMA.TABLE:TIMECOLUMN`; the first and last part can be left out. `HR.*` means every table of a schema.
- A target name with a dot, `sales.orders`, means a database, schema or namespace. It is created if it is missing, like tables and columns.
- A load that broke off goes on where it stopped when you start it again with the same options. No row is lost or doubled.

## Which rows an append takes

The form asks for one of three:

| In the form | In a plan or script | What it does |
| --- | --- | --- |
| **Only what is missing** | `only_missing: true` | Counts the rows of the source and of every target by day, or by ranges of a number, and adds what a target has nothing of. Deletes nothing. |
| **Wipe a range and load it again** | `wipe: true` with `start_date` and `end_date` | Deletes just this range from the targets and loads it as a whole. The rest of the table stays as it is. |
| **Add rows without looking** | neither of them | Adds all rows, or those of the range. Rows that are there already are there twice afterwards. |

**When a month has rows missing or double**, take the second one and give it the month. The form says which tables and which range lose their rows, and **Test this load** says how many that are.

```yaml
workflow: append
options:
  source: oracle:shop
  target: clickhouse:dw,iceberg:lake
  tables: ["readings:PLANT.READINGS:READING_NO"]  # a number works like a time
  start_date: "1200000"
  end_date: "1300000"                             # up to, without this number
  wipe: true
```

What to know about `only_missing`:

- Name the time or number column of each table. Without one, a table is only filled in targets where it is still empty.
- With several targets each gets what it lacks, and the source is read once.
- If a target has *some* rows of a day, but not as many as the source, nobody can tell which ones are missing or double. The load leaves that day alone, loads the rest, and then fails with the days that you should wipe and load again. The exception is a target that simply stops in the middle of its last day: the load goes on after its newest row.
- It compares numbers of rows, not values. **Suggest loads** in a [plan](plans.md) can compare values too.
- It needs a target that has the rows of this source alone. If several sites fill one table, load them [together](#many-sites-into-one-table).

## Details for one table

Write the table as a list of details instead of the short form. In the dashboard they are behind the small arrow of a table.

```yaml
tables:
  - source: SALES.ORDERS
    target: orders
    range_column: CREATED_AT
    columns: [ID, CUSTOMER_ID, AMOUNT, EMAIL, STATUS, CREATED_AT]
    filter: STATUS <> 'DRAFT'              # in the SQL of the source
    rename: { ID: order_id }
    calculate: { gross: AMOUNT * 1.19 }    # new column: expression in the SQL of the source
    mask: { EMAIL: hash }                  # hidden before it leaves the app
    upsert: true                           # a row takes the place of the old one with the same key
    key: [order_id]
```

| You want | Use |
| --- | --- |
| the result of a query | `target: name` and `query: select …`, with a `key` so that a large result is read in parts |
| the time from another table | `range_table: { name: SALES.ORDERS, key: ID }`; `key` is a column that both tables have under this name. The target doesn't know the time then, so such a load can't be started with `wipe` |
| a range of its own for one table | `from:` and `to:` |
| hide values | `mask:` with `hash` (same value, same code: joins still work), `last4` or `empty` |
| refuse bad rows | `checks:`, see [Quality](quality.md) |

## Targets that follow the source without a change log

`sync`, `history` and `snapshot` need nothing in the source but the right to read. Start them from a [plan](plans.md), for example every night.

```yaml
workflow: sync
options:
  source: oracle:shop
  target: clickhouse:dw,iceberg:lake
  tables: [SALES.CUSTOMERS, SALES.PRODUCTS]
```

- **`sync` and `history` need a key.** The primary key is used by itself; name another one with `key`.
- The target is read once, and of each row only a short code is kept in memory: about 36 bytes for a row. If that does not fit, the source is read several times, a part of the rows each time. Take [change capture](change-capture.md) or `append` with `upsert` for tables with billions of rows.
- With a time column and `start_date` and `end_date`, only the rows of that time are compared, and only those are ever removed. This is the quick way to put a month right.
- A source without a single row stops the load, because that is nearly always a mistake. Use `full_refresh` if the target really is to be empty.
- They run in one process, and start over after a break: what is already right is not written again.

**`history`** adds two columns, `valid_from` and `valid_to`. The present version of a row has no `valid_to`. The times are those of the runs, in UTC: a row that changes twice between two runs has one new version. What was valid on a day:

```sql
SELECT * FROM customers WHERE valid_from <= '2026-03-01' AND (valid_to IS NULL OR valid_to > '2026-03-01')
```

**`snapshot`** adds the column `snapshot_date`. A second run on the same day takes the place of the first one; earlier days are never touched. The day is that of the setting `TIMEZONE`.

In ClickHouse, tables that `sync` and `history` fill are of the type `ReplacingMergeTree`: ask them with `FINAL`, as in `SELECT … FROM customers FINAL`.

## Several sources and destinations

Any number of each goes, of any kind. In **Start a run** a click on a database answers the question and goes on; the **+** in its corner takes it and lets you pick more. **+ add** beside an answer adds one later.

```yaml
workflow: append
options:
  source: oracle:shop
  target: clickhouse:dw,iceberg:lake,mysql:reports,kafka:events
  tables: ["orders:SALES.ORDERS:CREATED_AT"]
```

- **Destinations**: each row is read once and written into all of them. Several of one kind go too, such as `clickhouse:main,clickhouse:backup`; in the form, write their names with a comma between them under **has another name**.
- **If a destination is down or slow**, the load waits for it and tries again. The others keep what they have. If it stays away the run fails; started again, it writes only what is missing in each. The slowest one sets the speed, so give a destination a load of its own if the others must never wait for it.
- **Sources**: each kind of source becomes a run of its own with its own tables. Several runs that write into one table cannot tell what is missing there, and must not wipe it: each would remove the rows of the others. If the tables have the same names in all of them, they can also fill one table: see below.
- **Kafka** as a destination: a table becomes a topic, named after the target table with the topic prefix of the connection before it, and a row becomes a message, a JSON object with the names of the columns. Times are in UTC. Numbers with more than 15 digits are text, because most readers of JSON would round them. A topic only takes new messages, so this works with `append`, once or always running, and with `cdc`, but not with a load that replaces, compares or wipes. With a topic among the destinations an append therefore always adds all rows, or those of the range. If a run breaks off, a few messages may come twice; both have the same key.
- **`cdc`** writes into ClickHouse, Iceberg and Kafka only, because it has to keep every version of a row.

## Many sites into one table

Name several connections as the source, also of different kinds, or choose **All into the same tables** in the dashboard:

```yaml
workflow: append
options:
  source: oracle:north,oracle:south,oracle:west
  target: iceberg:lake
  tables: ["machines:PLANT.MACHINES:CHANGED_AT"]
```

The target gets one more column, `site`, with the name of the connection; where two of different kinds have the same name, the kind stands before it, as in `oracle:north`. It becomes a part of the key, so the same number at two sites stays two rows. The table has to exist at every site; a column that only some sites have is empty for the others. This works for all workflows but `cdc`. If each site should have tables of its own, use `sites` in a [plan](plans.md).

## Very large tables

- From Oracle and Postgres a table needs no key, index or partition: it is cut by where its rows are stored, and each block is read once. This is also true for a range of dates, and for columns in which one value has millions of rows.
- If only a range is wanted again and again, partition the source by that column or give it an index. Otherwise the whole table has to be passed by for every range, once to read it and once to count it.
- Other databases are cut by the first column of the key. Tables without one, and views, are slow above some hundred million rows, because each part has to look at all rows.
- A load that broke off goes on where it was. A full refresh that had worked for less than 12 hours starts again if it is continued more than a day after its start.
- Give a load of many terabytes several nodes. The app takes only as many as make it faster.

## When a source changes

New columns are added to the target. A number or text that grew is widened. A column that is gone stays in the target and is empty for new rows. Where a type cannot be followed safely the load stops before it writes and says which column. `change_targets: false` never changes a target and stops instead.

## What some types become

Every value arrives as it is in the source, with all of its digits, for every type that a database has. The exceptions:

- No target keeps more than microseconds. Times that are finer (`TIMESTAMP(9)`, `datetime2(7)`, `DateTime64(9)`) are cut there, and the log names the column. If you need the rest, load the column as text with `calculate`.
- Oracle `NUMBER` without digits can hold anything. The load looks at its values first: whole numbers and long decimals become a decimal number with all digits, everything else a floating point number, which keeps about 15 digits. If a longer one turns up later, the log names the column; `calculate: { ID: "CAST(ID AS NUMBER(38))" }` or a column with digits keeps it.
- Oracle hands out an empty `CLOB`, `NCLOB` or `BLOB` as NULL, as it does with every empty text.
- Binary values arrive as text in hexadecimal.
- Postgres `numeric` without digits can hold anything too, and stays a text, so that no digit is lost. Calculated numbers have that type as well: write `calculate: { DOUBLE: "(amount * 2)::numeric(12,2)" }` to get a number.
- ClickHouse shows dates before the year 0 as `0000-01-01`, and older versions show those before 1900 and after 2299 as the nearest one they know. Iceberg, Postgres and Oracle show them as they are.
- A time before 1970 or after 2106 does not fit a ClickHouse column of the type `DateTime` or `Date`. The load stops and names the column; `DateTime64` and `Date32` take it.
- A time without a zone, also one that the source keeps as text, is a time of the zone in the setting `TIMEZONE`.
- One row may take up to about 25 % of the memory of the process. A larger one stops the load with a message that says how much it needs.

## Always running

```yaml
workflow: append
runs: always
options:
  source: oracle:shop
  target: clickhouse:dw
  tables: ["SALES.ORDERS:CREATED_AT"]
  start_date: "2026-01-01"      # or latest: after the newest rows that the target has
  poll_interval_secs: 60
  safety_lag_secs: 300          # leaves the last five minutes for later, for rows that are saved late
```

`start_date` counts for the first start; later the load goes on where it was. Only a `start_date` after that place moves it there, for example because another load has filled what is between. `latest` is for a target that another load has filled. Without `start_date` only rows that are new from now on are loaded.

### New files as they arrive

A folder of files needs no time column: leave it out, and every file is loaded once, as soon as it is there.

```yaml
workflow: append
runs: always
options:
  source: files:landing         # a folder, or s3://bucket/folder
  target: clickhouse:dw,iceberg:lake
  tables: [orders]              # the folder orders/ with everything below it
  poll_interval_secs: 30
  safety_lag_secs: 60           # on a disk, a file is left alone until nobody has written to it for this long
```

- The app remembers the names of the files, so one that comes late or has an old date is not missed.
- A file that is changed after it was loaded is not loaded again, and the log says so. With `upsert: true` and a `key` its rows replace the old ones.
- Names that begin with `_` or `.` are ignored: write a large file under such a name and rename it when it is complete.
- The first start loads the files that are there. With `start_date` it is those changed since that day (UTC), with `latest` only those that come from now on.
- Files that are loaded can be moved away or deleted.

"Now" is what the clocks of the source and of this machine both have reached. If they differ by more than a minute, the log says so: put the wrong clock right, because new rows arrive later until then.

## From a terminal

```bash
crossdock --workflow append_any__any__BT --nodes 4 \
  --param source=oracle:shop --param target=clickhouse:dw \
  --param tables=orders:SALES.ORDERS:CREATED_AT \
  --param start_date=2026-01-01 --param end_date=2026-02-01 --param wipe=true
```

Workflow names say what, source, targets and kind: `append_any__any__BT` (once) or `…__RT` (always running). Names and options of the older version still work.

## Memory and speed

A load finds out how much memory and CPU it has, also in a container and while it runs, and stays below it. With little it is slower, with more it gets faster; nothing needs to be set. `MEMORY_LIMIT_MB` gives it less than the machine has.
