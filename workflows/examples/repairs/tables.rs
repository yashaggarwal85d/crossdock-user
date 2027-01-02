//! The tables that are filled, and what in the workshop's database has their rows.

use arrow_array::RecordBatch;

use crossdock::foundation::base::models::month_table::{ReloadTable, ReloadTableParent};
use crossdock::foundation::engines::own::check::Compared;
use crossdock::foundation::engines::own::described::{column, needed, Described, Holds::*};
use crossdock::foundation::engines::validation::schema_check::SchemaFn;

/// One table and its query: the rows `r` of `source`, with what `joins` says about them. Every
/// row belongs to a repair order `o`.
pub struct Filled {
    pub table: Described,
    pub source: &'static str,
    pub select: &'static str,
    pub joins: &'static str,
}

/// The parts and the work have no time of their own: they belong to the day of their order.
pub static FILLED: [Filled; 3] = [
    Filled {
        table: Described {
            name: "repair_parts",
            columns: &[
                needed("order_no", Count), needed("line", Count), needed("part_no", Text), column("part", Text), column("supplier", Text),
                column("supplier_country", Text), column("quantity", Count), column("price", Money(2)), column("cost", Money(2)),
            ],
        },
        source: "repair_part",
        select: "r.order_no, r.line, r.part_no, p.name AS part, s.name AS supplier, s.country AS supplier_country, r.quantity, r.price, r.quantity * r.price AS cost",
        joins: " LEFT JOIN hangar.part p ON p.part_no = r.part_no LEFT JOIN hangar.supplier s ON s.supplier_id = p.supplier_id",
    },
    Filled {
        table: Described {
            name: "repair_work",
            columns: &[needed("order_no", Count), needed("line", Count), column("technician", Text), column("trade", Text), column("hours", Number), column("cost", Money(2))],
        },
        source: "repair_work",
        select: "r.order_no, r.line, t.name AS technician, t.trade, r.hours, ROUND(r.hours * t.hourly_rate, 2) AS cost",
        joins: " LEFT JOIN hangar.technician t ON t.person_id = r.person_id",
    },
    Filled {
        table: Described {
            name: "repair_orders",
            columns: &[
                needed("order_no", Count), needed("stored", Time), column("opened", Time), column("registration", Text), column("hangar", Text),
                column("status", Text), column("note", Text), column("estimate", Money(2)),
            ],
        },
        source: "repair_order",
        select: "r.order_no, r.stored, r.opened, r.registration, r.hangar, r.status, r.note, r.estimate",
        joins: "",
    },
];

pub static SCHEMAS: [SchemaFn; 3] = [|| FILLED[0].table.empty(), || FILLED[1].table.empty(), || FILLED[2].table.empty()];

const fn of_order(name: &'static str) -> ReloadTable {
    ReloadTable { name, date_column: None, parent: Some(ReloadTableParent { table: "repair_orders", join_columns: &["order_no"], date_column: "stored" }) }
}

/// Parts and work come before the orders: which of their rows are removed is looked up there.
pub static TABLES: [ReloadTable; 3] =
    [of_order("repair_parts"), of_order("repair_work"), ReloadTable { name: "repair_orders", date_column: Some("stored"), parent: None }];

pub static COMPARED: [Compared; 3] = [
    Compared { table: TABLES[0], source: "repair_part", key: &[] },
    Compared { table: TABLES[1], source: "repair_work", key: &[] },
    Compared { table: TABLES[2], source: "repair_order", key: &[] },
];

/// The rows of some orders, for each of [`FILLED`]; `None` where there are none.
pub type Rows = [Option<RecordBatch>; 3];
