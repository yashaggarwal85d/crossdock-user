# Reading the run graph

Click a run, then **Flow**. It shows the way of the rows from the source to the targets, with the time that all workers spent at each stage.

1. **The line on top** says what holds the load up most: the source, the network, the app itself (CPU or memory), or a target.
2. **Click a stage** for its details: tables, calls, rows, average and longest time, what was waited for, errors.
3. **Look closer** has more:
   - *Slowest queries*: the SQL, with the database's own number for it, so that an administrator finds it there.
   - *Decisions*: what the load has changed by itself, such as more or fewer workers and nodes or smaller pieces, and why.
   - *Memory*: how much is in use, and a list of what holds it, the largest first: rows read from each database, files being built, rows being sent, what is kept in reserve. Click a line to see what it consists of.
   - *Processor*: the same for the processors: how many are busy, and with what, such as reading, compressing or building files. It watches the running program for some seconds first.
   - Below both, *Every function, for developers* shows the functions of the program as a flame graph.

   The list needs a load that is running and the login of the administrator.

## What to do

| It says | Then |
| --- | --- |
| source, reading | look at the slowest query: missing index on the time column? Allow more queries at once in Settings if the database has room |
| source, network | the way to the source is slow; run the load on a machine that is nearer |
| waiting for memory | the rows are wide; give the pod or machine more memory, or leave it: it is only slower |
| CPU of the app | more CPU, or more nodes |
| target, writing | the target is busy; its limit in Settings, or fewer loads at the same time in the plan |
| held back by a limit or quiet hours | as you set it; change it in Settings |

The numbers are for the last minute, or for the whole run if you choose so. On a run with several nodes they are added up; choose a node to see it alone.
