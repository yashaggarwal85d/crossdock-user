//! Finds the flights of a time, page by page. The next page is read while the flights of the last
//! one are handed on.

use crossdock::adapters::extractors::{BindValue, DataExtractor};
use crossdock::foundation::base::constants::processing::default_timezone;
use crossdock::foundation::base::functions::datetime::{oracle_timestamp_to_millis, to_oracle_datetime, try_parse_datetime};
use crossdock::foundation::base::models::oracle_row::{ColumnValue, OracleRow};
use crossdock::foundation::engines::pipeline::range::Found;

use super::queries::{FlightList, BY_DEPARTURE, BY_LOG};
use super::Kind;

const FLIGHTS_PER_PAGE: usize = 2_000;

/// By which of its times a flight is found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoundBy {
    Departure,
    /// When all of it was stored.
    Log,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flight {
    pub flight_id: i64,
    /// `YYYY-MM-DD HH:MM:SS`, on the clock of the airline.
    pub departed: String,
    /// When the airline stored it (milliseconds since 1970), if its log was asked.
    pub stored_ms: Option<i64>,
}

impl Flight {
    pub fn name(&self) -> String {
        format!("{}|{}", self.flight_id, self.departed)
    }

    /// The opposite of [`name`](Self::name); `None` for anything else.
    pub fn of_name(name: &str) -> Option<Self> {
        let (number, departed) = name.split_once('|')?;
        try_parse_datetime(departed)?;
        Some(Self { flight_id: number.parse().ok()?, departed: departed.into(), stored_ms: None })
    }
}

pub fn whole_number(row: &OracleRow, column: &str) -> Option<i64> {
    match row.get(column)? {
        ColumnValue::Int(n) => Some(*n),
        ColumnValue::Float(n) => Some(*n as i64),
        ColumnValue::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

struct Search<'a> {
    source: &'a dyn DataExtractor,
    list: &'static FlightList,
    kind: &'static str,
    from: String,
    to: String,
}

struct Page {
    flights: Vec<Flight>,
    /// What the next page has to be asked for with, if there is one.
    next: Option<Vec<BindValue>>,
}

impl Search<'_> {
    async fn count(&self) -> Result<u64, String> {
        let found = self.source.extract(&self.list.count(self.kind, &self.from, &self.to), &[]).await?;
        let total = found.rows.first().and_then(|row| whole_number(row, "TOTAL"));
        total.and_then(|n| u64::try_from(n).ok()).ok_or_else(|| "counting the flights returned no number".into())
    }

    async fn page(&self, by: FoundBy, after: Option<Vec<BindValue>>) -> Result<Page, String> {
        let sql = self.list.page(self.kind, &self.from, &self.to, FLIGHTS_PER_PAGE, after.is_none());
        let rows = self.source.extract_with_binds(&sql, &after.unwrap_or_default()).await.map_err(|e| format!("could not look for flights: {e}"))?.rows;
        let at = |row: &OracleRow| row.get_str("AT").map(str::to_string);
        let flight = |row: &OracleRow| {
            let stored_ms = at(row).filter(|_| by == FoundBy::Log).map(|at| oracle_timestamp_to_millis(&at, default_timezone()));
            // A flight without a number has no identity: it fails the search instead of being left out.
            Some(Flight { flight_id: whole_number(row, "FLIGHT_ID")?, departed: row.get_str("DEPARTED")?.into(), stored_ms })
        };
        let flights = rows.iter().map(|row| flight(row).ok_or("a flight has no number or no departure")).collect::<Result<Vec<_>, _>>()?;
        let last = rows.last().zip(flights.last()).filter(|_| rows.len() >= FLIGHTS_PER_PAGE);
        let next = last.and_then(|(row, flight)| {
            let at = BindValue::Str(at(row)?);
            Some(vec![at.clone(), at, BindValue::Int(flight.flight_id)])
        });
        Ok(Page { flights, next })
    }
}

fn search<'a>(source: &'a dyn DataExtractor, kind: Kind, by: FoundBy, from: &str, to: &str) -> Result<Search<'a>, String> {
    let list = if by == FoundBy::Departure { &BY_DEPARTURE } else { &BY_LOG };
    Ok(Search { source, list, kind: kind.letter(), from: to_oracle_datetime(from)?, to: to_oracle_datetime(to)? })
}

/// Hands on every flight from `from` until before `to`.
pub async fn find(source: &dyn DataExtractor, kind: Kind, by: FoundBy, from: &str, to: &str, found: &mut Found<Flight>) -> Result<(), String> {
    let search = search(source, kind, by, from, to)?;
    match search.count().await {
        Ok(total) => found.expect(total),
        Err(e) => tracing::warn!("could not count the flights; the total will be known once all are found: {e}"),
    }
    let mut page = search.page(by, None).await?;
    loop {
        let hand_on = async {
            for flight in std::mem::take(&mut page.flights) {
                if !found.add(flight).await {
                    return false;
                }
            }
            true
        };
        let Some(after) = page.next.take() else {
            hand_on.await;
            return Ok(());
        };
        let (goes_on, next) = tokio::join!(hand_on, search.page(by, Some(after)));
        if !goes_on {
            return Ok(());
        }
        page = next?;
    }
}

/// Prints every flight that departed in `[from, to)`.
pub async fn print_all(source: &dyn DataExtractor, kind: Kind, from: &str, to: &str) -> Result<(), String> {
    let search = search(source, kind, FoundBy::Departure, from, to)?;
    let (mut count, mut after) = (0, None);
    loop {
        let page = search.page(FoundBy::Departure, after).await?;
        for flight in page.flights {
            count += 1;
            println!("  [{count}] flight {} departed {}", flight.flight_id, flight.departed);
        }
        if page.next.is_none() {
            println!("{count} flights");
            return Ok(());
        }
        after = page.next;
    }
}
