//! Everything that is asked of the airline's Oracle database (schema `AIRLINE`).
//!
//! Times are written into the queries and not bound: the tables are divided by `departed`, and with
//! a bound time Oracle reads every part of them.

use super::tables::{Detail, REPORT};

const TIME: &str = "YYYY-MM-DD HH24:MI:SS";

fn between(column: &str, from: &str, to: &str) -> String {
    format!("{column} >= TO_DATE('{from}', '{TIME}') AND {column} < TO_DATE('{to}', '{TIME}')")
}

/// A list of flights in the order of one of their times, read page by page.
pub struct FlightList {
    from: &'static str,
    time: &'static str,
}

/// By departure, for a range that is complete.
pub const BY_DEPARTURE: FlightList = FlightList { from: "AIRLINE.flight f", time: "f.departed" };

/// By when all of a flight was stored, for loads that keep running. The table `flight` has a flight
/// from the moment it departs; `flight_log` names it when its recorder was read.
pub const BY_LOG: FlightList = FlightList { from: "AIRLINE.flight_log g JOIN AIRLINE.flight f ON f.flight_id = g.flight_id", time: "g.stored" };

impl FlightList {
    fn rows(&self, kind: &str, from: &str, to: &str) -> String {
        format!("FROM {} WHERE f.kind = '{kind}' AND {}", self.from, between(self.time, from, to))
    }

    pub fn count(&self, kind: &str, from: &str, to: &str) -> String {
        format!("SELECT COUNT(*) AS total {}", self.rows(kind, from, to))
    }

    /// `size` flights with `departed` and their time in this list as `at`. The next page begins
    /// after the flight whose time (twice) and number are bound.
    pub fn page(&self, kind: &str, from: &str, to: &str, size: usize, is_first: bool) -> String {
        let time = self.time;
        let after = if is_first { String::new() } else { format!(" AND ({time} > TO_DATE(:1, '{TIME}') OR ({time} = TO_DATE(:2, '{TIME}') AND f.flight_id > :3))") };
        format!(
            "SELECT f.flight_id, TO_CHAR(f.departed, '{TIME}') AS departed, TO_CHAR({time}, '{TIME}') AS at {}{after} \
             ORDER BY {time}, f.flight_id FETCH FIRST {size} ROWS ONLY",
            self.rows(kind, from, to)
        )
    }
}

/// Fails if the login may not read the log. Reads no rows.
pub const LOG_IS_READABLE: &str = "SELECT flight_id, stored FROM AIRLINE.flight_log WHERE 1 = 0";

/// A flight with its aircraft and both airports.
pub fn flight(flight_id: i64) -> String {
    format!(
        "SELECT f.flight_id, f.flight_no, f.departed, f.landed, a.registration, a.model, a.seats, \
         o.code AS origin, o.country AS origin_country, d.code AS destination, d.country AS destination_country, \
         f.distance_km, f.recorder, f.contents \
         FROM AIRLINE.flight f \
         LEFT JOIN AIRLINE.aircraft a ON a.aircraft_id = f.aircraft_id \
         LEFT JOIN AIRLINE.airport o ON o.airport_id = f.origin_id \
         LEFT JOIN AIRLINE.airport d ON d.airport_id = f.destination_id \
         WHERE f.flight_id = {flight_id}"
    )
}

/// The rows of a flight in the table of `detail`, on the day of its departure.
fn of_flight(detail: &Detail, flight_id: i64, day: &str, next: &str) -> String {
    format!("FROM AIRLINE.{} t{} WHERE t.flight_id = {flight_id} AND t.departed >= DATE '{day}' AND t.departed < DATE '{next}'", detail.source, detail.joins)
}

pub fn detail(detail: &Detail, flight_id: i64, day: &str, next: &str) -> String {
    format!("SELECT {} {} ORDER BY 1", detail.select, of_flight(detail, flight_id, day, next))
}

/// `TABLE_NAME`, `TOTAL`: how many rows a flight has in each table.
pub fn counts(details: &[&Detail], flight_id: i64, day: &str, next: &str) -> String {
    let count = |d: &&Detail| format!("SELECT '{}' AS table_name, COUNT(*) AS total {}", d.source, of_flight(d, flight_id, day, next));
    details.iter().map(count).collect::<Vec<_>>().join(" UNION ALL ")
}

/// Which tables there are: not every airline has all of them.
pub const TABLES_PRESENT: &str = "SELECT LOWER(object_name) AS name FROM all_objects WHERE owner = 'AIRLINE' AND object_type IN ('TABLE', 'VIEW', 'MATERIALIZED VIEW')";

/// Which columns the report has: each airline has some of its own, and not all of ours.
pub const REPORT_COLUMNS: &str = "SELECT LOWER(column_name) AS name FROM all_tab_columns WHERE owner = 'AIRLINE' AND table_name = 'FLIGHT_REPORT'";

/// The report of the flight that is bound. What this airline does not have stays empty.
pub fn report(is_there: impl Fn(&str) -> bool) -> String {
    let columns = REPORT.columns.iter().map(|c| c.name).filter(|name| !super::tables::MADE_HERE.contains(name));
    let columns: Vec<String> = columns.map(|name| if is_there(name) { format!("t.{name}") } else { format!("CAST(NULL AS VARCHAR2(1)) AS {name}") }).collect();
    format!("SELECT {} FROM AIRLINE.flight_report t WHERE t.flight_id = :1", columns.join(", "))
}

// ── The recorder ──

/// Which tables have what a kind of recorder wrote.
pub const RECORDER_TABLES: &str = "SELECT table_name FROM AIRLINE.recorder_table WHERE recorder = :1 ORDER BY table_name";

/// What a kind of recorder measures.
pub const SENSORS: &str = "SELECT sensor, unit, is_text FROM AIRLINE.recorder_sensor WHERE recorder = :1 ORDER BY sensor";

/// The columns of a table with their types; none if there is no such table.
pub const COLUMNS_OF: &str = "SELECT column_name, data_type FROM all_tab_columns WHERE owner = 'AIRLINE' AND table_name = :1 ORDER BY column_id";

/// The next `size` seconds of a flight; the flight is bound, and the last second of the page before.
pub fn seconds(table: &str, sensors: &[&str], size: usize, is_first: bool) -> String {
    let after = if is_first { "" } else { " AND second > :2" };
    format!("SELECT second, {} FROM AIRLINE.{table} WHERE flight_id = :1{after} ORDER BY second FETCH FIRST {size} ROWS ONLY", sensors.join(", "))
}

// ── Comparing ──

/// How many rows `source` has for the flights that departed in this time.
pub fn count_of(source: &str, kind: &str, from: &str, to: &str) -> String {
    format!("SELECT COUNT(*) AS total FROM AIRLINE.{source} t JOIN AIRLINE.flight f ON f.flight_id = t.flight_id WHERE f.kind = '{kind}' AND {}", between("f.departed", from, to))
}

/// Up to `most` flights that departed in this time, chosen at random.
pub fn some_flights(kind: &str, most: usize, from: &str, to: &str) -> String {
    format!("SELECT f.flight_id, f.flight_no, TO_CHAR(f.departed, '{TIME}') AS departed {} ORDER BY dbms_random.value FETCH FIRST {most} ROWS ONLY", BY_DEPARTURE.rows(kind, from, to))
}

/// All rows of a flight in the table of `detail`, whatever their day.
pub fn whole_detail(detail: &Detail, flight_id: i128) -> String {
    format!("SELECT {} FROM AIRLINE.{} t{} WHERE t.flight_id = {flight_id}", detail.select, detail.source, detail.joins)
}

/// Everything that the report says about a flight.
pub fn whole_report(flight_id: i128) -> String {
    format!("SELECT * FROM AIRLINE.flight_report WHERE flight_id = {flight_id}")
}

/// The departure of the flight of each row, for counting by it.
pub fn departures(source: &str, kind: &str) -> String {
    format!("SELECT f.flight_id AS flight_id, f.departed AS departed FROM AIRLINE.{source} t JOIN AIRLINE.flight f ON f.flight_id = t.flight_id WHERE f.kind = '{kind}'")
}
