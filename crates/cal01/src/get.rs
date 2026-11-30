//! CAL-33 and CAL-36 v1.0, SCR-11 §2.7: the `Get` parameters of scripts, records,
//! layouts and windows. Their values come from [`crate::Context::get`];
//! this table holds their result type and their value outside a script.

use crate::Value;

/// `(name, numeric, default)`. `RecordNumber` and `RecordID` are observed
/// numbers (CAL-33 v1.1 §5, CAL-16 T01). 🔸 The other result types were
/// not observed (CAL-33 §5, CAL-36 §5): counts, numbers, states and ids are numbers,
/// names and the script parameter and result are text. The defaults are
/// the Data Viewer's, outside any script (CAL-36 §2.2); record, layout and
/// window values have no default without a database.
const PARAMS: &[(&str, bool, &str)] = &[
    ("ScriptParameter", false, ""),
    ("ScriptName", false, ""),
    ("ScriptResult", false, ""),
    ("LastError", true, "0"),
    ("LastMessageChoice", true, "0"),
    ("ScriptAnimationState", true, "0"),
    ("TransactionOpenState", true, "0"),
    ("AllowAbortState", true, "1"),
    ("ErrorCaptureState", true, "0"),
    ("RecordNumber", true, ""),
    ("RecordID", true, ""),
    ("FoundCount", true, ""),
    ("TotalRecordCount", true, ""),
    ("RecordOpenState", true, ""),
    ("RecordOpenCount", true, ""),
    ("RecordModificationCount", true, ""),
    ("LayoutName", false, ""),
    ("LayoutNumber", true, ""),
    ("LayoutTableName", false, ""),
    ("WindowName", false, ""),
    ("WindowMode", true, ""),
    // SCR-11 §2.7 (🔸 types: the count and numbers are numbers).
    ("LayoutCount", true, ""),
    ("ActiveFieldName", false, ""),
    ("ActiveRepetitionNumber", true, ""),
    ("ActivePortalRowNumber", true, ""),
    ("ActiveLayoutObjectName", false, ""),
];

fn find(param: &str) -> Option<&'static (&'static str, bool, &'static str)> {
    PARAMS.iter().find(|p| p.0.eq_ignore_ascii_case(param))
}

/// A parameter's value outside any script; empty for the parameters of
/// other milestones.
pub fn get_default(param: &str) -> Value {
    typed(param, Value::Text(find(param).map_or("", |p| p.2).into()))
}

/// A context's value with the parameter's result type: an integer given
/// as text becomes a number for a numeric parameter.
pub(crate) fn typed(param: &str, v: Value) -> Value {
    match (find(param), &v) {
        (Some((_, true, _)), Value::Text(s)) => match s.trim().parse::<i64>() {
            Ok(i) => Value::number(cal02::Number::from_i64(i)),
            Err(_) => v,
        },
        _ => v,
    }
}
