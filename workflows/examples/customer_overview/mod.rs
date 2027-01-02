//! One row for each customer with everything that is known about them: a join that the database
//! does, and rules that are easier to write and to test in Rust. It replaces the whole table every
//! time, which the beginning of its name says (`full_refresh_`).
//!
//! For Postgres, or any database that knows this SQL, with shop.customers (id, name, email, country),
//! shop.orders (id, customer_id, status, amount, changed_at) and shop.tickets (id, customer_id, closed_at).

use crossdock::prelude::*;

pub fn workflows() -> Vec<Own> {
    vec![Own::Rows("full_refresh_customer_overview_any__any__BT", &Customers)]
}

#[derive(Debug)]
struct Customers;

/// What kind of customer it is, by the first rule that fits.
fn segment(orders: i64, revenue: f64, returned: i64, days_away: Option<i64>) -> &'static str {
    match days_away {
        None => "never bought",
        Some(days) if days > 365 => "lost",
        _ if returned * 2 > orders => "returns a lot",
        _ if revenue >= 10_000.0 => "key account",
        _ if orders >= 5 => "regular",
        _ => "occasional",
    }
}

/// Where the address is, without the person: `mail.example.org` of `a.b@Mail.Example.org`.
fn domain(email: &str) -> Option<String> {
    email.rsplit_once('@').map(|(_, domain)| domain.trim().to_lowercase()).filter(|domain| domain.contains('.'))
}

impl Transformation for Customers {
    fn tables(&self) -> &str {
        // Orders and tickets are counted on their own before they are joined: joined first, every
        // order would count once for each ticket.
        r#"[{
            "target": "sales.customer_overview",
            "key": ["id"],
            "query": "SELECT c.id, c.name, c.email, c.country, COALESCE(o.orders, 0) AS orders, COALESCE(o.revenue, 0) AS revenue, COALESCE(o.returned, 0) AS returned, o.last_order, CURRENT_DATE - CAST(o.last_order AS DATE) AS days_away, COALESCE(t.open_tickets, 0) AS open_tickets FROM shop.customers c LEFT JOIN (SELECT customer_id, COUNT(*) AS orders, SUM(CASE WHEN status = 'returned' THEN 0 ELSE amount END) AS revenue, SUM(CASE WHEN status = 'returned' THEN 1 ELSE 0 END) AS returned, MAX(changed_at) AS last_order FROM shop.orders GROUP BY customer_id) o ON o.customer_id = c.id LEFT JOIN (SELECT customer_id, COUNT(*) AS open_tickets FROM shop.tickets WHERE closed_at IS NULL GROUP BY customer_id) t ON t.customer_id = c.id"
        }]"#
    }

    fn rows(&self, _table: &str, customers: &RecordBatch) -> Result<RecordBatch, String> {
        let (orders, returned) = (values::<Int64Type>(customers, "orders")?, values::<Int64Type>(customers, "returned")?);
        let (revenue, away) = (values::<Float64Type>(customers, "revenue")?, values::<Int64Type>(customers, "days_away")?);
        let segments = (0..customers.num_rows()).map(|i| Some(segment(orders.value(i), revenue.value(i), returned.value(i), away.is_valid(i).then(|| away.value(i)))));
        let domains: StringArray = texts(customers, "email")?.iter().map(|email| email.and_then(domain)).collect();
        let columns: Vec<(&str, ArrayRef)> = vec![
            ("id", Arc::new(values::<Int64Type>(customers, "id")?)),
            ("name", Arc::new(texts(customers, "name")?)),
            ("email_domain", Arc::new(domains)),
            ("country", Arc::new(texts(customers, "country")?)),
            ("segment", Arc::new(segments.collect::<StringArray>())),
            ("orders", Arc::new(orders)),
            ("revenue", Arc::new(revenue)),
            ("last_order", Arc::new(values::<TimestampMicrosecondType>(customers, "last_order")?)),
            ("open_tickets", Arc::new(values::<Int64Type>(customers, "open_tickets")?)),
        ];
        RecordBatch::try_from_iter(columns).map_err(|e| e.to_string())
    }

    /// So that the numbers of rows can be compared.
    fn keeps_every_row(&self, _table: &str) -> bool {
        true
    }
}
