<img src="logo.svg" width="72" alt="">

# Crossdock

Crossdock moves data between databases. It is fast, it goes on where it stopped after a crash, and you run it from a dashboard in your browser.

This is the folder of your company: it holds your settings, your own workflows and dbt models, and the way to deploy the app. The app itself comes as two files, `crossdock.tar.gz` and `crossdock-builder.tar.gz`: put them into this folder. Everything else the running app does itself: it starts loads and their pods, connects to your databases, checks every permission, and says on its first page what is missing.

## What it does

- **Connects** Oracle, ClickHouse, Iceberg, Postgres, MySQL, SQL Server, MongoDB, Kafka, Snowflake, BigQuery, files and more.
- **Loads** whole tables, a range of dates, new rows and files as they arrive, only what differs, or every change from the database's log. It can also keep the history of every row, or a copy for each day.
- **Creates the target tables** by itself and follows changes of their columns.
- **Plans** many loads that depend on each other, on a schedule.
- **Protects your databases**: limits, quiet hours, and it slows down by itself when a database is busy.
- **Shows everything live**: speed, progress, the bottleneck, and what went wrong.

**How fast?** 10 million rows from Postgres to ClickHouse took 11.7 seconds on one processor with 201 MB of memory; Spark took 52.3 seconds on the same machine. [Measured side by side](docs/comparison.md), with everything else that is different.

## Get started

**Just try it**, on any computer with Docker:

```bash
make image HOST=localhost   # takes the two files
docker compose up -d        # then http://localhost:9096/ui
```

Sign in with `rustuseradmin` / `rustuseradmin`. The first page asks for what is missing and tries it at once.

**For your company**, on servers or in Kubernetes. Your computer needs only `make`, the machine that builds only Docker, and the servers nothing:

```bash
cp .env.example .env   # say where to deploy: a server, this computer or Kubernetes
make image             # bring the app to the machine that builds
make build             # put your workflows into it
make deploy            # start it there
```

One `.env` is one target; for a second one, copy the folder. [Install](docs/install.md) has the details. None of it needs the internet. `make` alone says what it can do and where `.env` points.

## Ask Claude to do it

Open this folder in Claude Code and say what you want: *load January of SALES.ORDERS from shop into dw again*, *make a plan that copies these tables every night*, *stop the load of customers*, *why did last night fail?* It reads [CLAUDE.md](CLAUDE.md), works through `hub.sh` with the login in your `.env`, tests a load before it starts it, and asks before rows are removed. Without Claude, `hub.sh` does the same for scripts: [Everything from a terminal](docs/api.md).

## What is in here

| | |
| --- | --- |
| `.env` | Your settings: databases, passwords or your vault, where to deploy. You make it from `.env.example`. It holds passwords, so git leaves it out. |
| `workflows/` | Your own workflows, if the ones of the app are not enough: a query, or some lines of Rust. [Your own workflow](docs/own-workflow.md) has one of each to copy. `workflows/examples` has eleven to copy from, small and large, for different databases. They are not built in. |
| `dbt/` | Your [dbt](docs/dbt.md) project for silver and gold tables. It comes with a small one to start from; delete the folder if you don't use dbt. |
| `Makefile`, `deploy/` | Put your workflows into the image and deploy it. |
| `CLAUDE.md`, `hub.sh` | Tell Claude how to use the app, and do everything that the dashboard does from a terminal. |
| `docs/` | The guides: [install](docs/install.md), [databases](docs/databases.md), [loads](docs/loads.md), [load plans](docs/plans.md), [change capture](docs/change-capture.md), [data quality](docs/quality.md), [dbt](docs/dbt.md), [Iceberg upkeep](docs/iceberg-upkeep.md), [run graph](docs/run-graph.md), [daily work](docs/daily-work.md), [everything from a terminal](docs/api.md), [Crossdock, Spark and the others](docs/comparison.md). |
| `tests/`, `.github/` | Test this folder itself: `make` on Windows, macOS and Linux, and real deployments. They do nothing in your copy, and you may delete them. |

It runs on 64-bit Linux (x86) from about 2018 on.
