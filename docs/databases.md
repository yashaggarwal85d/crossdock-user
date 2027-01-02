# Databases and passwords

A connection has a kind and a name, and loads refer to it as `kind:name`, for example `oracle:shop`.

## Add one

**In the dashboard**: Start a run → where the data comes from or lands → add a database. The login is tried first and nothing is saved unless it works.

**In `.env`**, one line each:

```bash
CONNECTION_ORACLE__SHOP='oracle://app@db.example.com:1521/SHOP?schema_name=SALES&password=vault:secret/data/shop#password'
CONNECTION_CLICKHOUSE__DW='clickhouse://etl@ch.example.com:8443/dw?password=file:/run/secrets/dw'
CONNECTION_POSTGRES__CRM='postgres://etl@pg.example.com:5432/crm?ssl_mode=require&password=env:CRM_PW'
CONNECTION_ICEBERG__LAKE='iceberg://KEY:SECRET@s3.example.com/bronze?catalog_uri=https://catalog.example.com&warehouse=s3://lake&s3_endpoint=https://s3.example.com&iceberg_namespace=bronze'
CONNECTION_KAFKA__BUS='kafka://broker1.example.com:9092?security_protocol=PLAINTEXT'
CONNECTION_TRINO__LAKE='trino://etl@trino.example.com:8443/lake?schema_name=silver'
```

**Oracle**, all versions from 11g on:

- A cluster is reached through its common (SCAN) address. A whole entry of `tnsnames.ora` can't be given: use its host, port and service name (or `use_sid=true`).
- Encryption that the server asks for by itself is switched on without a setting.
- For encrypted connections (TCPS) add `tls_enabled=true`. The certificate has to come from an authority that the machine knows, or that `CA_CERT` or `CA_CERT_FILE` names. If it does not name the host, as those made by `orapki`, add `tls_match_name=false`.
- A wallet: `wallet_location=/path/to/folder` with an `ewallet.pem` in it, and `wallet_password=env:NAME` (or another place where it is kept). A `cwallet.sso` alone can't be read; `openssl pkcs12 -in ewallet.p12 -out ewallet.pem` makes the file.

**Any other database with a JDBC driver**, such as Db2 or Teradata: put the driver's `.jar` into the folder `drivers` next to the app (setting `JDBC_DRIVERS`), install Java 17 or later, and give the address without `jdbc:`:

```bash
CONNECTION_JDBC__LEGACY='jdbc://etl@db2://db2.example.com:50000/SALES?password=env:DB2_PW'
```

## Where logins are kept

`CONNECTION_STORE` names one or more stores, looked in from left to right. New connections go to the first.

| Store | What it is |
| --- | --- |
| `local` | `.env` or `connections.toml` on the machine |
| `database` | the state database, encrypted with `SECRETS_KEY` (`crossdock infradb new-key` makes one; keep a copy) |
| `cyberark` | CyberArk, with `CYBERARK_URL`, `CYBERARK_USERNAME` and `CYBERARK_PASSWORD` |

Independent of the store, any user or password may name a place instead of holding the secret: `env:NAME`, `file:/path`, `vault:secret/data/app#password`, `cyberark:<account>`, `aws-sm:<name>#field`, `gcp-sm:projects/p/secrets/s`, `azure-kv:https://v.vault.azure.net/secrets/s`.

## Rights

| To | The login needs |
| --- | --- |
| read tables | `SELECT` on them |
| read Oracle at the exact moment of the start | `FLASHBACK` on the tables of other users, as `GRANT FLASHBACK ON SALES.ORDERS TO etl`. Without it a load works too, but may miss rows that change while it reads; with `SELECT` on `V_$DATABASE` or `EXECUTE` on `DBMS_FLASHBACK` a load starts 4 seconds sooner |
| write to ClickHouse | `SELECT, INSERT, ALTER, CREATE, DROP` on the target database, as `GRANT … ON dw.* TO etl` |
| write to Postgres, MySQL, SQL Server, Oracle | insert, select, create, alter and drop tables in the target schema. In Postgres 15 and later that is `GRANT USAGE, CREATE ON SCHEMA public TO etl` |
| write to Iceberg | create, change and read tables in the catalog, and read, write and delete files in its storage |
| follow changes | see [Change capture](change-capture.md) |

A SQL database as target gets a small table `xd_load_parts`, in which a load notes what it has stored. If several logins write into one database, the owner of that table gives the others `SELECT, INSERT, UPDATE, DELETE` on it.

## Protect a source

**Settings** → the database:

- **Limits, queries at once**: all loads together never ask more than this at the same time, also when they run on different machines.
- **Quiet hours**: loads hold back while people work with it.
- When a database answers much slower than usual, loads ask it less by themselves, and more again when it has recovered. The run graph says so.

The number of nodes of a run is the most it may use. It begins with one and takes more only while that makes it faster and the databases keep up.

After a load, a stop or a crash the app leaves no session or query behind in any database.

## Tested

Oracle, Postgres, ClickHouse and Iceberg are tested thoroughly. Others work the same way but are marked "not tested yet" where they are chosen.
