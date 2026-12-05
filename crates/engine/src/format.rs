//! A field object's data formats applied to a value, as FileMaker Pro 26
//! shows it in Browse mode, Preview mode and print: LAY-03 v1.2, the
//! object's key 13 as `fmstore` decodes it, shown by `cal01::display`.
//! Kept from before (outside the spec, which observed fr-FR only): the
//! date formats of files in other languages (`Saturday, March 7, 2026`).

use cal01::display::{DateFormat as D, FieldFormat, Lead, NumberStyle, TimeStyle};
use calc::Value;
use fmp12::formats::Format;
use fmp12::schema::{DateOrder, Locale};

/// The text a field shows for `v`, and the negative colour (RGB, bytes
/// 22–24) when the number format asks for it. `None`: the value shows as
/// stored.
pub fn apply(f: &Format, v: &Value, loc: &Locale) -> Option<(String, Option<[u8; 3]>)> {
    let cf = &f.fmt;
    let el = calc::value::preset(loc.language);
    let year = calc::value::cal_ctx(el).current_year;
    let show =
        |v: &Value, ty| cal01::display::display(&crate::stored_text(v, loc), ty, cf, year, el);
    let other = !french(loc);
    let time_as_entered = cf.time.style == TimeStyle::AsEntered;
    let text = |s: String| Some((s, None));
    match v {
        Value::Number(_)
            if matches!(
                cf.number.style,
                NumberStyle::AsEntered | NumberStyle::General
            ) =>
        {
            None
        }
        Value::Number(n) => {
            // Oracle conflict, kept: FileMaker groups thousands with the
            // system's separators even without bit `0002` (`4A0C` gives
            // `$1,500.50` in its Assets template); LAY-03 §2.8.3 says only
            // `0002` groups but has no vector with « Paramètres système »
            // and `0002` cleared.
            let s = if cf.number.system_separators && !cf.number.thousands {
                let mut g = cf.clone();
                g.number.thousands = true;
                let stored = crate::stored_text(v, loc);
                cal01::display::display(&stored, "Number", &g, year, el)
            } else {
                show(v, "Number")
            };
            let neg = n.to_f64() < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0');
            let c = cf.number.color;
            let color = (neg && cf.number.negative_color).then_some([c[0], c[1], c[2]]);
            Some((s, color))
        }
        Value::Date(d) if other => text(date_other(cf, *d, loc)?),
        Value::Date(_) if cf.date == D::AsEntered => None,
        Value::Date(_) => text(show(v, "Date")),
        Value::Time(_) if time_as_entered => None,
        Value::Time(_) => text(show(v, "Time")),
        Value::Timestamp(_) if cf.date == D::AsEntered && time_as_entered => None,
        Value::Timestamp(ts) if other => {
            let day = calc::value::ts_date(ts);
            let d = date_other(cf, day, loc)
                .unwrap_or_else(|| crate::stored_text(&Value::Date(day), loc));
            let t = Value::Time(calc::value::ts_time(ts));
            let t = if time_as_entered {
                crate::stored_text(&t, loc)
            } else {
                show(&t, "Time")
            };
            text(format!("{d} {t}"))
        }
        Value::Timestamp(_) => text(show(v, "Timestamp")),
        _ => None,
    }
}

fn french(loc: &Locale) -> bool {
    loc.language == 24
}

const MONTHS_EN: [&str; 12] = [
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
];
const DAYS_EN: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn month(m: i64, abbr: bool) -> String {
    let s = MONTHS_EN[(m - 1).clamp(0, 11) as usize];
    if abbr { s[..3].into() } else { s.into() }
}

fn weekday(day: i64, abbr: bool) -> String {
    let s = DAYS_EN[(calc::value::day_of_week(day) - 1).rem_euclid(7) as usize];
    if abbr { s[..3].into() } else { s.into() }
}

fn padded(n: i64, l: Lead) -> String {
    match l {
        Lead::Zero => format!("{n:02}"),
        Lead::Space => format!("{n:>2}"),
        Lead::None => n.to_string(),
    }
}

/// A date in a file of another language than French: English names, the
/// file's date order; `None` for the stored text.
fn date_other(f: &FieldFormat, day: i64, loc: &Locale) -> Option<String> {
    let o = &f.date_opts;
    let (y, m, d) = calc::value::civil(day);
    let long = |abbr: bool| format!("{} {d}, {y}", month(m, abbr));
    let numeric = |year: String| {
        let sep = if o.separator == '\0' {
            String::new()
        } else {
            o.separator.to_string()
        };
        let (dd, mm) = (padded(d, o.day_lead), padded(m, o.month_lead));
        match loc.date_order {
            DateOrder::Mdy => format!("{mm}{sep}{dd}{sep}{year}"),
            DateOrder::Dmy => format!("{dd}{sep}{mm}{sep}{year}"),
            DateOrder::Ymd => format!("{year}{sep}{mm}{sep}{dd}"),
        }
    };
    Some(match f.date {
        D::Custom => {
            let mut s = o.separators[0].clone();
            for (e, sep) in o.elements.iter().zip(&o.separators[1..]) {
                s += &match e {
                    1 => padded(d, o.day_lead),
                    2 => weekday(day, true),
                    3 => weekday(day, false),
                    4 => padded(m, o.month_lead),
                    5 => month(m, true),
                    6 => month(m, false),
                    7 => format!("{:02}", y % 100),
                    8 => y.to_string(),
                    9 => format!("Q{}", (m - 1) / 3 + 1),
                    10 => {
                        let q = (m - 1) / 3 + 1;
                        let th = ["st", "nd", "rd", "th"][(q - 1) as usize];
                        format!("{q}{th} Quarter")
                    }
                    _ => String::new(),
                };
                s += sep;
            }
            s
        }
        D::Short2 => numeric(format!("{:02}", y % 100)),
        D::Short4 => numeric(y.to_string()),
        D::AbbrevMonth => long(true),
        D::LongMonth => long(false),
        D::AbbrevWeekday => format!("{}, {}", weekday(day, true), long(true)),
        D::LongWeekday | D::SystemLong => format!("{}, {}", weekday(day, false), long(false)),
        D::AsEntered | D::SystemShort => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    /// rendering. With system separators, FileMaker groups thousands
    /// without `0002` (`4A0C`), against LAY-03 §2.8.3 (kept); the system
    /// thousands separator is LAY-03's U+202F.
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
        assert_eq!(d(D::AsEntered, no, no), "=");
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
        // Another language: English names, the file's order.
        let en = Locale::default();
        f.fmt.date = D::LongWeekday;
        let got = apply(&f, &Value::Date(day), &en).map(|x| x.0);
        assert_eq!(got.as_deref(), Some("Saturday, March 7, 2026"));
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
        assert_eq!(t(T::AsEntered, true, no, no), "=");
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
}
