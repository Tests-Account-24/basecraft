//! Function registry and the logic/aggregate functions that need
//! unevaluated arguments.

mod crypt;
mod datetime;
mod design;
mod encode;
pub(crate) mod host;
mod jp;
mod json;
mod number;
mod sql;
mod system;
mod text;

pub use datetime::{builtin_get, set_user_name};
pub use json::to_cal01;
pub use system::{
    APPLICATION_VERSION, fm_folder, fm_path, nic_addresses, set_application_language,
    set_encryption_state, set_page, set_use_system_formats, use_system_formats, utc_offset_secs,
};

use crate::ast::Expr;
use crate::error::{EvalError, code};
use crate::eval::{Evaluator, R, to_index};
use crate::num::{self, Num, Precision};
use crate::value::{Container, Value};

pub type EagerFn = fn(&mut Evaluator, &[Value]) -> R;
pub type LazyFn = fn(&mut Evaluator, &[Expr]) -> R;

pub enum Imp {
    /// Arguments are evaluated first; any error propagates.
    Eager(EagerFn),
    /// Receives the argument expressions (short-circuit, field references).
    Lazy(LazyFn),
    /// Arguments are evaluated first, then the clean-room `cal01` runs it.
    Cal01,
}

pub struct Func {
    pub name: &'static str,
    pub min: usize,
    pub max: usize,
    pub imp: Imp,
}

/// No maximum number of parameters.
pub const N: usize = usize::MAX;

const fn e(name: &'static str, min: usize, max: usize, f: EagerFn) -> Func {
    Func {
        name,
        min,
        max,
        imp: Imp::Eager(f),
    }
}

const fn c(name: &'static str, min: usize, max: usize) -> Func {
    Func {
        name,
        min,
        max,
        imp: Imp::Cal01,
    }
}

const fn l(name: &'static str, min: usize, max: usize, f: LazyFn) -> Func {
    Func {
        name,
        min,
        max,
        imp: Imp::Lazy(f),
    }
}

/// Every implemented function. Names listed in the reference but missing
/// here parse fine and evaluate to error 1223 (not implemented).
pub static FUNCTIONS: &[Func] = &[
    // logic
    l("If", 2, 3, if_),
    l("Case", 2, N, case),
    l("Choose", 2, N, choose),
    l("Let", 2, 2, let_),
    l("While", 4, 4, while_),
    l("Evaluate", 1, 2, evaluate),
    l("EvaluationError", 1, 1, evaluation_error),
    l("IsEmpty", 1, 1, is_empty),
    l("IsValid", 1, 1, is_valid),
    e("IsValidExpression", 1, 1, is_valid_expression),
    l("SetPrecision", 2, 2, set_precision),
    l("SetRecursion", 2, 2, set_recursion),
    l("Get", 1, 1, get),
    // fields and repetitions
    e("GetField", 1, 1, get_field),
    l("GetFieldName", 1, 1, get_field_name),
    l("GetRepetition", 2, 2, get_repetition),
    l("Extend", 1, 1, extend),
    l("Last", 1, 1, last),
    // aggregates
    l("Sum", 1, N, sum),
    l("Average", 1, N, average),
    l("Count", 1, N, count),
    l("Min", 1, N, min),
    l("Max", 1, N, max),
    l("StDev", 1, N, stdev),
    l("StDevP", 1, N, stdevp),
    l("Variance", 1, N, variance),
    l("VarianceP", 1, N, variancep),
    l("List", 1, N, list),
    l("NPV", 2, 2, npv),
    // number
    c("Abs", 1, 1),
    c("Acos", 1, 1),
    c("Asin", 1, 1),
    c("Atan", 1, 1),
    c("Ceiling", 1, 1),
    c("Combination", 2, 2),
    c("Cos", 1, 1),
    c("Degrees", 1, 1),
    c("Div", 2, 2),
    c("Exp", 1, 1),
    c("Factorial", 1, 2),
    c("Floor", 1, 1),
    c("FV", 3, 3),
    c("Int", 1, 1),
    c("Lg", 1, 1),
    c("Ln", 1, 1),
    c("Log", 1, 1),
    e("Mod", 2, 2, number::modulo),
    e("Pi", 0, 0, number::pi),
    c("PMT", 3, 3),
    c("PV", 3, 3),
    c("Radians", 1, 1),
    e("Random", 0, 0, number::random),
    c("RGB", 3, 3),
    c("Round", 2, 2),
    c("Sign", 1, 1),
    c("Sin", 1, 1),
    c("Sqrt", 1, 1),
    c("Tan", 1, 1),
    c("Truncate", 2, 2),
    // text
    c("Char", 1, 1),
    c("Code", 1, 1),
    c("Exact", 2, 2),
    c("Filter", 2, 2),
    c("FilterValues", 2, 2),
    c("GetValue", 2, 2),
    e("Hiragana", 1, 1, jp::hiragana),
    e("Katakana", 1, 1, jp::katakana),
    c("Left", 2, 2),
    c("LeftValues", 2, 2),
    c("LeftWords", 2, 2),
    e("Length", 1, 1, text::length),
    c("Lower", 1, 1),
    c("Middle", 3, 3),
    c("MiddleValues", 3, 3),
    c("MiddleWords", 3, 3),
    c("PatternCount", 2, 2),
    c("Position", 4, 4),
    e("Proper", 1, 1, text::proper),
    c("Quote", 1, 1),
    c("Replace", 4, 4),
    c("Right", 2, 2),
    c("RightValues", 2, 2),
    c("RightWords", 2, 2),
    e("RomanHankaku", 1, 1, text::roman_hankaku),
    e("RomanZenkaku", 1, 1, text::roman_zenkaku),
    c("SerialIncrement", 2, 2),
    e("SortValues", 1, 3, text::sort_values),
    l("Substitute", 2, N, text::substitute),
    e("Trim", 1, 1, text::trim),
    e("TrimAll", 3, 3, text::trim_all),
    c("UniqueValues", 1, 3),
    c("Upper", 1, 1),
    c("ValueCount", 1, 1),
    c("WordCount", 1, 1),
    // styled text
    c("TextColor", 2, 2),
    c("TextColorRemove", 1, 2),
    c("TextFont", 2, 3),
    c("TextFontRemove", 1, 3),
    c("TextFormatRemove", 1, 1),
    c("TextSize", 2, 2),
    c("TextSizeRemove", 1, 2),
    c("TextStyleAdd", 2, 2),
    c("TextStyleRemove", 2, 2),
    // date and time
    e("Date", 3, 3, datetime::date),
    e("Day", 1, 1, datetime::day),
    e("DayName", 1, 1, datetime::day_name),
    e("DayNameJ", 1, 1, datetime::day_name_j),
    e("DayOfWeek", 1, 1, datetime::day_of_week),
    e("DayOfYear", 1, 1, datetime::day_of_year),
    e("Hour", 1, 1, datetime::hour),
    e("Minute", 1, 1, datetime::minute),
    e("Month", 1, 1, datetime::month),
    e("MonthName", 1, 1, datetime::month_name),
    e("Seconds", 1, 1, datetime::seconds),
    e("Time", 3, 3, datetime::time),
    e("Timestamp", 2, 2, datetime::timestamp),
    e("WeekOfYear", 1, 1, datetime::week_of_year),
    e("WeekOfYearFiscal", 2, 2, datetime::week_of_year_fiscal),
    e("Year", 1, 1, datetime::year),
    // conversion
    e("GetAsBoolean", 1, 1, get_as_boolean),
    e("GetAsDate", 1, 1, datetime::get_as_date),
    c("GetAsNumber", 1, 1),
    e("GetAsText", 1, 1, get_as_text),
    e("GetAsTime", 1, 1, datetime::get_as_time),
    e("GetAsTimestamp", 1, 1, datetime::get_as_timestamp),
    c("GetAsURLEncoded", 1, 1),
    // encoding and crypto
    c("Base64Decode", 1, 2),
    c("Base64Encode", 1, 1),
    c("Base64EncodeRFC", 2, 2),
    c("HexDecode", 1, 2),
    c("HexEncode", 1, 1),
    c("CryptDigest", 2, 2),
    e("CryptAuthCode", 3, 3, encode::crypt_auth_code),
    c("TextEncode", 3, 3),
    c("TextDecode", 2, 2),
    // JSON
    l("JSONSetElement", 2, N, json::set_element),
    e("JSONGetElement", 2, 2, json::get_element),
    e("JSONGetElementType", 2, 2, json::get_element_type),
    e("JSONDeleteElement", 2, 2, json::delete_element),
    e("JSONListKeys", 2, 2, json::list_keys),
    e("JSONListValues", 2, 2, json::list_values),
    e("JSONFormatElements", 1, 1, json::format_elements),
    e("JSONMakeArray", 3, 3, json::make_array),
    e("JSONParse", 1, 1, json::json_parse),
    e("JSONParsedState", 1, 1, json::json_parsed_state),
    e("JSONValueExists", 3, 3, json::value_exists),
    e("JSONValueCount", 3, 3, json::value_count),
    e("JSONAnyValuesExist", 3, 3, json::any_values_exist),
    e("JSONRemoveValues", 3, 3, json::remove_values),
    e("JSONUniqueValues", 2, 2, json::unique_values),
    // styled text as HTML/SVG
    c("GetAsCSS", 1, 1),
    c("GetAsSVG", 1, 1),
    // Japanese
    e("KanaHankaku", 1, 1, jp::kana_hankaku),
    e("KanaZenkaku", 1, 1, jp::kana_zenkaku),
    e("KanjiNumeral", 1, 1, jp::kanji_numeral),
    e("NumToJText", 3, 3, jp::num_to_j_text),
    e("YearName", 2, 2, jp::year_name),
    e("MonthNameJ", 1, 1, jp::month_name_j),
    // encryption and signatures
    e("CryptEncrypt", 2, 2, crypt::crypt_encrypt),
    e("CryptDecrypt", 2, 2, crypt::crypt_decrypt),
    e("CryptEncryptBase64", 2, 2, crypt::crypt_encrypt_base64),
    e("CryptDecryptBase64", 2, 2, crypt::crypt_decrypt_base64),
    e(
        "CryptGenerateSignature",
        4,
        4,
        crypt::crypt_generate_signature,
    ),
    e("CryptVerifySignature", 4, 4, crypt::crypt_verify_signature),
    // SQL
    e("ExecuteSQL", 3, N, sql::execute_sql),
    e("ExecuteSQLe", 3, N, sql::execute_sql_e),
    // design (schema through Context::schema; `c` ones on cal01::design)
    c("BaseTableComment", 2, 2),
    c("BaseTableIDs", 1, 1),
    c("BaseTableNames", 1, 1),
    e("FieldAnnotation", 2, 2, design::field_annotation),
    c("FieldBounds", 3, 3),
    c("FieldComment", 2, 2),
    e("FieldDisplayNames", 2, 2, design::field_display_names),
    c("FieldIDs", 2, 2),
    c("FieldNames", 2, 2),
    c("FieldRepetitions", 3, 3),
    c("FieldStyle", 3, 3),
    c("FieldType", 2, 2),
    l("GetBaseTableName", 1, 1, design::get_base_table_name),
    e("GetFieldsOnLayout", 1, 1, design::get_fields_on_layout),
    e("GetNextSerialValue", 2, 2, design::get_next_serial_value),
    e("GetTableDDL", 2, 2, design::get_table_ddl),
    c("LayoutIDs", 1, 1),
    c("LayoutNames", 1, 1),
    e("LayoutObjectNames", 2, 2, design::layout_object_names),
    e("RelationInfo", 2, 2, design::relation_info),
    c("ScriptIDs", 1, 1),
    c("ScriptNames", 1, 1),
    c("TableIDs", 1, 1),
    c("TableNames", 1, 1),
    c("ValueListIDs", 1, 1),
    c("ValueListItems", 2, 2),
    c("ValueListNames", 1, 1),
    // records (through Context)
    l("GetNthRecord", 2, 2, design::get_nth_record),
    l("GetSummary", 2, 2, design::get_summary),
    l("Lookup", 1, 2, design::lookup),
    l("LookupNext", 2, 2, design::lookup_next),
    e(
        "GetRecordIDsFromFoundSet",
        1,
        2,
        design::get_record_ids_from_found_set,
    ),
    e("Self", 0, 0, design::self_),
    l("Status", 1, 1, design::status),
    // containers, embeddings and paths
    e("GetContainerAttribute", 2, 2, host::get_container_attribute),
    e("GetHeight", 1, 1, host::get_height),
    e("GetWidth", 1, 1, host::get_width),
    e("VerifyContainer", 1, 1, host::verify_container),
    e("CosineSimilarity", 2, 2, host::cosine_similarity),
    e("AddEmbeddings", 2, 2, host::add_embeddings),
    e("SubtractEmbeddings", 2, 2, host::subtract_embeddings),
    e("NormalizeEmbedding", 1, 2, host::normalize_embedding),
    e("GetEmbeddingAsText", 1, 1, host::get_embedding_as_text),
    e("GetEmbeddingAsFile", 1, 2, host::get_embedding_as_file),
    c("ConvertFromFileMakerPath", 2, 2),
    c("ConvertToFileMakerPath", 2, 2),
    // platform and services (Context::host_function; "not available" by default)
    e("Location", 1, 2, host::location),
    e("LocationValues", 1, 2, host::location_values),
    e("GetSensor", 1, 3, host::get_sensor),
    e("RangeBeacons", 1, 4, host::range_beacons),
    e("Furigana", 1, 2, host::furigana),
    e("GetLiveText", 2, 2, host::get_live_text),
    e("GetLiveTextAsJSON", 2, 2, host::get_live_text_as_json),
    e("ReadQRCode", 1, 1, host::read_qr_code),
    e("GetTextFromPDF", 1, 1, host::get_text_from_pdf),
    e("GetThumbnail", 3, 3, host::get_thumbnail),
    e("GetAVPlayerAttribute", 1, 1, host::get_av_player_attribute),
    e("GetAddonInfo", 1, 1, host::get_addon_info),
    e("GetPersistentData", 2, 2, host::get_persistent_data),
    e(
        "ListPersistentDataIDs",
        1,
        1,
        host::list_persistent_data_ids,
    ),
    e(
        "GetLayoutObjectAttribute",
        2,
        4,
        host::get_layout_object_attribute,
    ),
    e(
        "GetLayoutObjectOwnerInfo",
        1,
        1,
        host::get_layout_object_owner_info,
    ),
    e("GetEmbedding", 3, 3, host::get_embedding),
    e("GetTokenCount", 1, 1, host::get_token_count),
    e("ComputeModel", 1, N, host::compute_model),
    e("PredictFromModel", 2, 2, host::predict_from_model),
    e("GetModelAttributes", 1, 1, host::get_model_attributes),
    e("GetRAGSpaceInfo", 1, 2, host::get_rag_space_info),
];

/// The function signatures extracted from FileMaker Pro 26.
pub const REFERENCE: &str = include_str!("../../../../docs/reference/functions.txt");
/// The `Get()` flags extracted from FileMaker Pro 26.
pub const GET_REFERENCE: &str = include_str!("../../../../docs/reference/get_functions.txt");

/// Name part of a reference line: `Left ( text ; n )` -> `Left`.
pub fn reference_name(line: &str) -> &str {
    line.split(|c: char| c == '(' || c.is_whitespace())
        .next()
        .unwrap_or("")
}

pub fn lookup(name: &str) -> Option<&'static Func> {
    // The canonical name (what cal01's parser gives) by hash; any other
    // spelling by a scan.
    static BY_NAME: std::sync::OnceLock<std::collections::HashMap<&'static str, usize>> =
        std::sync::OnceLock::new();
    let map = BY_NAME.get_or_init(|| {
        FUNCTIONS
            .iter()
            .enumerate()
            .map(|(i, f)| (f.name, i))
            .collect()
    });
    match map.get(name) {
        Some(&i) => Some(&FUNCTIONS[i]),
        None => FUNCTIONS.iter().find(|f| f.name.eq_ignore_ascii_case(name)),
    }
}

/// A function calc evaluates beyond cal01's own, for the parser: its
/// name and parameter counts. A reference function not implemented takes
/// any count (error 1223 when evaluated).
pub fn signature(name: &str) -> Option<(&'static str, usize, usize)> {
    if let Some(f) = lookup(name) {
        return Some((f.name, f.min, f.max));
    }
    REFERENCE
        .lines()
        .map(reference_name)
        .find(|n| n.eq_ignore_ascii_case(name))
        .map(|n| (n, 0, N))
}

/// The canonical name of a `Get` parameter of FileMaker Pro 26.
pub fn get_parameter(flag: &str) -> Option<&'static str> {
    GET_REFERENCE
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches("Get")
                .trim()
                .trim_start_matches('(')
                .trim_end_matches(')')
                .trim()
        })
        .find(|k| k.eq_ignore_ascii_case(flag) && *k != "flag")
}

/// Whether `name` is a FileMaker function (implemented or not).
pub fn exists(name: &str) -> bool {
    lookup(name).is_some()
        || REFERENCE
            .lines()
            .any(|l| reference_name(l).eq_ignore_ascii_case(name))
}

pub fn call(ev: &mut Evaluator, name: &str, args: &[Expr]) -> R {
    let Some(f) = lookup(name) else {
        if let Some(c) = ev.ctx.custom_function(name) {
            return ev.call_custom(&c, args);
        }
        let known = REFERENCE
            .lines()
            .any(|l| reference_name(l).eq_ignore_ascii_case(name));
        return Err(if known {
            EvalError::new(
                code::NOT_IMPLEMENTED,
                format!("function {name} is not implemented yet"),
            )
        } else {
            EvalError::new(
                code::NO_SUCH_FUNCTION,
                format!("function {name} does not exist"),
            )
        });
    };
    if args.is_empty() && f.min > 0 {
        return Err(EvalError::new(
            code::OPERAND_EXPECTED,
            format!("{} ( ) needs a parameter", f.name),
        ));
    }
    if args.len() < f.min {
        return Err(EvalError::new(
            code::TOO_FEW_PARAMS,
            format!("too few parameters in {}", f.name),
        ));
    }
    if args.len() > f.max {
        return Err(EvalError::new(
            code::TOO_MANY_PARAMS,
            format!("too many parameters in {}", f.name),
        ));
    }
    let r = match f.imp {
        Imp::Lazy(g) => g(ev, args),
        Imp::Eager(g) => {
            let vals = args
                .iter()
                .map(|a| ev.eval(a))
                .collect::<Result<Vec<_>, _>>()?;
            g(ev, &vals)
        }
        Imp::Cal01 => {
            let vals = args
                .iter()
                .map(|a| ev.eval(a))
                .collect::<Result<Vec<_>, _>>()?;
            cal01(ev, f.name, &vals)
        }
    };
    // Design functions answer a missing file, table, layout, field or
    // value list with empty text, not an error.
    match r {
        Err(e)
            if EMPTY_WHEN_MISSING.contains(&f.name)
                && matches!(
                    e.code,
                    code::FILE_MISSING
                        | code::FIELD_MISSING
                        | code::LAYOUT_MISSING
                        | code::TABLE_MISSING
                ) =>
        {
            Ok(Value::empty())
        }
        r => r,
    }
}

/// `name` on cal01, in the calculation's locale and precision.
fn cal01(ev: &mut Evaluator, name: &str, a: &[Value]) -> R {
    if cal01::design::FUNCTIONS.iter().any(|(n, _)| *n == name) {
        return sql::design(ev, name, a);
    }
    let loc = crate::value::current_locale();
    let mut args: Vec<cal01::Value> = a.iter().map(json::to_cal01).collect();
    // UniqueValues with no `locale` uses the file's language (cal01 takes
    // English), as calc did.
    if name == "UniqueValues" && a.get(2).is_none_or(Value::is_empty) {
        let lang = crate::collate::file_language(loc).name().to_string();
        if args.len() < 2 {
            args.push(cal01::Value::number(num::int(1)));
        }
        args.truncate(2);
        args.push(cal01::Value::Text(lang));
    }
    let out = cal01::call_outcome(name, &args, loc, ev.prec);
    if out.result.is_ok() && out.error != 0 {
        ev.sticky.get_or_insert(EvalError::new(out.error, name));
    }
    match out.result {
        Ok(v) => Ok(from_cal01(v, loc)),
        Err(c) => Err(EvalError::new(c, name)),
    }
}

/// A cal01 value as this engine's: numbers, containers and styled text
/// keep their kind, anything else is its text in `loc`.
pub fn from_cal01(v: cal01::Value, loc: crate::Locale) -> Value {
    match v {
        cal01::Value::Number(Some(n)) => Value::Number(n),
        cal01::Value::Container { name, bytes } => Value::Container(Container {
            name,
            data: bytes,
            ..Default::default()
        }),
        cal01::Value::Styled(runs) => Value::Styled {
            text: runs.iter().map(|r| r.text.as_str()).collect(),
            runs,
        },
        v => Value::Text(v.to_text(loc)),
    }
}

/// `Get ( param )` answered by cal01 (CAL-32, CAL-34, CAL-37): its result
/// type and its value without a host, `host` giving the machine's and the
/// window's values. `None` when cal01 does not know `param`.
pub fn cal01_get(param: &str, host: &mut dyn cal01::Context) -> Option<Value> {
    let loc = crate::value::current_locale();
    let out = cal01::evaluate(&format!("Get ( {param} )"), loc, host);
    match out.result.ok()? {
        cal01::Value::Temporal(t) => crate::value::from_cal(t, loc).ok(),
        v => Some(from_cal01(v, loc)),
    }
}

const EMPTY_WHEN_MISSING: [&str; 25] = [
    "BaseTableComment",
    "BaseTableIDs",
    "BaseTableNames",
    "FieldAnnotation",
    "FieldBounds",
    "FieldComment",
    "FieldDisplayNames",
    "FieldIDs",
    "FieldNames",
    "FieldRepetitions",
    "FieldStyle",
    "FieldType",
    "GetNextSerialValue",
    "LayoutIDs",
    "LayoutNames",
    "LayoutObjectNames",
    "RelationInfo",
    "ScriptIDs",
    "ScriptNames",
    "TableIDs",
    "TableNames",
    "ValueListIDs",
    "ValueListItems",
    "ValueListNames",
    "GetFieldsOnLayout",
];

// ---- small argument helpers shared by the function modules -------------

pub(crate) fn txt(a: &[Value], i: usize) -> String {
    a.get(i).map(Value::to_text).unwrap_or_default()
}

pub(crate) fn number(a: &[Value], i: usize) -> Num {
    a.get(i)
        .map(Value::num_or_zero)
        .unwrap_or_else(|| num::int(0))
}

pub(crate) fn int(a: &[Value], i: usize) -> Result<i64, EvalError> {
    a.get(i).map(to_index).unwrap_or(Ok(0))
}

// ---- logic ----------------------------------------------------------------

fn if_(ev: &mut Evaluator, a: &[Expr]) -> R {
    if ev.eval(&a[0])?.truth() {
        ev.eval(&a[1])
    } else {
        a.get(2).map_or(Ok(Value::empty()), |e| ev.eval(e))
    }
}

fn case(ev: &mut Evaluator, a: &[Expr]) -> R {
    for pair in a.chunks(2) {
        match pair {
            [test, result] => {
                if ev.eval(test)?.truth() {
                    return ev.eval(result);
                }
            }
            [default] => return ev.eval(default),
            _ => unreachable!(),
        }
    }
    Ok(Value::empty())
}

fn choose(ev: &mut Evaluator, a: &[Expr]) -> R {
    let i = to_index(&ev.eval(&a[0])?)?;
    match usize::try_from(i).ok().and_then(|i| a.get(i + 1)) {
        Some(e) => ev.eval(e),
        None => Ok(Value::empty()),
    }
}

fn let_(ev: &mut Evaluator, a: &[Expr]) -> R {
    ev.scoped(|ev| {
        ev.bind(&a[0])?;
        ev.eval(&a[1])
    })
}

fn while_(ev: &mut Evaluator, a: &[Expr]) -> R {
    ev.scoped(|ev| {
        ev.bind(&a[0])?;
        let mut n = 0u64;
        while ev.eval(&a[1])?.truth() {
            n += 1;
            if n > ev.max_iterations {
                return Err(EvalError::generic(WHILE_LIMIT));
            }
            ev.bind(&a[2])?;
        }
        ev.eval(&a[3])
    })
}

fn evaluate(ev: &mut Evaluator, a: &[Expr]) -> R {
    let src = ev.eval(&a[0])?.to_text();
    if let Some(triggers) = a.get(1) {
        // Trigger fields only matter for stored calculations; evaluated
        // for a missing field (102).
        match triggers {
            Expr::List(fields) => {
                for f in fields {
                    ev.eval(f)?;
                }
            }
            f => {
                ev.eval(f)?;
            }
        }
    }
    if src.trim().is_empty() {
        return Ok(Value::empty());
    }
    let ctx = &*ev.ctx;
    // Text that does not parse evaluates to "?" (not empty), the error
    // left for EvaluationError: IsEmpty ( Evaluate ( "1 +" ) ) is 0.
    let custom = |n: &str| ctx.custom_function(n).map(|f| f.params.len());
    // LOC-01 §2.4: the text is read with the file locale, not the one the
    // formula itself is written in.
    let expr = match crate::parser::parse_in(&src, &custom, ctx.locale()) {
        Ok(e) => e,
        Err(e) => return absorb(ev, e.into()).map(|_| Value::text("?")),
    };
    if ev.evaluate_depth >= 32 {
        return Err(EvalError::generic("Evaluate is nested too deeply"));
    }
    ev.evaluate_depth += 1;
    // The evaluated text counts its own custom function calls.
    let calls = std::mem::take(&mut ev.custom_calls);
    let r = ev.isolated(|ev| ev.eval(&expr));
    ev.custom_calls = calls;
    ev.evaluate_depth -= 1;
    r
}

/// The error code of its argument; a While or recursion limit is not
/// caught (FileMaker returns "?").
fn evaluation_error(ev: &mut Evaluator, a: &[Expr]) -> R {
    let outer = ev.sticky.take();
    let r = ev.eval(&a[0]);
    let inner = std::mem::replace(&mut ev.sticky, outer);
    match r {
        Ok(_) => Ok(Value::int(inner.map_or(0, |e| e.code as i64))),
        Err(e) if fatal(&e) => Err(e),
        Err(e) => Ok(Value::int(e.code as i64)),
    }
}

/// Records an error a function absorbs (the first one wins): FileMaker
/// goes on with "?" for the failed value. Missing fields and tables (what
/// FileMaker finds before evaluating) and the limits are not absorbed.
fn absorb(ev: &mut Evaluator, e: EvalError) -> R {
    if fatal(&e) || matches!(e.code, code::FIELD_MISSING | code::TABLE_MISSING) {
        return Err(e);
    }
    ev.sticky.get_or_insert(e);
    Ok(Value::empty())
}

const WHILE_LIMIT: &str = "While exceeded its iteration limit";

/// A While or custom function limit: no function catches it.
fn fatal(e: &EvalError) -> bool {
    e.message == WHILE_LIMIT || e.message == crate::eval::CUSTOM_LIMIT
}

/// A failed value is "?", not empty (`IsEmpty ( 1/0 )` is 0, error 15);
/// a missing field is empty.
fn is_empty(ev: &mut Evaluator, a: &[Expr]) -> R {
    match ev.eval(&a[0]) {
        Ok(v) => Ok(Value::bool(v.is_empty())),
        Err(e) if matches!(e.code, code::FIELD_MISSING | code::TABLE_MISSING) => {
            Ok(Value::bool(true))
        }
        Err(e) => absorb(ev, e).map(|_| Value::bool(false)),
    }
}

/// Invalid when the value fails or carries an error ([`absorb`]); the
/// error stays here.
fn is_valid(ev: &mut Evaluator, a: &[Expr]) -> R {
    let outer = ev.sticky.take();
    let r = ev.eval(&a[0]);
    let inner = std::mem::replace(&mut ev.sticky, outer);
    match r {
        Err(e) if fatal(&e) => Err(e),
        r => Ok(Value::bool(r.is_ok() && inner.is_none())),
    }
}

/// Valid when it parses and every field it names exists (Let and While
/// variables aside).
fn is_valid_expression(ev: &mut Evaluator, a: &[Value]) -> R {
    let loc = ev.ctx.locale();
    let Ok(e) = crate::parser::parse_in(&txt(a, 0), &|_| None, loc) else {
        return Ok(Value::bool(false));
    };
    Ok(Value::bool(fields_exist(ev, &e, &mut vec![])))
}

fn fields_exist(ev: &mut Evaluator, e: &Expr, locals: &mut Vec<String>) -> bool {
    let missing = |r: R| matches!(r, Err(e) if e.code == code::FIELD_MISSING);
    match e {
        Expr::Field {
            table: None, name, ..
        } if locals.iter().any(|l| l.eq_ignore_ascii_case(name)) || ev.local(name).is_some() => {
            true
        }
        Expr::Field { table, name, .. } => !missing(ev.ctx.field(table.as_deref(), name, 1)),
        Expr::Call { name, args } => {
            let binds = ["Let", "While"]
                .iter()
                .any(|f| f.eq_ignore_ascii_case(name));
            if binds && let Some(b) = args.first() {
                let list = match b {
                    Expr::List(items) => items.as_slice(),
                    one => std::slice::from_ref(one),
                };
                for item in list {
                    if let Expr::Binary(_, target, value) = item {
                        if !fields_exist(ev, value, locals) {
                            return false;
                        }
                        if let Expr::Field { name, .. } = &**target {
                            locals.push(name.clone());
                        }
                    }
                }
                return args[1..].iter().all(|a| fields_exist(ev, a, locals));
            }
            args.iter().all(|a| fields_exist(ev, a, locals))
        }
        Expr::Unary(_, x) => fields_exist(ev, x, locals),
        Expr::Binary(_, l, r) => fields_exist(ev, l, locals) && fields_exist(ev, r, locals),
        Expr::List(items) => items.iter().all(|a| fields_exist(ev, a, locals)),
        _ => true,
    }
}

/// The expression at `Precision::set_precision(n)`, a number result then
/// rounded by CAL-02's `set_precision` (SetPrecision ( 1/3 ; 5 ) * 3 =
/// .9999999999999999).
fn set_precision(ev: &mut Evaluator, a: &[Expr]) -> R {
    let n = to_index(&ev.eval(&a[1])?)?;
    let saved = std::mem::replace(&mut ev.prec, Precision::set_precision(n));
    let r = ev.eval(&a[0]);
    ev.prec = saved;
    match r? {
        Value::Number(v) => Ok(Value::Number(v.set_precision(n))),
        v => Ok(v),
    }
}

fn set_recursion(ev: &mut Evaluator, a: &[Expr]) -> R {
    let n = to_index(&ev.eval(&a[1])?)?.max(0) as u64;
    let saved = std::mem::replace(&mut ev.max_iterations, n);
    let r = ev.eval(&a[0]);
    ev.max_iterations = saved;
    r
}

fn get(ev: &mut Evaluator, a: &[Expr]) -> R {
    let Expr::Field {
        table: None,
        name: flag,
        rep: None,
    } = &a[0]
    else {
        return Err(EvalError::new(code::BAD_GET_PARAM, "invalid Get parameter"));
    };
    let Some(canonical) = get_parameter(flag) else {
        return Err(EvalError::new(
            code::BAD_GET_PARAM,
            format!("{flag} is not a Get parameter"),
        ));
    };
    get_value(&mut *ev.ctx, canonical).ok_or_else(|| {
        EvalError::new(
            code::NOT_SUPPORTED,
            format!("Get ( {canonical} ) needs a host"),
        )
    })
}

/// `Get ( canonical )`: the host's value, else the built-in one; `None`
/// when it needs a host.
pub(crate) fn get_value(ctx: &mut dyn crate::Context, canonical: &str) -> Option<Value> {
    if let Some(v) = ctx.get(canonical) {
        return Some(v);
    }
    // LOC-01 §2.8: the locales' elements, `Misc.Active` from the state.
    let state = use_system_formats();
    match canonical {
        "FileLocaleElements" => Some(Value::text(state.file_locale_elements(ctx.locale()))),
        "SystemLocaleElements" => Some(Value::text(
            state.system_locale_elements(ctx.system_locale()),
        )),
        _ => datetime::builtin_get(canonical),
    }
}

// ---- fields -----------------------------------------------------------------

fn get_field(ev: &mut Evaluator, a: &[Value]) -> R {
    let name = txt(a, 0);
    match name.split_once("::") {
        Some((t, f)) => ev.ctx.field(Some(t), f, 1),
        None => ev.ctx.field(None, &name, 1),
    }
}

fn get_field_name(_: &mut Evaluator, a: &[Expr]) -> R {
    match &a[0] {
        Expr::Field { table, name, .. } => Ok(Value::text(match table {
            Some(t) => format!("{t}::{name}"),
            None => name.clone(),
        })),
        _ => Err(EvalError::new(
            code::NAME_MISSING,
            "GetFieldName needs a field",
        )),
    }
}

fn get_repetition(ev: &mut Evaluator, a: &[Expr]) -> R {
    let n = to_index(&ev.eval(&a[1])?)?.max(0) as usize;
    match &a[0] {
        // CAL-16 §2.5: repetition 0 is `?` (code unobserved).
        Expr::Field { .. } if n == 0 => Err(EvalError::new(
            code::NUMBER_DOMAIN,
            "repetition 0 does not exist",
        )),
        Expr::Field { table, name, .. } => ev.ctx.field(table.as_deref(), name, n),
        Expr::Var { name, .. } => Ok(ev.ctx.variable(name, n)),
        // CAL-16 §2.1 v1.1: `GetRepetition ( 5 ; 1 )` is 1214.
        _ => field_alone(&a[..1]).map(|_| Value::empty()),
    }
}

fn extend(ev: &mut Evaluator, a: &[Expr]) -> R {
    field_alone(a)?;
    match &a[0] {
        Expr::Field {
            table,
            name,
            rep: None,
        } if table.is_some() || ev.local(name).is_none() => ev.ctx.extended(table.as_deref(), name),
        e => ev.eval(e),
    }
}

fn last(ev: &mut Evaluator, a: &[Expr]) -> R {
    field_alone(a)?;
    let vals = expand(ev, &a[0])?;
    Ok(vals
        .into_iter()
        .rev()
        .find(|v| !v.is_empty())
        .unwrap_or_else(Value::empty))
}

// ---- aggregates ---------------------------------------------------------------

/// A bare field reference stands for all its values (related records or
/// repetitions); any other expression for its single value.
fn expand(ev: &mut Evaluator, e: &Expr) -> Result<Vec<Value>, EvalError> {
    match e {
        Expr::Field {
            table,
            name,
            rep: None,
        } => {
            // A Let variable or constant shadows the field.
            if let Some(v) = table.is_none().then(|| ev.local(name)).flatten() {
                return Ok(vec![v]);
            }
            ev.ctx.field_values(table.as_deref(), name)
        }
        e => Ok(vec![ev.eval(e)?]),
    }
}

/// An aggregate given a single value that is not a field: error 1214.
fn field_alone(a: &[Expr]) -> Result<(), EvalError> {
    match a {
        [Expr::Field { .. }] => Ok(()),
        [_] => Err(EvalError::new(
            code::FIELD_ALONE_NEEDED,
            "a field alone is needed here",
        )),
        _ => Ok(()),
    }
}

/// The values of an aggregate's arguments. One that fails is left out,
/// its error kept for EvaluationError (`Sum ( 1 ; 1/0 )` is 1, error 15).
fn values(ev: &mut Evaluator, a: &[Expr]) -> Result<Vec<Value>, EvalError> {
    Ok(values_or_errors(ev, a)?.into_iter().flatten().collect())
}

/// [`values`] with `None` for each argument that failed.
fn values_or_errors(ev: &mut Evaluator, a: &[Expr]) -> Result<Vec<Option<Value>>, EvalError> {
    Ok(tagged_values(ev, a)?.into_iter().map(|(v, _)| v).collect())
}

/// [`values_or_errors`], each value with whether a field reference gave it.
fn tagged_values(ev: &mut Evaluator, a: &[Expr]) -> Result<Vec<(Option<Value>, bool)>, EvalError> {
    field_alone(a)?;
    let mut out = Vec::new();
    for e in a {
        let whole;
        let e = match e {
            // CAL-16 §2.1 v1.3: a lone `field[n]` is the whole field.
            Expr::Field { table, name, .. } if a.len() == 1 => {
                whole = Expr::Field {
                    table: table.clone(),
                    name: name.clone(),
                    rep: None,
                };
                &whole
            }
            e => e,
        };
        let field = matches!(e, Expr::Field { table, name, rep: None }
            if table.is_some() || ev.local(name).is_none());
        match expand(ev, e) {
            Ok(v) => out.extend(v.into_iter().map(|v| (Some(v), field))),
            Err(e) => {
                absorb(ev, e)?;
                out.push((None, false));
            }
        }
    }
    Ok(out)
}

fn numbers(ev: &mut Evaluator, a: &[Expr]) -> Result<Vec<Num>, EvalError> {
    Ok(values(ev, a)?.iter().filter_map(Value::to_num).collect())
}

fn sum(ev: &mut Evaluator, a: &[Expr]) -> R {
    Ok(Value::num(num::sum(&numbers(ev, a)?)?))
}

fn average(ev: &mut Evaluator, a: &[Expr]) -> R {
    let n = numbers(ev, a)?;
    if n.is_empty() {
        return Ok(Value::empty());
    }
    let total = num::sum(&n)?;
    Ok(Value::Number(num::div(
        &total,
        &num::int(n.len() as i64),
        &ev.prec,
    )?))
}

fn count(ev: &mut Evaluator, a: &[Expr]) -> R {
    Ok(Value::int(
        values(ev, a)?.iter().filter(|v| !v.is_empty()).count() as i64,
    ))
}

/// Min / Max: text values compare as text (collation order) when every
/// value is text, otherwise as numbers (text without a number counts as
/// 0); on a tie the later value wins. Beside numbers, a field's text
/// without a number is ignored (CAL-16 §2.2: repetitions `1, x, 3` and
/// related `17, 18, 19, abc` give min 1 and 17); an argument's is not
/// (oracle: `Min ( "a" ; 1 )` = a).
fn extreme(ev: &mut Evaluator, a: &[Expr], want: std::cmp::Ordering) -> R {
    let tagged: Vec<(Value, bool)> = tagged_values(ev, a)?
        .into_iter()
        .filter_map(|(v, field)| Some((v?, field)))
        .filter(|(v, _)| !v.is_empty())
        .collect();
    let any_number = tagged.iter().any(|(v, _)| v.to_num().is_some());
    let vals: Vec<Value> = tagged
        .into_iter()
        .filter(|(v, field)| !(any_number && *field && v.to_num().is_none()))
        .map(|(v, _)| v)
        .collect();
    let all_text = vals.iter().all(|v| {
        matches!(
            v,
            Value::Text(_) | Value::Json { .. } | Value::Styled { .. }
        )
    });
    let mut best: Option<Value> = None;
    for v in vals {
        let better = best.as_ref().is_none_or(|b| {
            let o = if all_text {
                let lang = crate::collate::file_language(crate::value::current_locale());
                let key = |v: &Value| crate::collate::Key::new(lang, &v.to_text());
                key(&v).cmp(&key(b))
            } else {
                num::cmp(&v.num_or_zero(), &b.num_or_zero())
            };
            o == want || o.is_eq()
        });
        if better {
            best = Some(v);
        }
    }
    Ok(best.unwrap_or_else(Value::empty))
}
fn min(ev: &mut Evaluator, a: &[Expr]) -> R {
    extreme(ev, a, std::cmp::Ordering::Less)
}

fn max(ev: &mut Evaluator, a: &[Expr]) -> R {
    extreme(ev, a, std::cmp::Ordering::Greater)
}

/// Sum of squared deviations / (n - sample).
fn var(ev: &mut Evaluator, a: &[Expr], sample: bool, root: bool) -> Result<Option<Num>, EvalError> {
    let n = numbers(ev, a)?;
    let count = n.len() as i64 - sample as i64;
    if n.is_empty() {
        return Ok(None);
    }
    // One value (CAL-16 §2.1 v1.1): StDevP 0, StDev, Variance and VarianceP
    // `?` (code unobserved, taken as 1/0's).
    if n.len() == 1 && (sample || !root) {
        return Err(EvalError::new(code::DIVIDE_BY_ZERO, "one value only"));
    }
    if count <= 0 {
        return Ok(Some(num::int(0)));
    }
    let w = ev.prec;
    let mean = num::div(&num::sum(&n)?, &num::int(n.len() as i64), &w)?;
    let squares = n
        .iter()
        .map(|x| num::sub(x, &mean).and_then(|d| num::mul(&d, &d)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(num::div(&num::sum(&squares)?, &num::int(count), &w)?))
}

fn variance_like(ev: &mut Evaluator, a: &[Expr], sample: bool, root: bool) -> R {
    let p = ev.prec;
    match var(ev, a, sample, root)? {
        None => Ok(Value::empty()),
        Some(v) if root => v.sqrt(&p).map(Value::Number).map_err(num::err),
        Some(v) => Ok(Value::Number(v)),
    }
}

fn stdev(ev: &mut Evaluator, a: &[Expr]) -> R {
    variance_like(ev, a, true, true)
}

fn stdevp(ev: &mut Evaluator, a: &[Expr]) -> R {
    variance_like(ev, a, false, true)
}

fn variance(ev: &mut Evaluator, a: &[Expr]) -> R {
    variance_like(ev, a, true, false)
}

fn variancep(ev: &mut Evaluator, a: &[Expr]) -> R {
    variance_like(ev, a, false, false)
}

/// An argument that fails is listed as "?" (`List ( 1 ; 1/0 ; 2 )`).
fn list(ev: &mut Evaluator, a: &[Expr]) -> R {
    let vals = values_or_errors(ev, a)?;
    let parts: Vec<String> = vals
        .iter()
        .map(|v| v.as_ref().map_or_else(|| "?".into(), Value::to_text))
        .filter(|v| !v.is_empty())
        .collect();
    Ok(Value::Text(parts.join("\r")))
}

/// Sum of payment_i / (1 + rate)^i, i starting at 1.
/// NPV over the payments' repetitions, on cal01 (CAL-14).
fn npv(ev: &mut Evaluator, a: &[Expr]) -> R {
    field_alone(&a[..1])?;
    let mut args = expand(ev, &a[0])?;
    args.push(ev.eval(&a[1])?);
    cal01(ev, "NPV", &args)
}

// ---- conversion ----------------------------------------------------------------

fn get_as_text(_: &mut Evaluator, a: &[Value]) -> R {
    Ok(Value::Text(a[0].to_text()))
}

fn get_as_boolean(_: &mut Evaluator, a: &[Value]) -> R {
    Ok(Value::bool(a[0].truth()))
}
