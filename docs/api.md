# Everything from a terminal

Whatever the dashboard shows or does is an address under `/hub`. Scripts use it, and so does Claude: [CLAUDE.md](../CLAUDE.md) tells it how, so in this folder you can just ask for what you want, for example *load January of SALES.ORDERS from shop into dw again* or *why did the plan Every night fail?*

```bash
bash hub.sh runs                                   # look
bash hub.sh POST launch load.json                  # send a file with JSON
echo '{"running": true}' | bash hub.sh POST plan/Every%20night/stop -     # or from a pipe
bash hub.sh POST plans --plan night.yaml by=Ann    # a load plan as YAML; NAME=VALUE goes along with it
```

`hub.sh` needs `bash` and `curl`; on Windows they come with Git. It prints the answer as JSON and ends with 1 if the app refuses, with 2 if it cannot ask.

| It takes | From |
| --- | --- |
| the address | `HUB_URL`, otherwise `HOST` and `HUB_PORT` of `.env`. For Kubernetes set `HUB_URL`, such as `http://node1.example.com:30090` |
| the login | `HUB_API_TOKEN`, otherwise `HUB_USERNAME` and `HUB_PASSWORD`, each from the environment or `.env` |

If `.env` only names the place of the password (`vault:…`, or a file on the server), set `HUB_PASSWORD` or `HUB_API_TOKEN` in the environment of your terminal. With the login of the viewer it can look at everything below that is marked **v**, and change nothing.

Without `hub.sh`: `curl -u user:password http://etl.example.com:9096/hub/runs`, or the header `x-hub-token`.

What to know about all of them:

- A refusal has a status from 400 on and says why in `error`.
- In an address a space is `%20` and a `:` is `%3A`.
- A connection is `kind:name`, such as `oracle:shop`. `node_id`, `run_uuid`, `launch_id` and `id` come from the lists.

## The installation

| Address | |
| --- | --- |
| `GET health` | whether it is there; needs no login |
| `GET session` **v** | the login, its `role` (`admin`, `viewer`), and `setup`: the first page in the browser still has to be answered |
| `GET environment` **v** | where loads run and what is allowed there, whether dbt is set up, the last cleanup |
| `GET hosts` **v** | the machines that loads can run on (`host_id`) |
| `GET workflows` **v** | `workflows[]`: every kind of load (`folder` is its name) with its options in `params[]`, and whether it can wipe; `connections`: the names of the databases by kind |

## Loads

The body of a load is the same everywhere:

| Field | |
| --- | --- |
| `workflow` | its `folder` from `workflows` |
| `run_name` | up to 30 characters |
| `host_id` | from `hosts` |
| `nodes` | the most processes it may use; 1 if left out |
| `params` | the options, all as text. What a [load plan](plans.md) writes as `options` is the same, but a list of detailed tables is JSON inside the text |
| `connection_keys` | the sites; for a single load the name of its source |

| Address | Body | |
| --- | --- | --- |
| `POST load/tables` | `{"source": "oracle:shop", "like": "order"}` | tables whose name has this in it |
| `POST load/columns` | `{"source": "oracle:shop", "table": "SALES.ORDERS"}` | columns with their type and key, rows, size |
| `POST load/preview` | a load | what it would do: rows, new tables and columns, `removed_rows`, the first rows |
| `POST ready` | a load with `connection_keys` | tries everything it needs (`needs`), estimates the time, and has the preview too. Can take some minutes |
| `POST load/newest` | `workflow` and `params` | where a load with `start_date: latest` would begin |
| `GET db-settings?workflow=…&sources=oracle&targets=clickhouse&wipe=true` | | what the load sets in the databases and why. `"db_settings": "clickhouse.async_insert=off"` in `params` switches one off |
| `POST launch` | a load | starts it; answers with `launch_id` |
| `POST launch/bulk` | a load with `connection_keys` | starts it for each site. `"source": "oracle"` becomes `oracle:<site>` |
| `GET launch` **v**, `GET launch/ID` **v** | | what was started, newest first; `error_text` if it could not be started. `success` means started, not finished |

Options that every load of any table knows besides those in `workflows`: `wipe` (only `append …__BT`), `chunk_rows` (rows read at once), `timezone`, and `restart` (`true`: a load that broke off begins again instead of going on).

Detailed tables in a launch:

```json
"tables": "[{\"source\": \"SALES.ORDERS\", \"target\": \"orders\", \"range_column\": \"CREATED_AT\", \"filter\": \"STATUS <> 'DRAFT'\"}]"
```

## Runs

| Address | |
| --- | --- |
| `GET runs` **v** | what runs now, with progress, speed, memory, options and, if it belongs to one, its plan; and totals |
| `GET history/completed?range_secs=86400` **v** | what has ended in this time, at most 200: `status`, `error`, `validation`. A run appears up to a minute after its end |
| `GET logs/workflow?workflow=…&node=NODE_ID` **v** | the newest 500 lines of a live run, newest first |
| `GET logs/download?node=NODE_ID` **v**, or `?run=RUN_UUID` | the whole log as text, of a live run or of one that has ended |
| `GET alerts` **v** | what needs attention |
| `GET flow?nodes=NODE_ID` **v**, or `?run=RUN_UUID` | the time of every step; `queries` has the slowest queries, `condition` memory, processors and decisions |
| `GET dead-letters?workflow=…&site=…` **v** | items that failed again and again |
| `POST control/pause` | `{"nodes": ["NODE_ID"], "paused": true}`; `false` lets it go on |
| `POST control/kill` | `{"target": "node", "id": "NODE_ID"}`. `"mode": "force"` does not wait for what is in hand; `"target": "workflow"` with its name stops **all** runs of this workflow |
| `GET checkpoints` | where unfinished loads would go on |
| `POST checkpoints/delete` | `{"workflow": "…", "site": "…"}`: the load forgets how far it was. Rows that it has loaded stay, so add a wipe when you start it again |
| `POST alerts/clear`, `history/delete-all`, `launch/delete-all`, `logs/purge-all` | empty these lists, or delete the logs of finished runs. Loaded data stays, but why something failed is gone |

## Load plans

`NAME` is the name of the plan, with `%20` for a space.

| Address | Body | |
| --- | --- | --- |
| `GET plans` **v** | | all plans, also deleted ones, with schedule, next start and last run |
| `GET plan/NAME` **v** | | its YAML in `text`, its `version`, and the `states` of its loads |
| `GET plan/NAME/states` **v** | | only how the newest run is doing |
| `GET plans/runs?name=NAME` **v** | | earlier runs |
| `POST plans/check` | `{"text": "…"}` | mistakes with their line, connections that are missing, the next start. Saves nothing |
| `POST plans/ready` | `{"text": "…", "load": "orders", "site": "north"}` | tests one load of a plan that need not be saved |
| `POST plans` | `{"text": "…", "by": "Ann", "note": "…"}` | a new plan |
| `PUT plan/NAME` | the same, with `"version": 4` | a new version. Refused if someone else has saved one since version 4 |
| `POST plans/import` | `{"text": "…", "by": "Ann"}` | several plans in one file, with `---` between them; all or none |
| `GET plans/export?name=NAME` | | as a YAML file; all plans without `name` |
| `POST plan/NAME/start` | `{"by": "Ann", "which": "all"}` | `"unfinished"`: what failed or did not start. `{"only": ["orders", "lists", "orders/north"]}`: loads, folders, one site |
| `POST plan/NAME/stop` | `{"by": "Ann", "running": true}` | `false`: loads that run go on, and no new ones start |
| `DELETE plan/NAME?by=Ann` | | loaded data and old versions stay |
| `GET plan/NAME/versions`, `…/versions/3` | | what was changed when and by whom; the text of version 3 |
| `POST plan/NAME/restore` | `{"number": 3}` | makes version 3 the newest. Without a number it brings back a deleted plan |

With `--plan file.yaml` `hub.sh` makes the body of the addresses that take a `text`.

## Compare and suggest

What to compare:

```json
{
  "source": "oracle:shop", "targets": "clickhouse:dw,iceberg:lake",
  "tables": "orders:SALES.ORDERS:CREATED_AT",
  "from": "2026-01-01", "to": "2026-03-31", "period": "month", "values": false
}
```

Here `to` is the last day that counts. For many sites write only the kinds (`"source": "oracle"`) and `"sites": ["north", "south"]`. `period` is `day`, `week`, `month`, `quarter` or `year`. Without `tables` it takes all that are known. `values` also compares what is in the columns; it takes much longer, and is on if you leave it out.

**A report**, for the page Data:

| Address | |
| --- | --- |
| `POST suggest` | the above with `"repair": false, "title": "Orders", "folder": "daily"`. It works in the background |
| `GET compared` **v** | all reports; `job.running` while it is being made |
| `GET compared/ID` **v** | each table with its rows in the source and in each target, by period; `state` is `right`, `close`, `wrong`, or `unknown` if one could not be counted |
| `POST compared/ID` | `{}` counts again; `{"only": ["orders"]}` only these tables |
| `PUT compared` | `[{"id": "…", "title": "…", "folder": "…"}]`: other names |
| `DELETE compared/ID` | deletes the report |

**Loads that put it right**, for a plan:

| Address | |
| --- | --- |
| `POST drafts` | `{"plan": "Repair orders", "ask": { the above }}`, answers with an `id` |
| `GET drafts` | all of them, with `state`: `open` while it compares, then `ready` |
| `GET drafts/ID` | what was found; `answer.sites[].loads[]` has each suggested `load`, `reasons`, `removes` (rows) and `seconds`, and `warnings` what no load can put right |
| `POST drafts/ID/stop`, `POST drafts/ID/again`, `DELETE drafts/ID` | stop, go on or compare again, forget it |

Each `load` is an entry for `loads:` of a plan. Copy those you want into the YAML, with the order that `answer.flow` suggests, and save the plan. Or open the plan in the browser and take them with one click.

## Tables

| Address | |
| --- | --- |
| `GET tables` **v** | every table that loads have filled: rows, newest row, source, `wrong` checks |
| `GET table?place=clickhouse:dw&table=orders` **v** | its columns and last loads |
| `GET table/lineage?place=…&table=…` **v** | what it is made of and what is made of it, column by column |
| `POST table/forget` | `{"place": "clickhouse:dw", "table": "orders"}` takes it off the list. Its rows stay |

## Databases

| Address | |
| --- | --- |
| `GET databases` | all connections with their limits |
| `POST databases/rule` | `{"kind": "oracle", "key": "shop", "rule": {"sessions": 8, "quiet": {"from": "08:00", "to": "17:00", "workdays": true, "sessions": 2}}}`: at most 8 queries at once, and 2 while people work. `"rule": {}` takes the limits away. Running loads follow within seconds |
| `POST credentials/check` | `{"kind": "oracle", "key": "shop"}`: does the login work? |
| `POST credentials/create` | adds a database, if the login works. The body holds the password, so delete the file afterwards; adding it in the dashboard is easier |

```json
{
  "kind": "oracle", "conn_key": "shop", "host": "db.example.com", "port": 1521,
  "username": "app", "password": "…", "database": "SHOPSVC",
  "config": { "schema_name": "SALES" }
}
```

What each kind needs in `config` is what the form of the dashboard asks for; [databases](databases.md) has an example address for most.
