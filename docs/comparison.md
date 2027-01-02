# Crossdock, Spark and the others

**The same 10 million rows, the same machine, the same target. Crossdock needed 4.5 times less time than Apache Spark from Postgres and 3 times less from Oracle, with about a fifth of the processor time and memory.**

Crossdock does one thing: it moves data between databases. Spark is a general engine for computing on a cluster, and most other tools are platforms with hundreds of connectors. Being built for this one job is why Crossdock is fast and small, and also why there are things that the others do better. Both are on this page.

- [Measured side by side](#measured-side-by-side)
- [Why it is faster and smaller](#why-it-is-faster-and-smaller)
- [When something breaks](#when-something-breaks)
- [Against Spark](#against-spark)
- [Against the other tools](#against-the-other-tools)
- [Everything else it does](#everything-else-it-does)
- [When another tool is the better choice](#when-another-tool-is-the-better-choice)
- [How this was measured](#how-this-was-measured)

## Measured side by side

One table with 10 columns (numbers, decimals, timestamps, texts, some of them empty), copied as a whole into ClickHouse. After every run, the number of rows, the keys, sums and empty values in the target were checked: all runs were complete.

### One processor

| 10 million rows | Time | Processor time | Most memory | Rows a second |
| --- | --- | --- | --- | --- |
| **Postgres to ClickHouse** | | | | |
| **Crossdock** | **11.7 s** | **9.5 s** | 201 MB | 855,000 |
| Spark | 52.3 s | 51.0 s | 1,655 MB | 191,000 |
| dlt | 63.0 s | 48.8 s | 399 MB | 159,000 |
| Sling | 81.5 s | 73.1 s | **178 MB** | 123,000 |
| **Oracle to ClickHouse** | | | | |
| **Crossdock** | **18.9 s** | **12.8 s** | 350 MB | 529,000 |
| Spark | 59.8 s | 58.4 s | 1,633 MB | 167,000 |
| Sling | 109.6 s | 94.4 s | **172 MB** | 91,000 |
| dlt | 134.9 s | 116.4 s | 438 MB | 74,000 |

Against Spark that is 4.5 times faster from Postgres and 3.2 times from Oracle, with 5.4 and 4.6 times less processor time, and 8 and 4.7 times less memory. Sling needs a little less memory than Crossdock, and 6 to 7 times as long.

### Two processors

| 10 million rows | Time | Processor time | Most memory |
| --- | --- | --- | --- |
| **Postgres to ClickHouse**: Crossdock | **9.6 s** | **9.7 s** | **423 MB** |
| Spark | 36.4 s | 56.6 s | 1,972 MB |
| **Oracle to ClickHouse**: Crossdock | **17.9 s** | **13.8 s** | **482 MB** |
| Spark | 39.6 s | 66.2 s | 1,825 MB |

**Crossdock with one processor is faster than Spark with two.**

- **Time** is from the start of the program to its end, with everything: starting, planning, loading. Crossdock also creates the table and compares the number of rows at the end, within its time.
- **Processor time** is what you pay for in a cloud and what other programs on the server go without. It hardly depends on how fast the database answers, so it is the fairest number here.
- **From Oracle the lead in time is smaller**, because there both wait for the small Oracle database of this test. With two processors Crossdock is hardly faster than with one for the same reason: the databases are the limit, not Crossdock.

### How little memory it needs

Spark takes as much memory as it is given, so the numbers above are not the least it can live with. Held to 1 GB and one task at a time it also finished the copy from Postgres: in 64.7 s, with 841 MB. Crossdock did it in the same box in 11.7 s with 201 MB.

Larger loads of Crossdock alone, each in a box with 1 processor and 1 GB, with every row compared afterwards. The rows are narrow. No other tool ran these, so they are no comparison:

| Load | Time | Most memory |
| --- | --- | --- |
| 100 million rows, Oracle to ClickHouse | 51 s | 211 MB |
| 100 million rows, Oracle to Iceberg | 77 s | 329 MB |
| 100 million rows, Oracle to both at once | 95 s | 394 MB |
| 100 million rows, Postgres to Iceberg | 74 s | 302 MB |
| 5 million rows changed in one Oracle transaction, followed from the log | 53 s | 536 MB |
| 10 million Postgres changes that had piled up | 111 s | 88 MB |

Ten times the rows do not take ten times the memory: it stays within its limit whatever the size of the table. Wide rows take longer: a table with 500 columns loads about 8,000 rows a second into ClickHouse and Iceberg together in the same box.

## Why it is faster and smaller

| | Crossdock | Spark and other tools on the Java machine | Tools in Python |
| --- | --- | --- | --- |
| Program | one native program, written in Rust | needs a Java machine | needs Python and its libraries |
| Start | less than a second | several seconds before the first row | a few seconds |
| Rows on their way | straight from the driver into columns of memory (Arrow), from there into the format of the target | through JDBC, which hands over row by row and value by value, as Java objects | depends on the library; often a file on disk in between |
| Memory | every read asks a budget first; a smaller machine makes it slower and doesn't kill it | heap, plus memory beside it, sized by you | grows with the size of the chunks, chosen by you |
| How many workers | found while it runs: more only while that makes it faster | chosen by you beforehand | chosen by you beforehand |
| Dividing a table | by itself, by key, time or file, also if values are very unevenly spread | `partitionColumn`, `lowerBound`, `upperBound` and `numPartitions` for each table; without them one connection reads everything | differs |

Two settings show what that means in practice. Spark's own guide points out that [the Oracle driver fetches 10 rows at a time](https://spark.apache.org/docs/latest/sql-data-sources-jdbc.html) unless you set `fetchsize`, and writes 1,000 rows at a time unless you set `batchsize`. For the numbers above both were set to good values. In Crossdock there is nothing to set.

## When something breaks

Both programs were killed in the middle of a load with `SIGKILL`, as it happens when a machine fails, and then started again in exactly the same way.

| Postgres to ClickHouse, rows are added | Crossdock | Spark |
| --- | --- | --- |
| Rows in the target when it was killed | 4,250,336 | 4,000,000 |
| Rows after the second start (right: 10,000,000) | **10,000,000** | **14,000,000**: 4 million are there twice |
| Processor time of the second start | 5.6 s, only what was missing | 49.8 s, everything again |
| Time of the second start | 67 s, of which 60 s are waiting | 52 s |

The 60 seconds are on purpose: after a crash Crossdock first makes sure that the old run is really gone, so that two never write the same rows. In a table for which ClickHouse's own recognition of repeated inserts was switched on, Spark left 1 million rows twice instead of 4.

Spark is not broken here: a job that appends to a database writes each batch for good, and [a repeated task or job writes its rows again](https://kb.databricks.com/sql/jdbc-write-fails-primarykeyviolation). The usual answer is a staging table and a merge, which you write, test and look after yourself for every table. Crossdock keeps its plan and every finished part in its state database, and writes the parts so that repeating one changes nothing.

The same holds for cut connections, restarted databases, full disks and columns that change in the middle of a load. Most of its more than 200 test scenarios break something on purpose and then compare every row.

## Against Spark

| | Crossdock | Spark |
| --- | --- | --- |
| Made for | moving data between databases | computing on large data, in a cluster |
| Smallest sensible machine | 1 processor, 1 GB | its guide says [8 GB and up, 8 to 16 cores](https://spark.apache.org/docs/latest/hardware-provisioning.html) for each machine |
| To copy a table | choose source, target and tables in a form | write a program, find the right drivers, choose partitions and batch sizes |
| A new table in the target | created with fitting types, key and order | created with what the connector derives; often made by hand before |
| Columns added or widened | followed | your program |
| After a crash | goes on where it was; every row once | starts the job again; rows may be there twice unless you prevent it |
| Inserts, updates and deletes from the log | built in, for Oracle, Postgres, MySQL, MariaDB, SQL Server and MongoDB | not for databases by itself; usually Debezium and Kafka in front of it |
| Reload one month | wipes just that range and loads it | your program |
| Load on the source database | limits, quiet hours, slows down by itself when the source is under strain | as many connections as partitions that run at once |
| Checks | compares source and target after each load | your program |
| Schedule and dependencies | load plans, built in | Airflow or something like it |
| What you see | speed, progress, bottleneck in the words of a load | jobs, stages and tasks of a cluster |
| Transformations | columns, filters, masks, queries, dbt, your own Rust | **anything, across many machines: this is where Spark is at home** |

## Against the other tools

Sling and dlt ran in the tests above. **The others did not run here, so this page claims no speed for them**, only what their own documentation says.

| Tool | What it is | What is different with Crossdock |
| --- | --- | --- |
| **Sling** | a small, good command line tool in Go | In the tests above it took 6 to 7 times as long and 7 to 8 times the processor time, with a little less memory. Loads that go on after a crash, change capture from the log, plans and the dashboard are in the one program |
| **dlt** | a Python library for your own pipelines | In the tests above it took 5 to 7 times as long and 5 to 9 times the processor time. Nothing to program; the change log of Oracle and others is built in |
| **Airbyte** | a platform with hundreds of connectors | Airbyte suggests [4 processors and 8 GB](https://docs.airbyte.com/platform/using-airbyte/getting-started/oss-quickstart) for its smallest installation; Crossdock runs with 1 and 1 GB. In Airbyte, [Oracle's change log](https://docs.airbyte.com/integrations/enterprise-connectors/source-oracle-enterprise) needs the enterprise connector |
| **Fivetran** | a cloud service | billed by [rows that change in a month](https://fivetran.com/docs/usage-based-pricing); run in your own network it asks for [2 processors and 4 GB for each connection](https://www.fivetran.com/docs/core-concepts/architecture/hybrid-deployment). Crossdock has no charge for rows, and no data leaves your network |
| **Debezium and Kafka Connect** | change capture into Kafka | does the first half: you still run Kafka and something that writes to the target. After a crash [events can arrive twice](https://debezium.io/documentation/faq/), and the [Oracle connector always uses a single task](https://debezium.io/documentation/reference/stable/connectors/oracle.html). Crossdock goes from the log to the target without Kafka, each change once, and can write to Kafka too |
| **Apache NiFi** | flows of data, drawn in the browser | NiFi is strong at routing files and messages. Tables, keys, ranges and resuming a large copy are for you to build from its parts |
| **Apache SeaTunnel, DataX** | batch and change tools, on the Java machine | each job is described in a file, with the splitting chosen by you; [SeaTunnel](https://seatunnel.apache.org/docs/getting-started/locally/deployment) needs Java. Crossdock finds the splitting, the workers and the types |
| **Azure Data Factory, AWS DMS, Informatica** | services of a cloud, or large licensed suites | tied to a cloud or a licence. Crossdock is one image that also runs without any internet access |
| **Airflow** | starts and orders jobs | moves no large data itself: its own transfer is [meant for small data that fits in memory](https://airflow.apache.org/docs/apache-airflow-providers-common-sql/stable/_api/airflow/providers/common/sql/operators/generic_transfer/index.html). Load plans cover the ordering of loads; Airflow can also start Crossdock [from a script](api.md) |
| **Your own scripts** | quick to write | the first version is easy. Resuming, limits, changed columns, wiping a month, checks and somebody who sees that it failed are the other nine tenths |

## Everything else it does

**Loads**

- Whole tables, swapped in when complete, so that nobody reads half a table.
- A range of days or months, with just that range wiped first; or only what is missing.
- New rows all the time, or every change from the log, deletes as well.
- Only the differences between two databases; the history of every row; a copy for each day.
- Many sites into one table. Several targets at once, and the source is read only once.
- Parquet, CSV and JSON files as they arrive, on disk or S3.

**Connections**: Oracle, ClickHouse, Iceberg, Postgres, MySQL, MariaDB, SQL Server, SQLite, MongoDB, Kafka, Snowflake, BigQuery, Redshift, Delta Lake, Elasticsearch, OpenSearch, files, and anything with a JDBC driver. No Oracle client has to be installed. See [databases](databases.md).

**Safe for your databases**: limits and quiet hours for each one, and it slows down by itself. In one test it went from 32 workers to 1 when the source was under strain. No sessions stay behind after a stop.

**Before a load**: [a test](loads.md#test-first) says which rights are missing, how many rows there are, how long it will take and what will be removed.

**While it runs**: speed, progress, and [where the time goes](run-graph.md), so that the bottleneck is plain to see. Pause, go on, stop.

**Load plans**: hundreds of loads that wait for each other, on a [schedule](plans.md), as a form, a graph or YAML, with every earlier version kept. A plan with 3,000 loads ran to its end on a dashboard with 2 GB.

**After it**: [quality, freshness and origin](quality.md) of every table and column; source and target compared month by month; and suggested loads that repair what is missing or there twice.

**Yours**: one image and one settings file, on a laptop, on servers or in Kubernetes. It needs no internet, no account, and sends nothing home. Passwords come from CyberArk, Vault, a cloud's secret store, a file or the environment, and are never logged.

**For people and for Claude**: everything in the dashboard can also be done [from a terminal](api.md), or by asking Claude in this folder.

## When another tool is the better choice

- **Joining and computing on terabytes across many machines**: Spark. Crossdock brings the data there, or leaves the computing to the target database with [dbt](dbt.md).
- **Sources that are web applications** (Salesforce, Stripe, Google Ads): Airbyte, Fivetran or dlt. Crossdock connects databases, files and Kafka.
- **Many readers of one stream of events**: Kafka, with Crossdock or Debezium in front of it.
- **One small table, once**: whatever you have at hand.
- **From Postgres into ClickHouse without anything in between**: ClickHouse can read Postgres itself, and did this table in about 10 s, using the three processors of the databases. For a single table that needs no checks, plans or resuming, that is hard to beat.

## How this was measured

On 2 January 2027, on one cloud machine with 4 processors and 15 GB.

- **Databases**, on the same machine: Postgres 17, Oracle Database Free 23, ClickHouse 26.12. They used processors 1 to 3; the program under test ran in a container on processor 4, or on 3 and 4 in the runs with two. So with two processors the program and the databases shared one of them, for every tool alike.
- **The table**: 10 million rows, 1.3 GB in Postgres. 10 columns: a key, a number, two short texts, a whole number, two decimals, two timestamps, and a text of 43 characters.
- **Crossdock**: a `full_refresh` with no options besides source, target and table. It may use 1 GB with one processor and 2 GB with two.
- **Spark 4.2.1** in local mode, with 2 GB and 4 GB, because it was to have more than enough. Read over JDBC in 8 partitions on the key, `fetchsize` 10,000; written with ClickHouse's own Spark connector 0.11.0, batches of 100,000 rows, its extra sorting switched off. Four tasks at once, which was the fastest of 1, 2 and 4 on one processor. With one task it took 67 s and 840 MB from Postgres. Writing over JDBC was slower than with the connector: 70 s.
- **Sling 1.6.10** in mode `truncate`, and **dlt 1.34.0** with its PyArrow reader and Parquet files, both as they come, with 2 GB.
- The tables show the middle one of three runs for Crossdock and Spark, and the average of two for Sling and dlt. The runs of one kind were mostly within 10 % of each other in time; memory varies more. Processor time and memory were read from the container's own counters; memory is without the file cache.
- The larger loads of Crossdock alone are from 23 and 24 December 2026, on a machine of the same kind.

It is one table on one machine. Spark is made to spread over many machines, and a cluster of ten will copy a huge table faster than one small box does, for the price of ten machines. Your network, your databases and your rows will give other numbers, so try it with your own table: **Test this load** gives an estimate in seconds, and a load shows its rows per second, processor time and memory while it runs.
