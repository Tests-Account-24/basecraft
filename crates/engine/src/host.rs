//! Describes the database to the calculation engine (design functions,
//! ExecuteSQL, GetNthRecord…).

use std::collections::BTreeSet;

use calc::schema as cs;
use fmp12::layouts::{Layout, LayoutObject, field_flags, kind};
use fmp12::schema::{DataType, FieldKind};
use fmp12::valuelists::Source;
use fmstore::layouts::shown_repetitions;

use crate::Database;

fn data_type(d: DataType) -> cs::DataType {
    match d {
        DataType::Number => cs::DataType::Number,
        DataType::Date => cs::DataType::Date,
        DataType::Time => cs::DataType::Time,
        DataType::Timestamp => cs::DataType::Timestamp,
        DataType::Container => cs::DataType::Container,
        _ => cs::DataType::Text,
    }
}

/// FieldStyle's word for a field object's control style.
fn field_style(o: &LayoutObject) -> &'static str {
    match o.display {
        0 if o.field_flags & field_flags::FO_SCROLL_BAR != 0 => "Scrolling",
        1 => "Popuplist",
        2 => "Popupmenu",
        3 => "Checkbox",
        4 => "RadioButton",
        6 => "Calendar",
        _ => "Standard",
    }
}

impl Database {
    /// The objects of `s`'s layouts, which [`Self::calc_schema`] leaves out
    /// (GetNextSerialValue and ExecuteSQL do not need them).
    pub(crate) fn describe_objects(&self, s: &mut cs::Schema) {
        for d in &mut s.layouts {
            if let Some(l) = self.layouts.iter().find(|l| l.id as u64 == d.id) {
                // A popover is listed inside its button (LAY-02 §2.9).
                let held: BTreeSet<u64> = (l.objects.iter())
                    .filter(|o| o.kind == kind::POPOVER_BUTTON)
                    .filter_map(|o| o.popover)
                    .collect();
                let top = |o: &&LayoutObject| o.parent.is_none() && !held.contains(&o.id);
                // Back to front (LAY-02 §2.9; LayoutObjectNames).
                d.objects = (l.objects.iter().rev().filter(top))
                    .map(|o| self.describe_object(l, &held, o, 0))
                    .collect();
            }
        }
    }

    fn describe_object(
        &self,
        l: &Layout,
        held: &BTreeSet<u64>,
        o: &LayoutObject,
        depth: usize,
    ) -> cs::LayoutObject {
        let mine = |x: &LayoutObject| match held.contains(&x.id) {
            true => o.kind == kind::POPOVER_BUTTON && o.popover == Some(x.id),
            false => x.parent == Some(o.id),
        };
        let field = o.field.and_then(|(to, f, _)| {
            let to = (to & 0xFFF) as u32;
            let name = &self.occurrences.iter().find(|x| x.id == to)?.name;
            Some(format!(
                "{name}::{}",
                self.table_of(to)?.field(f as u32)?.name
            ))
        });
        let list = o.value_list.filter(|_| o.field.is_some());
        let b = l.absolute(o);
        // Back to front; panels and segments first to last (LAY-02 §2.9).
        // (A damaged file may hold an object that is its own parent.)
        let mut children: Vec<cs::LayoutObject> = (l.objects.iter())
            .filter(|x| depth < 32 && x.id != o.id && mine(x))
            .map(|x| self.describe_object(l, held, x, depth + 1))
            .collect();
        if !fmp12::layouts::in_order(o.kind) {
            children.reverse();
        }
        cs::LayoutObject {
            name: o.name.clone(),
            field,
            bounds: [b.left, b.top, b.right, b.bottom],
            rotation: fmstore::themes::style_rotation(&o.style_raw) as f64 / 10.0,
            style: field_style(o).into(),
            value_list: list
                .and_then(|id| self.value_lists.iter().find(|v| v.id == id))
                .map_or(String::new(), |v| v.name.clone()),
            repetitions_shown: u32::from(shown_repetitions(o.repetitions).0),
            vertical: !shown_repetitions(o.repetitions).1,
            is_group: matches!(
                o.kind,
                8 | kind::PORTAL
                    | kind::TAB_CONTROL
                    | kind::TAB_PANEL
                    | kind::POPOVER_BUTTON
                    | kind::POPOVER
                    | kind::SLIDE_CONTROL
                    | kind::SLIDE_PANEL
                    | kind::BUTTON_BAR
            ),
            children,
        }
    }

    /// Schema description for calc's design functions.
    pub fn calc_schema(&self, file: &str) -> cs::Schema {
        let to_name = |id: u32| {
            self.occurrences
                .iter()
                .find(|o| o.id == id)
                .map_or(String::new(), |o| o.name.clone())
        };
        let field_name = |to: u32, f: u32| {
            self.table_of(to)
                .and_then(|t| t.field(f))
                .map_or(String::new(), |f| f.name.clone())
        };
        let base_table = |t: &crate::Table| cs::BaseTable {
            id: t.id as u64,
            name: t.name.clone(),
            comment: String::new(),
            fields: t
                .fields
                .iter()
                .map(|f| cs::Field {
                    id: f.id as u64,
                    name: f.name.clone(),
                    storage: match f.kind {
                        FieldKind::Summary => cs::Storage::Summary,
                        _ if f.def.global() => cs::Storage::Global,
                        FieldKind::Calculated if f.def.stored() => cs::Storage::StoredCalc,
                        FieldKind::Calculated => cs::Storage::UnstoredCalc,
                        _ => cs::Storage::Standard,
                    },
                    data_type: data_type(f.data_type),
                    indexed: f.def.indexing() != fmp12::schema::Indexing::None,
                    repetitions: f.def.max_repetitions().max(1) as u32,
                    comment: f.def.comment.clone(),
                    // GetNextSerialValue (REC-06 §2.3): the value
                    // in memory, advanced by each assignment.
                    next_serial: (f.def.auto_serial() && !f.def.global())
                        .then(|| f.def.serial_next.clone()),
                    ..Default::default()
                })
                .collect(),
        };
        cs::Schema {
            file: file.to_string(),
            base_tables: self.tables.iter().map(base_table).collect(),
            external_tables: self
                .external
                .values()
                .flatten()
                .flat_map(|d| &d.tables)
                .map(base_table)
                .collect(),
            occurrences: self
                .occurrences
                .iter()
                .map(|o| cs::Occurrence {
                    // As FileMaker writes it (CAL-20 §2.2, 1065089).
                    id: 0x10_4000 | u64::from(o.id),
                    name: o.name.clone(),
                    base_table: self
                        .table(o.base_table)
                        .map_or(String::new(), |t| t.name.clone()),
                    table: o.base_table.into(),
                    ..Default::default()
                })
                .collect(),
            relationships: self
                .relationships
                .iter()
                .map(|r| cs::Relationship {
                    left: to_name(r.left),
                    right: to_name(r.right),
                    criteria: r
                        .predicates
                        .iter()
                        .map(|p| {
                            (
                                field_name(r.left, p.left_field),
                                p.op.symbol().replace('×', "x"),
                                field_name(r.right, p.right_field),
                            )
                        })
                        .collect(),
                    left_options: cs::RelOptions {
                        create: r.left_cascade_create(),
                        delete: r.left_cascade_delete(),
                        sorted: !r.left_sort.is_empty(),
                    },
                    right_options: cs::RelOptions {
                        create: r.right_cascade_create(),
                        delete: r.right_cascade_delete(),
                        sorted: !r.right_sort.is_empty(),
                    },
                })
                .collect(),
            layouts: self
                .layouts
                .iter()
                .filter(|l| !l.is_folder() && (l.is_separator() || l.table_occurrence != 0))
                // FileMaker 26: those of no access are left out.
                .filter(|l| self.layout_access(l.id) != fmp12::security::NO_ACCESS)
                .map(|l| cs::Layout {
                    id: l.id as u64,
                    name: l.name.clone(),
                    occurrence: to_name((l.table_occurrence & 0xFFF) as u32),
                    // [`Self::describe_objects`].
                    objects: Vec::new(),
                })
                .collect(),
            scripts: self
                .scripts
                .iter()
                // One of no access is not listed.
                .filter(|(id, _)| self.script_access(*id) != fmp12::security::NO_ACCESS)
                .map(|(id, name)| cs::Named {
                    id: *id as u64,
                    name: name.clone(),
                })
                .collect(),
            value_lists: self
                .value_lists
                .iter()
                .map(|v| cs::ValueList {
                    id: v.id as u64,
                    name: v.name.clone(),
                    // Read when asked for (ValueListItems).
                    items: Vec::new(),
                    source: match &v.source {
                        Source::Custom(_) => "Custom",
                        Source::Field {
                            related_from: Some(_),
                            ..
                        } => "Related",
                        Source::Field { .. } => "Field",
                        Source::External { .. } => "External",
                        Source::Unknown(_) => "",
                    }
                    .into(),
                })
                .collect(),
        }
    }

    /// Rows of an occurrence's table for ExecuteSQL (CAL-41a §2.1: a base
    /// table's name is not one): the columns that are not `read` are empty.
    pub fn calc_rows(&self, table: &str, read: &dyn Fn(&str) -> bool) -> Option<cs::Rows> {
        let same = |o: &&fmp12::graph::TableOccurrence| o.name.eq_ignore_ascii_case(table);
        let t = self.table(self.occurrences.iter().find(same)?.base_table)?;
        // FileMaker 26: a table with no view right and a field with no
        // access do not exist here, and hidden records give no row.
        if self.unseen_table(t.id) {
            return None;
        }
        let fields: Vec<&crate::Field> = (t.fields.iter())
            .filter(|f| !self.refuses(t.id, f.id))
            .collect();
        let read: Vec<bool> = fields.iter().map(|f| read(&f.name)).collect();
        let mut records: Vec<usize> = (0..t.records.len()).collect();
        self.retain_viewable(t.id, &mut records);
        let _held = calc::hold(records.len() * fields.len() * size_of::<calc::Value>());
        let ids = |r: &usize| {
            let r = &t.records[*r];
            [u64::from(r.id), u64::from(r.modifications)]
        };
        Some(cs::Rows {
            columns: fields.iter().map(|f| f.name.clone()).collect(),
            ids: Some(records.iter().map(ids).collect()),
            rows: records
                .into_iter()
                .map(|r| {
                    fields
                        .iter()
                        .zip(&read)
                        .map(|(f, read)| match read {
                            true => self.text_kept(t.id, r, f, 1, None),
                            false => calc::Value::empty(),
                        })
                        .collect()
                })
                .collect(),
        })
    }
}
