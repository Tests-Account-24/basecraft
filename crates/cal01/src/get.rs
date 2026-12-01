//! CAL-33, CAL-34 and CAL-36 v1.0, SCR-11 §2.7, SCR-16, CAL-31, CAL-35, CAL-39 and
//! CAL-32 v1.0: the `Get` parameters of scripts, records, layouts, windows, the
//! file, the system, the clock and the network. Their values come from [`crate::Context::get`];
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
    // PRN-01 §2.2: the current page in preview (🔸 type: a number).
    ("PageNumber", true, ""),
    // SCR-11 §2.7 (🔸 types: the count and numbers are numbers).
    ("LayoutCount", true, ""),
    ("ActiveFieldName", false, ""),
    ("ActiveRepetitionNumber", true, ""),
    ("ActivePortalRowNumber", true, ""),
    ("ActiveLayoutObjectName", false, ""),
    // SCR-12 (🔸 types: numbers).
    ("ActiveSelectionStart", true, ""),
    ("ActiveSelectionSize", true, ""),
    // CAL-34 §2.1 (🔸 types: the contents and table name are text, the
    // record number a number); CalculationRepetitionNumber is 1 outside a
    // repeating calculation.
    ("ActiveFieldContents", false, ""),
    ("ActiveFieldTableName", false, ""),
    ("ActiveRecordNumber", true, ""),
    ("CalculationRepetitionNumber", true, "1"),
    // SCR-16 §2.3 (🔸 types: numbers).
    ("WindowTop", true, ""),
    ("WindowLeft", true, ""),
    ("WindowWidth", true, ""),
    ("WindowHeight", true, ""),
    ("WindowZoomLevel", true, ""),
    ("LayoutViewState", true, ""),
    // CAL-35 §2.1: the date, time and timestamps come from the context as
    // cal15 values; no default (no clock here).
    ("CurrentDate", false, ""),
    ("CurrentTime", false, ""),
    ("CurrentTimestamp", false, ""),
    ("CurrentTimeUTCMilliseconds", true, ""),
    ("CurrentTimeUTCMicroseconds", true, ""),
    ("CurrentHostTimestamp", false, ""),
    // CAL-31 §2.1: the machine's values have no default.
    ("FileName", false, ""),
    ("FilePath", false, ""),
    ("FileSize", true, ""),
    ("DocumentsPath", false, ""),
    ("TemporaryPath", false, ""),
    ("DesktopPath", false, ""),
    ("PreferencesPath", false, ""),
    ("FileMakerPath", false, ""),
    ("SystemDrive", false, ""),
    ("ApplicationVersion", false, ""),
    ("ApplicationArchitecture", false, ""),
    ("SystemPlatform", true, ""),
    ("SystemVersion", false, ""),
    ("SystemLanguage", false, ""),
    ("SystemAppearance", false, ""),
    ("SystemStorageAvailable", true, ""),
    ("Device", false, ""),
    ("ScreenWidth", true, ""),
    ("ScreenHeight", true, ""),
    ("InstalledFMPlugins", false, ""),
    ("CacheFileName", false, ""),
    ("CacheFilePath", false, ""),
    ("OpenDataFileInfo", false, ""),
    // CAL-39 §2.1, a local file's values (🔸 UserCount's type).
    ("HostName", false, ""),
    ("NetworkProtocol", false, "TCP/IP"),
    ("UserCount", true, "1"),
    ("MultiUserState", true, "0"),
    ("ApplicationLanguage", false, ""),
    ("TextRulerVisible", true, "0"),
    // CAL-37 §2.1: device and hardware. The host supplies the machine's
    // values through `Context::get`; the defaults are a neutral desktop.
    // ScreenWidth/ScreenHeight are logical units (physical pixels divided
    // by ScreenScaleFactor, §2.3); a fractional factor comes as a
    // `Value::Number` (🔸 §5). SystemNICAddress is one lowercase
    // `hh:hh:hh:hh:hh:hh` line per interface (§2.2). ActiveModifierKeys
    // is the sum of the keys held (🔸 §5).
    ("ActiveModifierKeys", true, "0"),
    ("GuidedAccessState", false, ""),
    ("HighContrastState", true, "0"),
    ("RegionMonitorEvents", false, ""),
    ("ScreenDepth", true, ""),
    ("ScreenScaleFactor", true, ""),
    ("SystemNICAddress", false, ""),
    ("TouchKeyboardState", true, "0"),
    // SCR-04 §2.3: the key inside a keystroke trigger, else empty.
    ("TriggerKeystroke", false, ""),
    // CAL-32 §2.2: layout and window states (🔸 types: states, sizes and
    // counts are numbers; names, the UUID and the printer are text).
    ("LayoutAccess", true, ""),
    ("StatusAreaState", true, ""),
    ("MenubarState", true, ""),
    ("AllowFormattingBarState", true, ""),
    ("CustomMenuSetName", false, ""),
    ("WindowStyle", true, ""),
    ("WindowContentHeight", true, ""),
    ("WindowContentWidth", true, ""),
    ("WindowDesktopHeight", true, ""),
    ("WindowDesktopWidth", true, ""),
    ("WindowOrientation", true, "-1"),
    ("WindowVisible", true, ""),
    ("WindowUUID", false, ""),
    // Empty with no error, in Browse and Preview (🔸 while printing).
    ("PageCount", true, ""),
    // `name,driver,port` from the host, else empty.
    ("PrinterName", false, ""),
];

/// The `Get` parameters of [`PARAMS`], for the parser.
pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    PARAMS.iter().map(|p| p.0)
}

fn find(param: &str) -> Option<&'static (&'static str, bool, &'static str)> {
    PARAMS.iter().find(|p| p.0.eq_ignore_ascii_case(param))
}

/// A parameter's value outside any script; empty for the parameters of
/// other milestones. `ApplicationLanguage` and `SystemLanguage` are the
/// host's [`fmlocale::languages`] (LOC-02 §2.1), whatever the file.
pub fn get_default(param: &str) -> Value {
    let lang = |f: fn(fmlocale::Languages) -> String| Value::Text(f(fmlocale::languages()));
    match find(param).map(|p| p.0) {
        Some("ApplicationLanguage") => lang(|l| l.application),
        Some("SystemLanguage") => lang(|l| l.system),
        _ => typed(param, Value::Text(find(param).map_or("", |p| p.2).into())),
    }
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
