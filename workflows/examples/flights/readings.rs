//! What the recorder of a flight wrote. The airline has a table for each kind of recorder and
//! system, with a row for every second and a column for every sensor; here every sensor becomes one
//! row that holds all its seconds. Tables are read page by page, and the next page is read while
//! one is written.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use arrow::compute::{cast, concat, concat_batches};
use arrow_array::cast::AsArray;
use arrow_array::types::{Float64Type, Int64Type};
use arrow_array::{new_null_array, Array, ArrayRef, Float64Array, Int64Array, ListArray, RecordBatch, StringArray, StructArray};
use arrow_buffer::OffsetBuffer;
use arrow_schema::{DataType, Field};
use futures::future::{try_join_all, BoxFuture};

use crossdock::adapters::extractors::oracle::extras::cache::{OracleMetadataCache, TableColumns};
use crossdock::adapters::extractors::{BindValue, DataExtractor};
use crossdock::foundation::base::functions::columnar::{Columns, Layout};
use crossdock::foundation::base::functions::dedup::dedup_by_key;
use crossdock::foundation::engines::own::stores::Stores;
use crossdock::foundation::engines::pipeline::context::WorkflowContext;
use crossdock::foundation::engines::pipeline::retry::process_with_default_retry;
use crossdock::foundation::runtime::flow::{self, Step};
use crossdock::foundation::runtime::memory_budget::{self, Held};

use super::flight::Keys;
use super::queries;
use super::tables::{reading_fields, readings_schema, READINGS};

/// Sensors of one query. A page of a wide table is read by several at the same time.
const SENSORS_PER_QUERY: usize = 50;
/// Values of one page.
const VALUES_PER_PAGE: usize = 1_000_000;
/// Seconds that a row has at most, whatever fits into memory: Kafka takes no message over 1 MB.
const SECONDS_PER_ROW: usize = 15_000;
/// Memory for one value, from the answer of Oracle to what is sent to the targets.
const VALUE_BYTES: usize = 64;
/// How many seconds a first page had lately, so that short flights don't wait for memory they don't need.
static USUAL_SECONDS: AtomicUsize = AtomicUsize::new(2_000);

/// Seconds of one page. It depends on nothing but the table: a page that is sent again after a
/// failure is recognised by its seconds.
fn seconds_per_page(sensors: usize) -> usize {
    (VALUES_PER_PAGE / sensors.max(1)).clamp(3_000, SECONDS_PER_ROW)
}

fn bytes_of(sensors: usize, seconds: usize) -> u64 {
    (sensors * seconds * VALUE_BYTES) as u64
}

/// A sensor that a table has a column for.
#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    pub name: String,
    pub unit: Option<String>,
    pub is_text: bool,
    /// How the column is read: numbers in a column of texts are read as text.
    read: DataType,
}

impl Sensor {
    /// Those of `known` that the table has, in a fixed order: the same flight must always give the
    /// same rows, so that a target recognises them if they are sent again.
    pub fn of_table(known: &[Self], table: &TableColumns) -> Vec<Self> {
        let type_of = |name: &str| table.columns.iter().position(|c| c == name).and_then(|i| table.data_types.get(i));
        let mut found: Vec<Self> = dedup_by_key(known.iter().collect(), |s: &Self| s.name.to_uppercase())
            .into_iter()
            .filter_map(|s| {
                let ty = type_of(&s.name.to_uppercase())?;
                let is_number = !s.is_text && matches!(ty.as_str(), "NUMBER" | "FLOAT" | "BINARY_FLOAT" | "BINARY_DOUBLE");
                Some(Self { read: if is_number { DataType::Float64 } else { DataType::Utf8 }, ..s.clone() })
            })
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    /// The numbers and the texts that are stored; one of them has only NULL.
    fn values(&self, read: &ArrayRef) -> Result<(ArrayRef, ArrayRef), String> {
        let none = |ty| new_null_array(ty, read.len());
        if self.is_text {
            return Ok((none(&DataType::Float64), Arc::clone(read)));
        }
        // What is no number has no value.
        let numbers = cast(read, &DataType::Float64).map_err(|e| format!("{}: {e}", self.name))?;
        let finite: Float64Array = numbers.as_primitive::<Float64Type>().iter().map(|v| v.filter(|v| v.is_finite())).collect();
        Ok((Arc::new(finite), none(&DataType::Utf8)))
    }
}

/// Some seconds of a flight, with their values for every sensor.
pub struct Page {
    seconds: Int64Array,
    values: Vec<ArrayRef>,
}

impl Page {
    /// Puts together what was read in `parts`, each with the same seconds and some of the sensors.
    pub fn of(parts: &[Columns]) -> Result<Self, String> {
        let mut page = Self { seconds: Int64Array::from(Vec::<i64>::new()), values: Vec::new() };
        for (i, part) in parts.iter().enumerate() {
            let batches = part.outputs.first().map_or(&[][..], Vec::as_slice);
            let Some(first) = batches.first() else {
                if page.seconds.is_empty() { continue } else { return Err(changed()) }
            };
            let all = concat_batches(first.schema_ref(), batches).map_err(|e| e.to_string())?;
            let seconds = all.column(0).as_primitive::<Int64Type>();
            if i == 0 {
                page.seconds = seconds.clone();
            } else if page.seconds != *seconds {
                return Err(changed());
            }
            page.values.extend_from_slice(&all.columns()[1..]);
        }
        Ok(page)
    }

    /// The first and the last second; `None` if there are none.
    pub fn span(&self) -> Option<(i64, i64)> {
        Some((*self.seconds.values().first()?, *self.seconds.values().last()?))
    }

    /// A row for each of `sensors`, which the page was read with.
    pub fn rows(&self, sensors: &[Sensor], keys: &Keys) -> Result<RecordBatch, String> {
        let wrong = |e: arrow_schema::ArrowError| format!("{READINGS}: {e}");
        let joined = |all: &[ArrayRef]| concat(&all.iter().map(AsRef::as_ref).collect::<Vec<&dyn Array>>()).map_err(wrong);
        let (mut numbers, mut texts) = (Vec::new(), Vec::new());
        for (sensor, read) in sensors.iter().zip(&self.values) {
            let (number, text) = sensor.values(read)?;
            numbers.push(number);
            texts.push(text);
        }
        let seconds: Vec<ArrayRef> = sensors.iter().map(|_| Arc::new(self.seconds.clone()) as ArrayRef).collect();
        let values = StructArray::try_new(reading_fields(), vec![joined(&seconds)?, joined(&numbers)?, joined(&texts)?], None).map_err(wrong)?;
        let schema = readings_schema();
        let DataType::List(item) = schema.field(4).data_type() else { return Err(format!("{READINGS} has no list")) };
        let offsets = OffsetBuffer::from_lengths(sensors.iter().map(|_| self.seconds.len()));
        let readings = ListArray::try_new(Arc::clone(item), offsets, Arc::new(values), None).map_err(wrong)?;
        let (key, departed) = keys.columns(sensors.len())?;
        let names: StringArray = sensors.iter().map(|s| Some(s.name.as_str())).collect();
        let units: StringArray = sensors.iter().map(|s| s.unit.as_deref()).collect();
        RecordBatch::try_new(schema, vec![key, departed, Arc::new(names), Arc::new(units), Arc::new(readings)]).map_err(wrong)
    }
}

/// The queries of a page see the table at slightly different times.
fn changed() -> String {
    "the table of the recorder was changed while it was read".into()
}

/// Loads the readings of one flight.
pub struct Recorder<'a> {
    pub source: &'a dyn DataExtractor,
    pub stores: &'a Stores,
    pub ctx: &'a WorkflowContext,
    /// Which columns the tables have.
    pub known: &'a OracleMetadataCache,
    pub keys: &'a Keys,
}

impl Recorder<'_> {
    /// All tables at the same time. Each is repeated on its own if it fails: what the targets
    /// already have of it is recognised by its seconds.
    pub async fn load(&self, recorder: &str) -> Result<(), String> {
        let kind = [recorder];
        let (tables, sensors) = tokio::try_join!(self.source.extract(queries::RECORDER_TABLES, &kind), self.source.extract(queries::SENSORS, &kind))?;
        let sensors: Vec<Sensor> = sensors
            .rows
            .iter()
            .filter_map(|row| {
                let is_text = row.get_str("IS_TEXT") == Some("Y");
                Some(Sensor { name: row.get_str("SENSOR")?.into(), unit: row.get_str("UNIT").map(Into::into), is_text, read: DataType::Utf8 })
            })
            .collect();
        let sensors = &sensors;
        let one = |table: String| -> BoxFuture<'_, Result<(), String>> {
            Box::pin(async move { process_with_default_retry(self.ctx.shutdown.token(), || self.load_table(&table, sensors)).await })
        };
        let names = tables.rows.iter().filter_map(|row| row.get_str("TABLE_NAME").map(str::to_uppercase));
        try_join_all(names.map(one)).await.map(drop)
    }

    async fn load_table(&self, table: &str, known: &[Sensor]) -> Result<(), String> {
        let columns = self.known.get_or_fetch(table, || self.columns_of(table)).await?;
        let sensors = Sensor::of_table(known, &columns);
        if sensors.is_empty() {
            // Usual: not every recorder is fitted with everything.
            tracing::debug!(table, "no sensors of this recorder are in the table, skipping it");
            return Ok(());
        }
        let size = seconds_per_page(sensors.len());
        let mut memory = self.memory(bytes_of(sensors.len(), size.min(USUAL_SECONDS.load(Ordering::Relaxed)))).await?;
        let mut page = self.read(table, &sensors, size, None, &mut memory).await?;
        let mut last = None;
        while let Some((from, to)) = page.span() {
            if last >= Some(to) {
                return Err(format!("{table}: the page after second {last:?} ends with second {to}"));
            }
            last = Some(to);
            let is_last = page.seconds.len() < size;
            let write = self.write(table, &sensors, page, (from, to));
            if is_last {
                return write.await;
            }
            let need = bytes_of(sensors.len(), size);
            // Without memory for two pages, one comes after the other.
            (page, memory) = if let Some(mut next) = memory_budget::reserve_now(need) {
                (tokio::try_join!(self.read(table, &sensors, size, last, &mut next), write)?.0, next)
            } else {
                write.await?;
                drop(memory);
                let mut next = self.memory(need).await?;
                (self.read(table, &sensors, size, last, &mut next).await?, next)
            };
        }
        Ok(())
    }

    /// An error if the run is being stopped: the flight must not count as loaded then.
    async fn memory(&self, bytes: u64) -> Result<Held, String> {
        let held = if self.ctx.shutdown.is_shutting_down() { None } else { memory_budget::reserve(bytes, &self.ctx.shutdown).await };
        held.ok_or_else(|| flow::CANCELLED.into())
    }

    async fn columns_of(&self, table: &str) -> Result<TableColumns, String> {
        let found = self.ctx.metadata_limiter.run(self.source.extract(queries::COLUMNS_OF, &[table])).await?;
        let mut columns = TableColumns::default();
        for row in &found.rows {
            if let (Some(name), Some(ty)) = (row.get_str("COLUMN_NAME"), row.get_str("DATA_TYPE")) {
                columns.columns.push(name.to_uppercase());
                columns.data_types.push(ty.into());
            }
        }
        Ok(columns)
    }

    async fn read(&self, table: &str, sensors: &[Sensor], size: usize, after: Option<i64>, memory: &mut Held) -> Result<Page, String> {
        let mut binds = vec![BindValue::Int(self.keys.flight_id)];
        binds.extend(after.map(BindValue::Int));
        let binds = &binds;
        let parts = sensors.chunks(SENSORS_PER_QUERY).map(|some| async move {
            let names: Vec<&str> = some.iter().map(|s| s.name.as_str()).collect();
            let fields = std::iter::once(Field::new("second", DataType::Int64, false)).chain(some.iter().map(|s| Field::new(&s.name, s.read.clone(), true)));
            let layout = Layout::default().with_table_columns(fields.collect());
            let sql = queries::seconds(table, &names, size, after.is_none());
            self.ctx.col_batch_limiter.run(self.source.extract_columns(&sql, binds, &layout)).await
        });
        let page = Page::of(&try_join_all(parts).await?).map_err(|e| format!("{table}: {e}"))?;
        memory.resize(bytes_of(sensors.len(), page.seconds.len()));
        USUAL_SECONDS.store((USUAL_SECONDS.load(Ordering::Relaxed) * 15 + page.seconds.len()).div_ceil(16), Ordering::Relaxed);
        Ok(page)
    }

    async fn write(&self, table: &str, sensors: &[Sensor], page: Page, (from, to): (i64, i64)) -> Result<(), String> {
        let (all, keys) = (sensors.to_vec(), self.keys.clone());
        let arrange = tokio::task::spawn_blocking(flow::same_step_blocking(move || page.rows(&all, &keys)));
        let rows = flow::measure(Step::Arrange, "", READINGS, async { arrange.await.map_err(|e| format!("{table}: arranging the readings failed: {e}"))? }).await?;
        self.stores.write(READINGS, &format!("{}|{table}|{from}-{to}", self.keys.flight_key), &rows).await
    }
}

/// In ClickHouse a sensor without a unit has `-`: a column of few texts is faster without NULL.
pub fn without_empty_units(rows: &RecordBatch) -> Result<RecordBatch, String> {
    let units: StringArray = rows.column(3).as_string::<i32>().iter().map(|unit| Some(unit.unwrap_or("-"))).collect();
    let mut columns = rows.columns().to_vec();
    columns[3] = Arc::new(units);
    RecordBatch::try_new(rows.schema(), columns).map_err(|e| format!("{READINGS}: {e}"))
}
