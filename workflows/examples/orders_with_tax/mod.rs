//! Orders become sales with tax, and what was returned goes into a table of its own: one source and
//! two targets, with the rows changed in Rust. For any database with a table shop.orders (id, status,
//! amount, changed_at).

use crossdock::prelude::*;

pub fn workflows() -> Vec<Own> {
    vec![Own::Rows("orders_with_tax_any__any__BT", &Orders)]
}

const TAX: f64 = 0.19;

#[derive(Debug)]
struct Orders;

impl Transformation for Orders {
    fn tables(&self) -> &str {
        r#"[
            {"target": "sales.orders_with_tax", "source": "shop.orders", "range_column": "changed_at", "key": ["id"]},
            {"target": "sales.returns", "source": "shop.orders", "range_column": "changed_at", "key": ["id"]}
        ]"#
    }

    fn rows(&self, table: &str, orders: &RecordBatch) -> Result<RecordBatch, String> {
        // Only the rows that belong into this table.
        let status = texts(orders, "status")?;
        let is_return = |status: Option<&str>| status == Some("returned");
        let wanted: BooleanArray = status.iter().map(|s| Some(is_return(s) == (table == "sales.returns"))).collect();
        let orders = filter_record_batch(orders, &wanted).map_err(|e| e.to_string())?;

        // Columns are taken as the type that is needed, whatever type the source has.
        let id: ArrayRef = Arc::new(values::<Int64Type>(&orders, "id")?);
        let changed: ArrayRef = Arc::new(values::<TimestampMicrosecondType>(&orders, "changed_at")?);
        let amount = values::<Float64Type>(&orders, "amount")?;
        let columns = if table == "sales.returns" {
            vec![("id", id), ("refund", Arc::new(amount) as ArrayRef), ("changed_at", changed)]
        } else {
            let tax: Float64Array = amount.iter().map(|a| Some(a? * TAX)).collect();
            let total: Float64Array = amount.iter().map(|a| Some(a? * (1.0 + TAX))).collect();
            vec![("id", id), ("amount", Arc::new(amount) as ArrayRef), ("tax", Arc::new(tax)), ("total", Arc::new(total)), ("changed_at", changed)]
        };
        RecordBatch::try_from_iter(columns).map_err(|e| e.to_string())
    }
}
