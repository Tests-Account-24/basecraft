//! LOC-01: the file locale and the system locale.
//!
//! Clean-room implementation of specification LOC-01 v1.2:
//! - [`LocaleElements`], every element of §2.5, with the five observed
//!   files as presets (§3.1);
//! - the exact text of `Get(FileLocaleElements)` /
//!   `Get(SystemLocaleElements)` (§2.8), see [`LocaleElements::to_json`];
//! - Windows regional settings → elements (§2.9), see [`from_windows`];
//! - the *Use System Formats* state (§2.2, §2.3), see [`UseSystemFormats`];
//! - the host's system locale ([`system_locale`]) and the active locale,
//!   which formula syntax follows (§2.4.1), see [`active_locale`].
//!
//! And LOC-02 v1.0 (languages): the host's [`Languages`] (application and
//! system language, never the file's), and [`default_index_language`],
//! the file locale's default index language. Calculations take day and
//! month names from the file locale (§2.2), so they come from the
//! [`LocaleElements`] the evaluator is given, not from the application.

use std::sync::{LazyLock, OnceLock, RwLock};
use std::time::Duration;

static CLOCK: OnceLock<fn() -> Duration> = OnceLock::new();

/// The clock [`unix_now`] reads instead of std's, which panics on
/// wasm32-unknown-unknown: the web build's application passes the
/// browser's (calc's) before anything else. The first call wins.
pub fn set_clock(now: fn() -> Duration) {
    let _ = CLOCK.set(now);
}

/// The time since 1970-01-01 00:00 UTC, for the crates that have no clock
/// of their own on the web; zero there without [`set_clock`].
pub fn unix_now() -> Duration {
    match CLOCK.get() {
        Some(now) => now(),
        None if cfg!(target_arch = "wasm32") => Duration::ZERO,
        None => std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default(),
    }
}

static UTC_OFFSET: OnceLock<fn() -> i64> = OnceLock::new();

/// Where [`local_secs`] reads the seconds to add to UTC for the computer's
/// local time (the engine passes calc's). The first call wins.
pub fn set_utc_offset(offset: fn() -> i64) {
    let _ = UTC_OFFSET.set(offset);
}

/// Seconds since 1970-01-01 00:00 on the computer's local clock; UTC until
/// [`set_utc_offset`].
pub fn local_secs() -> i64 {
    unix_now().as_secs() as i64 + UTC_OFFSET.get().map_or(0, |f| f())
}

/// Date order (`Date.DateOrderID` / `Date.DateOrderName`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    Mdy,
    Dmy,
    Ymd,
}

impl DateOrder {
    /// `Date.DateOrderID`: 0 MDY, 1 DMY, 2 YMD.
    pub fn id(self) -> i64 {
        match self {
            DateOrder::Mdy => 0,
            DateOrder::Dmy => 1,
            DateOrder::Ymd => 2,
        }
    }
    /// `Date.DateOrderName`.
    pub fn name(self) -> &'static str {
        match self {
            DateOrder::Mdy => "MDY",
            DateOrder::Dmy => "DMY",
            DateOrder::Ymd => "YMD",
        }
    }
}

/// Every element of a locale (LOC-01 §2.5). `APIVers` is always 1 and
/// `Misc.Active` is not a property of the locale but of the session
/// (§2.2), so neither is stored here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleElements {
    pub currency_leading: bool,
    pub currency_symbol: String,
    /// `Date.DMQ.1stDayOfWeek`, 1 = Sunday … 7 = Saturday.
    pub first_day_of_week: i64,
    /// Sunday first.
    pub day_names: [String; 7],
    pub day_abbrevs: [String; 7],
    pub month_names: [String; 12],
    pub month_abbrevs: [String; 12],
    pub quarter_names: [String; 4],
    pub quarter_abbrevs: [String; 4],
    /// `Date.<order>.ElementArray.NameList` / `.SepList`.
    pub long_date_elements: Vec<String>,
    pub long_date_seps: Vec<String>,
    /// LAY-03 v1.5 §2.11: the four elements of date formats 3–6, in the
    /// locale's order, as LOC-01 element names (`D$` the weekday, `D#`,
    /// `M$`, `M#`, `YYYY#`), empty for none; a file's own when it holds
    /// them (`fmstore::locale_data`).
    pub format_order: [&'static str; 4],
    /// LAY-03 v1.5 §2.11: the five separator texts of formats 3–6 (before
    /// element 1, then after elements 1–4); a file's own when it holds
    /// them (`fmstore::locale_data`).
    pub format_seps: [String; 5],
    /// `Date.<order>.MustUseLocalesSep`.
    pub must_use_locales_sep: bool,
    /// `Date.DateNums.0d` / `.0m` / `.YYyy`.
    pub pad_day: bool,
    pub pad_month: bool,
    pub four_digit_year: bool,
    pub date_order: DateOrder,
    /// LAY-03 v1.11–v1.13 (V61, V70): a file whose date-order byte is
    /// 6–255. No text reads as a date, and a date's text is empty.
    pub no_dates: bool,
    pub date_sep: char,
    pub id_num: i64,
    /// `LocaleID.IDStr`, also written as `LocaleID.LID`.
    pub id_str: String,
    pub iso_lang_code: String,
    /// `LocaleID.Name`, in the application's language.
    pub name: String,
    pub metric: bool,
    /// `Num.1000s`; may be empty or longer than one character.
    pub thousands_sep: String,
    pub decimal_sep: char,
    pub lead_zero: bool,
    pub smart_quote_lead: String,
    pub smart_quote_trail: String,
    /// `Text.Sep`, the list separator.
    pub list_sep: char,
    pub twelve_hour: bool,
    /// `Time.HMS.0h`.
    pub pad_hour: bool,
    /// `Time.HMS.24h`.
    pub hms_24h: String,
    /// `Time.HMS.Seconds`.
    pub hms_seconds: bool,
    /// `Time.NightDay.12hSuffix`.
    pub suffix_12h: bool,
    /// `Time.NightDay.amStr` / `.pmStr`, leading space included.
    pub am: String,
    pub pm: String,
    pub time_sep: char,
}

fn strs<const N: usize>(a: [&str; N]) -> [String; N] {
    a.map(String::from)
}

fn vstrs(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

const DAYS_FR: [&str; 7] = [
    "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
];
const DAYS_FR_AB: [&str; 7] = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];
const MONTHS_FR_AB: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];
const QUARTERS_EN: [&str; 4] = ["1st Quarter", "2nd Quarter", "3rd Quarter", "4th Quarter"];
const QUARTERS_EN_AB: [&str; 4] = ["Q1", "Q2", "Q3", "Q4"];

fn build_fr_fr() -> LocaleElements {
    LocaleElements {
        currency_leading: false,
        currency_symbol: "€".into(),
        first_day_of_week: 2,
        day_names: strs(DAYS_FR),
        day_abbrevs: strs(DAYS_FR_AB),
        month_names: strs(MONTHS_FR),
        month_abbrevs: strs(MONTHS_FR_AB),
        quarter_names: strs([
            "1er trimestre",
            "2ème trimestre",
            "3ème trimestre",
            "4ème trimestre",
        ]),
        quarter_abbrevs: strs(["T1", "T2", "T3", "T4"]),
        long_date_elements: vstrs(&["D#", "M$", "YYYY#", "D$"]),
        long_date_seps: vstrs(&[" ", " ", " ", ""]),
        format_order: ["D$", "D#", "M$", "YYYY#"],
        format_seps: strs(["", " ", " ", " ", ""]),
        must_use_locales_sep: false,
        pad_day: true,
        pad_month: true,
        four_digit_year: true,
        date_order: DateOrder::Dmy,
        no_dates: false,
        date_sep: '/',
        id_num: 24,
        id_str: "French".into(),
        iso_lang_code: "fr".into(),
        name: "Français".into(),
        metric: true,
        thousands_sep: "\u{202F}".into(),
        decimal_sep: ',',
        lead_zero: true,
        smart_quote_lead: "“".into(),
        smart_quote_trail: "”".into(),
        list_sep: ';',
        twelve_hour: false,
        pad_hour: true,
        hms_24h: String::new(),
        hms_seconds: false,
        suffix_12h: true,
        am: String::new(),
        pm: String::new(),
        time_sep: ':',
    }
}

fn build_en_us() -> LocaleElements {
    LocaleElements {
        currency_leading: true,
        currency_symbol: "$".into(),
        first_day_of_week: 1,
        day_names: strs([
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ]),
        day_abbrevs: strs(["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]),
        month_names: strs([
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ]),
        month_abbrevs: strs([
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]),
        quarter_names: strs(QUARTERS_EN),
        quarter_abbrevs: strs(QUARTERS_EN_AB),
        long_date_elements: vstrs(&["M$", "D#", "YYYY#", "D$"]),
        long_date_seps: vstrs(&[", ", " ", ", ", ""]),
        format_order: ["D$", "M$", "D#", "YYYY#"],
        format_seps: strs(["", ", ", " ", ", ", ""]),
        pad_day: false,
        pad_month: false,
        date_order: DateOrder::Mdy,
        no_dates: false,
        id_num: 21,
        id_str: "English".into(),
        iso_lang_code: "en".into(),
        name: "Anglais".into(),
        metric: false,
        thousands_sep: ",".into(),
        decimal_sep: '.',
        list_sep: ',',
        twelve_hour: true,
        pad_hour: false,
        am: " AM".into(),
        pm: " PM".into(),
        ..build_fr_fr()
    }
}

/// 🔸 de and ja day and month names: LOC-02 §2.2 observed `Montag` /
/// `Februar` and `月曜日` / `2月` only; the others are the Unicode CLDR
/// full names, not observed in FileMaker.
fn build_de_de() -> LocaleElements {
    LocaleElements {
        day_names: strs([
            "Sonntag",
            "Montag",
            "Dienstag",
            "Mittwoch",
            "Donnerstag",
            "Freitag",
            "Samstag",
        ]),
        day_abbrevs: strs(["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"]),
        month_names: strs([
            "Januar",
            "Februar",
            "März",
            "April",
            "Mai",
            "Juni",
            "Juli",
            "August",
            "September",
            "Oktober",
            "November",
            "Dezember",
        ]),
        month_abbrevs: strs([
            "Jan", "Feb", "Mrz", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
        ]),
        quarter_names: strs(["1. Quartal", "2. Quartal", "3. Quartal", "4. Quartal"]),
        quarter_abbrevs: strs(QUARTERS_EN_AB),
        long_date_seps: vstrs(&[", ", ". ", " ", ""]),
        format_seps: strs(["", ", ", ". ", " ", ""]),
        date_sep: '.',
        id_num: 25,
        id_str: "German".into(),
        iso_lang_code: "de".into(),
        name: "Allemand".into(),
        thousands_sep: ".".into(),
        ..build_fr_fr()
    }
}

fn build_ja_jp() -> LocaleElements {
    LocaleElements {
        currency_leading: true,
        currency_symbol: "¥".into(),
        first_day_of_week: 1,
        day_names: strs([
            "日曜日",
            "月曜日",
            "火曜日",
            "水曜日",
            "木曜日",
            "金曜日",
            "土曜日",
        ]),
        day_abbrevs: strs(["日", "月", "火", "水", "木", "金", "土"]),
        month_names: strs([
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ]),
        month_abbrevs: strs([
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
        ]),
        quarter_names: strs(QUARTERS_EN),
        quarter_abbrevs: strs(QUARTERS_EN_AB),
        long_date_elements: vstrs(&["M#", "D#"]),
        long_date_seps: vstrs(&["年", "月"]),
        format_order: ["YYYY#", "M#", "D#", ""],
        format_seps: strs(["", "年", "月", "日", ""]),
        date_order: DateOrder::Ymd,
        no_dates: false,
        id_num: 31,
        id_str: "Japanese".into(),
        iso_lang_code: "ja".into(),
        name: "Japonais".into(),
        thousands_sep: ",".into(),
        decimal_sep: '.',
        list_sep: ',',
        pad_hour: false,
        am: " 午前".into(),
        pm: " 午後".into(),
        ..build_fr_fr()
    }
}

fn build_fr_custom() -> LocaleElements {
    LocaleElements {
        date_order: DateOrder::Ymd,
        date_sep: '-',
        thousands_sep: "'".into(),
        decimal_sep: '.',
        list_sep: ',',
        time_sep: '.',
        ..build_fr_fr()
    }
}

static FR_FR: LazyLock<LocaleElements> = LazyLock::new(build_fr_fr);
static EN_US: LazyLock<LocaleElements> = LazyLock::new(build_en_us);
static DE_DE: LazyLock<LocaleElements> = LazyLock::new(build_de_de);
static JA_JP: LazyLock<LocaleElements> = LazyLock::new(build_ja_jp);
static FR_CUSTOM: LazyLock<LocaleElements> = LazyLock::new(build_fr_custom);

/// The fr-FR file of §3.1.
pub fn fr_fr() -> &'static LocaleElements {
    &FR_FR
}
/// The en-US file of §3.1.
pub fn en_us() -> &'static LocaleElements {
    &EN_US
}
/// The de-DE file of §3.1.
pub fn de_de() -> &'static LocaleElements {
    &DE_DE
}
/// The ja-JP file of §3.1.
pub fn ja_jp() -> &'static LocaleElements {
    &JA_JP
}
/// The fr-custom file of §3.1 (French with user overrides, §1).
pub fn fr_custom() -> &'static LocaleElements {
    &FR_CUSTOM
}

// ------------------------------------------------- Languages (LOC-02)

/// The application and system languages (LOC-02 §2.1): host state, the
/// same whatever file is open. `Get ( ApplicationLanguage )` /
/// `Get ( SystemLanguage )` return these names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Languages {
    /// The installation's language; it also picks the names written into
    /// a new file (§2.4).
    pub application: String,
    /// Windows' language.
    pub system: String,
}

impl Default for Languages {
    /// BaseCraft's French UI on a French system (§2.1 G01).
    fn default() -> Self {
        Languages {
            application: "French".into(),
            system: "French".into(),
        }
    }
}

static LANGUAGES: LazyLock<RwLock<Languages>> = LazyLock::new(Default::default);

/// The current host languages ([`Languages::default`] until set).
pub fn languages() -> Languages {
    LANGUAGES.read().map(|l| l.clone()).unwrap_or_default()
}

/// Sets the host languages, for the whole process.
pub fn set_languages(l: Languages) {
    if let Ok(mut g) = LANGUAGES.write() {
        *g = l;
    }
}

/// Index language codes (byte 7 of a field's definition, LOC-02 §2.3,
/// REC-03): 2 `Unicode`, 3 `Unicode_Standard`, 21 English, 24 French,
/// 41 Swedish; 25 German and 31 Japanese are 🔸 (read from their files,
/// not named by an export).
pub const INDEX_UNICODE: u16 = 2;

/// The default index language of the fields a new file creates with its
/// first table (LOC-02 §2.3): the file locale's language, never the
/// application's. fr and fr-custom 24, de 25, ja 31 (🔸 en 21 not
/// observed as a default). It is the locale's `LocaleID.IDNum`, which
/// numbers languages as index languages do. The primary key takes
/// [`INDEX_UNICODE`] instead. 🔸 A field added later uses the same rule.
pub fn default_index_language(file: &LocaleElements) -> u16 {
    u16::try_from(file.id_num).unwrap_or(24)
}

// ------------------------------------------------------------------ JSON

enum J {
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<String>),
    Obj(Vec<(&'static str, J)>),
}

fn s(v: &str) -> J {
    J::Str(v.to_string())
}
fn arr(v: &[String]) -> J {
    J::Arr(v.to_vec())
}

impl LocaleElements {
    fn tree(&self, active: bool) -> J {
        use J::{Bool, Num, Obj};
        Obj(vec![
            ("APIVers", Num(1)),
            (
                "Currency",
                Obj(vec![
                    ("Leading", Bool(self.currency_leading)),
                    ("Symbol", s(&self.currency_symbol)),
                ]),
            ),
            (
                "Date",
                Obj(vec![
                    (
                        "DMQ",
                        Obj(vec![
                            ("1stDayOfWeek", Num(self.first_day_of_week)),
                            (
                                "DaysOfWeek",
                                Obj(vec![
                                    ("AbbrvList", arr(&self.day_abbrevs)),
                                    ("NameList", arr(&self.day_names)),
                                ]),
                            ),
                            (
                                "Months",
                                Obj(vec![
                                    ("AbbrvList", arr(&self.month_abbrevs)),
                                    ("NameList", arr(&self.month_names)),
                                ]),
                            ),
                            (
                                "Quarters",
                                Obj(vec![
                                    ("AbbrvList", arr(&self.quarter_abbrevs)),
                                    ("NameList", arr(&self.quarter_names)),
                                ]),
                            ),
                        ]),
                    ),
                    (
                        "DateNums",
                        Obj(vec![
                            ("0d", Bool(self.pad_day)),
                            ("0m", Bool(self.pad_month)),
                            ("YYyy", Bool(self.four_digit_year)),
                        ]),
                    ),
                    ("DateOrderID", Num(self.date_order.id())),
                    ("DateOrderName", s(self.date_order.name())),
                    (
                        self.date_order.name(),
                        Obj(vec![
                            (
                                "ElementArray",
                                Obj(vec![
                                    ("NameList", arr(&self.long_date_elements)),
                                    ("SepList", arr(&self.long_date_seps)),
                                ]),
                            ),
                            ("MustUseLocalesSep", Bool(self.must_use_locales_sep)),
                        ]),
                    ),
                    ("Sep", J::Str(self.date_sep.to_string())),
                ]),
            ),
            (
                "LocaleID",
                Obj(vec![
                    ("IDNum", Num(self.id_num)),
                    ("IDStr", s(&self.id_str)),
                    ("ISOLangCode", s(&self.iso_lang_code)),
                    ("LID", s(&self.id_str)),
                    ("Name", s(&self.name)),
                ]),
            ),
            (
                "Misc",
                Obj(vec![
                    ("Active", Bool(active)),
                    ("Metric", Bool(self.metric)),
                ]),
            ),
            (
                "Num",
                Obj(vec![
                    ("1000s", s(&self.thousands_sep)),
                    ("Decimal", J::Str(self.decimal_sep.to_string())),
                    ("Lead0", Bool(self.lead_zero)),
                ]),
            ),
            (
                "Text",
                Obj(vec![
                    ("SQuotLead", s(&self.smart_quote_lead)),
                    ("SQuotTrail", s(&self.smart_quote_trail)),
                    ("Sep", J::Str(self.list_sep.to_string())),
                ]),
            ),
            (
                "Time",
                Obj(vec![
                    ("12h", Bool(self.twelve_hour)),
                    (
                        "HMS",
                        Obj(vec![
                            ("0h", Bool(self.pad_hour)),
                            ("24h", s(&self.hms_24h)),
                            ("Seconds", Bool(self.hms_seconds)),
                        ]),
                    ),
                    (
                        "NightDay",
                        Obj(vec![
                            ("12hSuffix", Bool(self.suffix_12h)),
                            ("amStr", s(&self.am)),
                            ("pmStr", s(&self.pm)),
                        ]),
                    ),
                    ("Sep", J::Str(self.time_sep.to_string())),
                ]),
            ),
        ])
    }

    /// These elements with `LocaleID.Name` in the application's language
    /// (§2.5). 🔸 Only the French names were observed; the English ones are
    /// `IDStr`'s.
    pub fn named_in(&self, application: &str) -> LocaleElements {
        let mut l = self.clone();
        if application == "English" {
            l.name.clone_from(&l.id_str);
        }
        l
    }

    /// The exact text of `Get(FileLocaleElements)` /
    /// `Get(SystemLocaleElements)` (§2.8). `active` is `Misc.Active`.
    pub fn to_json(&self, active: bool) -> String {
        let mut out = String::new();
        write_json(&self.tree(active), 0, &mut out);
        out
    }

    /// Every leaf as `(path, compact JSON value)`, paths as in §3.1
    /// (`Date.DMQ.1stDayOfWeek`), keys sorted. Arrays are one leaf.
    pub fn flatten(&self, active: bool) -> Vec<(String, String)> {
        let mut out = Vec::new();
        flatten(&self.tree(active), "", &mut out);
        out
    }
}

/// Strings are written as is: §2.8 escapes nothing, and no element holds
/// a quote or a backslash.
fn quote(v: &str) -> String {
    format!("\"{v}\"")
}

fn sorted<'a>(members: &'a [(&'static str, J)]) -> Vec<&'a (&'static str, J)> {
    let mut m: Vec<_> = members.iter().collect();
    m.sort_by_key(|(k, _)| *k);
    m
}

fn write_json(v: &J, depth: usize, out: &mut String) {
    let ind = |d: usize| "\t".repeat(d);
    match v {
        J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        J::Num(n) => out.push_str(&n.to_string()),
        J::Str(t) => out.push_str(&quote(t)),
        J::Arr(items) => {
            out.push('[');
            for (i, it) in items.iter().enumerate() {
                out.push('\r');
                out.push_str(&ind(depth + 1));
                out.push_str(&quote(it));
                if i + 1 < items.len() {
                    out.push(',');
                }
            }
            out.push('\r');
            out.push_str(&ind(depth));
            out.push(']');
        }
        J::Obj(members) => {
            out.push('{');
            let m = sorted(members);
            for (i, (k, v)) in m.iter().enumerate() {
                out.push('\r');
                out.push_str(&ind(depth + 1));
                out.push_str(&quote(k));
                out.push_str(" : ");
                if matches!(v, J::Arr(_) | J::Obj(_)) {
                    out.push('\r');
                    out.push_str(&ind(depth + 1));
                }
                write_json(v, depth + 1, out);
                if i + 1 < m.len() {
                    out.push(',');
                }
            }
            out.push('\r');
            out.push_str(&ind(depth));
            out.push('}');
        }
    }
}

fn flatten(v: &J, path: &str, out: &mut Vec<(String, String)>) {
    let leaf = match v {
        J::Bool(b) => b.to_string(),
        J::Num(n) => n.to_string(),
        J::Str(t) => quote(t),
        J::Arr(items) => format!(
            "[{}]",
            items.iter().map(|i| quote(i)).collect::<Vec<_>>().join(",")
        ),
        J::Obj(members) => {
            for (k, v) in sorted(members) {
                let p = if path.is_empty() {
                    k.to_string()
                } else {
                    format!("{path}.{k}")
                };
                flatten(v, &p, out);
            }
            return;
        }
    };
    out.push((path.to_string(), leaf));
}

// ------------------------------------------------- Windows settings (§2.9)

/// The Windows user regional settings LOC-01 §2.9 maps to elements
/// (registry values under `HKCU\Control Panel\International`). Reading
/// them is left to the integrator.
///
/// `iFirstDayOfWeek` and `sLongDate` are not here: §2.9 observes that
/// neither reaches the elements (the language's values are used).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowsSettings {
    /// `LocaleName`, e.g. `fr-FR`; only the language part is used.
    pub locale_name: String,
    /// `sShortDate`, e.g. `dd/MM/yyyy`.
    pub short_date: String,
    /// `sTimeFormat`, e.g. `h:mm:ss tt`.
    pub time_format: String,
    /// `s1159` / `s2359`.
    pub am_symbol: String,
    pub pm_symbol: String,
    /// `sDecimal`, `sThousand`, `sList`.
    pub decimal: String,
    pub thousand: String,
    pub list: String,
    /// `sCurrency`.
    pub currency: String,
    /// The currency symbol precedes the amount.
    pub currency_leading: bool,
    /// `iMeasure`: 0 is metric.
    pub measure: u32,
}

/// Language-level data (names, locale ID, first day of week, long-date
/// elements) for an ISO 639-1 code, from the observed files.
pub fn language_data(iso: &str) -> Option<&'static LocaleElements> {
    Some(match iso {
        "fr" => fr_fr(),
        "en" => en_us(),
        "de" => de_de(),
        "ja" => ja_jp(),
        _ => return None,
    })
}

/// The usual short formats of the common regions, for the systems that give
/// only a language and a region (macOS, Linux): tag, date, time, decimal and
/// thousands separators, currency symbol, and whether it precedes the amount.
/// Public knowledge of those systems, not FileMaker's. Left out, their
/// sources disagreeing on the decimal separator: fr-CH, it-CH, en-ZA. Where
/// the AM/PM text precedes the time (ko-KR, zh-TW), 24 hours.
type Region = (
    &'static str,
    &'static str,
    &'static str,
    [&'static str; 2],
    (&'static str, bool),
);
const REGIONS: [Region; 28] = [
    ("en-gb", "dd/MM/yyyy", "HH:mm", [".", ","], ("£", true)),
    ("en-ie", "dd/MM/yyyy", "HH:mm", [".", ","], ("€", true)),
    ("en-au", "d/MM/yyyy", "h:mm tt", [".", ","], ("$", true)),
    ("en-nz", "d/MM/yyyy", "h:mm tt", [".", ","], ("$", true)),
    ("en-ca", "yyyy-MM-dd", "h:mm tt", [".", ","], ("$", true)),
    ("en-in", "dd/MM/yyyy", "h:mm tt", [".", ","], ("₹", true)),
    (
        "fr-be",
        "dd/MM/yyyy",
        "HH:mm",
        [",", "\u{202F}"],
        ("€", false),
    ),
    (
        "fr-ca",
        "yyyy-MM-dd",
        "HH:mm",
        [",", "\u{A0}"],
        ("$", false),
    ),
    ("de-ch", "dd.MM.yyyy", "HH:mm", [".", "’"], ("CHF", true)),
    ("de-li", "dd.MM.yyyy", "HH:mm", [".", "’"], ("CHF", true)),
    ("es-es", "dd/MM/yyyy", "H:mm", [",", "."], ("€", false)),
    ("es-mx", "dd/MM/yyyy", "HH:mm", [".", ","], ("$", true)),
    ("es-ar", "d/M/yyyy", "HH:mm", [",", "."], ("$", true)),
    ("es-cl", "dd-MM-yyyy", "HH:mm", [",", "."], ("$", true)),
    ("it-it", "dd/MM/yyyy", "HH:mm", [",", "."], ("€", false)),
    ("nl-nl", "dd-MM-yyyy", "HH:mm", [",", "."], ("€", true)),
    ("nl-be", "d/MM/yyyy", "HH:mm", [",", "."], ("€", true)),
    ("pt-br", "dd/MM/yyyy", "HH:mm", [",", "."], ("R$", true)),
    (
        "pt-pt",
        "dd/MM/yyyy",
        "HH:mm",
        [",", "\u{A0}"],
        ("€", false),
    ),
    (
        "sv-se",
        "yyyy-MM-dd",
        "HH:mm",
        [",", "\u{A0}"],
        ("kr", false),
    ),
    ("da-dk", "dd-MM-yyyy", "HH:mm", [",", "."], ("kr.", false)),
    (
        "nb-no",
        "dd.MM.yyyy",
        "HH:mm",
        [",", "\u{A0}"],
        ("kr", false),
    ),
    ("fi-fi", "d.M.yyyy", "H.mm", [",", "\u{A0}"], ("€", false)),
    (
        "pl-pl",
        "dd.MM.yyyy",
        "HH:mm",
        [",", "\u{A0}"],
        ("zł", false),
    ),
    (
        "cs-cz",
        "dd.MM.yyyy",
        "H:mm",
        [",", "\u{A0}"],
        ("Kč", false),
    ),
    ("zh-cn", "yyyy/M/d", "HH:mm", [".", ","], ("¥", true)),
    ("zh-tw", "yyyy/M/d", "HH:mm", [".", ","], ("NT$", true)),
    ("ko-kr", "yyyy-MM-dd", "HH:mm", [".", ","], ("₩", true)),
];

/// The formats of a language tag (`de-DE`, `de_DE.UTF-8`, `de-Latn-AT`):
/// LOC-01's four, the regions that write dates and the decimal separator
/// exactly so, and [`REGIONS`]. `None` when they are not known, as for a
/// language alone whose big regions differ (`en`, `es`, `pt`, `zh`…). A
/// language LOC-01 does not describe has English names.
pub fn from_tag(tag: &str) -> Option<LocaleElements> {
    let tag = tag.split(['.', '@']).next()?.to_ascii_lowercase();
    let mut parts = tag.split(['-', '_']);
    let language = parts.next()?;
    // A script (`Latn`) has four letters.
    let region = parts.find(|p| p.len() != 4).unwrap_or("");
    let (language, region) = match (language, region) {
        ("fr", "fr") => return Some(fr_fr().clone()),
        ("en", "us") => return Some(en_us().clone()),
        ("de", "" | "de" | "at" | "lu") => return Some(de_de().clone()),
        ("ja", "" | "jp") => return Some(ja_jp().clone()),
        ("nb" | "nn" | "no", "" | "no") => ("nb", "no"),
        ("it", "") => ("it", "it"),
        ("da", "") => ("da", "dk"),
        ("fi", "") => ("fi", "fi"),
        ("pl", "") => ("pl", "pl"),
        ("cs", "") => ("cs", "cz"),
        ("ko", "" | "kr") => ("ko", "kr"),
        other => other,
    };
    let name = format!("{language}-{region}");
    let row = REGIONS.iter().find(|r| r.0 == name)?;
    let (_, date, time, [decimal, thousand], (currency, leading)) = *row;
    let marker = |s: &str| if time.contains("tt") { s } else { "" }.to_string();
    from_windows(&WindowsSettings {
        locale_name: language_data(language).map_or("en", |_| language).into(),
        short_date: date.into(),
        time_format: time.into(),
        am_symbol: marker("AM"),
        pm_symbol: marker("PM"),
        decimal: decimal.into(),
        thousand: thousand.into(),
        list: if decimal == "," { ";" } else { "," }.into(),
        currency: currency.into(),
        currency_leading: leading,
        measure: 0,
    })
}

/// Runs of one pattern letter, outside quoted text: `(letter, count, start,
/// end)` in chars.
fn runs(pattern: &str, letters: &[char]) -> Vec<(char, usize, usize, usize)> {
    let cs: Vec<char> = pattern.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut quoted = false;
    while i < cs.len() {
        let c = cs[i];
        let start = i;
        while i < cs.len() && cs[i] == c {
            i += 1;
        }
        quoted ^= c == '\'' && (i - start) % 2 == 1;
        if letters.contains(&c) && !quoted {
            out.push((c, i - start, start, i));
        }
    }
    out
}

fn first_char(s: &str, default: char) -> char {
    s.chars().next().unwrap_or(default)
}

/// The literal between two runs of `pattern`: its first character that can
/// separate two numbers. Not a quote, a space or a letter (`d 'de' M`), nor
/// one that is not ASCII, which `reg` may have damaged: what is written with
/// it would not read back.
fn literal(pattern: &str, from: usize, to: usize) -> Option<char> {
    let mut between = pattern.chars().skip(from).take(to.saturating_sub(from));
    between.find(|c| c.is_ascii_punctuation() && !matches!(c, '\'' | '?'))
}

/// Maps Windows regional settings to locale elements (§2.9). `None` when
/// the language has no known language data ([`language_data`]).
pub fn from_windows(w: &WindowsSettings) -> Option<LocaleElements> {
    let lang = w.locale_name.split('-').next().unwrap_or("");
    let mut e = language_data(lang)?.clone();

    // Short date: order of the d/M/y runs, separator between the first two.
    // `ddd` is a weekday.
    let mut date = runs(&w.short_date, &['d', 'M', 'y']);
    date.retain(|r| r.0 != 'd' || r.1 < 3);
    let order: String = date.iter().map(|r| r.0).collect();
    e.date_order = match order.as_str() {
        "Mdy" => DateOrder::Mdy,
        "dMy" => DateOrder::Dmy,
        "yMd" => DateOrder::Ymd,
        _ => e.date_order,
    };
    if let [a, b, ..] = date.as_slice() {
        e.date_sep = literal(&w.short_date, a.3, b.2).unwrap_or(e.date_sep);
    }
    for (c, n, ..) in &date {
        match c {
            'd' => e.pad_day = *n >= 2,
            'M' => e.pad_month = *n >= 2,
            _ => e.four_digit_year = *n >= 4,
        }
    }

    // Time: separator between the hour and minute runs.
    let time = runs(&w.time_format, &['H', 'h', 'm', 't']);
    let hour = time.iter().find(|r| matches!(r.0, 'H' | 'h'));
    let minute = time.iter().find(|r| r.0 == 'm');
    let tt = time.iter().find(|r| r.0 == 't');
    if let (Some(h), Some(m)) = (hour, minute) {
        e.time_sep = literal(&w.time_format, h.3, m.2).unwrap_or(e.time_sep);
    }
    if let Some(h) = hour {
        e.pad_hour = h.1 >= 2;
        e.twelve_hour = h.0 == 'h' && tt.is_some();
        e.suffix_12h = tt.is_none_or(|t| t.2 > h.2);
    }
    let marker = |s: &str| {
        if s.is_empty() {
            String::new()
        } else {
            format!(" {s}")
        }
    };
    e.am = marker(&w.am_symbol);
    e.pm = marker(&w.pm_symbol);
    // Without two markers 1 and 13 hours would be written alike.
    e.twelve_hour &= !e.am.is_empty() && !e.pm.is_empty() && e.am != e.pm;

    e.decimal_sep = first_char(&w.decimal, e.decimal_sep);
    e.thousands_sep = w.thousand.clone();
    e.list_sep = first_char(&w.list, e.list_sep);
    e.currency_symbol = w.currency.clone();
    e.currency_leading = w.currency_leading;
    e.metric = w.measure == 0;
    Some(e)
}

// --------------------------------------------- Use System Formats (§2.3)

/// File Options › Text › *Data entry* (§2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataEntryOption {
    /// "Always use current system settings", the default for a new file.
    #[default]
    AlwaysSystem,
    /// "Always use file's saved settings".
    AlwaysFile,
    /// "Ask whenever settings are different".
    Ask,
}

/// The buttons of the "Ask" dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskChoice {
    /// "System's settings" / "Paramètres du système".
    System,
    /// "File's settings" / "Paramètres du fichier".
    File,
}

/// The *Use System Formats* state of one open file (§2.2): `true` is
/// state 1, the system locale is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UseSystemFormats(pub bool);

impl UseSystemFormats {
    /// State on opening a file (§2.3 item 1). `ask` shows the dialog; it
    /// is called only with [`DataEntryOption::Ask`] and when the two
    /// locales differ. Identical locales give state 1 (not observed, and
    /// not observable, §2.2).
    pub fn on_open(
        option: DataEntryOption,
        file: &LocaleElements,
        system: &LocaleElements,
        ask: impl FnOnce() -> AskChoice,
    ) -> Self {
        UseSystemFormats(match option {
            DataEntryOption::AlwaysSystem => true,
            DataEntryOption::AlwaysFile => false,
            DataEntryOption::Ask => file == system || ask() == AskChoice::System,
        })
    }

    /// A change of the File Options choice on the open file (§2.3 item 2).
    /// `Ask` leaves the state as it is.
    pub fn option_changed(&mut self, option: DataEntryOption) {
        match option {
            DataEntryOption::AlwaysSystem => self.0 = true,
            DataEntryOption::AlwaysFile => self.0 = false,
            DataEntryOption::Ask => {}
        }
    }

    /// Format › Use System Formats (§2.3 item 3).
    pub fn toggle(&mut self) {
        self.0 = !self.0;
    }

    /// The script step `Set Use System Formats [On|Off]` (§2.3 item 4).
    pub fn set(&mut self, on: bool) {
        self.0 = on;
    }

    /// `Get(UseSystemFormatsState)`.
    pub fn state(self) -> u8 {
        u8::from(self.0)
    }

    /// The active locale: the system's in state 1, the file's in state 0.
    /// Conversions always use the file locale (§2.4); this one governs
    /// formula syntax (§2.4.1), data entry, find requests and display.
    pub fn active<'a>(
        self,
        file: &'a LocaleElements,
        system: &'a LocaleElements,
    ) -> &'a LocaleElements {
        if self.0 { system } else { file }
    }

    /// `Get(FileLocaleElements)`: `Misc.Active` is the negated state.
    pub fn file_locale_elements(self, file: &LocaleElements) -> String {
        file.to_json(!self.0)
    }

    /// `Get(SystemLocaleElements)`: `Misc.Active` is the state.
    pub fn system_locale_elements(self, system: &LocaleElements) -> String {
        system.to_json(self.0)
    }
}

// ------------------------------------- System and active locale (§2.4.1)

static SYSTEM: LazyLock<RwLock<&'static LocaleElements>> = LazyLock::new(|| RwLock::new(fr_fr()));

/// The system locale (§2.2, §2.9): host state, the Windows regional
/// format read at startup. [`fr_fr`] until set.
pub fn system_locale() -> &'static LocaleElements {
    SYSTEM.read().map_or_else(|_| fr_fr(), |l| *l)
}

/// Sets the system locale, for the whole process.
pub fn set_system_locale(l: &'static LocaleElements) {
    if let Ok(mut g) = SYSTEM.write() {
        *g = l;
    }
}

static COMPUTER: LazyLock<RwLock<Option<&'static LocaleElements>>> =
    LazyLock::new(|| RwLock::new(Some(fr_fr())));

/// The computer's own formats; `None` when they are not known. [`fr_fr`]
/// until read.
pub fn computer_locale() -> Option<&'static LocaleElements> {
    COMPUTER.read().map_or_else(|_| Some(fr_fr()), |l| *l)
}

/// The computer's formats, which are the system locale's too: [`iso`] when
/// they are not known, until a file gives its own.
pub fn set_computer_locale(known: Option<&'static LocaleElements>) {
    if let Ok(mut g) = COMPUTER.write() {
        *g = known;
    }
    set_system_locale(known.unwrap_or(iso()));
}

/// The formats of a computer whose own are not known: year-month-day, 24
/// hours, a decimal point. The one date nobody reads as another day.
/// BaseCraft's choice.
pub fn iso() -> &'static LocaleElements {
    static ISO: LazyLock<LocaleElements> = LazyLock::new(|| LocaleElements {
        date_order: DateOrder::Ymd,
        date_sep: '-',
        pad_day: true,
        pad_month: true,
        twelve_hour: false,
        pad_hour: true,
        am: String::new(),
        pm: String::new(),
        metric: true,
        ..build_en_us()
    });
    &ISO
}

/// The active locale under the file's *Data entry* choice (§2.3,
/// §2.4.1): the system's for "Always use current system settings", the
/// file's for "Always use file's saved settings". Formula syntax (the
/// decimal of number literals, the argument separator) follows it.
///
/// 🔸 "Ask" is taken as state 1 (the system's): the dialog's answer is
/// session state, see [`UseSystemFormats::on_open`].
pub fn active_locale<'a>(
    file: &'a LocaleElements,
    system: &'a LocaleElements,
    setting: DataEntryOption,
) -> &'a LocaleElements {
    match setting {
        DataEntryOption::AlwaysFile => file,
        DataEntryOption::AlwaysSystem | DataEntryOption::Ask => system,
    }
}
