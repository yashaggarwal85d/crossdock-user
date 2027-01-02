# Daily work

## Pause, resume, stop

- **Pause** finishes what is in the workers' hands, saves the position and gives connections and memory back. **Resume** goes on from there, also after a restart of the machine or of the dashboard.
- **Stop** does the same but ends the run. Started again with the same options, it goes on.
- A change capture that is paused for more than an hour is shown under Needs attention, because its source keeps the log for it.

## What is running, and what has run

The page **Running** has three tabs. **Now** has what needs attention and the metrics, **All runs** every live run by site, and **History** the runs that have ended, up to 90 days back, and every launch, also those that never got to run. The search works on all three; in the history it also finds a word of an error.

## Something failed

**Needs attention** and the bell say what and why. Click for the run:

- The reason is on top, with what to do where the app knows it.
- **Checkpoint & dead letters** lists items that failed again and again, with their error. They are tried again on the next start.
- **Run again** starts with the same options. **Clone** opens the form with them first.
- **Logs** has search, levels and the whole file for download. Finished runs keep their log on their machine for `LOG_RETENTION_DAYS` (14). Why a run failed stays in the history when its log is gone, and a start that was refused is noted there too.

The app tries again by itself when a network breaks, a database restarts or a node dies, and only gives up when that does not help.

| Message | Usually |
| --- | --- |
| login refused | password changed; correct it where it is kept, the next try takes it |
| … checks failed, so nothing was transferred | a right, table or setting is missing; the line names the command |
| the table was changed under way (ORA-01555, snapshot too old) | a very long load; raise `UNDO_RETENTION`, or load in ranges |
| does not fit into column … | the target's type is smaller; allow changes of targets or widen it |

## The assistant

The box on Start a run understands what you type ("reload orders of shop october on 3 nodes") and fills in the form. With a language model of your company (`ASSISTANT_URL`, any server with the interface of OpenAI) it also answers questions, explains errors, sums up what happened and starts or stops loads. It shows what it is about to do and waits for your yes. It gets log lines and names of tables, never passwords.

## From scripts, and with Claude

Everything the dashboard does can be done from a terminal with `hub.sh`, and Claude Code does it for you when you open this folder in it. [Everything from a terminal](api.md) has every address.

```bash
bash hub.sh POST ready load.json        # test a load
bash hub.sh POST launch load.json       # start it
bash hub.sh runs                        # what is running
bash hub.sh "history/completed?range_secs=86400"    # what has ended today
```

To start the same load for many sites, send it to `launch/bulk` with their names as `"connection_keys": ["north", "south"]`; a source or target that names only the kind (`oracle`) becomes the one of the site.

The **checks** button on Start a run shows the exact command for what is filled in.

## Cleaning up

Every day at midnight UTC, and a minute after the dashboard starts, the app removes log files that are older than `LOG_RETENTION_DAYS` (14) and run history older than `HISTORY_RETENTION_DAYS` (90). It also forgets what a full refresh had done that broke off and was not started again for 30 days. **Settings**, **This installation** shows when it last did so and what it removed. It never touches loaded data or the resume points of loads that append.

How much room to plan for:

| Where | What | Size |
| --- | --- | --- |
| state database | each different load; repeating it adds nothing | about 0.4 KB |
| state database | each table that the app fills | about 2 KB |
| state database | each load that is not finished | about 10 KB, more for very large tables |
| state database | each failed item until it succeeds | up to 4.5 KB |
| disk of the dashboard | the run history: `HISTORY_RETENTION_DAYS`, but at most the newest 5,000 processes of runs | below 200 MB |

So 1 GB is plenty for the state database, also for thousands of runs over 10,000 tables.
