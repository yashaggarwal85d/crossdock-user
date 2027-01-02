//! Reads the repair orders of a day, with their parts and the work on them, and stores them.

use arrow_array::RecordBatch;
use xxhash_rust::xxh3::Xxh3;

use crossdock::adapters::extractors::DataExtractor;
use crossdock::foundation::base::functions::columnar::is_too_large;
use crossdock::foundation::base::functions::datetime::{date_to_days, days_to_date, to_oracle_datetime, try_parse_datetime};
use crossdock::foundation::engines::own::described::all_rows;
use crossdock::foundation::engines::own::stores::Stores;
use crossdock::prelude::{values, Int64Type};

use super::queries::Orders;
use super::tables::{Filled, Rows, FILLED};

/// Orders of one query where those of a day have too many rows for one.
const ORDERS_PER_QUERY: usize = 500;

/// From one moment until before another, never over midnight. Both are `YYYY-MM-DD HH:MM:SS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    pub from: String,
    pub to: String,
}

fn midnight_after(time: &str) -> String {
    format!("{} 00:00:00", days_to_date(date_to_days(time) + 1))
}

impl Day {
    /// The days from `from` until before `to`, in their order.
    pub fn all(from: &str, to: &str) -> Result<Vec<Self>, String> {
        let (mut from, end) = (to_oracle_datetime(from)?, to_oracle_datetime(to)?);
        let mut days = Vec::new();
        // Times of this form are in the order of their texts.
        while from < end {
            let to = midnight_after(&from).min(end.clone());
            days.push(Self { from, to: to.clone() });
            from = to;
        }
        Ok(days)
    }

    pub fn name(&self) -> String {
        format!("{}|{}", self.from, self.to)
    }

    /// The opposite of [`name`](Self::name); `None` for anything else.
    pub fn of_name(name: &str) -> Option<Self> {
        let (from, to) = name.split_once('|')?;
        let is_time = |text| try_parse_datetime(text).is_some();
        (is_time(from) && is_time(to) && from < to && to <= midnight_after(from).as_str()).then(|| Self { from: from.into(), to: to.into() })
    }
}

/// The rows of some orders for every table.
pub struct Repairs {
    /// Which orders these are, for people and for recognising the rows if they are sent again.
    pub name: String,
    pub rows: Rows,
}

/// The orders of a day, their parts and the work.
pub async fn read(source: &dyn DataExtractor, day: &Day) -> Result<Repairs, String> {
    let orders = Orders { from: &day.from, to: &day.to, only: &[] };
    let (parts, work, orders) = tokio::try_join!(rows_of(source, &FILLED[0], orders), rows_of(source, &FILLED[1], orders), rows_of(source, &FILLED[2], orders))?;
    Ok(Repairs { name: day.name(), rows: [parts, work, orders] })
}

/// The rows of `orders` for one table. If they are too many for one query, some orders come after
/// the others.
pub async fn rows_of(source: &dyn DataExtractor, filled: &Filled, orders: Orders<'_>) -> Result<Option<RecordBatch>, String> {
    let layout = filled.table.layout(&[]);
    let mut batches = Vec::new();
    match source.extract_columns(&orders.rows(filled), &[], &layout).await {
        Ok(read) => batches.extend(all_rows(&read)?),
        Err(e) if is_too_large(&e) && orders.only.is_empty() => {
            let numbers = numbers(source, orders, filled.source).await?;
            for only in numbers.chunks(ORDERS_PER_QUERY) {
                batches.extend(all_rows(&source.extract_columns(&Orders { only, ..orders }.rows(filled), &[], &layout).await?)?);
            }
        }
        Err(e) => return Err(e),
    }
    let made = batches.iter().map(|read| filled.table.rows(read, &[])).collect::<Result<Vec<_>, _>>()?;
    let Some(first) = made.first() else { return Ok(None) };
    arrow::compute::concat_batches(first.schema_ref(), &made).map(Some).map_err(|e| e.to_string())
}

/// The numbers of those `orders` that have rows in the table `table`, in their order.
pub async fn numbers(source: &dyn DataExtractor, orders: Orders<'_>, table: &str) -> Result<Vec<i64>, String> {
    let found = source.extract(&orders.numbers(table), &[]).await?;
    found.rows.iter().map(|row| super::order_no(row).ok_or_else(|| "a repair order has no number".to_string())).collect()
}

/// Stores the orders last: whoever sees one finds its parts and the work, too.
pub async fn store(stores: &Stores, repairs: &Repairs) -> Result<(), String> {
    let [parts, work, orders] = &repairs.rows;
    let one = async |filled: &Filled, rows: &Option<RecordBatch>| match rows {
        Some(rows) => stores.write(filled.table.name, &item(&repairs.name, rows)?, rows).await,
        None => Ok(()),
    };
    // Both end, even if one fails.
    let (parts, work) = tokio::join!(one(&FILLED[0], parts), one(&FILLED[1], work));
    parts.and(work)?;
    one(&FILLED[2], orders).await
}

/// Names these rows, in whatever order they came. A day that is read again may have orders that
/// were stored late: then these are other rows.
fn item(name: &str, rows: &RecordBatch) -> Result<String, String> {
    let mut numbers: Vec<i64> = values::<Int64Type>(rows, "order_no")?.values().to_vec();
    numbers.sort_unstable();
    let mut hash = Xxh3::new();
    numbers.iter().for_each(|n| hash.update(&n.to_le_bytes()));
    Ok(format!("{name}|{:016x}", hash.digest()))
}
