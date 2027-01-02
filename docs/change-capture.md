# Change capture

Follows every insert, update and delete by reading the log of the database. It copies the rows that are there first and goes on with the changes from exactly that moment, so none is missed or doubled.

```yaml
workflow: cdc
options:
  source: oracle:shop                     # or postgres:…, mysql:…, mssql:…, mongodb:…
  target: clickhouse:dw,iceberg:lake      # or kafka:…
  tables: [SALES.CUSTOMERS, SALES.ORDERS]
  snapshot_mode: initial                  # `never` follows changes only, `resnapshot` copies again
  poll_interval_secs: 5
```

## What arrives

| Target | How |
| --- | --- |
| ClickHouse | the newest state of each row; query the view `<table>_current`, which leaves out old versions and deleted rows |
| Iceberg | the history: one row for each change, with its kind and time |
| Kafka | one message for each change; topic `<prefix>.<schema>.<table>`; after a delete an empty message too (`kafka_tombstones`) |

A table of that name that is already in ClickHouse and was not made by change capture (another engine or sorting key) is kept as `<table>_bak_<time>`, and a new one takes its place. The test before a load says so.

Added, widened and dropped columns are followed. If the log can no longer be read, because it was deleted or the load stood still for too long, the tables are copied again by themselves and the run says why.

If a table is dropped and made again, swapped with another one, or gets a partition exchanged, the app copies just that table again by itself. If a table is dropped for good, the run reports it and goes on with the others. If a partition is dropped or emptied in Oracle, its rows stay in the targets and the log warns about it; start the load again with a fresh copy (`resnapshot`) to remove them. When a column with a default value is added, rows that were loaded earlier are NULL in it, and the log warns about it.

A very large transaction waits on disk, not in memory (`SPILL_DIR`).

## Oracle

A database administrator runs once:

```sql
-- archive log on, then in the database (and in the container it is in):
ALTER DATABASE ADD SUPPLEMENTAL LOG DATA;
ALTER TABLE SALES.ORDERS ADD SUPPLEMENTAL LOG DATA (ALL) COLUMNS;
ALTER SYSTEM SET UNDO_RETENTION = 10800;

GRANT CREATE SESSION, LOGMINING, SELECT ANY TRANSACTION, SELECT_CATALOG_ROLE TO etl;
GRANT EXECUTE ON SYS.DBMS_LOGMNR TO etl;        -- as SYS
GRANT SELECT, FLASHBACK ON SALES.ORDERS TO etl;
```

Keep archived logs for at least a day (`CDC_MIN_REDO_HOURS` says how much must be there at the start). Names of tables and columns must not be longer than 30 characters; Oracle does not report the others.

The log does not hold long texts and pictures (`CLOB`, `NCLOB`, `BLOB`, `BFILE`): these columns are left out, and the check before the start names them. Tables with columns of the types `LONG`, `XMLTYPE`, `JSON`, `BOOLEAN`, `VECTOR` or of your own types are refused, because Oracle does not report their changes. Load them with `sync` or `full_refresh` instead.

## Postgres

`wal_level = logical` in the server's settings, and once for each load:

```sql
CREATE ROLE etl LOGIN REPLICATION PASSWORD '…';
GRANT USAGE ON SCHEMA sales TO etl;
GRANT SELECT ON sales.orders TO etl;
ALTER TABLE sales.orders REPLICA IDENTITY FULL;   -- so that the log tells the whole row
```

The log only tells the changes of tables that are published. A login that owns the tables and has `CREATE` on the database does that itself. For any other, start the load once: it stops and shows the command `CREATE PUBLICATION … FOR TABLE …` for the owner of the tables to run.

The app makes the replication slot. A slot keeps the log until it is read, so remove a load you no longer need instead of leaving it stopped, and set `max_slot_wal_keep_size` as a safety net. A paused load that holds the log back is shown under **Needs attention**.

## MySQL and MariaDB

The binary log has to tell whole rows. These are the defaults of MySQL 8; MariaDB needs `log_bin` and `binlog_format = ROW`:

```ini
log_bin = ON
binlog_format = ROW
binlog_row_image = FULL
binlog_row_value_options = ''
log_bin_compress = OFF          # MariaDB only
```

```sql
GRANT SELECT ON shop.* TO etl;
GRANT REPLICATION SLAVE, REPLICATION CLIENT ON *.* TO etl;   -- MariaDB: BINLOG MONITOR instead of REPLICATION CLIENT
```

Keep the log for at least a day (`binlog_expire_logs_seconds`).

## SQL Server

2016 or newer, with SQL Server Agent running. An owner of the database runs once:

```sql
EXEC sys.sp_cdc_enable_db;
EXEC sys.sp_cdc_enable_table @source_schema = 'dbo', @source_name = 'orders', @role_name = NULL;
GRANT SELECT ON SCHEMA::cdc TO etl;
GRANT SELECT ON dbo.orders TO etl;
```

SQL Server records the columns that a table had when this was run. After a new column run `sp_cdc_enable_table` again with another `@capture_instance`; the load changes over to it by itself. Calculated columns are left out, because the server does not record them.

## MongoDB

The server has to be a replica set, which can have a single member. The login needs the role `read` on the database, which covers change streams too. The key is `_id`. New fields become columns; a field with values of different kinds becomes text.

## What some types become

Values arrive as they do in a [load](loads.md#what-some-types-become), with these differences:

- `RAW` of Oracle and `bytea` of Postgres arrive as bytes, not as hexadecimal text.
- Oracle `NUMBER` without digits keeps 10 digits after the point. The log says so.

Every missing right or setting is named before the load starts, with the command that fixes it.
