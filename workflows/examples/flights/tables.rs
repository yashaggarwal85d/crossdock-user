//! The tables that are filled, what in the airline's database has their rows, and which of them
//! belong to passenger and to cargo flights. A cargo flight has no bookings: that table is the last
//! in every list, so that cargo takes all but the last.

use std::sync::Arc;

use crossdock::foundation::base::functions::arrow_helpers::fid;
use crossdock::foundation::base::models::month_table::ReloadTable;
use crossdock::foundation::engines::own::check::{Compared, KnownBy};
use crossdock::foundation::engines::own::described::{column, needed, Described, Holds::*};
use crossdock::foundation::engines::validation::schema_check::SchemaFn;

use arrow_array::RecordBatch;
use arrow_schema::{DataType, Field, Fields, Schema, TimeUnit};

use super::Kind;

/// The columns that say to which flight a row belongs. The workflow makes them.
pub const MADE_HERE: &[&str] = &["flight_key", "departed", "stored_at", "minutes_in_air"];

pub static INFO: Described = Described {
    name: "flight_info",
    columns: &[
        needed("flight_key", Id), needed("departed", Time), needed("stored_at", Time), needed("flight_id", Count), needed("flight_no", Text),
        column("landed", Time), column("minutes_in_air", Number), column("registration", Text), column("model", Text), column("seats", Count),
        column("origin", Text), column("origin_country", Text), column("destination", Text), column("destination_country", Text),
        column("distance_km", Number), column("recorder", Text), column("contents", Count),
    ],
};

pub static KEYS: Described = Described {
    name: "flight_keys",
    columns: &[needed("flight_key", Id), needed("departed", Time), needed("stored_at", Time), needed("flight_id", Count), needed("flight_no", Text), column("registration", Text)],
};

pub static REPORT: Described = Described {
    name: "flight_report",
    columns: &[
        needed("flight_key", Id), needed("departed", Time), column("route", Text), column("alternate_airport", Text), column("weather_origin", Text),
        column("weather_destination", Text), column("runway_out", Text), column("runway_in", Text), column("gate_out", Text), column("gate_in", Text),
        column("handler", Text), column("deicing", Text), column("remarks", Text),
    ],
};

/// A table of the airline with some rows for each flight.
pub struct Detail {
    pub table: Described,
    pub source: &'static str,
    pub select: &'static str,
    /// The tables that say more about a row.
    pub joins: &'static str,
    /// The bit of `flight.contents` that announces rows.
    pub bit: i64,
    /// What tells the rows of a flight apart.
    pub key: &'static [(&'static str, &'static str)],
}

pub static DETAILS: [Detail; 5] = [
    Detail {
        table: Described {
            name: "crew_on_board",
            columns: &[needed("flight_key", Id), needed("departed", Time), needed("person_id", Count), column("name", Text), column("home_base", Text), column("role", Text), column("minutes", Count)],
        },
        source: "crew",
        select: "t.person_id, p.name, b.code AS home_base, t.role, t.minutes",
        joins: " LEFT JOIN AIRLINE.person p ON p.person_id = t.person_id LEFT JOIN AIRLINE.airport b ON b.airport_id = p.base_id",
        bit: 1,
        key: &[("person_id", "person_id")],
    },
    Detail {
        table: Described { name: "fuel_used", columns: &[needed("flight_key", Id), needed("departed", Time), needed("tank", Count), column("loaded", Number), column("burned", Number)] },
        source: "fuel",
        select: "t.tank, t.loaded, t.burned",
        joins: "",
        bit: 2,
        key: &[("tank", "tank")],
    },
    Detail {
        table: Described { name: "baggage", columns: &[needed("flight_key", Id), needed("departed", Time), needed("hold", Count), column("pieces", Count), column("kilograms", Number)] },
        source: "baggage",
        select: "t.hold, t.pieces, t.kilograms",
        joins: "",
        bit: 4,
        key: &[("hold", "hold")],
    },
    Detail {
        table: Described { name: "delays", columns: &[needed("flight_key", Id), needed("departed", Time), needed("reason", Text), column("minutes", Count)] },
        source: "delay",
        select: "t.reason, t.minutes",
        joins: "",
        bit: 8,
        key: &[("reason", "reason")],
    },
    Detail {
        table: Described { name: "bookings", columns: &[needed("flight_key", Id), needed("departed", Time), needed("fare_class", Text), column("passengers", Count), column("revenue", Money(2))] },
        source: "booking",
        select: "t.fare_class, t.passengers, t.revenue",
        joins: "",
        bit: 16,
        key: &[("fare_class", "fare_class")],
    },
];

/// One row for each sensor of a flight, with a list of (second, number, text).
pub const READINGS: &str = "sensor_readings";

/// The fields of one reading.
pub fn reading_fields() -> Fields {
    Fields::from(vec![
        fid(Field::new("__1", DataType::Int64, false), 7),
        fid(Field::new("__2", DataType::Float64, true), 8),
        fid(Field::new("__3", DataType::Utf8, true), 9),
    ])
}

pub fn readings_schema() -> Arc<Schema> {
    let item = fid(Field::new("item", DataType::Struct(reading_fields()), true), 6);
    Arc::new(Schema::new(vec![
        fid(Field::new("flight_key", DataType::Decimal128(20, 0), false), 1),
        fid(Field::new("departed", DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())), false), 2),
        fid(Field::new("sensor", DataType::Utf8, false), 3),
        fid(Field::new("unit", DataType::Utf8, true), 4),
        fid(Field::new("readings", DataType::List(Arc::new(item)), false), 5),
    ]))
}

/// How ClickHouse gets the readings: the other tables have the layout that the app gives them.
pub fn readings_sql(zone: &str) -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS {READINGS} (\
         flight_key UInt64 CODEC(ZSTD(3)), departed DateTime64(3, '{zone}') CODEC(ZSTD(3)), \
         sensor LowCardinality(String), unit LowCardinality(Nullable(String)), \
         readings Array(Tuple(Int64, Nullable(Float64), Nullable(String))) CODEC(ZSTD(3))) \
         ENGINE = MergeTree PARTITION BY toYYYYMM(departed) ORDER BY (flight_key, departed, sensor)"
    )
}

static SCHEMAS: [SchemaFn; 9] = [
    || INFO.empty(),
    || KEYS.empty(),
    || REPORT.empty(),
    || Ok((READINGS, RecordBatch::new_empty(readings_schema()))),
    || DETAILS[0].table.empty(),
    || DETAILS[1].table.empty(),
    || DETAILS[2].table.empty(),
    || DETAILS[3].table.empty(),
    || DETAILS[4].table.empty(),
];

const fn by_departure(name: &'static str) -> ReloadTable {
    ReloadTable { name, date_column: Some("departed"), parent: None }
}

static TABLES: [ReloadTable; 9] = [
    by_departure("flight_info"),
    by_departure("flight_keys"),
    by_departure("flight_report"),
    by_departure("sensor_readings"),
    by_departure("crew_on_board"),
    by_departure("fuel_used"),
    by_departure("baggage"),
    by_departure("delays"),
    by_departure("bookings"),
];

const fn compared(name: &'static str, source: &'static str, key: &'static [(&'static str, &'static str)]) -> Compared {
    Compared { table: by_departure(name), source, key }
}

/// The readings are not among them: they are too many to be counted on every side.
static COMPARED: [Compared; 8] = [
    compared("flight_info", "flight", &[]),
    compared("flight_keys", "flight", &[]),
    compared("flight_report", "flight_report", &[]),
    compared("crew_on_board", "crew", DETAILS[0].key),
    compared("fuel_used", "fuel", DETAILS[1].key),
    compared("baggage", "baggage", DETAILS[2].key),
    compared("delays", "delay", DETAILS[3].key),
    compared("bookings", "booking", DETAILS[4].key),
];

/// Says which key a flight got. `flight_info` gets its row last.
pub static KNOWN_BY: KnownBy = KnownBy { table: "flight_keys", number: "flight_id", id: "flight_key", time: "departed", stored: "stored_at", last: "flight_info" };

impl Kind {
    /// `all`, for cargo without the last.
    fn of<T>(self, all: &'static [T]) -> &'static [T] {
        if self == Self::Cargo { &all[..all.len() - 1] } else { all }
    }

    pub fn details(self) -> &'static [Detail] {
        self.of(&DETAILS)
    }

    pub fn schemas(self) -> &'static [SchemaFn] {
        self.of(&SCHEMAS)
    }

    pub fn tables(self) -> &'static [ReloadTable] {
        self.of(&TABLES)
    }

    pub fn compared(self) -> &'static [Compared] {
        self.of(&COMPARED)
    }
}
