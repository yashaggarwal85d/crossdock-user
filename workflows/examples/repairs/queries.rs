//! Everything that is asked of the workshop's Postgres database (schema `hangar`). It takes no
//! bound values: they are written into the queries.

use super::tables::Filled;

/// Repair orders that were stored from one moment until before another, both
/// `YYYY-MM-DD HH:MM:SS`; only those with one of the numbers `only`, unless that is empty.
#[derive(Debug, Clone, Copy)]
pub struct Orders<'a> {
    pub from: &'a str,
    pub to: &'a str,
    pub only: &'a [i64],
}

impl Orders<'_> {
    fn condition(&self) -> String {
        let stored = format!("o.stored >= TIMESTAMP '{}' AND o.stored < TIMESTAMP '{}'", self.from, self.to);
        if self.only.is_empty() {
            return stored;
        }
        let numbers = self.only.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
        format!("{stored} AND o.order_no IN ({numbers})")
    }

    /// The numbers of those that have rows in the table `source`.
    pub fn numbers(&self, source: &str) -> String {
        format!("SELECT DISTINCT o.order_no {} ORDER BY o.order_no", self.of(source, ""))
    }

    /// The rows of these orders for one table.
    pub fn rows(&self, filled: &Filled) -> String {
        format!("SELECT {} {}", filled.select, self.of(filled.source, filled.joins))
    }

    pub fn count(&self, source: &str) -> String {
        format!("SELECT COUNT(*) AS total {}", self.of(source, ""))
    }

    fn of(&self, source: &str, joins: &str) -> String {
        format!("FROM hangar.{source} r JOIN hangar.repair_order o ON o.order_no = r.order_no{joins} WHERE {}", self.condition())
    }
}
