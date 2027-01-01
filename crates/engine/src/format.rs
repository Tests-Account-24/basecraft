//! A field object's data formats applied to a value, as FileMaker Pro 26
//! shows it in Browse mode, Preview mode and print: LAY-03 v1.3, the
//! object's key 13 as `fmstore` decodes it, shown by `cal01::display`.
//! Names and the numeric date order follow the file's *Options de fichier
//! › Texte* choice through the session's Use System Formats state (§2.9.8,
//! LOC-01 §2.3).

use cal01::display::{DateFormat, NumberStyle, TimeStyle};
use calc::Value;
use fmp12::formats::Format;
use fmp12::schema::{DataType, Locale};
use fmstore::locale_data::keep;

/// The file locale: its own stored names, quarters and long-date
/// separators when it holds them (LAY-03 v1.5 §2.11), else its language's
/// LOC-01 preset.
pub fn elements(loc: &Locale) -> calc::Locale {
    let el = loc
        .elements
        .unwrap_or_else(|| calc::value::preset(loc.language));
    // A date-order byte of 6–255 (LAY-03 v1.13 V70) also when the file's
    // own elements were not read.
    if loc.no_dates && !el.no_dates {
        let mut e = el.clone();
        e.no_dates = true;
        return keep(e).unwrap_or(el);
    }
    el
}

/// The elements of a file of `language` whose bytes are `file`, when its
/// stored locale data differs from the preset's.
pub fn read_elements(file: &[u8], language: u32) -> Option<calc::Locale> {
    let base = calc::value::preset(language);
    let el = fmstore::locale_data::read(file).ok()??.apply(base);
    if el == *base {
        return None;
    }
    keep(el)
}

/// `el` with times that read back: one whose time separator is its decimal
/// one reads none (LOC-01 §2.7), and a value written in it to be compared
/// would be lost. Its times are then written with `:`.
pub(crate) fn readable(el: calc::Locale) -> calc::Locale {
    if el.time_sep != el.decimal_sep {
        return el;
    }
    let mut e = el.clone();
    e.time_sep = ':';
    keep(e).unwrap_or(el)
}

/// The text a field shows for `v`, and the negative colour (RGB, bytes
/// 22–24) when the number format asks for it. `None`: the value shows as
/// stored.
/// A General number keeps all its digits, as in a merge field (🔸 and in an
/// export).
pub fn apply(f: &Format, v: &Value, loc: &Locale) -> Option<(String, Option<[u8; 3]>)> {
    let mut f = f.clone();
    if f.fmt.number.style == NumberStyle::General {
        f.fmt.number.style = NumberStyle::AsEntered;
    }
    apply_stored(&f, v, DataType::Text, None, loc)
}

/// The formats of a value that no object of a layout shows, or that is being
/// edited: a number with all its digits, dates and times as entered.
pub(crate) fn as_typed() -> Format {
    let mut f = Format::new_default();
    f.fmt.number.style = NumberStyle::AsEntered;
    f
}

/// [`apply`] given the record's stored text of `v` when the caller has
/// it: « as entered » shows that text under the file's settings (LAY-03
/// v1.10 §2.11 V56, v1.11 §2.11.1 V57, V63). Without it the text is
/// produced again from `v` in the file's current form. `dt`: the field's
/// type ([`crate::Database::shown_type`]): what is no value of it shows
/// nothing but as entered (§2.2, §2.4).
pub fn apply_stored(
    f: &Format,
    v: &Value,
    dt: DataType,
    stored: Option<&str>,
    loc: &Locale,
) -> Option<(String, Option<[u8; 3]>)> {
    // A result that keeps the text it was made from (CAL-15 SF01).
    let stored = stored.or(match v {
        Value::Shown { text, .. } => Some(text),
        _ => None,
    });
    let v = v.plain_ref();
    let cf = &f.fmt;
    let el = elements(loc);
    let year = calc::value::cal_ctx(el).current_year;
    let system = fmlocale::system_locale();
    let use_system = calc::functions::use_system_formats().0;
    let show = |v: &Value, ty| {
        let stored = stored.map_or_else(|| crate::stored_text(v, loc), str::to_string);
        cal01::display::display(&stored, ty, cf, year, el, system, use_system)
    };
    let time_as_entered = cf.time.style == TimeStyle::AsEntered;
    let date_as_entered = cf.date == DateFormat::AsEntered;
    let text = |s: String| Some((s, None));
    // « As entered » dates and timestamps (LAY-03 §2.9.6, v1.4 §2.10,
    // v1.5–v1.6 §2.11) show through `cal01::display` in the active
    // locale's form.
    match v {
        Value::Number(n)
            if matches!(
                cf.number.style,
                NumberStyle::AsEntered | NumberStyle::General
            ) =>
        {
            // The stored text, its decimal separator the active locale's
            // (LOC-01 §3.4, DS01–DS03).
            let to = if use_system {
                system.decimal_sep
            } else {
                loc.decimal
            };
            if cf.number.style == NumberStyle::General
                && let Some(short) = cal01::display::general(&n.visible(), to)
            {
                return text(short);
            }
            // Where a point and a comma are both decimal separators, one the
            // value does not have (`1,5` typed in a US file is 15) is not
            // shown either.
            let either = use_system && fmlocale::computer_locale().is_none();
            if to == loc.decimal && !either {
                return None;
            }
            let mut own = stored.map_or_else(|| crate::stored_text(v, loc), str::to_string);
            if either && own.contains(|c: char| c.is_ascii_digit()) {
                own.retain(|c| c == loc.decimal || !matches!(c, '.' | ','));
            }
            text(crate::external::with_decimal(&own, loc.decimal, to))
        }
        Value::Number(n) => {
            let s = show(v, "Number");
            let neg = n.to_f64() < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0');
            let c = cf.number.color;
            let color = (neg && cf.number.negative_color).then_some([c[0], c[1], c[2]]);
            Some((s, color))
        }
        Value::Date(_) => text(show(v, "Date")),
        // Under the file's settings the stored text, as stored.
        Value::Time(_) if time_as_entered && !use_system => stored.map(|s| (s.to_string(), None)),
        Value::Time(_) => text(show(v, "Time")),
        // V62: where dates are never read, the time alone.
        Value::Timestamp(_)
            if use_system && loc.no_dates && (date_as_entered || time_as_entered) =>
        {
            let stored = stored.map_or_else(|| crate::stored_text(v, loc), str::to_string);
            let cf = &Format::new_default().fmt;
            text(cal01::display::display(
                &stored, "Time", cf, year, el, system, use_system,
            ))
        }
        Value::Timestamp(_) => text(show(v, "Timestamp")),
        // (🔸 The `?` of a calculation shows.)
        Value::Text(t) if !t.trim().is_empty() && stored.unwrap_or(t) != "?" => {
            let kept = match dt {
                DataType::Number => matches!(
                    cf.number.style,
                    NumberStyle::AsEntered | NumberStyle::General
                ),
                DataType::Date => date_as_entered,
                DataType::Time => time_as_entered,
                DataType::Timestamp => date_as_entered || time_as_entered,
                _ => true,
            };
            (!kept).then(|| (String::new(), None))
        }
        _ => None,
    }
}

/// The text an edit box shows for the stored text `raw` of a `dt` field: a
/// date, a time, a timestamp or a number in the active locale's form (LAY-03
/// v1.12 V66, LOC-01 §3.4), any other as stored.
pub fn edit_text(raw: &str, dt: DataType, loc: &Locale) -> String {
    let v = crate::typed_in(raw, dt, loc);
    apply_stored(&as_typed(), &v, dt, Some(raw), loc).map_or_else(|| raw.into(), |x| x.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal01::display::{DateFormat as D, Lead};
    use fmp12::schema::DateOrder;

    fn fr() -> Locale {
        Locale {
            language: 24,
            thousands: '\u{a0}',
            decimal: ',',
            date_order: DateOrder::Dmy,
            am: String::new(),
            pm: String::new(),
            ..Locale::default()
        }
    }

    /// The template record (separators `,` `.`, `Yes` / `No`, ` AM` /
    /// ` PM`) with the number flags, negative style, `€` and 2 decimals.
    fn fmt(flags: u16, neg: u8) -> Format {
        let mut b = Format::new_default().encode();
        b[2..4].copy_from_slice(&flags.to_be_bytes());
        b[5] = neg;
        b[6..8].copy_from_slice(&[0x20, 0xAC]);
        b[27] = 2;
        Format::parse(&b).unwrap()
    }

    fn show(f: &Format, v: Value) -> String {
        apply(f, &v, &fr())
            .map(|x| x.0)
            .unwrap_or_else(|| "=".into())
    }

    fn n(s: &str) -> Value {
        Value::Number(calc::num::parse(s).unwrap())
    }

    /// -1234.5678 in a French file, one format option at a time
    /// (thousands ",", decimal ".", 2 digits, "€"): FileMaker Pro 26's
    /// rendering. With system separators the system groups whatever
    /// `0002` says (`4A0C`, LAY-03 §2.9.1); its thousands separator is
    /// LAY-03's U+202F.
    #[test]
    fn numbers() {
        let cases: &[(u16, u8, &str)] = &[
            (0x0001, 0, "="),
            (0x0002, 0, "-1,234.5678"),
            (0x0004, 0, "-1234.5678€"),
            (0x0008, 0, "-1234.57"),
            (0x0020, 0, "Yes"),
            (0x0100, 0, "="),
            (0x0A0E, 0, "-€1,234.57"),
            (0x0A08, 0, "-1234.57"),
            (0x0A04, 0, "-€1234.5678"),
            (0x0A1C, 0, "-123456.78%"),
            (0x0E0C, 0, "€-1234.57"),
            (0x020C, 0, "-1234.57€"),
            (0x080C, 1, "€1234.57-"),
            (0x080C, 2, "(€1234.57)"),
            (0x080C, 3, "<€1234.57>"),
            (0x080C, 4, "€1234.57 CR"),
            (0x080C, 5, "\u{25B2}€1234.57"),
            (0x080C, 6, "€1234.57"),
            (0x4A0C, 0, "-€1\u{202F}234,57"),
            (0x4A0E, 0, "-€1\u{202F}234,57"),
        ];
        for (flags, neg, want) in cases {
            assert_eq!(
                show(&fmt(*flags, *neg), n("-1234.5678")),
                *want,
                "{flags:#x} {neg}"
            );
        }
        let red = apply(&fmt(0x1A0C, 0), &n("-1234.5678"), &fr()).unwrap();
        assert_eq!(red.1, Some([0xDD, 0, 0]));
        assert_eq!(show(&fmt(0x2A0C, 0), n("0")), "");
        assert_eq!(show(&fmt(0xC104, 0), n("12.5")), "1,25E+1");
    }

    #[test]
    fn dates() {
        // 7 March 2026, a Saturday.
        let day = calc::value::day_number(2026, 3, 7);
        let d = |date: D, day_lead: Lead, month_lead: Lead| {
            let mut f = Format::new_default();
            f.fmt.date = date;
            f.fmt.date_opts.day_lead = day_lead;
            f.fmt.date_opts.month_lead = month_lead;
            show(&f, Value::Date(day))
        };
        let (no, z, sp) = (Lead::None, Lead::Zero, Lead::Space);
        assert_eq!(d(D::AsEntered, no, no), "07/03/2026");
        assert_eq!(d(D::Short2, z, no), "07/3/26");
        assert_eq!(d(D::Short2, sp, no), " 7/3/26");
        assert_eq!(d(D::Short4, no, z), "7/03/2026");
        assert_eq!(d(D::AbbrevMonth, no, no), "7 mars 2026");
        let nov = Value::Date(calc::value::day_number(2026, 11, 28));
        let mut f4 = Format::new_default();
        f4.fmt.date = D::LongMonth;
        f4.fmt.date_opts.day_lead = no;
        assert_eq!(show(&f4, nov.clone()), "28 novembre 2026");
        f4.fmt.date = D::AbbrevMonth;
        assert_eq!(show(&f4, nov), "28 nov. 2026");
        assert_eq!(d(D::AbbrevWeekday, no, no), "sam. 7 mars 2026");
        assert_eq!(d(D::LongWeekday, no, no), "samedi 7 mars 2026");
        let mut f = Format::new_default();
        f.fmt.date = D::Custom;
        f.fmt.date_opts.day_lead = no;
        f.fmt.date_opts.month_lead = no;
        f.fmt.date_opts.elements = [1, 2, 3, 4];
        f.fmt.date_opts.separators = [" ", "/", "-", ".", "!"].map(String::from);
        assert_eq!(show(&f, Value::Date(day)), " 7/sam.-samedi.3!");
        f.fmt.date_opts.elements = [5, 7, 9, 10];
        assert_eq!(show(&f, Value::Date(day)), " mars/26-T1.1er trimestre!");
        // LAY-03 §2.9.8, an English file: names and the numeric order
        // from the system (French here) with system settings, from the
        // file with the file's (v1.4 §2.10: its long-date order too);
        // « Date système longue » from the system.
        let en = Locale::default();
        let got = |f: &Format| apply(f, &Value::Date(day), &en).map(|x| x.0);
        f.fmt.date = D::LongWeekday;
        assert_eq!(got(&f).as_deref(), Some("samedi 7 mars 2026"));
        calc::functions::set_use_system_formats(false);
        assert_eq!(got(&f).as_deref(), Some("Saturday, March 7, 2026"));
        f.fmt.date = D::Short4;
        assert_eq!(got(&f).as_deref(), Some("3/7/2026"));
        f.fmt.date = D::SystemLong;
        assert_eq!(got(&f).as_deref(), Some("samedi 7 mars 2026"));
        calc::functions::set_use_system_formats(true);
        f.fmt.date = D::Short4;
        assert_eq!(got(&f).as_deref(), Some("7/3/2026"));
    }

    /// LAY-03 §2.9.6: a timestamp with either part « as entered » shows as
    /// entered, with system or file settings: the stored fraction and the
    /// `00:00` midnight form (v1.6 §2.11, V39).
    #[test]
    fn timestamps_as_entered() {
        let at = |y, m, d, secs: &str| {
            let t = calc::num::parse(secs).unwrap();
            Value::Timestamp(calc::value::make_ts(calc::value::day_number(y, m, d), &t))
        };
        let ts = calc::value::make_ts(
            calc::value::day_number(2020, 1, 5),
            &calc::num::int(8 * 3600 + 5 * 60 + 3),
        );
        let mut f = Format::new_default();
        f.fmt.date = D::LongMonth;
        f.fmt.time.style = TimeStyle::AsEntered;
        for system in [true, false] {
            calc::functions::set_use_system_formats(system);
            let got = |v: &Value| apply(&f, v, &fr()).map(|x| x.0);
            assert_eq!(
                got(&Value::Timestamp(ts.clone())).as_deref(),
                Some("05/01/2020 08:05:03")
            );
            assert_eq!(
                got(&at(2020, 11, 25, "49530.5")).as_deref(),
                Some("25/11/2020 13:45:30,5")
            );
            assert_eq!(
                got(&at(2019, 12, 31, "0")).as_deref(),
                Some("31/12/2019 00:00")
            );
        }
        calc::functions::set_use_system_formats(true);
        f.fmt.time.style = TimeStyle::Hms;
        f.fmt.time.twelve_hour = false;
        let got = apply(&f, &Value::Timestamp(ts), &fr()).map(|x| x.0);
        assert_eq!(got.as_deref(), Some("05 janvier 2020 8:05:03"));
    }

    /// LAY-03 §2.11.1 V62: with date-order byte 6, a timestamp stored as its
    /// time shows that time under the system's settings.
    #[test]
    fn a_time_only_timestamp_shows_no_date() {
        let loc = Locale {
            no_dates: true,
            ..Locale::default()
        };
        calc::functions::set_use_system_formats(true);
        let shown = edit_text(" 1:45 PM", DataType::Timestamp, &loc);
        assert_eq!(shown, "13:45");
        calc::functions::set_use_system_formats(false);
        let shown = edit_text(" 1:45 PM", DataType::Timestamp, &loc);
        assert_eq!(shown, " 1:45 PM");
        calc::functions::set_use_system_formats(true);
    }

    /// LAY-03 v1.11 §2.11.1 (V57, V63): « as entered » objects of the
    /// English file `n9` show the record's stored text under the file's
    /// settings, the value again in the system's (French) form under the
    /// system's.
    #[test]
    fn as_entered_shows_the_stored_text() {
        use fmp12::schema::DataType::{Date, Time, Timestamp};
        let en = Locale::default();
        let mut f = Format::new_default();
        f.fmt.date = D::AsEntered;
        f.fmt.time.style = TimeStyle::AsEntered;
        let show = |raw: &str, dt| {
            let v = crate::typed_in(raw, dt, &en);
            apply_stored(&f, &v, dt, Some(raw), &en).map(|x| x.0)
        };
        calc::functions::set_use_system_formats(false);
        for (raw, dt) in [
            ("8:30:00 am", Time),
            ("6-12-2026", Date),
            ("1/31/2024 13:45:00", Timestamp),
        ] {
            assert_eq!(show(raw, dt).as_deref(), Some(raw));
        }
        calc::functions::set_use_system_formats(true);
        for (raw, dt, want) in [
            ("8:30", Time, "08:30:00"),
            ("8:30:00 AM", Time, "08:30"),
            ("20:15", Time, "20:15:00"),
            ("8:30:00 am", Time, "08:30"),
            ("0:00", Time, "00:00:00"),
            ("8:30:00", Time, "08:30:00"),
            ("6/12/2026", Date, "12/06/2026"),
            ("1/2/2003", Date, "02/01/2003"),
            ("6-12-2026", Date, "12/06/2026"),
            ("12/6/2026", Date, "06/12/2026"),
            ("1/31/2024 1:45 PM", Timestamp, "31/01/2024 13:45"),
            ("1/31/2024 13:45:00", Timestamp, "31/01/2024 13:45"),
            ("1/31/2024 1:45:00 PM", Timestamp, "31/01/2024 13:45"),
            ("1/31/2024 0:00", Timestamp, "31/01/2024 00:00"),
        ] {
            assert_eq!(show(raw, dt).as_deref(), Some(want), "{raw}");
        }
    }

    /// 14:05:09 (50709 s) with 2 fixed decimals and system separators:
    /// FileMaker Pro 26's rendering, with LAY-03 v1.2 §2.8.6's correction
    /// that the seconds lose their leading character (`9,00`, not
    /// `09,00`).
    #[test]
    fn times() {
        use cal01::display::TimeStyle as T;
        let t = |style: T, twelve: bool, hour_lead: Lead, minsec_lead: Lead| {
            let mut f = fmt(0x4A0C, 0);
            f.fmt.time.style = style;
            f.fmt.time.twelve_hour = twelve;
            f.fmt.time.hour_lead = hour_lead;
            f.fmt.time.minsec_lead = minsec_lead;
            show(&f, Value::Time(calc::num::parse("50709").unwrap()))
        };
        let (no, z, sp) = (Lead::None, Lead::Zero, Lead::Space);
        // « As entered » under system settings: the system's form (v1.11
        // V63); its object options do not apply.
        assert_eq!(t(T::AsEntered, true, no, no), "14:05:09");
        assert_eq!(t(T::Hm, true, no, z), "2:05 PM");
        assert_eq!(t(T::Hm, true, z, z), "02:05 PM");
        assert_eq!(t(T::Hm, true, sp, z), " 2:05 PM");
        assert_eq!(t(T::Hms, true, no, no), "2:5:9,00 PM");
        assert_eq!(t(T::Hms, true, no, z), "2:05:9,00 PM");
        assert_eq!(t(T::H, true, no, z), "2 PM");
        assert_eq!(t(T::Ms, true, no, z), "845:9,00 PM");
        assert_eq!(t(T::Hms, false, no, z), "14:05:9,00");
        let mut f = Format::new_default();
        f.fmt.time.style = T::Hm;
        f.fmt.time.twelve_hour = false;
        let v = Value::Time(calc::num::parse("50709").unwrap());
        assert_eq!(show(&f, v), "14:05");
    }

    /// A long number in General format shows shortened in its field. The
    /// edit box, a merge field, an export and a place without a format keep
    /// all its digits.
    #[test]
    fn a_long_general_number() {
        let (fr, raw) = (fr(), "1234567891");
        let v = crate::typed_in(raw, DataType::Number, &fr);
        let general = Format::new_default();
        let shown = apply_stored(&general, &v, DataType::Number, Some(raw), &fr);
        assert_eq!(shown.map(|x| x.0).as_deref(), Some("1,2346E+09"));
        assert_eq!(edit_text(raw, DataType::Number, &fr), raw);
        let text = |x: Option<(String, _)>| x.map_or_else(|| crate::stored_text(&v, &fr), |x| x.0);
        assert_eq!(text(apply(&general, &v, &fr)), raw);
        assert_eq!(
            text(apply_stored(&as_typed(), &v, DataType::Text, None, &fr)),
            raw
        );
    }
}
