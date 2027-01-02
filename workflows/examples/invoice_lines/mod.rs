//! Invoices that are stored as one JSON document each become a table with a row for every line, so
//! one row of the source gives many or none. Documents that cannot be read are not lost: they go
//! into a table of their own with the reason.
//!
//! For any database with a table shop.invoices (id, customer_id, issued, document), where a document is
//! `{"currency": "EUR", "lines": [{"sku": "A-1", "text": "Bolt", "quantity": 2, "price": 1.5, "discount": 0.1}]}`.

use std::collections::BTreeMap;

use crossdock::prelude::*;
use serde::Deserialize;

pub fn workflows() -> Vec<Own> {
    vec![Own::Rows("invoice_lines_any__any__BT", &Invoices)]
}

#[derive(Debug)]
struct Invoices;

#[derive(Debug, Deserialize)]
struct Document {
    currency: String,
    lines: Vec<Line>,
}

#[derive(Debug, Deserialize)]
struct Line {
    sku: String,
    text: Option<String>,
    quantity: f64,
    price: f64,
    /// 0.1 is ten percent.
    #[serde(default)]
    discount: f64,
    /// Whatever else a line says, by name.
    #[serde(flatten)]
    more: BTreeMap<String, serde_json::Value>,
}

impl Line {
    fn total(&self) -> f64 {
        (self.quantity * self.price * (1.0 - self.discount) * 100.0).round() / 100.0
    }
}

const UNREADABLE: &str = "sales.invoices_unreadable";

impl Transformation for Invoices {
    fn tables(&self) -> &str {
        r#"[
            {"target": "sales.invoice_lines", "source": "shop.invoices", "range_column": "issued", "key": ["id"]},
            {"target": "sales.invoices_unreadable", "source": "shop.invoices", "range_column": "issued", "key": ["id"]}
        ]"#
    }

    fn rows(&self, table: &str, invoices: &RecordBatch) -> Result<RecordBatch, String> {
        let ids = values::<Int64Type>(invoices, "id")?;
        let customers = values::<Int64Type>(invoices, "customer_id")?;
        let issued = values::<TimestampMicrosecondType>(invoices, "issued")?;
        let documents = texts(invoices, "document")?;
        let read: Vec<Result<Document, String>> = documents.iter().map(|d| serde_json::from_str(d.ok_or("there is no document")?).map_err(|e| e.to_string())).collect();
        if table == UNREADABLE {
            let (rows, reasons): (Vec<usize>, Vec<&str>) = read.iter().enumerate().filter_map(|(row, d)| Some((row, d.as_ref().err()?.as_str()))).unzip();
            let documents: StringArray = rows.iter().map(|row| documents.is_valid(*row).then(|| documents.value(*row))).collect();
            return batch(vec![("id", pick(&ids, &rows)), ("issued", pick(&issued, &rows)), ("reason", Arc::new(StringArray::from(reasons))), ("document", Arc::new(documents))]);
        }
        // Each line with its invoice: the row of it, the number of the line, and the currency.
        let mut lines: Vec<(usize, i64, &str, &Line)> = Vec::new();
        for (row, document) in read.iter().enumerate() {
            if let Ok(document) = document {
                lines.extend(document.lines.iter().zip(1..).map(|(line, number)| (row, number, document.currency.as_str(), line)));
            }
        }
        let rows: Vec<usize> = lines.iter().map(|(row, ..)| *row).collect();
        let text = |of: &dyn Fn(&Line) -> Option<String>| Arc::new(lines.iter().map(|(.., line)| of(line)).collect::<StringArray>()) as ArrayRef;
        let number = |of: &dyn Fn(&Line) -> f64| Arc::new(lines.iter().map(|(.., line)| Some(of(line))).collect::<Float64Array>()) as ArrayRef;
        batch(vec![
            ("id", pick(&ids, &rows)),
            ("line", Arc::new(lines.iter().map(|(_, n, ..)| Some(*n)).collect::<Int64Array>())),
            ("customer_id", pick(&customers, &rows)),
            ("issued", pick(&issued, &rows)),
            ("currency", Arc::new(lines.iter().map(|(_, _, c, _)| Some(*c)).collect::<StringArray>())),
            ("sku", text(&|line| Some(line.sku.clone()))),
            ("text", text(&|line| line.text.clone())),
            ("quantity", number(&|line| line.quantity)),
            ("price", number(&|line| line.price)),
            ("discount", number(&|line| line.discount)),
            ("total", number(&Line::total)),
            ("more", text(&|line| (!line.more.is_empty()).then(|| serde_json::json!(line.more).to_string()))),
        ])
    }
}

/// The values of `rows`, once for each time that a row is named.
fn pick<T: ArrowPrimitiveType>(values: &PrimitiveArray<T>, rows: &[usize]) -> ArrayRef {
    let picked: PrimitiveArray<T> = rows.iter().map(|row| values.is_valid(*row).then(|| values.value(*row))).collect();
    Arc::new(picked.with_data_type(values.data_type().clone()))
}

fn batch(columns: Vec<(&str, ArrayRef)>) -> Result<RecordBatch, String> {
    RecordBatch::try_from_iter(columns).map_err(|e| e.to_string())
}
