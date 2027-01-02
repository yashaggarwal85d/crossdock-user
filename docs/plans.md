# Load plans

A plan is a set of loads that belong together: what waits for what, when it starts, and how much may run at the same time. It has room for thousands of loads.

**Start a run → Load plans.** Make a plan there or put the load you are just setting up into one. A plan has three views of the same thing, and you can change it in each:

- **List**: folders, search, group by site, source or target, change many loads at once.
- **Graph**: draw an arrow to say "waits for". Circles are refused.
- **YAML**: with completion and checks while you type. Comments stay.

## The idea

```yaml
plan: Every night
schedule: "30 2 * * *"            # minute hour day month weekday; leave it out to start by hand
timezone: America/Chicago
at_most: 4                        # loads at the same time

defaults:                         # for every load that does not say otherwise
  tries: 3
  options: { source: "oracle:shop", target: "clickhouse:dw" }

folders:
  - folder: lists
  - folder: facts
    after: [lists]                # the whole folder waits for the whole folder

loads:
  - load: customers
    folder: lists
    workflow: full_refresh
    options: { tables: [SALES.CUSTOMERS] }

  - load: orders of yesterday
    folder: facts
    critical: true                # if it fails, nothing else starts
    workflow: append
    options:
      tables: ["SALES.ORDERS:CREATED_AT"]
      start_date: "{yesterday}"
      end_date: "{today}"
      wipe: true
```

A load starts once everything in its `after` is over.

## Let the app suggest the loads

**Suggest loads** on the page of a plan compares a source with its targets and says which loads put right what is wrong there. Choose the databases, the sites, and if you like the tables and days; then press **Compare**. It only reads. **+ New plan** has a button for it too.

It works in the background. You can leave the page, close the browser or ask for the next plan: the comparisons wait in line, and the list of plans shows how far each one is. What was found is kept, also when the app is restarted meanwhile. Open it when it is ready.

It looks for

- rows that are missing, by month and day, or by ranges of a number where a table has no time,
- rows that are there twice, also where others are missing in the same month,
- values that differ although the number of rows is the same, if **Compare the values too** is ticked. It reads every column and takes much longer, so it is off at first,
- tables that nothing keeps fresh, if that is ticked.

Many sites are compared at the same time, and the loads of each site appear as soon as it is done. How many queries a database gets at once is still limited by `max_concurrent_queries` of its connection. Naming the first day makes it faster too.

**Edit** next to a suggested load puts it into the plan and opens it as a form. **Change it in the plan** puts it back in its place.

For each site you see what it found and the best loads for it, with the reason for every setting. The best load is the one that puts right all that is wrong and asks the source for as little as possible. A gap in ClickHouse whose rows are in Iceberg is filled from Iceberg, for example. Where two workflows are equally good you choose one.

What is wrong is loaded again by whole time frames: if some days of a month have rows missing or double, the load wipes that month and loads all of it, and months beside each other go into one load. A little that is right between two wrong time frames goes with them. The rest of the table is not touched. Tables without a time go by ranges of their number in the same way.

**What runs when** shows the order: which loads run side by side, which wait, and why. The app asks each database how many processors and sessions are free, tries a few small reads at the same time, and looks at the machine it runs on. A weak or busy database gets one load after the other, a strong one up to 16 at a time. There are no fixed groups: as soon as one load is over, the next one starts. Where a login may not see such numbers, the app goes by the other signs and stays careful. A limit you set for a database under Settings always counts.

One click puts the ticked loads into the plan, with this order. It is ordinary content of the plan: `at_most` of a folder or the plan, and `after`. Change it in the graph, where − and + set how many run at a time and arrows say what waits for what, or in the YAML. Suggesting again does not change what is in the plan. **Edit** puts a load into the plan and opens its form. Nothing runs before the plan is saved and started.

A target with *more* rows than its source gets a warning and no load: the rows may be the only copy, and only you know whether they may go.

A load that keeps running begins after the days that were compared, or after the newest rows of the target. So it never waits for the repair beside it, and neither loads the other's rows.

## When a load fails

It is started again as often as `tries` says. If it still fails:

- **A critical load** (`critical: true`): nothing else in the plan starts. What already runs may finish. The dashboard names the load that held the plan.
- **Any other load**: the plan goes on, also with the loads after it.

Mark a load as critical when others need its rows, such as the bronze tables before dbt. In the dashboard it is a tick box when you put a load into a plan, and **If it fails** in the panel of a load. Under `defaults` it counts for a whole folder or plan, and `exceptions` can differ for one site. **Again** starts the failed load and all that did not start.

A load that a person stops or pauses keeps those after it from starting. Stopping a critical load holds the plan as well.

In the dashboard a load is tested before it goes into a plan, see [Test first](loads.md#test-first). **Test and save** in a plan tests all loads that you changed.

## One load for many sites

```yaml
  - load: measurements
    workflow: append
    sites: [north, south, west]       # one run each, with connections of that name
    at_most: 1                        # one site after the other
    after: ["small tables/{site}"]    # north waits only for north
    options: { source: oracle, target: iceberg, tables: ["PLANT.MEASUREMENTS:MEASURED_AT"] }
    exceptions:
      west: { nodes: 1, options: { start_date: "2025-06-01" } }
      south: { paused: true }
```

## Words for dates

`{today}`, `{yesterday}`, `{today-7}`, `{month}`, `{last_month}`, `{month-2}` and `{site}`. They are worked out when a load starts, in the time zone of the plan.

## Loads that never end

`runs: always` keeps a load going, and the plan starts it again if it stops by itself. `cdc` always runs. Pause a load to keep it off.

## Examples to copy

| Example | Shows |
| --- | --- |
| first plan | the smallest plan |
| every night | schedule, folders, waiting |
| history site by site | history without straining a source |
| always running | live loads and change capture |
| everything | **every word a plan knows, each explained** |
| iceberg upkeep | merging small files at night |
| silver and gold | bronze, then dbt |
| follow and remember | sync, history, daily snapshot, many sites into one table |

The page of the load plans offers them: choose one under **or look at an example**, change it and save it under your name.

## Versions

Every change is kept with who, when and what. **Versions** compares them and brings one back. Export a plan, or all of them, as YAML and import it elsewhere. A plan holds names of connections and never a password.

To delete a plan, open it, click its schedule (such as **Started by hand**) and choose **Delete the plan**. That deletes no loaded data, and the plan can be brought back: **deleted**, above the list, shows those. A plan that is running has to be stopped first.

## From a script

```bash
bash hub.sh POST plans/import --plan plans.yaml by=Ann
echo '{"by": "Ann"}' | bash hub.sh POST plan/Every%20night/start -
```

[Everything from a terminal](api.md#load-plans) has the rest: change, stop, delete, versions.
