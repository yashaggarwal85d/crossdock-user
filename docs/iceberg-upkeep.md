# Iceberg upkeep

Every load leaves files behind, and many small files make a table slow to read. Upkeep puts them together. It changes no row, and loads and queries can go on meanwhile.

**Settings → the Iceberg connection → Upkeep**: do it once now or every night. This makes an ordinary plan:

```yaml
plan: Iceberg upkeep
schedule: "0 3 * * *"
loads:
  - load: busy tables
    workflow: upkeep
    options:
      source: iceberg:lake
      tables: [orders, facts_*]    # leave it out for all tables
      keep_days: 30                # clears older versions; leave it out to keep all
      unused_files_days: 7         # removes files that no table uses; leave it out to keep them
```

| Option | Gives | Mind |
| --- | --- | --- |
| nothing | fewer, larger files; faster queries | |
| `keep_days` | storage back | a cleared version cannot be brought back or queried any more |
| `unused_files_days` | storage of loads that broke off | only files that no version of any table refers to; keep at least 3 days if other tools write to the lake too |

Upkeep only runs when you start or plan it. It waits up to 30 minutes for a load that is replacing the same table.
