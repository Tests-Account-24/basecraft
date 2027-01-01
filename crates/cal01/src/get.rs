//! CAL-33, CAL-34 and CAL-36 v1.0, SCR-11 §2.7, SCR-16, CAL-31, CAL-35, CAL-39 and
//! CAL-32 v1.0, CAL-30 v1.0: the `Get` parameters of scripts, records, layouts,
//! windows, the file, the system, the clock, the network, the session and the
//! account. Their values come from [`crate::Context::get`];
//! this table holds their result type and their value outside a script.

use crate::Value;

/// `Get ( InstalledFMPluginsAsJSON )` with no plug-in (PLG-02 §2.3),
/// on the observed computer; a host gives its own ([`no_plugins_json`]).
const NO_PLUGINS_JSON: &str = "{\r\t\"APIVers\" : 2,\r\t\"environment\" : \r\t{\r\t\t\"architecture\" : \"x86_64\",\r\t\t\"platform\" : -2,\r\t\t\"version\" : \"10.0\"\r\t},\r\t\"plugins\" : null\r}";

/// `Get ( InstalledFMPluginsAsJSON )` with no plug-in, on a computer whose
/// ApplicationArchitecture, SystemPlatform and system version are these.
pub fn no_plugins_json(architecture: &str, platform: &str, version: &str) -> String {
    NO_PLUGINS_JSON
        .replace("x86_64", architecture)
        .replace("-2", platform)
        .replace("10.0", version)
}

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
    // PLG-02 §2.3: no plug-in loaded (BaseCraft runs none); the host
    // supplies its own machine values through `Context::get`.
    ("InstalledFMPluginsAsJSON", false, NO_PLUGINS_JSON),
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
    // CAL-38 §2.1, a local unshared file: not connected, no host. 🔸 A
    // hosted file's values (§4) come from the host through `Context::get`.
    ("ConnectionState", true, "0"),
    ("ConnectionAttributes", false, ""),
    ("HostApplicationVersion", false, ""),
    ("HostIPAddress", false, ""),
    ("NetworkType", false, ""),
    // CAL-38 §2.2: the host's addresses, filtered by [`system_ip_address`].
    ("SystemIPAddress", false, ""),
    // CAL-30 §2.1: the session and the account, from the host (the rules
    // are [`privilege_set_get_name`], [`extended_privileges_get`],
    // [`password_days_remaining`], [`account_type`], [`persistent_id`]).
    // A local file has no group and no session identifier.
    ("AccountName", false, ""),
    ("AccountType", false, ""),
    ("AccountGroupName", false, ""),
    ("AccountPrivilegeSetName", false, ""),
    ("CurrentPrivilegeSetName", false, ""),
    ("AccountExtendedPrivileges", false, ""),
    ("CurrentExtendedPrivileges", false, ""),
    ("AccountPasswordDaysRemaining", true, ""),
    ("SessionIdentifier", false, ""),
    ("PersistentID", false, ""),
    ("UserName", false, ""),
    ("SystemLocaleElements", false, ""),
    ("UseSystemFormatsState", true, "1"),
];

/// CAL-30 §2.6: `Get ( AccountName )` of the guest account.
pub const GUEST_ACCOUNT_NAME: &str = "[Guest]";

/// CAL-30 §2.2: a privilege set's name for `Get`: the English name of the
/// three standard sets (1 [Full Access], 2 [Data Entry Only], 3 [Read-Only
/// Access]), whatever the application language; else `name` as written.
pub fn privilege_set_get_name(id: u32, name: &str) -> String {
    match id {
        1 => "[Full Access]",
        2 => "[Data Entry Only]",
        3 => "[Read-Only Access]",
        _ => name,
    }
    .to_string()
}

/// CAL-30 §2.3: the enabled extended privileges' keywords, in alphabetical
/// order, one per line (¶).
pub fn extended_privileges_get<S: AsRef<str>>(keywords: &[S]) -> String {
    let mut k: Vec<&str> = keywords.iter().map(AsRef::as_ref).collect();
    k.sort_unstable();
    k.join("\r")
}

/// CAL-30 §2.1: `Get ( AccountType )`.
pub fn account_type(guest: bool) -> &'static str {
    if guest { "Guest" } else { "FileMaker File" }
}

/// CAL-30 §2.4: `-1` when the set has no password expiry (`period_days`
/// 0); else the period minus the whole days (24 h) since the password was
/// set: set less than 24 h ago gives the period. 🔸 Rounding, and the
/// value at 0 and after expiry (here it goes on below 0), are not
/// specified.
pub fn password_days_remaining(period_days: u32, elapsed_secs: i64) -> i64 {
    if period_days == 0 {
        return -1;
    }
    i64::from(period_days) - elapsed_secs.max(0) / 86_400
}

/// CAL-30 §2.5: `Get ( PersistentID )`, 32 upper-case hexadecimal digits
/// of a 16-byte identifier ([`persistent_id_of_uuid`] makes it).
pub fn persistent_id(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02X}")).collect()
}

/// CAL-30 v1.1 §2.5 (G20): `Get ( PersistentID )` of the machine whose
/// SMBIOS system UUID is `uuid`: the MD5 of its 36-character text form,
/// upper case with hyphens, encoded UTF-16BE, in upper-case hexadecimal.
/// The host reads the UUID; 🔸 a missing one (here: empty) is not known.
pub fn persistent_id_of_uuid(uuid: &str) -> String {
    let text: Vec<u8> = uuid
        .to_ascii_uppercase()
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    persistent_id(&crate::digest::md5(&text))
}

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
        (Some(("SystemIPAddress", _, _)), Value::Text(s)) => Value::Text(system_ip_address(s)),
        (Some((_, true, _)), Value::Text(s)) => match s.trim().parse::<i64>() {
            Ok(i) => Value::number(cal02::Number::from_i64(i)),
            Err(_) => v,
        },
        _ => v,
    }
}

/// CAL-38 §2.2: the host's address list (one per line, ¶ or line feed)
/// reduced to its IPv4 addresses, the loopback dropped, in the host's
/// order (🔸 adapter order, not sorted), one per ¶ with no trailing ¶.
/// 🔸 An IPv6-only machine (§4) gets an empty list.
fn system_ip_address(list: &str) -> String {
    list.split(['\r', '\n'])
        .filter_map(|a| a.trim().parse::<std::net::Ipv4Addr>().ok())
        .filter(|a| !a.is_loopback())
        .map(|a| a.to_string())
        .collect::<Vec<_>>()
        .join("\r")
}

#[cfg(test)]
mod tests {
    use super::system_ip_address as f;

    #[test]
    fn system_ip_address_rules() {
        let host = "198.51.100.7\n127.0.0.1\nfe80::1\r192.0.2.10\r\n::1\n\n192.0.2.3\n";
        assert_eq!(f(host), "198.51.100.7\r192.0.2.10\r192.0.2.3");
        assert_eq!(f("127.0.0.1\r::1"), "");
        assert_eq!(f(""), "");
    }
}
