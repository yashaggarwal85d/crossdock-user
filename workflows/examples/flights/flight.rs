//! Reads a flight out of the many tables it is spread over, and stores it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use arrow_array::cast::AsArray;
use arrow_array::types::TimestampMicrosecondType;
use arrow_array::{ArrayRef, Decimal128Array, Float64Array, RecordBatch, TimestampMicrosecondArray};
use async_trait::async_trait;
use futures::future::try_join_all;
use parking_lot::Mutex;
use tokio::sync::OnceCell;

use crossdock::adapters::extractors::oracle::extras::cache::OracleMetadataCache;
use crossdock::adapters::extractors::DataExtractor;
use crossdock::foundation::base::functions::columnar::from_rows;
use crossdock::foundation::base::functions::datetime::{date_to_days, days_to_date};
use crossdock::foundation::base::models::oracle_row::OracleRow;
use crossdock::foundation::engines::own::described::all_rows;
use crossdock::foundation::engines::own::presence::Item;
use crossdock::foundation::engines::own::stores::Stores;
use crossdock::foundation::engines::own::Opened;
use crossdock::foundation::engines::pipeline::context::WorkflowContext;
use crossdock::foundation::engines::pipeline::range::{Found, RangeLoad};
use crossdock::foundation::engines::pipeline::retry::process_with_default_retry;
use crossdock::prelude::{texts, values, Int64Type};

use super::find::{self, whole_number, Flight, FoundBy};
use super::readings::Recorder;
use super::tables::{Detail, INFO, KEYS, KNOWN_BY, MADE_HERE, REPORT};
use super::{queries, Kind};

/// The report hangs at times where any other query takes a moment. Few of them are asked at once,
/// and a new try is better than waiting for the limit of the connection.
const REPORT_WITHIN: Duration = Duration::from_secs(8);
/// How many tables a process remembers the columns of.
const TABLES_KNOWN: std::num::NonZeroUsize = std::num::NonZeroUsize::new(128).unwrap();

/// What every row of a flight says about it.
#[derive(Debug, Clone)]
pub struct Keys {
    pub flight_id: i64,
    pub flight_key: u64,
    /// Microseconds since 1970, like `stored_at`.
    departed: i64,
    stored_at: i64,
}

impl Keys {
    /// `flight_key` is a hash of what a flight is called and of when it was stored: two flights
    /// that are called the same stay two, and a flight that is loaded anew gets another one.
    pub fn new(flight_id: i64, name: &str, departed: i64) -> Self {
        let stored_at = stored_at(flight_id);
        Self { flight_id, flight_key: xxhash_rust::xxh64::xxh64(format!("{name}|{departed}|{stored_at}").as_bytes(), 0), departed, stored_at }
    }

    /// The columns `flight_key` and `departed` of `rows` rows.
    pub fn columns(&self, rows: usize) -> Result<(ArrayRef, ArrayRef), String> {
        let keys = Decimal128Array::from_value(i128::from(self.flight_key), rows).with_precision_and_scale(20, 0).map_err(|e| e.to_string())?;
        Ok((Arc::new(keys), time_column(self.departed, rows)))
    }
}

fn time_column(micros: i64, rows: usize) -> ArrayRef {
    Arc::new(TimestampMicrosecondArray::from_value(micros, rows).with_timezone("UTC"))
}

/// When this process stored a flight, in microseconds since 1970 and whole milliseconds.
///
/// - The same whenever the flight is tried again, or it would get another key and be there twice.
/// - Another one for every flight, so that no two get the same key.
///
/// What an earlier process has stored is looked up (`Flights::lacking`).
fn stored_at(flight_id: i64) -> i64 {
    static GIVEN: Mutex<Option<(HashMap<i64, i64>, i64)>> = Mutex::new(None);
    let mut given = GIVEN.lock();
    let (known, last) = given.get_or_insert_with(Default::default);
    *known.entry(flight_id).or_insert_with(|| {
        *last = chrono::Utc::now().timestamp_millis().max(*last + 1);
        *last * 1000
    })
}

/// A flight, all but its report and what its recorder wrote: these go from the source to the
/// targets while the flight is stored.
pub struct FlightRows {
    keys: Keys,
    /// As the airline writes it.
    departed: String,
    stored_ms: Option<i64>,
    recorder: Option<String>,
    info: RecordBatch,
    known: RecordBatch,
    details: Vec<(&'static str, RecordBatch)>,
}

/// The load of all flights of one kind.
pub struct Flights {
    own: Opened,
    kind: Kind,
    by: FoundBy,
    known: OracleMetadataCache,
    tables_there: OnceCell<HashSet<String>>,
    report: OnceCell<String>,
    /// When this process began, in milliseconds since 1970.
    since: i64,
}

impl Flights {
    pub fn new(own: &Opened, kind: Kind, by: FoundBy) -> Self {
        let since = chrono::Utc::now().timestamp_millis();
        Self { own: own.clone(), kind, by, known: OracleMetadataCache::new(TABLES_KNOWN), tables_there: OnceCell::new(), report: OnceCell::new(), since }
    }

    /// The flight itself, with its keys.
    async fn info(&self, item: &Flight) -> Result<(Keys, RecordBatch, RecordBatch), String> {
        let sql = queries::flight(item.flight_id);
        let read = self.own.source.extract_columns(&sql, &[], &INFO.layout(&["flight_key", "stored_at", "minutes_in_air"])).await?;
        let read = all_rows(&read)?.ok_or_else(|| format!("flight {} is not in the table flight any more", item.flight_id))?;
        let time = |name: &str| read.column_by_name(name).map(|c| c.as_primitive::<TimestampMicrosecondType>().iter().collect::<Vec<_>>()).unwrap_or_default();
        let (departed, landed) = (time("departed"), time("landed"));
        let took = departed.iter().zip(&landed).map(|(d, l)| Some((l.as_ref()? - d.as_ref()?) as f64 / 60e6)).collect::<Float64Array>();
        let departed = departed.first().copied().flatten().ok_or_else(|| format!("flight {} has no departure", item.flight_id))?;
        let name = [first_text(&read, "flight_no")?, first_text(&read, "registration")?].map(Option::unwrap_or_default).join("|");
        let keys = Keys::new(item.flight_id, &name, departed);
        let (key, departed) = keys.columns(1)?;
        let made = [("flight_key", key), ("departed", departed), ("stored_at", time_column(keys.stored_at, 1)), ("minutes_in_air", Arc::new(took) as ArrayRef)];
        Ok((keys, INFO.rows(&read, &made)?, KEYS.rows(&read, &made)?))
    }

    async fn details(&self, keys: &Keys, item: &Flight, contents: i64) -> Result<Vec<(&'static str, RecordBatch)>, String> {
        let there = self.tables_there().await?;
        let day = date_to_days(&item.departed);
        let (day, next) = (days_to_date(day), days_to_date(day + 1));
        let mut found = Vec::new();
        let mut empty: Vec<&Detail> = Vec::new();
        // One after the other, so that a flight never takes more than one of the airline's connections.
        for detail in self.kind.details().iter().filter(|d| there.contains(d.source)) {
            if self.kind.announces_contents() && contents & detail.bit == 0 {
                continue;
            }
            let read = self.own.source.extract_columns(&queries::detail(detail, item.flight_id, &day, &next), &[], &detail.table.layout(MADE_HERE)).await?;
            match all_rows(&read)? {
                Some(read) => {
                    let (key, departed) = keys.columns(read.num_rows())?;
                    found.push((detail.table.name, detail.table.rows(&read, &[("flight_key", key), ("departed", departed)])?));
                }
                None => empty.push(detail),
            }
        }
        // A read that lost its rows must fail the flight, which is then read again, and never pass
        // as "this flight has none".
        if !empty.is_empty() {
            for row in self.own.source.extract(&queries::counts(&empty, item.flight_id, &day, &next), &[]).await?.rows {
                let total = whole_number(&row, "TOTAL").ok_or("counting the rows of a flight returned no number")?;
                if total > 0 {
                    return Err(format!("{} gave no rows for flight {} but has {total}", row.get_str("TABLE_NAME").unwrap_or_default(), item.flight_id));
                }
            }
        }
        Ok(found)
    }

    async fn tables_there(&self) -> Result<&HashSet<String>, String> {
        // If this fails, the next flight asks again.
        self.tables_there.get_or_try_init(|| tables_there(self.own.source.as_ref())).await
    }

    /// The query for the reports of this airline.
    async fn report(&self) -> Result<&String, String> {
        let find = || async {
            let there = names(self.own.source.extract(queries::REPORT_COLUMNS, &[]).await?.rows);
            Ok(queries::report(|column| there.contains(column)))
        };
        self.report.get_or_try_init(find).await
    }

    async fn store_report(&self, ctx: &WorkflowContext, stores: &Stores, keys: &Keys) -> Result<(), String> {
        let (sql, number) = (self.report().await?, keys.flight_id.to_string());
        // The turn is given back before a failed query waits.
        process_with_default_retry(ctx.shutdown.token(), || async {
            let read = ctx.attr_fetch_limiter.run(self.own.source.extract_with_timeout(sql, &[&number], REPORT_WITHIN)).await?;
            let read = from_rows(&read.rows, &REPORT.layout(MADE_HERE), "UTC")?;
            // Some flights have none.
            let Some(read) = all_rows(&read)? else { return Ok(()) };
            let (key, departed) = keys.columns(read.num_rows())?;
            stores.write(REPORT.name, &keys.flight_key.to_string(), &REPORT.rows(&read, &[("flight_key", key), ("departed", departed)])?).await
        })
        .await
    }

    /// Those of `stores` that do not have the flight. The log names flights again long after they
    /// were loaded, and storing them again would double their rows. A month is wiped before it is
    /// loaded, or added on purpose, so nothing is asked there.
    async fn lacking(&self, stores: &Stores, data: &FlightRows) -> Result<Stores, String> {
        if self.by == FoundBy::Departure {
            return Ok(stores.clone());
        }
        let keys = &data.keys;
        let item = Item { known: &KNOWN_BY, number: keys.flight_id.into(), id: keys.flight_key.into(), time: &data.departed, changed: data.stored_ms, since: self.since };
        stores.lacking(&item).await
    }
}

fn first_text(rows: &RecordBatch, column: &str) -> Result<Option<String>, String> {
    Ok(texts(rows, column)?.iter().next().flatten().map(str::to_string))
}

fn names(rows: Vec<OracleRow>) -> HashSet<String> {
    rows.iter().filter_map(|row| row.get_str("NAME").map(str::to_string)).collect()
}

/// The tables that this airline has. None at all is an error and not an answer: every flight would
/// come without its details.
pub async fn tables_there(source: &dyn DataExtractor) -> Result<HashSet<String>, String> {
    let there = names(source.extract(queries::TABLES_PRESENT, &[]).await?.rows);
    if there.is_empty() { Err("the login sees no table of the schema AIRLINE".into()) } else { Ok(there) }
}

#[async_trait]
impl RangeLoad for Flights {
    const ITEMS: &'static str = "flights";

    type Item = Flight;
    type Data = FlightRows;

    async fn find(&self, _ctx: &WorkflowContext, from: &str, to: &str, found: &mut Found<Flight>) -> Result<(), String> {
        find::find(self.own.source.as_ref(), self.kind, self.by, from, to, found).await
    }

    async fn read(&self, _ctx: &WorkflowContext, item: &Flight) -> Result<FlightRows, String> {
        let (keys, info, known) = self.info(item).await?;
        let contents = values::<Int64Type>(&info, "contents")?.iter().next().flatten().unwrap_or_default();
        let recorder = first_text(&info, "recorder")?;
        let details = self.details(&keys, item, contents).await?;
        Ok(FlightRows { keys, departed: item.departed.clone(), stored_ms: item.stored_ms, recorder, info, known, details })
    }

    /// The row in `flight_info` last: a flight counts as loaded once it is there.
    async fn store(&self, ctx: &WorkflowContext, data: &FlightRows) -> Result<(), String> {
        let stores = self.lacking(&self.own.stores, data).await?;
        if stores.is_empty() {
            tracing::debug!(flight = data.keys.flight_id, "every target has this flight already");
            return Ok(());
        }
        // A flight has one block in each of these tables, which its key identifies.
        let item = data.keys.flight_key.to_string();
        let blocks = data.details.iter().map(|(table, rows)| (*table, rows)).chain([(KEYS.name, &data.known)]);
        try_join_all(blocks.map(|(table, rows)| stores.write(table, &item, rows))).await?;
        // Before the readings: this fails most, and a new try would read all of them again.
        self.store_report(ctx, &stores, &data.keys).await?;
        if let Some(recorder) = &data.recorder {
            Recorder { source: self.own.source.as_ref(), stores: &stores, ctx, known: &self.known, keys: &data.keys }.load(recorder).await?;
        }
        // What a killed process sent last may have been stored after this one had looked for it.
        let lacking = self.lacking(&stores, data).await?;
        if lacking.all().len() < stores.all().len() {
            tracing::warn!(flight = data.keys.flight_id, "an earlier run has stored this flight in the meantime; this copy gets no row in flight_info there");
        }
        lacking.write(INFO.name, &item, &data.info).await
    }

    async fn clock(&self) -> Result<Option<String>, String> {
        self.own.clock().await
    }

    fn name(item: &Flight) -> String {
        item.name()
    }

    fn item(name: &str) -> Option<Flight> {
        Flight::of_name(name)
    }
}
