//! Flights out of an airline's Oracle database (schema `AIRLINE`): a large example, with rows that
//! are put together from a dozen tables. Passenger and cargo flights, each month by month (`__BT`)
//! and as they arrive (`__RT`). Which connection that is and where the rows go is chosen when a
//! load is started; nothing here knows it.
//!
//! One flight is one item: `find` looks for them, `flight` reads and stores one, `readings` turns
//! the columns of its recorder into rows. Every other file only says what there is: `queries` all
//! SQL, `tables` what is filled.
//!
//! What it reads: `flight`, `aircraft`, `airport`, `person`, `crew`, `fuel`, `baggage`, `delay`,
//! `booking`, `flight_report`, `flight_log`, and for the recorder `recorder_table`,
//! `recorder_sensor` and the tables that these name. `delay` and columns of the report may be missing.

mod find;
mod flight;
mod queries;
mod readings;
mod tables;

use std::collections::HashMap;
use std::time::Duration;

use arrow_array::RecordBatch;
use async_trait::async_trait;

use crossdock::adapters::extractors::DataExtractor;
use crossdock::foundation::base::models::load::TableName;
use crossdock::foundation::base::models::month_table::ReloadTable;
use crossdock::foundation::base::models::oracle_row::OracleRow;
use crossdock::foundation::engines::load::spec::TableSpec;
use crossdock::foundation::engines::own::check::{Compared, KnownBy, Sample};
use crossdock::foundation::engines::own::{month_param, Own, OwnTables};
use crossdock::foundation::engines::pipeline::context::{Workflow, WorkflowContext};
use crossdock::foundation::engines::pipeline::range::{run_following, run_range};
use crossdock::foundation::engines::realtime_common::{loading_since, RealtimeParams};
use crossdock::foundation::engines::validation::schema_check::SchemaFn;

use find::{whole_number, FoundBy};
use flight::{tables_there, Flights};

/// A table of details joined to the flights of a whole month takes minutes if it is large.
const COUNT_WITHIN: Duration = Duration::from_secs(1500);

/// The kind of a flight, which says what there is about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Passengers,
    Cargo,
}

impl Kind {
    /// As in `flight.kind`.
    fn letter(self) -> &'static str {
        if self == Self::Cargo { "C" } else { "P" }
    }

    /// Whether `flight.contents` can be relied on. For cargo nobody fills it.
    fn announces_contents(self) -> bool {
        self == Self::Passengers
    }
}

struct Flying {
    name: &'static str,
    /// Its name when that still said where the rows go: plans and loads that have it go on.
    former: &'static str,
    kind: Kind,
}

static ALL: [Flying; 4] = [
    Flying { name: "passenger_flights_any__any__BT", former: "passenger_flights_oracle__clickhouse_iceberg__BT", kind: Kind::Passengers },
    Flying { name: "passenger_flights_any__any__RT", former: "passenger_flights_oracle__clickhouse__RT", kind: Kind::Passengers },
    Flying { name: "cargo_flights_any__any__BT", former: "cargo_flights_oracle__clickhouse_iceberg__BT", kind: Kind::Cargo },
    Flying { name: "cargo_flights_any__any__RT", former: "cargo_flights_oracle__clickhouse__RT", kind: Kind::Cargo },
];

pub fn workflows() -> Vec<Own> {
    ALL.iter().map(|flying| Own::Tables(flying.name, flying)).collect()
}

/// What is asked for when a load by month is started.
#[allow(dead_code)] // The form of the dashboard is made from it.
pub struct FlightParams {
    pub month: String, // YYYY-MM
}

impl Flying {
    fn is_following(&self) -> bool {
        self.name.ends_with("__RT")
    }
}

#[async_trait]
impl Workflow for Flying {
    fn validate_params(&self, params: &HashMap<String, String>) -> Result<(), String> {
        if self.is_following() {
            RealtimeParams::from_map(params).map(drop)
        } else {
            month_param(params, self.name).map(drop)
        }
    }

    async fn run(&self, ctx: WorkflowContext) -> Result<bool, String> {
        if !self.is_following() {
            let day = |name: &str| ctx.params.get(name).cloned().ok_or_else(|| format!("missing {name} param"));
            let (from, to) = (day("start_date")?, day("end_date")?);
            return run_range(Flights::new(ctx.own()?, self.kind, FoundBy::Departure), ctx, from, to).await;
        }
        let since = loading_since(&ctx.params).unwrap_or(chrono::NaiveDate::MIN);
        let checks = ctx.own()?.clone().now_and_then(&ctx, since);
        let result = run_following(Flights::new(ctx.own()?, self.kind, FoundBy::Log), ctx, self.name).await;
        if let Some(checks) = checks {
            checks.abort();
        }
        result
    }
}

#[async_trait]
impl OwnTables for Flying {
    fn title(&self) -> Option<&str> {
        Some(if self.kind == Kind::Cargo { "Cargo flights" } else { "Passenger flights" })
    }

    fn options(&self) -> &'static str {
        if self.is_following() { "" } else { include_str!("mod.rs") }
    }

    fn schemas(&self) -> &'static [SchemaFn] {
        self.kind.schemas()
    }

    fn former_name(&self) -> Option<&'static str> {
        Some(self.former)
    }

    fn create_sql(&self, table: &str, _columns: &[&str], zone: &str) -> Option<String> {
        (table == tables::READINGS).then(|| tables::readings_sql(zone))
    }

    fn iceberg_layout(&self, table: &str) -> (Option<&'static str>, Option<&'static str>) {
        // By far the largest table, which is mostly read and replaced by month.
        if table == tables::READINGS { (Some("departed"), Some("flight_key")) } else { (None, None) }
    }

    fn fit(&self, kind: &str, table: &str, rows: &RecordBatch) -> Result<Option<RecordBatch>, String> {
        (kind == "clickhouse" && table == tables::READINGS).then(|| readings::without_empty_units(rows)).transpose()
    }

    /// Keys are hashed from the departure: with a guessed zone every flight that is already in the
    /// tables would get a second one.
    fn needs_timezone(&self) -> bool {
        true
    }

    async fn check_source(&self, source: &dyn DataExtractor) -> Result<(), String> {
        let read = source.extract(queries::LOG_IS_READABLE, &[]).await;
        read.map(drop).map_err(|e| format!("the log of the flights cannot be read; the login may need GRANT SELECT ON AIRLINE.FLIGHT_LOG: {e}"))
    }

    fn month_tables(&self) -> &'static [ReloadTable] {
        self.kind.tables()
    }

    fn compared(&self) -> &'static [Compared] {
        self.kind.compared()
    }

    async fn count_in_source(&self, source: &dyn DataExtractor, table: &Compared, from: &str, to: &str) -> Result<Option<u64>, String> {
        if !tables_there(source).await?.contains(table.source) {
            return Ok(None);
        }
        let found = source.extract_with_timeout(&queries::count_of(table.source, self.kind.letter(), from, to), &[], COUNT_WITHIN).await?;
        let total = found.rows.first().and_then(|row| whole_number(row, "TOTAL")).and_then(|n| u64::try_from(n).ok());
        total.map(Some).ok_or_else(|| "the answer is not a number".into())
    }

    fn known_by(&self) -> Option<&'static KnownBy> {
        Some(&tables::KNOWN_BY)
    }

    async fn samples(&self, source: &dyn DataExtractor, most: usize, from: &str, to: &str) -> Result<Vec<Sample>, String> {
        let found = source.extract(&queries::some_flights(self.kind.letter(), most, from, to), &[]).await?;
        let sample = |row: &OracleRow| {
            let number = whole_number(row, "FLIGHT_ID")?;
            Some(Sample { number: number.into(), name: format!("flight {} of {} (flight_id {number})", row.get_str("FLIGHT_NO")?, row.get_str("DEPARTED")?) })
        };
        Ok(found.rows.iter().filter_map(sample).collect())
    }

    async fn rows_of_sample(&self, source: &dyn DataExtractor, table: &Compared, sample: &Sample) -> Result<Option<Vec<OracleRow>>, String> {
        let there = tables_there(source).await?;
        if !there.contains(table.source) {
            return Ok(None);
        }
        let number = sample.number.to_string();
        let sql = match self.kind.details().iter().find(|d| d.source == table.source) {
            Some(detail) => queries::whole_detail(detail, sample.number),
            None if table.source == "flight_report" => queries::whole_report(sample.number),
            None => queries::flight(number.parse().map_err(|e| format!("{number}: {e}"))?),
        };
        Ok(Some(source.extract(&sql, &[]).await?.rows))
    }

    fn compared_tables(&self) -> Vec<(ReloadTable, Option<TableSpec>)> {
        let of = |table: &ReloadTable| {
            let compared = self.kind.compared().iter().find(|t| t.table.name == table.name)?;
            // A flight that is there twice was loaded twice.
            let key = if compared.source == "flight" { ["FLIGHT_NO", "REGISTRATION", "DEPARTED"].map(String::from).to_vec() } else { Vec::new() };
            let source = TableName::new(Some("AIRLINE"), &compared.source.to_uppercase());
            Some(TableSpec { target: Some(table.name.into()), query: Some(queries::departures(compared.source, self.kind.letter())), key, range_column: Some("DEPARTED".into()), ..TableSpec::whole(source) })
        };
        self.month_tables().iter().map(|t| (*t, of(t))).collect()
    }

    fn skips_what_is_there(&self) -> bool {
        true
    }

    async fn list(&self, source: &dyn DataExtractor, from: &str, to: &str) -> Result<(), String> {
        find::print_all(source, self.kind, from, to).await
    }
}
