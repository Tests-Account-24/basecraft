//! LAY-03 v1.3: what a field object displays under its data format.
//!
//! [`display`] turns a field's stored text, its data type and the object's
//! [`FieldFormat`] into the shown text, as observed for fr-FR. Month and
//! day names and the numeric date order come from the active
//! [`LocaleElements`] (the system's or the file's, §2.9.8); the
//! « système » formats and the « Paramètres système » separators always
//! from the system's. Every other label and separator is the object's own
//! (§2.8.1). The
//! stored form (key `0D`, §2.8) is read and written by the storage layer
//! (`fmstore::layouts::{decode_format, encode_format}`).
//!
//! Choices (🔸):
//! - « Tel que saisi » and « Général » show the stored text; every other
//!   number format shows empty when CAL-02 text → number finds no digit.
//! - Fixed decimals, grouping, the negative form and « Si valeur = 0 »
//!   apply to Décimal, Devise and Pourcentage alike.
//! - The system formats ignore the 12-hour option and wrap at 24 hours.
//! - Formats 3–6 (v1.5 §2.11): the four elements of the active locale's
//!   order ([`LocaleElements::format_order`]), each followed by its
//!   separator ([`LocaleElements::format_seps`]), the file's own; the
//!   day and month numbers take the object's leading characters.

use cal02::Decimal;
use cal15::cal;
use fmlocale::LocaleElements;

/// The data formats of one field object (inspector, *Formatage des
/// données*); a timestamp uses both `date` and `time`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldFormat {
    pub number: NumberFormat,
    pub date: DateFormat,
    /// Leading characters, separators and the custom date (§2.8.4–2.8.5).
    pub date_opts: DateOptions,
    pub time: TimeFormat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumberStyle {
    /// « Tel que saisi ».
    #[default]
    AsEntered,
    /// « Général ».
    General,
    /// « Booléen »: the object's labels.
    Boolean,
    /// « Décimal ».
    Decimal,
    /// « Devise ».
    Currency,
    /// « Pourcentage ».
    Percent,
    /// « Notation scientifique ».
    Scientific,
}

/// The negative styles (byte 5, §2.3 and §2.8.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Negative {
    /// 0 `-1234`.
    #[default]
    Minus,
    /// 1 `1234-`.
    Trailing,
    /// 2 `(1234)`.
    Parens,
    /// 3 `<1234>`.
    Angle,
    /// 4 `1234 CR`.
    Cr,
    /// 5 `▲1234`.
    Triangle,
    /// 6: not in the inspector's list; the absolute value, no mark.
    Absolute6,
    /// 7: the same.
    Absolute7,
}

/// Where the symbol goes (bits `0004`, `0800`, `0C00`, §2.8.2), for
/// Décimal (notation) and Devise (currency position). Devise and
/// Pourcentage always carry `0004` (§2.9.2: without it they are a plain
/// number, read as Décimal); the `%` does not move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Notation {
    /// « Aucun »: no symbol (Devise: after, the French default).
    #[default]
    None,
    /// `#-1234`: before the minus sign, outside the negative form.
    SymbolSign,
    /// `-#1234`: before the number, after the minus sign.
    SignSymbol,
    /// `-1234#`: after the number.
    After,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberFormat {
    pub style: NumberStyle,
    /// « Nombre fixe de décimales » (byte 27 the count).
    pub decimals: Option<u32>,
    /// « Si valeur = 0, ne pas afficher ».
    pub hide_zero: bool,
    /// « Utiliser le séparateur de milliers » (bit `0002`).
    pub thousands: bool,
    /// « Paramètres système »: both separators from the system, and the
    /// thousands grouped whatever `thousands` says (§2.9.1).
    pub system_separators: bool,
    /// The object's separators (bytes 18–19, 20–21), used without
    /// « Paramètres système ».
    pub thousands_sep: char,
    pub decimal_sep: char,
    pub negative: Negative,
    pub notation: Notation,
    /// The symbol (bytes 6–17, up to 6 characters): currency or notation.
    pub symbol: String,
    /// A colour for negative values (bit `1000`); `color` is bytes 22–25.
    pub negative_color: bool,
    pub color: [u8; 4],
    /// The Booléen labels (bytes 28–43, 44–59).
    pub true_label: String,
    pub false_label: String,
}

impl Default for NumberFormat {
    /// The fr-FR defaults of §2.2 and §2.8.1 (« Paramètres système » off:
    /// the default Décimal does not group, §2.2).
    fn default() -> Self {
        NumberFormat {
            style: NumberStyle::AsEntered,
            decimals: None,
            hide_zero: false,
            thousands: false,
            system_separators: false,
            thousands_sep: '\u{202F}',
            decimal_sep: ',',
            negative: Negative::Minus,
            notation: Notation::None,
            symbol: "€".into(),
            negative_color: false,
            color: [0xDD, 0, 0, 0],
            true_label: "Oui".into(),
            false_label: "Non".into(),
        }
    }
}

/// The date formats (byte 60, §2.8.4), named by the inspector's examples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateFormat {
    /// 0.
    #[default]
    AsEntered,
    /// 1 « Personnalisé » ([`DateOptions::elements`]).
    Custom,
    /// 2 `25/12/24`.
    Short2,
    /// 7 `25/12/2024`.
    Short4,
    /// 3 `25 déc. 2024`.
    AbbrevMonth,
    /// 4 `25 décembre 2024`.
    LongMonth,
    /// 5 `mer. 25 déc. 2024`.
    AbbrevWeekday,
    /// 6 `mercredi 25 décembre 2024`.
    LongWeekday,
    /// 8 « Date système courte ».
    SystemShort,
    /// 9 « Date système longue »: the day without a leading zero.
    SystemLong,
}

/// A leading character (0 none, 1 zero, 2 space).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lead {
    #[default]
    None,
    Zero,
    Space,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateOptions {
    /// Byte 63 / 62 (default zero).
    pub day_lead: Lead,
    pub month_lead: Lead,
    /// Bytes 64–65: the separator of formats 2 and 7.
    pub separator: char,
    /// Bytes 66–69: the custom date's elements (codes 0–10).
    pub elements: [u8; 4],
    /// Bytes 70–149: before element 1, then after elements 1–4.
    pub separators: [String; 5],
}

impl Default for DateOptions {
    fn default() -> Self {
        DateOptions {
            day_lead: Lead::Zero,
            month_lead: Lead::Zero,
            separator: '/',
            elements: [0; 4],
            separators: Default::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeStyle {
    #[default]
    AsEntered,
    /// `hhmmss`.
    Hms,
    /// `hhmm`.
    Hm,
    /// `mmss`: whole minutes.
    Ms,
    /// `hh`.
    H,
    /// `mm`: whole minutes.
    M,
    /// `ss`: whole seconds.
    S,
    /// « Heure système courte ».
    SystemShort,
    /// « Heure système longue ».
    SystemLong,
}

/// A time format (§2.5, §2.8.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeFormat {
    pub style: TimeStyle,
    /// 12 hours (byte 151 bit `10` cleared).
    pub twelve_hour: bool,
    /// The « avant midi » / « après midi » texts (bytes 158–189).
    pub am: String,
    pub pm: String,
    /// Bytes 153 (default none) and 154 (default zero).
    pub hour_lead: Lead,
    pub minsec_lead: Lead,
    /// Bytes 156–157.
    pub separator: char,
}

impl Default for TimeFormat {
    fn default() -> Self {
        TimeFormat {
            style: TimeStyle::AsEntered,
            twelve_hour: false,
            am: String::new(),
            pm: String::new(),
            hour_lead: Lead::None,
            minsec_lead: Lead::Zero,
            separator: ':',
        }
    }
}

/// The displayed text of `stored` for a field of type `data_type`
/// (`Number`, `Date`, `Time`, `Timestamp`; anything else is text, shown
/// as stored). `current_year` resolves 2-digit years of the stored text.
/// `file` is the locale of the stored text and `system` the system's (the
/// « système » formats and separators). `use_system` is the file's
/// *Options de fichier › Texte* choice, as the session's Use System
/// Formats state: names and the numeric date order come from `system`
/// when set, else from `file` (§2.9.8).
pub fn display(
    stored: &str,
    data_type: &str,
    fmt: &FieldFormat,
    current_year: i32,
    file: &'static LocaleElements,
    system: &'static LocaleElements,
    use_system: bool,
) -> String {
    let ctx = cal15::Ctx {
        locale: file,
        current_year,
    };
    let loc = if use_system { system } else { file };
    // v1.10 §2.11 (V53, V56): the record keeps a date or timestamp as text
    // in the form it was produced, and « as entered » under the file's
    // settings is that text; under the system's it is the value in the
    // system's form (v1.4 §2.10, V47, V49).
    match data_type {
        "Date" | "Timestamp"
            if !use_system
                && (fmt.date == DateFormat::AsEntered
                    || (data_type == "Timestamp" && fmt.time.style == TimeStyle::AsEntered)) =>
        {
            stored.into()
        }
        "Number" => number(stored, &fmt.number, file, system),
        // v1.4 §2.10: « as entered » here is the date in the system's
        // form; 🔸 an unreadable text as stored.
        "Date" => match cal15::text::parse_date(stored, &ctx) {
            Some((s, _)) => date_text(s, fmt, loc, system),
            None if fmt.date == DateFormat::AsEntered => stored.into(),
            None => String::new(),
        },
        "Time" if fmt.time.style == TimeStyle::AsEntered && !use_system => stored.into(),
        // v1.11 §2.11.1 (V63): under the system's settings the time in the
        // system's form, its seconds always unless it was stored with an
        // AM/PM text (`8:30` → `08:30:00`, `8:30:00 AM` → `08:30`); 🔸 an
        // unreadable text as stored.
        "Time" if fmt.time.style == TimeStyle::AsEntered => cal15::text::parse_time(stored, &ctx)
            .map_or_else(
                || stored.into(),
                |(us, twelve)| cal15::text::format_time(us, twelve, system),
            ),
        "Time" => cal15::text::parse_time(stored, &ctx)
            .map(|(us, _)| time_text(us, fmt, loc, system))
            .unwrap_or_default(),
        // §2.9.6: either part as entered shows the whole as entered, here
        // in the system's form (v1.5 §2.11, V47); 🔸 an unreadable text as
        // stored.
        "Timestamp"
            if fmt.date == DateFormat::AsEntered || fmt.time.style == TimeStyle::AsEntered =>
        {
            cal15::text::parse_timestamp(stored, &ctx).map_or_else(
                || stored.into(),
                |us| cal15::text::format_timestamp(us, loc),
            )
        }
        "Timestamp" => cal15::text::parse_timestamp(stored, &ctx)
            .map(|us| {
                let serial = i64::try_from(us.div_euclid(DAY_US)).unwrap_or(0) + 1;
                format!(
                    "{} {}",
                    date_text(serial, fmt, loc, system),
                    time_text(us.rem_euclid(DAY_US), fmt, loc, system)
                )
            })
            .unwrap_or_default(),
        _ => stored.into(),
    }
}

const DAY_US: i128 = 86_400 * 1_000_000;

/// The (thousands, decimal) separators the number format uses, and
/// whether it groups (§2.8.3, §2.9.1).
fn separators(f: &NumberFormat, system: &LocaleElements) -> (Option<String>, char) {
    if f.system_separators {
        (Some(system.thousands_sep.clone()), system.decimal_sep)
    } else {
        (
            f.thousands.then(|| f.thousands_sep.to_string()),
            f.decimal_sep,
        )
    }
}

fn number(
    stored: &str,
    f: &NumberFormat,
    loc: &'static LocaleElements,
    system: &'static LocaleElements,
) -> String {
    use NumberStyle as N;
    if f.style == N::AsEntered {
        return stored.into();
    }
    let l = cal02::Locale {
        decimal: loc.decimal_sep,
        month_first: false,
    };
    let n = cal02::text_to_number(stored, &l).ok().flatten();
    if f.style == N::General {
        let short = n.and_then(|n| general(&n.visible(), loc.decimal_sep));
        return short.unwrap_or_else(|| stored.into());
    }
    let Some(n) = n else {
        return String::new();
    };
    let mut x = n.visible();
    let (tsep, dsep) = separators(f, system);
    match f.style {
        N::Boolean => {
            return if x.is_zero() {
                &f.false_label
            } else {
                &f.true_label
            }
            .clone();
        }
        // v1.4 §2.10 (V45): 🔸 the decimal mark is the file's.
        N::Scientific => return scientific(&x, loc.decimal_sep),
        N::Percent => x = x.mul(&Decimal::from_i64(100)),
        _ => {}
    }
    if let Some(d) = f.decimals {
        x = x.round(i64::from(d));
    }
    if f.hide_zero && x.is_zero() {
        return String::new();
    }
    let body = plain(&x, f.decimals, tsep.as_deref(), dsep);
    let sym = f.symbol.as_str();
    // The symbol and its position; `outside`: before the negative form.
    let (inner, outside) = match (f.style, f.notation) {
        (N::Percent, _) => (format!("{body}%"), ""),
        (N::Decimal, Notation::None) => (body, ""),
        (_, Notation::None | Notation::After) => (format!("{body}{sym}"), ""),
        (_, Notation::SignSymbol) => (format!("{sym}{body}"), ""),
        (_, Notation::SymbolSign) => (body, sym),
    };
    if !x.is_negative() {
        return format!("{outside}{inner}");
    }
    let signed = match f.negative {
        Negative::Minus => format!("-{inner}"),
        Negative::Trailing => format!("{inner}-"),
        Negative::Parens => format!("({inner})"),
        Negative::Angle => format!("<{inner}>"),
        Negative::Cr => format!("{inner} CR"),
        Negative::Triangle => format!("▲{inner}"),
        Negative::Absolute6 | Negative::Absolute7 => inner,
    };
    format!("{outside}{signed}")
}

/// `x` in General format, as FileMaker Pro 26.0.1 shortens it; `None` when it
/// shows as typed, because eight digits are enough to write it (`0.00012345`:
/// the zeros after the point count, the one before it doesn't). At most nine
/// digits, without a zero before the point; from 1,000,000,000 on, five
/// digits and an exponent: `1.2346E+09`. Below 0.0001, ten digits and an
/// exponent where nine decimals would lose some: `3.333333333E-6`.
/// (FileMaker shows 999999999.9 as `1E-9`. Here it is `1E+09`.)
pub fn general(x: &Decimal, dec: char) -> Option<String> {
    // The digits of |x|, its last one's exponent, and how many of the digits
    // stand before the point (below 0.1: less than none).
    let parts = |x: &Decimal| {
        let (ds, e) = x.abs().digits();
        let whole = ds.len() as i64 + e;
        (ds, e, whole)
    };
    let sign = if x.is_negative() { "-" } else { "" };
    let (ds, e, whole) = parts(x);
    let written = if e < 0 {
        (-e).max(ds.len() as i64)
    } else {
        whole
    };
    if written <= 8 {
        return None;
    }
    if whole <= 9 && (written == 9 || whole > -4) {
        let short = x.round(9 - whole.max(0));
        if parts(&short).2 <= 9 {
            let s = plain(&short, None, None, dec);
            let s = s.strip_prefix('0').filter(|s| !s.is_empty()).unwrap_or(&s);
            return Some(format!("{sign}{s}"));
        }
    }
    let most = if whole > 0 { 5 } else { 10 };
    let (ds, _, whole) = parts(&x.round(most - whole));
    let (first, rest) = ds.split_at(1);
    let point = if rest.is_empty() {
        String::new()
    } else {
        dec.to_string()
    };
    let power = match whole - 1 {
        p if p < 0 => p.to_string(),
        p => format!("+{p:02}"),
    };
    Some(format!("{sign}{first}{point}{rest}E{power}"))
}

/// |x| in positional form: `decimals` fixed (padded), else as few as
/// needed; the integer part grouped by threes with `thousands`.
fn plain(x: &Decimal, decimals: Option<u32>, thousands: Option<&str>, dec: char) -> String {
    let (ds, e) = x.abs().digits();
    let (int, mut frac) = if e >= 0 {
        (ds + &"0".repeat(e as usize), String::new())
    } else {
        let k = e.unsigned_abs() as usize;
        if ds.len() > k {
            let (a, b) = ds.split_at(ds.len() - k);
            (a.to_string(), b.to_string())
        } else {
            ("0".into(), "0".repeat(k - ds.len()) + &ds)
        }
    };
    let int = int.trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    frac.truncate(frac.trim_end_matches('0').len());
    if let Some(d) = decimals {
        frac = format!("{frac:0<width$}", width = d as usize);
    }
    let int = match thousands {
        Some(sep) => {
            let n = int.len();
            let mut s = String::new();
            for (i, c) in int.chars().enumerate() {
                if i > 0 && (n - i) % 3 == 0 {
                    s.push_str(sep);
                }
                s.push(c);
            }
            s
        }
        None => int.to_string(),
    };
    if frac.is_empty() {
        int
    } else {
        format!("{int}{dec}{frac}")
    }
}

/// `1,25E+1`: a mantissa with at least one decimal, the exponent unpadded.
fn scientific(x: &Decimal, dec: char) -> String {
    if x.is_zero() {
        return format!("0{dec}0E+0");
    }
    let (ds, e) = x.abs().digits();
    let t = ds.trim_end_matches('0');
    let exp = e + ds.len() as i64 - 1;
    let rest = if t.len() > 1 { &t[1..] } else { "0" };
    let sign = if x.is_negative() { "-" } else { "" };
    let es = if exp < 0 { '-' } else { '+' };
    format!("{sign}{}{dec}{rest}E{es}{}", &t[..1], exp.unsigned_abs())
}

fn lead(n: i128, l: Lead) -> String {
    match l {
        Lead::None => n.to_string(),
        Lead::Zero => format!("{n:02}"),
        Lead::Space => format!("{n:>2}"),
    }
}

fn date_text(
    serial: i64,
    fmt: &FieldFormat,
    loc: &'static LocaleElements,
    system: &'static LocaleElements,
) -> String {
    use DateFormat::*;
    let o = &fmt.date_opts;
    let (y, m, d) = cal::ymd(serial);
    let wd = (cal::day_of_week(serial) - 1) as usize;
    let mi = (m - 1) as usize;
    let (mo, mab) = (&loc.month_names[mi], &loc.month_abbrevs[mi]);
    let (dn, dab) = (&loc.day_names[wd], &loc.day_abbrevs[wd]);
    let dd = lead(i128::from(d), o.day_lead);
    let mm = lead(i128::from(m), o.month_lead);
    let s = o.separator;
    // Formats 2 and 7: the active locale's element order (§2.9.8).
    let numeric = |yy: String| match loc.date_order {
        fmlocale::DateOrder::Mdy => format!("{mm}{s}{dd}{s}{yy}"),
        fmlocale::DateOrder::Ymd => format!("{yy}{s}{mm}{s}{dd}"),
        fmlocale::DateOrder::Dmy => format!("{dd}{s}{mm}{s}{yy}"),
    };
    // v1.4 §2.10: the active locale's quarter names (`T4` / `4ème
    // trimestre`, `Q4` / `4th Quarter`, `Q4` / `4. Quartal`).
    let (qi, year) = (mi / 3, y.to_string());
    // Formats 3–6 (v1.5 §2.11, LOC-D1 R7): the four elements in the
    // locale's order, each followed by its separator; 3 and 4 leave out
    // the weekday's full name and its separator. Japanese full forms (4,
    // 6) write the era year.
    let era = crate::japanese::year_name(serial, 0);
    let yy = format!("{:02}", y.rem_euclid(100));
    let long = |abbrev: bool, weekday: bool| {
        let mut out = loc.format_seps[0].clone();
        for (e, sep) in loc.format_order.iter().zip(&loc.format_seps[1..]) {
            out += match (*e, abbrev) {
                ("", _) => continue,
                ("D$", _) if !weekday => continue,
                ("D-$", _) => dab,
                ("M-$", _) => mab,
                ("YY#", _) => &yy,
                ("D$", true) => dab,
                ("D$", false) => dn,
                ("M$", true) => mab,
                ("M$", false) => mo,
                ("D#", _) => &dd,
                ("M#", _) => &mm,
                ("YYYY#", false) if loc.iso_lang_code == "ja" => &era,
                ("YYYY#", _) => &year,
                _ => "",
            };
            out += sep;
        }
        out
    };
    match fmt.date {
        AsEntered => cal15::text::format_date(serial, None, loc),
        Custom => {
            let mut out = o.separators[0].clone();
            for (e, sep) in o.elements.iter().zip(&o.separators[1..]) {
                out += &match e {
                    1 => dd.clone(),
                    2 => dab.clone(),
                    3 => dn.clone(),
                    4 => mm.clone(),
                    5 => mab.clone(),
                    6 => mo.clone(),
                    7 => format!("{:02}", y.rem_euclid(100)),
                    8 => y.to_string(),
                    9 => loc.quarter_abbrevs[qi].clone(),
                    10 => loc.quarter_names[qi].clone(),
                    _ => String::new(),
                };
                out += sep;
            }
            out
        }
        Short2 => numeric(format!("{:02}", y.rem_euclid(100))),
        Short4 => numeric(format!("{y:04}")),
        // The system's own short form (seen in French): in another order
        // than its reader's, 03/04 is another day.
        SystemShort => cal15::text::format_date(serial, None, system),
        AbbrevMonth => long(true, false),
        LongMonth => long(false, false),
        AbbrevWeekday => long(true, true),
        LongWeekday => long(false, true),
        SystemLong => system_long(serial, system),
    }
}

/// The computer's long date (§2.9.4): its language's order and separators.
/// 🔸 Seen on a French computer only. Where the short date has another
/// order than the language's (en-GB), the day, the month then the year.
fn system_long(serial: i64, system: &LocaleElements) -> String {
    use fmlocale::DateOrder::*;
    let (y, m, d) = cal::ymd(serial);
    let day = &system.day_names[(cal::day_of_week(serial) - 1) as usize];
    let month = &system.month_names[(m - 1) as usize];
    let order = &system.format_order;
    let usual = match system.iso_lang_code.as_str() {
        "en" => Mdy,
        "ja" => Ymd,
        _ => Dmy,
    };
    if system.date_order != usual {
        return format!("{day} {d} {month} {y}");
    }
    let mut out = system.format_seps[0].clone();
    for (i, (e, sep)) in order.iter().zip(&system.format_seps[1..]).enumerate() {
        out += &match *e {
            // German and Japanese repeat their first element: the year is
            // the fourth, or already written.
            "YYYY#" if i > 0 && order[0] == *e => break,
            "D$" if i > 0 && order[0] == *e => y.to_string(),
            "D$" => day.clone(),
            "D#" => d.to_string(),
            "M$" => month.clone(),
            "M#" => m.to_string(),
            "" => String::new(),
            _ => y.to_string(),
        };
        out += sep;
    }
    out
}

/// The computer's time of day (§2.9.8), `t` in seconds.
fn system_time(t: i128, seconds: bool, system: &LocaleElements) -> String {
    let (h, m, s) = (t / 3600 % 24, t / 60 % 60, t % 60);
    let (h, mark) = match (system.twelve_hour, h < 12) {
        (false, _) => (h, ""),
        (_, true) => ((h + 11) % 12 + 1, system.am.as_str()),
        (_, false) => ((h + 11) % 12 + 1, system.pm.as_str()),
    };
    let sep = system.time_sep;
    let h = lead(
        h,
        if system.pad_hour {
            Lead::Zero
        } else {
            Lead::None
        },
    );
    let s = if seconds {
        format!("{sep}{s:02}")
    } else {
        String::new()
    };
    // The markers start with a space; Windows may write them first.
    let time = format!("{h}{sep}{m:02}{s}");
    match mark.trim_start() {
        before if !system.suffix_12h && !before.is_empty() => format!("{before} {time}"),
        _ => time + mark,
    }
}

fn time_text(
    us: i128,
    fmt: &FieldFormat,
    loc: &'static LocaleElements,
    system: &'static LocaleElements,
) -> String {
    use TimeStyle::*;
    let f = &fmt.time;
    let sign = if us < 0 { "-" } else { "" };
    let t = us.abs() / 1_000_000;
    let (h, m, s, mins) = (t / 3600, t / 60 % 60, t % 60, t / 60);
    let (h, mark) = if f.twelve_hour {
        let r = h % 12;
        let mark = if h % 24 < 12 { &f.am } else { &f.pm };
        (if r == 0 { 12 } else { r }, mark.as_str())
    } else {
        (h, "")
    };
    // §2.8.6, §2.9.7: fixed decimals give the seconds zero decimals (never
    // the value's) and no lead.
    let secs = |s: i128| match fmt.number.decimals {
        Some(d) if d > 0 => {
            let (_, dec) = separators(&fmt.number, system);
            format!("{s}{dec}{}", "0".repeat(d as usize))
        }
        _ => lead(s, f.minsec_lead),
    };
    let (hl, ml, sep) = (f.hour_lead, f.minsec_lead, f.separator);
    let body = match f.style {
        AsEntered => return cal15::text::format_time(us, false, loc),
        Hms => format!("{}{sep}{}{sep}{}", lead(h, hl), lead(m, ml), secs(s)),
        Hm => format!("{}{sep}{}", lead(h, hl), lead(m, ml)),
        H => lead(h, hl),
        Ms => format!("{}{sep}{}", lead(mins, ml), secs(s)),
        M => lead(mins, ml),
        S => secs(t),
        SystemShort => return format!("{sign}{}", system_time(t, false, system)),
        SystemLong => return format!("{sign}{}", system_time(t, true, system)),
    };
    // §2.9.5: the AM/PM text, chosen by the hour, follows every FileMaker
    // format, `mmss`, `mm` and `ss` included.
    format!("{sign}{body}{mark}")
}
