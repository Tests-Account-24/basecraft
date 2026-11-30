//! FND-01 / FND-04 / FND-05 over a file: [`StoreTable`] is fmfind's
//! [`Table`] for one base table, read once from the file.
//!
//! - Field names are matched without case; a calculation or summary has
//!   its result type, a container reads as text.
//! - The index language is the field's W3 (SCH-03), *Par défaut* when it
//!   names none.
//! - Globals are [`Table::global`] (their criteria do not count, FND-01).
//!
//! ponytail: unstored calculations read as stored (empty); fmformula would
//! have to compute them (FND-03 §2.6).

use std::collections::HashMap;

use fmfind::{FieldType, Language, RecordId, Table};
use fmlocale::LocaleElements;

use crate::fields::{DataType, read_fields};
use crate::occurrences::GraphError;
use crate::records::RecordError;
use crate::relations::{TableData, table_data};

/// One base table as fmfind sees it.
pub struct StoreTable {
    locale: &'static LocaleElements,
    /// Lower-case name → (field id, type, language).
    fields: HashMap<String, (u16, FieldType, Language)>,
    /// Field id → name, as stored.
    names: HashMap<u32, String>,
    data: TableData,
}

impl StoreTable {
    /// Table `table` of `file`, read with `locale`.
    pub fn read(
        file: &[u8],
        table: u32,
        locale: &'static LocaleElements,
    ) -> Result<Self, RecordError> {
        let data = table_data(file, table).map_err(|e| match e {
            GraphError::Record(e) => e,
            _ => RecordError::NoTable(table),
        })?;
        let mut fields = HashMap::new();
        let mut names = HashMap::new();
        for (id, f) in read_fields(file, table)?.fields {
            let (Some(d), Ok(fid)) = (f.definition, u16::try_from(id)) else {
                continue;
            };
            let ty = match d.data_type() {
                Some(DataType::Number) => FieldType::Number,
                Some(DataType::Date) => FieldType::Date,
                Some(DataType::Time) => FieldType::Time,
                Some(DataType::Timestamp) => FieldType::Timestamp,
                _ => FieldType::Text,
            };
            let lang = d.options().index_lang().lang().unwrap_or(Language::Default);
            fields.insert(f.name.to_lowercase(), (fid, ty, lang));
            names.insert(id, f.name);
        }
        Ok(Self {
            locale,
            fields,
            names,
            data,
        })
    }

    /// The name of field `id`.
    pub fn name(&self, id: u32) -> Option<&str> {
        self.names.get(&id).map(String::as_str)
    }
}

impl Table for StoreTable {
    fn records(&self) -> Vec<RecordId> {
        self.data
            .records
            .iter()
            .map(|r| RecordId::from(r.0))
            .collect()
    }

    fn field(&self, name: &str) -> Option<(FieldType, Language)> {
        self.fields.get(&name.to_lowercase()).map(|f| (f.1, f.2))
    }

    fn value(&self, record: RecordId, field: &str) -> String {
        let Some(&(fid, ..)) = self.fields.get(&field.to_lowercase()) else {
            return String::new();
        };
        if let Some(g) = self.data.globals.get(&fid) {
            return g.clone();
        }
        let recs = &self.data.records;
        u32::try_from(record)
            .ok()
            .and_then(|id| recs.binary_search_by_key(&id, |r| r.0).ok())
            .and_then(|i| recs[i].1.fields.get(&fid)?.get(&1).cloned())
            .unwrap_or_default()
    }

    fn locale(&self) -> &'static LocaleElements {
        self.locale
    }

    fn global(&self, name: &str) -> bool {
        self.fields
            .get(&name.to_lowercase())
            .is_some_and(|f| self.data.globals.contains_key(&f.0))
    }
}
