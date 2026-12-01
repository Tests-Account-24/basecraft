//! LAY-03 v1.0: what a field object displays under its data format.
//!
//! [`display`] turns a field's stored text, its data type and the object's
//! [`FieldFormat`] into the shown text, as observed for fr-FR (names,
//! separators and the currency symbol come from the [`LocaleElements`]).
//! The stored form (LAY-03 v1.1 §2.7, key `0D`) is decoded into this model
//! by the storage layer (`fmstore::layouts::decode_format`).
//!
//! Choices (🔸):
//! - « Tel que saisi » and « Général » show the stored text; every other
//!   number format shows empty when CAL-02 text → number finds no digit.
//! - Fixed decimals, the thousands separator, the negative form and
//!   « Si valeur = 0 » apply to Décimal, Devise and Pourcentage alike.
//! - With `-1234`, the notation `#-1234` writes the symbol before the
//!   minus; every other negative form encloses symbol and number.
//! - A 12-hour marker text is appended as is; the system formats ignore
//!   the 12-hour option and wrap at 24 hours.
//! - Fractions of a second are dropped by the FileMaker time formats.

use cal02::Decimal;
use cal15::cal;
use fmlocale::LocaleElements;

/// The data formats of one field object (inspector, *Formatage des
/// données*); a timestamp uses both `date` and `time`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldFormat {
    pub number: NumberFormat,
    pub date: DateFormat,
    pub time: TimeFormat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumberStyle {
    /// « Tel que saisi ».
    #[default]
    AsEntered,
    /// « Général ».
    General,
    /// « Booléen »: `Non` / `Oui`.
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

/// The negative forms (§2.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Negative {
    /// `-1234`.
    #[default]
    Minus,
    /// `1234-`.
    Trailing,
    /// `(1234)`.
    Parens,
    /// `<1234>`.
    Angle,
    /// `1234 CR`.
    Cr,
    /// `▲1234`.
    Triangle,
}

/// The notation (symbol) of Décimal (§2.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Notation {
    /// « Aucun ».
    #[default]
    None,
    /// `#-1234`.
    SymbolSign,
    /// `-#1234`.
    SignSymbol,
    /// `-1234#`.
    After,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NumberFormat {
    pub style: NumberStyle,
    /// « Nombre fixe de décimales ».
    pub decimals: Option<u32>,
    /// « Si valeur = 0, ne pas afficher ».
    pub hide_zero: bool,
    /// The locale's thousands separator (« Paramètres système »: U+202F).
    pub thousands: bool,
    pub negative: Negative,
    pub notation: Notation,
    /// The notation's symbol.
    pub symbol: String,
}

/// The date formats (§2.4), named by the inspector's examples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DateFormat {
    #[default]
    AsEntered,
    /// `25/12/24`.
    Short2,
    /// `25/12/2024`.
    Short4,
    /// `25 déc. 2024`.
    AbbrevMonth,
    /// `25 décembre 2024`.
    LongMonth,
    /// `mer. 25 déc. 2024`.
    AbbrevWeekday,
    /// `mercredi 25 décembre 2024`.
    LongWeekday,
    /// « Date système courte ».
    SystemShort,
    /// « Date système longue »: the day without a leading zero.
    SystemLong,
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

/// A time format (§2.5): style, 12 hours, and the « avant midi » /
/// « après midi » texts (empty by default in fr-FR).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeFormat {
    pub style: TimeStyle,
    pub twelve_hour: bool,
    pub am: String,
    pub pm: String,
}

/// The displayed text of `stored` for a field of type `data_type`
/// (`Number`, `Date`, `Time`, `Timestamp`; anything else is text, shown
/// as stored). `current_year` resolves 2-digit years of the stored text.
pub fn display(
    stored: &str,
    data_type: &str,
    fmt: &FieldFormat,
    current_year: i32,
    loc: &'static LocaleElements,
) -> String {
    let ctx = cal15::Ctx {
        locale: loc,
        current_year,
    };
    match data_type {
        "Number" => number(stored, &fmt.number, loc),
        "Date" if fmt.date == DateFormat::AsEntered => stored.into(),
        "Date" => cal15::text::parse_date(stored, &ctx)
            .map(|(s, _)| date_text(s, fmt.date, loc))
            .unwrap_or_default(),
        "Time" if fmt.time.style == TimeStyle::AsEntered => stored.into(),
        "Time" => cal15::text::parse_time(stored, &ctx)
            .map(|(us, _)| time_text(us, &fmt.time, loc))
            .unwrap_or_default(),
        "Timestamp"
            if fmt.date == DateFormat::AsEntered && fmt.time.style == TimeStyle::AsEntered =>
        {
            stored.into()
        }
        "Timestamp" => cal15::text::parse_timestamp(stored, &ctx)
            .map(|us| {
                let serial = i64::try_from(us.div_euclid(DAY_US)).unwrap_or(0) + 1;
                format!(
                    "{} {}",
                    date_text(serial, fmt.date, loc),
                    time_text(us.rem_euclid(DAY_US), &fmt.time, loc)
                )
            })
            .unwrap_or_default(),
        _ => stored.into(),
    }
}

const DAY_US: i128 = 86_400 * 1_000_000;

fn number(stored: &str, f: &NumberFormat, loc: &'static LocaleElements) -> String {
    use NumberStyle as N;
    if matches!(f.style, N::AsEntered | N::General) {
        return stored.into();
    }
    let l = cal02::Locale {
        decimal: loc.decimal_sep,
        month_first: false,
    };
    let Ok(Some(n)) = cal02::text_to_number(stored, &l) else {
        return String::new();
    };
    let mut x = n.visible();
    match f.style {
        N::Boolean => return if x.is_zero() { "Non" } else { "Oui" }.into(),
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
    let body = plain(&x, f.decimals, f.thousands, loc);
    // (symbol, written after the number)
    let (sym, after) = match f.style {
        N::Currency => (loc.currency_symbol.as_str(), !loc.currency_leading),
        N::Percent => ("%", true),
        _ => match f.notation {
            Notation::None => ("", true),
            Notation::After => (f.symbol.as_str(), true),
            Notation::SymbolSign | Notation::SignSymbol => (f.symbol.as_str(), false),
        },
    };
    let inner = if after {
        format!("{body}{sym}")
    } else {
        format!("{sym}{body}")
    };
    if !x.is_negative() {
        return inner;
    }
    match f.negative {
        Negative::Minus if f.style == N::Decimal && f.notation == Notation::SymbolSign => {
            format!("{sym}-{body}")
        }
        Negative::Minus => format!("-{inner}"),
        Negative::Trailing => format!("{inner}-"),
        Negative::Parens => format!("({inner})"),
        Negative::Angle => format!("<{inner}>"),
        Negative::Cr => format!("{inner} CR"),
        Negative::Triangle => format!("▲{inner}"),
    }
}

/// |x| in positional form: `decimals` fixed (padded), else as few as
/// needed; the integer part grouped by threes when `thousands`.
fn plain(x: &Decimal, decimals: Option<u32>, thousands: bool, loc: &LocaleElements) -> String {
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
    let int = if thousands {
        let n = int.len();
        let mut s = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (n - i) % 3 == 0 {
                s.push_str(&loc.thousands_sep);
            }
            s.push(c);
        }
        s
    } else {
        int.to_string()
    };
    if frac.is_empty() {
        int
    } else {
        format!("{int}{}{frac}", loc.decimal_sep)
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

fn date_text(serial: i64, f: DateFormat, loc: &'static LocaleElements) -> String {
    use DateFormat::*;
    let (y, m, d) = cal::ymd(serial);
    let wd = (cal::day_of_week(serial) - 1) as usize;
    let mi = (m - 1) as usize;
    let (mo, mab) = (&loc.month_names[mi], &loc.month_abbrevs[mi]);
    let (dn, dab) = (&loc.day_names[wd], &loc.day_abbrevs[wd]);
    let s = loc.date_sep;
    match f {
        AsEntered => cal15::text::format_date(serial, None, loc),
        Short2 => format!("{d:02}{s}{m:02}{s}{:02}", y.rem_euclid(100)),
        Short4 | SystemShort => format!("{d:02}{s}{m:02}{s}{y:04}"),
        AbbrevMonth => format!("{d:02} {mab} {y}"),
        LongMonth => format!("{d:02} {mo} {y}"),
        AbbrevWeekday => format!("{dab} {d:02} {mab} {y}"),
        LongWeekday => format!("{dn} {d:02} {mo} {y}"),
        SystemLong => format!("{dn} {d} {mo} {y}"),
    }
}

fn time_text(us: i128, f: &TimeFormat, loc: &'static LocaleElements) -> String {
    use TimeStyle::*;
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
    let body = match f.style {
        AsEntered => return cal15::text::format_time(us, false, loc),
        Hms => format!("{h}:{m:02}:{s:02}{mark}"),
        Hm => format!("{h}:{m:02}{mark}"),
        H => format!("{h}{mark}"),
        Ms => format!("{mins:02}:{s:02}"),
        M => format!("{mins:02}"),
        S => format!("{t:02}"),
        SystemShort => format!("{:02}:{m:02}", t / 3600 % 24),
        SystemLong => format!("{:02}:{m:02}:{s:02}", t / 3600 % 24),
    };
    format!("{sign}{body}")
}
