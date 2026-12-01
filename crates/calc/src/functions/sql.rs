//! ExecuteSQL / ExecuteSQLe on the clean-room `cal01::sql` (CAL-41a,
//! CAL-41b). This module only adapts the host: tables come from
//! [`Context::rows`](crate::Context::rows), typed by the schema's fields,
//! and the system tables from [`Context::schema`](crate::Context::schema).

use std::cell::RefCell;
use std::sync::Arc;

use super::builtin_get;
use super::json::to_cal01;
use crate::Context;
use crate::error::EvalError;
use crate::eval::{Evaluator, R};
use crate::schema::{DataType, Schema, Storage};
use crate::value::{Value, current_locale};
use cal01::design::{self as d, Design};

fn type_name(t: DataType) -> &'static str {
    match t {
        DataType::Text => "Text",
        DataType::Number => "Number",
        DataType::Date => "Date",
        DataType::Time => "Time",
        DataType::Timestamp => "Timestamp",
        DataType::Container => "Container",
    }
}

/// The schema as the system tables read it.
struct SchemaDesign {
    schema: Arc<Schema>,
    file: String,
}

impl Design for SchemaDesign {
    fn file_name(&self) -> String {
        self.file.clone()
    }
    fn database_names(&self) -> Vec<String> {
        vec![self.file.clone()]
    }
    fn window_names(&self) -> Vec<String> {
        Vec::new()
    }
    fn context_occurrence(&self) -> Option<u32> {
        None
    }
    fn tables(&self) -> Vec<d::BaseTable> {
        let s = &self.schema;
        s.base_tables
            .iter()
            .map(|t| d::BaseTable {
                id: t.id as u32,
                name: t.name.clone(),
                comment: t.comment.clone(),
            })
            .collect()
    }
    fn occurrences(&self) -> Vec<d::Occurrence> {
        let s = &self.schema;
        s.occurrences
            .iter()
            .map(|o| d::Occurrence {
                id: o.id as u32,
                name: o.name.clone(),
                table: s.base_table(&o.base_table).map_or(0, |t| t.id as u32),
                file: o.source.clone(),
            })
            .collect()
    }
    fn fields(&self, table: u32) -> Vec<d::Field> {
        let s = &self.schema;
        let Some(t) = s.base_tables.iter().find(|t| t.id as u32 == table) else {
            return Vec::new();
        };
        t.fields
            .iter()
            .map(|f| d::Field {
                id: f.id as u32,
                name: f.name.clone(),
                kind: match f.storage {
                    Storage::StoredCalc => "StoredCalc",
                    Storage::UnstoredCalc => "UnstoredCalc",
                    Storage::Summary => "Summary",
                    Storage::Global => "Global",
                    _ => "Standard",
                }
                .into(),
                data_type: type_name(f.data_type).into(),
                indexed: f.indexed,
                repetitions: f.repetitions,
                comment: f.comment.clone(),
            })
            .collect()
    }
    fn layouts(&self) -> Vec<d::Layout> {
        Vec::new()
    }
    fn layout_objects(&self, _layout: u32) -> Vec<d::LayoutObject> {
        Vec::new()
    }
    fn scripts(&self) -> Vec<(u32, String)> {
        Vec::new()
    }
    fn value_lists(&self) -> Vec<(u32, String)> {
        Vec::new()
    }
    fn value_list_items(&self, _id: u32) -> Vec<String> {
        Vec::new()
    }
    fn relationships(&self) -> Vec<d::Relationship> {
        Vec::new()
    }
}

/// A calc host seen as a cal01 context: only what `cal01::sql` reads.
struct SqlHost<'a> {
    ctx: RefCell<&'a mut dyn Context>,
    design: Option<SchemaDesign>,
    now: cal01::Value,
}

impl cal01::Context for SqlHost<'_> {
    fn field(&self, _table: Option<&str>, _name: &str) -> Result<cal01::Value, u32> {
        Err(102)
    }
    fn variable(&self, _name: &str, _rep: i64) -> cal01::Value {
        cal01::Value::empty()
    }
    fn set_variable(&mut self, _name: &str, _rep: i64, _value: cal01::Value) {}
    fn current_year(&self) -> i32 {
        2000
    }
    fn get(&self, param: &str) -> cal01::Value {
        if param == "CurrentTimestamp" {
            return self.now.clone();
        }
        cal01::get_default(param)
    }
    fn design(&self) -> Option<&dyn Design> {
        self.design.as_ref().map(|d| d as &dyn Design)
    }
    /// All records of the occurrence's table, each column typed by its
    /// field (text when the schema does not know it).
    fn sql_table(&self, name: &str) -> Option<cal01::SqlTable> {
        let rows = self.ctx.borrow_mut().rows(name).ok()?;
        let table = self.design.as_ref().and_then(|d| {
            let s = &d.schema;
            s.occurrence_table(name).or_else(|| s.base_table(name))
        });
        let ty = |c: &str| {
            table
                .and_then(|t| t.field(c))
                .map_or("Text", |f| type_name(f.data_type))
        };
        Some(cal01::SqlTable {
            columns: rows
                .columns
                .iter()
                .map(|c| (c.clone(), ty(c).to_string()))
                .collect(),
            rows: rows
                .rows
                .iter()
                .map(|r| r.iter().map(to_cal01).collect())
                .collect(),
        })
    }
}

fn run(ev: &mut Evaluator, a: &[Value]) -> Result<String, cal01::SqlError> {
    let ctx = &mut *ev.ctx;
    let design = ctx.schema("").map(|schema| {
        let file = ctx
            .get("FileName")
            .map(|v| v.to_text())
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| schema.file.clone());
        SchemaDesign { schema, file }
    });
    let now = ctx
        .get("CurrentTimestamp")
        .or_else(|| builtin_get("CurrentTimestamp"))
        .map_or_else(cal01::Value::empty, |v| to_cal01(&v));
    let host = SqlHost {
        ctx: RefCell::new(ctx),
        design,
        now,
    };
    let args: Vec<cal01::Value> = a[3..].iter().map(to_cal01).collect();
    cal01::sql::execute(
        &a[0].to_text(),
        &a[1].to_text(),
        &a[2].to_text(),
        &args,
        &host,
        current_locale(),
    )
}

/// ExecuteSQL ( query ; fieldSeparator ; rowSeparator { ; arguments... } ):
/// an error is `?` with the FQL error's code (CAL-41a §2.7).
pub fn execute_sql(ev: &mut Evaluator, a: &[Value]) -> R {
    run(ev, a)
        .map(Value::Text)
        .map_err(|e| EvalError::new(e.code, e.text()))
}

/// ExecuteSQLe: an error gives its `? ERROR: …` message.
pub fn execute_sql_e(ev: &mut Evaluator, a: &[Value]) -> R {
    Ok(Value::Text(run(ev, a).unwrap_or_else(|e| e.text())))
}
