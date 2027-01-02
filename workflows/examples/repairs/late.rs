//! Finds repair orders that a load which follows has missed. The workshop writes the time `stored`
//! into an order, but some orders can be seen only days later, when the load has long gone past
//! that time. So the last days are searched now and then: every target is asked which of their
//! orders it has, in each table, and gets only what it lacks. One that cannot be asked, such as
//! Kafka, gets what the others lack.

use std::collections::HashSet;

use arrow_array::RecordBatch;
use futures::future::try_join_all;

use crossdock::adapters::extractors::DataExtractor;
use crossdock::foundation::base::functions::datetime::{date_to_days, days_to_date, now_in_zone, to_oracle_datetime};
use crossdock::foundation::base::functions::lifecycle_log::milestone;
use crossdock::foundation::base::models::oracle_row::OracleRow;
use crossdock::foundation::engines::own::stores::{Named, Span, Stores, Wanted};

use super::days::{numbers, rows_of, store, Repairs};
use super::queries::Orders;
use super::tables::{FILLED, TABLES};

/// How many days are searched.
const DAYS: i32 = 7;
/// Orders that are asked for at once.
const ORDERS_AT_ONCE: usize = 500;

/// The orders that a target lacks in each of [`TABLES`].
type Missing = [Vec<i64>; 3];

pub async fn search(source: &dyn DataExtractor, stores: &Stores, workflow: &str) -> Result<(), String> {
    let today = date_to_days(&now_in_zone().format("%Y-%m-%d").to_string());
    let (from, to) = (days_to_date(today - DAYS), days_to_date(today + 1));
    let (first, last) = (to_oracle_datetime(&from)?, to_oracle_datetime(&to)?);
    let orders = Orders { from: &first, to: &last, only: &[] };
    // Not every order has parts or work: what the source has for a table is asked for each table.
    let there = try_join_all(FILLED.iter().map(|filled| numbers(source, orders, filled.source))).await?;
    if there[2].is_empty() {
        return Ok(());
    }
    let days = Span::Days(from.clone(), to.clone());
    let mut lacking: Vec<(Stores, Missing)> = Vec::new();
    for target in stores.readable() {
        let missing = lacks(target, &there, &days).await.map_err(|e| format!("{}: {e}", target.name))?;
        lacking.push((stores.only(|s| s.name == target.name), missing));
    }
    let most = lacking.iter().map(|(_, missing)| missing).max_by_key(|m| m.iter().map(Vec::len).sum::<usize>()).cloned();
    lacking.extend(most.map(|most| (stores.only(|s| !s.store.can_be_read()), most)));

    for (stores, missing) in lacking.iter().filter(|(stores, missing)| !stores.is_empty() && missing.iter().any(|m| !m.is_empty())) {
        let [parts, work, all] = missing.each_ref().map(Vec::len);
        milestone(workflow, "late_orders", &format!("{} lacks repair orders of the days {from} to {to} ({all} orders, parts of {parts}, work of {work}): adding them", stores.names()));
        // The orders last, as ever.
        for (i, missing) in missing.iter().enumerate() {
            for only in missing.chunks(ORDERS_AT_ONCE) {
                let mut rows: [Option<RecordBatch>; 3] = [None, None, None];
                rows[i] = rows_of(source, &FILLED[i], Orders { only, ..orders }).await?;
                store(stores, &Repairs { name: format!("late:{from}:{to}"), rows }).await?;
            }
        }
    }
    Ok(())
}

/// Which of the orders that are `there` the target does not have, table by table: a load may have
/// broken off between two of them.
async fn lacks(target: &Named, there: &[Vec<i64>], days: &Span) -> Result<Missing, String> {
    let mut missing = Missing::default();
    for (i, (table, there)) in TABLES.iter().zip(there).enumerate() {
        let among: Vec<i128> = there.iter().map(|n| i128::from(*n)).collect();
        let wanted = Wanted { columns: &["order_no"], among: ("order_no", &among), within: table.date_column.map(|column| (column, days)) };
        let found = target.store.rows(table.name, wanted).await?;
        missing[i] = without(there, &found);
    }
    Ok(missing)
}

fn without(there: &[i64], found: &[OracleRow]) -> Vec<i64> {
    let found: HashSet<i64> = found.iter().filter_map(super::order_no).collect();
    there.iter().copied().filter(|n| !found.contains(n)).collect()
}
