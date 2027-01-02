# Quality and lineage

The page **Data** has a tab for each question:

- **Compare**: do the source and the destinations have the same rows?
- **Freshness**: how old is the newest row of every table that a load has filled, in each database that has a copy, and when was it loaded? Tables that are too old or did not pass a check come first.
- **Silver and gold**: the tables that dbt has built, and a form to build them now. It is there when dbt is set up.

## Everything about one table

Click a table in a report or under Freshness. It opens with all its databases side by side, the source included:

- **Counts** (in a report): the rows of each period.
- **Schema**: the columns with their type and key in every database, as they are there now. What is missing somewhere is marked, and *Show only these* leaves only that.
- **Lineage**: see [below](#lineage).
- **Loads**: for each destination how fresh it is, what the checks found, and its last loads, with **Load again** and **Take off the list**. Taking it off the list touches no row.

## Compare the databases

**Compare** opens with an overview of all reports, laid out like a sheet in Excel:

- There is a tab for each report, mostly one per site, with a dot that is red if something differs. **All** shows, for every report and month, how many tables differ.
- In a report, every table is a row and every month a column. Each cell has the rows of the source and of each destination. Green is within the tolerance, red is not; yellow could not be counted, and grey means that the source has removed old rows.
- **Tolerance** says how far a destination may be off, up or down. With 1, everything within 1 % of the source is green. Another number changes the colours at once, without counting again, and your browser remembers it.
- **To look at** leaves only the tables that differ. ↻ beside a table compares it again, and **Excel** downloads the numbers.
- Click a table for its chart and all details. **All reports** is the list for finding, renaming and moving reports.

For a new report choose **New report** and answer the questions as in *Start a run*: the source, one or more destinations, the credentials, the tables, the time frame, and whether to count by day, week, month, quarter or year. **Compare** then makes a report:

- For each table, the rows in the source and in every destination, how old the newest row is in each, and whether they agree. The tables that differ come first.
- Click a table for its counts: the rows of every database side by side for each period, and the exact numbers of the periods that differ.
- **Excel** downloads all numbers. **Compare again** counts again, for the whole report or one table. **Suggest loads that repair it** opens [the suggestions](plans.md#let-the-app-suggest-the-loads) with the table and its days filled in.

It only reads, keeps to the limits of each database, and does not need the tables to have been loaded by this app. Today is left out, because its rows are still on their way. If the source has fewer rows than the destinations, and these agree with each other, the source has removed old rows; that is not shown as a mistake. Counting by day or week needs a first day. *Compare the values too* reads every column and takes much longer.

The words of a report (*less than 1 % apart*) always go by 1 %, whatever the tolerance of the overview is.

A report stays until it is deleted, and the viewer can see it too.

Give a report a name and a folder when you make it, or later with ✎. The list of reports shows for each whether the tables are the same and when that was last checked:

- **Folders**, **Databases** and **Sites** sort the list in three ways, for example a folder for the daily loads and one for the live tables.
- The search finds a name, a folder, a site or a database. **To look at** leaves only the reports that found a difference.
- **Compare all again** makes every report of a group again, 16 sites at a time; ↻ makes one again.
- **Rename** gives a folder another name. With a name that exists already, the two become one.

## Checks of a load

Every load compares the number of rows with the source by itself. If they differ, the run shows both numbers:

- as an **error**, when a target does not have the rows that were loaded, or has some twice.
- as a **warning**, when the target has every row that was read, but the source could not be read as it was at one moment. Then the difference can be rows that changed there during the load. For Oracle the right `FLASHBACK` avoids it, see [Rights](databases.md#rights). ClickHouse as a source cannot do it.

More is up to you, for each table:

```yaml
checks:
  filled: [ID, CREATED_AT]                       # always have a value
  unique: [ID]                                   # never twice
  allowed: { STATUS: [OPEN, PAID] }              # no other values
  between: { AMOUNT: [0, 100000], CHANGED_AT: ["2020-01-01", null] }
  at_least: 1000                                 # rows
  change_at_most: 20                             # percent more or fewer rows than last time
  same_columns: true                             # the source has not changed since the last load
  same_values: true                              # every column has as many values and the same sum as in the source
  fresh_hours: 24                                # warn when the newest row is older
  reject: true                                   # see below
```

- A broken check fails the load. A full refresh then leaves the table as it was, and in a plan nothing else starts if the load is [critical](plans.md#when-a-load-fails).
- `reject: true` lets the good rows in and puts the others, with the reason, into `<table>_rejected`. It holds for `filled`, `allowed` and `between`.
- `same_columns` is the contract with the owner of the source: the load stops before it writes anything if columns were added, removed or changed.
- `same_values` reads the source once more. Use it for tables where a wrong number would hurt.
- `fresh_hours` never fails a load. The page Data and the bell warn.

## Hide personal data

The preview points out columns that look like names, addresses, phone or card numbers. Give them a mask:

```yaml
mask: { EMAIL: hash, PHONE: last4, NOTES: empty }
```

The value is changed before it reaches any target, log, preview or rejected row. For a whole schema (`HR.*`) the mask holds for every table that has such a column.

## Lineage

Under **Lineage**, point at a column of a table: the graph shows the source column it was read from, its other copies, renames and calculations on the way, and every table, also those built by dbt, that is made of it. Use it before you change or drop a column. A dotted line stands for a way that no load of this app has noted: there the columns are joined by their names.

## Load a day again

Under **Loads** of a table choose **Load a day again** and the day. The app removes just that day and loads it as it was loaded the last time.
