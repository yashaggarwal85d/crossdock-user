//! Repairs of aircraft out of a workshop's Postgres database (schema `hangar`): a large example
//! with three tables that belong together. They are loaded day by day, by the time at which a repair
//! order was stored (`__BT`), or followed as they come (`__RT`), and then orders that show up late are
//! searched for as well (`late`). Which connection that is and where the rows go is chosen when a
//! load is started.
//!
//! What it reads: `repair_order` (order_no, stored, opened, registration, hangar, status, note,
//! estimate), `repair_part` (order_no, line, part_no, quantity, price) with `part` and `supplier`, and
//! `repair_work` (order_no, line, person_id, hours) with `technician`.

mod days;
mod late;
mod queries;
mod tables;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use async_trait::async_trait;

use crossdock::adapters::extractors::DataExtractor;
use crossdock::foundation::base::functions::datetime::{check_order, now_in_zone, to_oracle_datetime};
use crossdock::foundation::base::models::load::TableName;
use crossdock::foundation::base::models::month_table::ReloadTable;
use crossdock::foundation::base::models::oracle_row::OracleRow;
use crossdock::foundation::engines::load::spec::TableSpec;
use crossdock::foundation::engines::own::check::Compared;
use crossdock::foundation::engines::own::{month_param, Opened, Own, OwnTables};
use crossdock::foundation::engines::pipeline::context::{Workflow, WorkflowContext};
use crossdock::foundation::engines::pipeline::range::{run_following, run_range, Found, RangeLoad};
use crossdock::foundation::engines::pipeline::retry::process_with_default_retry;
use crossdock::foundation::engines::realtime_common::{loading_since, RealtimeParams};
use crossdock::foundation::engines::validation::schema_check::SchemaFn;
use crossdock::foundation::engines::validation::table_counts::column_value_to_u64;
use crossdock::foundation::runtime::coordinator::monthly_reload::wipe_date_range;

use days::{Day, Repairs};
use queries::Orders;
use tables::{COMPARED, SCHEMAS, TABLES};

/// Every how many looks for new orders the late ones are searched for: about once an hour.
const LOOKS_PER_SEARCH: u64 = 60;

/// What is asked for when a load by month is started. A command may give `start_date` and
/// `end_date` instead.
#[allow(dead_code)] // The form of the dashboard is made from it.
pub struct RepairParams {
    pub month: String, // YYYY-MM
}

fn order_no(row: &OracleRow) -> Option<i64> {
    column_value_to_u64(row.get("ORDER_NO")).and_then(|n| i64::try_from(n).ok())
}

struct Workshop {
    own: Opened,
    looks: AtomicU64,
    /// The last search for late orders failed: the next look repeats it.
    is_search_due: AtomicBool,
}

impl Workshop {
    fn new(own: &Opened) -> Self {
        Self { own: own.clone(), looks: AtomicU64::new(0), is_search_due: AtomicBool::new(false) }
    }
}

#[async_trait]
impl RangeLoad for Workshop {
    const ITEMS: &'static str = "days";

    type Item = Day;
    type Data = Repairs;

    async fn find(&self, _ctx: &WorkflowContext, from: &str, to: &str, found: &mut Found<Day>) -> Result<(), String> {
        let days = Day::all(from, to)?;
        found.expect(days.len() as u64);
        for day in days {
            if !found.add(day).await {
                break;
            }
        }
        Ok(())
    }

    async fn read(&self, _ctx: &WorkflowContext, day: &Day) -> Result<Repairs, String> {
        days::read(self.own.source.as_ref(), day).await
    }

    async fn store(&self, _ctx: &WorkflowContext, repairs: &Repairs) -> Result<(), String> {
        days::store(&self.own.stores, repairs).await
    }

    async fn clock(&self) -> Result<Option<String>, String> {
        self.own.clock().await
    }

    /// The load goes on if the search for late orders fails.
    async fn before_look(&self, ctx: &WorkflowContext) {
        let look = self.looks.fetch_add(1, Ordering::Relaxed);
        if !look.is_multiple_of(LOOKS_PER_SEARCH) && !self.is_search_due.load(Ordering::Relaxed) {
            return;
        }
        let search = || late::search(self.own.source.as_ref(), &self.own.stores, ctx.run_events.workflow());
        let searched = process_with_default_retry(ctx.shutdown.token(), search).await;
        self.is_search_due.store(searched.is_err(), Ordering::Relaxed);
        if let Err(e) = searched {
            tracing::warn!("the search for repair orders that were stored late failed; the next look repeats it: {e}");
        }
    }

    fn name(day: &Day) -> String {
        day.name()
    }

    fn item(name: &str) -> Option<Day> {
        Day::of_name(name)
    }
}

struct AircraftRepairs {
    name: &'static str,
    /// Its name when that still said where the rows go: plans and loads that have it go on.
    former: &'static str,
}

static ALL: [AircraftRepairs; 2] = [
    AircraftRepairs { name: "aircraft_repairs_any__any__BT", former: "aircraft_repairs_postgres__clickhouse_iceberg__BT" },
    AircraftRepairs { name: "aircraft_repairs_any__any__RT", former: "aircraft_repairs_postgres__clickhouse__RT" },
];

pub fn workflows() -> Vec<Own> {
    ALL.iter().map(|repairs| Own::Tables(repairs.name, repairs)).collect()
}

impl AircraftRepairs {
    fn is_following(&self) -> bool {
        self.name.ends_with("__RT")
    }

    /// Loads the days of a month, or from `start_date` until before `end_date`.
    async fn load(&self, ctx: WorkflowContext) -> Result<bool, String> {
        let day = |name: &str| ctx.params.get(name).cloned().ok_or_else(|| format!("missing {name} param"));
        let (from, to) = (day("start_date")?, day("end_date")?);
        // A month is wiped by whoever started this process, before any node begins.
        let wipes = ctx.params.get("wipe").is_some_and(|v| v == "true");
        if wipes && !ctx.params.contains_key("month") {
            if ctx.num_nodes > 1 {
                return Err("a range that is not given as months can only be wiped by a load with one node".into());
            }
            wipe_date_range(ctx.own()?, &from, &to).await?;
            // What was loaded before is gone.
            if let Some(checkpoint) = &ctx.checkpoint {
                checkpoint.lock().await.reset();
            }
        }
        run_range(Workshop::new(ctx.own()?), ctx, from, to).await
    }
}

#[async_trait]
impl Workflow for AircraftRepairs {
    fn validate_params(&self, params: &HashMap<String, String>) -> Result<(), String> {
        if self.is_following() {
            return RealtimeParams::from_map(params).map(drop);
        }
        if params.contains_key("month") {
            return month_param(params, self.name).map(drop);
        }
        for name in ["start_date", "end_date"] {
            let date = params.get(name).ok_or_else(|| format!("{} param errors:\n  missing: {name} (or month)", self.name))?;
            to_oracle_datetime(date).map_err(|e| format!("{} param errors:\n  {name}: {e}", self.name))?;
        }
        check_order(&params["start_date"], &params["end_date"])
    }

    async fn run(&self, ctx: WorkflowContext) -> Result<bool, String> {
        if !self.is_following() {
            return self.load(ctx).await;
        }
        // What was there before the first look is not missing.
        let since = loading_since(&ctx.params).unwrap_or_else(|| now_in_zone().date_naive());
        let checks = ctx.own()?.clone().now_and_then(&ctx, since);
        let result = run_following(Workshop::new(ctx.own()?), ctx, self.name).await;
        if let Some(checks) = checks {
            checks.abort();
        }
        result
    }
}

#[async_trait]
impl OwnTables for AircraftRepairs {
    fn title(&self) -> Option<&str> {
        Some("Aircraft repairs")
    }

    fn options(&self) -> &'static str {
        if self.is_following() { "" } else { include_str!("mod.rs") }
    }

    fn schemas(&self) -> &'static [SchemaFn] {
        &SCHEMAS
    }

    fn reads_from(&self) -> &'static [&'static str] {
        &["postgres"]
    }

    fn former_name(&self) -> Option<&'static str> {
        Some(self.former)
    }

    fn month_tables(&self) -> &'static [ReloadTable] {
        &TABLES
    }

    /// Orders are only added, never changed: a month is removed only if someone asks for it.
    fn wipes_by_default(&self) -> bool {
        false
    }

    fn compared(&self) -> &'static [Compared] {
        &COMPARED
    }

    async fn count_in_source(&self, source: &dyn DataExtractor, table: &Compared, from: &str, to: &str) -> Result<Option<u64>, String> {
        let (from, to) = (to_oracle_datetime(from)?, to_oracle_datetime(to)?);
        let found = source.extract(&Orders { from: &from, to: &to, only: &[] }.count(table.source), &[]).await?;
        let rows = found.rows.first().and_then(|row| column_value_to_u64(row.get_by_index(0)));
        rows.map(Some).ok_or_else(|| "the answer is not a number".into())
    }

    fn compared_tables(&self) -> Vec<(ReloadTable, Option<TableSpec>)> {
        let of = |compared: &Compared| {
            // Parts and work have no time that they could be compared by.
            let column = compared.table.date_column?;
            let source = TableName::new(Some("hangar"), compared.source);
            Some(TableSpec { target: Some(compared.table.name.into()), key: vec!["order_no".into()], range_column: Some(column.into()), ..TableSpec::whole(source) })
        };
        COMPARED.iter().map(|compared| (compared.table, of(compared))).collect()
    }
}
