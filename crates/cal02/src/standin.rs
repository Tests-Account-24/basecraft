//! **Minimal stand-ins** for dates, times, timestamps (CAL-15) and containers
//! (REC-08), only as far as the CAL-02 vectors need them. Not a CAL-15
//! implementation: no text → date/time parsing, no typed date arithmetic.

use crate::{CalcError, Decimal, Locale, Number, Value, decimal_to_text};

const ERR_DATE: CalcError = CalcError::Code(500);
const MAX_DAY: i64 = 1_460_970;
const MAX_TIMESTAMP: i64 = 126_227_808_000;

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe
}

/// Day number of a proleptic Gregorian date; `serial(1, 1, 1) = 1`.
pub fn serial(y: i64, m: i64, d: i64) -> i64 {
    days_from_civil(y, m, d) - days_from_civil(1, 1, 1) + 1
}

/// (year, month, day) of a day number.
pub fn civil(serial: i64) -> (i64, i64, i64) {
    let z = serial - 1 + days_from_civil(1, 1, 1);
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub fn date_text(serial: i64, locale: &Locale) -> String {
    let (y, m, d) = civil(serial);
    if locale.month_first {
        format!("{m}/{d}/{y:04}")
    } else {
        format!("{d:02}/{m:02}/{y:04}")
    }
}

/// (negative, whole seconds, fraction digits after the separator).
fn split_seconds(secs: &Decimal) -> (bool, i64, String) {
    let t = secs.abs().trunc(6);
    let whole = t.trunc(0);
    let frac = decimal_to_text(&t.sub(&whole), '.');
    let frac = frac.strip_prefix('.').unwrap_or("").to_string();
    let whole = decimal_to_text(&whole, '.').parse().unwrap_or(0);
    (secs.is_negative(), whole, frac)
}

fn with_fraction(frac: &str, locale: &Locale) -> String {
    if frac.is_empty() {
        String::new()
    } else {
        format!("{}{frac}", locale.decimal)
    }
}

pub fn time_text(secs: &Decimal, locale: &Locale) -> String {
    let (neg, s, frac) = split_seconds(secs);
    let sign = if neg { "-" } else { "" };
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    let f = with_fraction(&frac, locale);
    if locale.month_first {
        format!("{sign}{h}:{m:02}:{s:02}{f}")
    } else {
        format!("{sign}{h:02}:{m:02}:{s:02}{f}")
    }
}

pub fn timestamp_text(secs: &Decimal, locale: &Locale) -> String {
    let (_, s, frac) = split_seconds(secs);
    let date = date_text(s.div_euclid(86_400) + 1, locale);
    let tod = s.rem_euclid(86_400);
    let (h, m, sec) = (tod / 3600, tod / 60 % 60, tod % 60);
    let ss = if sec == 0 && frac.is_empty() {
        String::new()
    } else {
        format!(":{sec:02}{}", with_fraction(&frac, locale))
    };
    if locale.month_first {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        let ampm = if h < 12 { "AM" } else { "PM" };
        format!("{date} {h12}:{m:02}{ss} {ampm}")
    } else {
        format!("{date} {h:02}:{m:02}{ss}")
    }
}

fn num(v: &Value, locale: &Locale) -> Result<Number, CalcError> {
    Ok(v.to_number(locale)?.unwrap_or_else(Number::zero))
}

fn int(n: &Number) -> i64 {
    decimal_to_text(&n.value().trunc(0), '.')
        .parse()
        .unwrap_or(i64::MAX)
}

/// `Date(month; day; year)` (CAL-15), without the empty-argument rules.
pub fn date(month: &Value, day: &Value, year: &Value, locale: &Locale) -> Result<Value, CalcError> {
    let (m, d, y) = (
        int(&num(month, locale)?),
        int(&num(day, locale)?),
        int(&num(year, locale)?),
    );
    if y < 1 {
        return Err(ERR_DATE);
    }
    let total = y * 12 + m - 1;
    let (yy, mm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    if !(1..=4000).contains(&yy) {
        return Err(ERR_DATE);
    }
    let r = serial(yy, mm, 1) + d - 1;
    if (1..=MAX_DAY).contains(&r) {
        Ok(Value::Date(r))
    } else {
        Err(ERR_DATE)
    }
}

fn seconds(n: Decimal) -> Result<Number, CalcError> {
    Number::exact(n.trunc(6))
}

/// `Time(hours; minutes; seconds)` (CAL-15).
pub fn time(h: &Value, m: &Value, s: &Value, locale: &Locale) -> Result<Value, CalcError> {
    let t = num(h, locale)?
        .value()
        .mul(&Decimal::from_i64(3600))
        .add(&num(m, locale)?.value().mul(&Decimal::from_i64(60)))
        .add(num(s, locale)?.value());
    Ok(Value::Time(seconds(t)?))
}

fn date_serial(v: &Value) -> Result<Option<i64>, CalcError> {
    match v {
        Value::Date(d) => Ok(Some(*d)),
        Value::Timestamp(t) => Ok(Some(int(t).div_euclid(86_400) + 1)),
        Value::Number(Some(n)) => {
            let d = int(n);
            if (1..=MAX_DAY).contains(&d) {
                Ok(Some(d))
            } else {
                Err(ERR_DATE)
            }
        }
        Value::Container { .. } => Ok(None),
        v if v.is_empty() => Ok(None),
        // Text → date is CAL-15 and not modelled here.
        _ => Err(ERR_DATE),
    }
}

fn ts_check(t: Decimal) -> Result<Value, CalcError> {
    if t.is_negative() || t >= Decimal::from_i64(MAX_TIMESTAMP) {
        return Err(ERR_DATE);
    }
    Ok(Value::Timestamp(seconds(t)?))
}

/// `Timestamp(date; time)` (CAL-15), for date and number arguments.
pub fn timestamp(date: &Value, time: &Value, locale: &Locale) -> Result<Value, CalcError> {
    if time.is_empty() {
        return Ok(Value::Number(None));
    }
    let d = date_serial(date)?.ok_or(ERR_DATE)?;
    let t = num(time, locale)?;
    ts_check(Decimal::from_i64((d - 1) * 86_400).add(t.value()))
}

/// `GetAsDate` for date, timestamp, number, empty and container arguments
/// (a container gives empty, CAL-02 §2.10).
pub fn get_as_date(v: &Value) -> Result<Value, CalcError> {
    Ok(date_serial(v)?.map_or(Value::Text(String::new()), Value::Date))
}

/// `GetAsTime` for non-text arguments: a number is seconds.
pub fn get_as_time(v: &Value, locale: &Locale) -> Result<Value, CalcError> {
    match v {
        Value::Text(_) if !v.is_empty() => Err(CalcError::Code(501)),
        v if v.is_empty() => Ok(Value::Text(String::new())),
        Value::Timestamp(t) => Ok(Value::Time(seconds(Decimal::from_i64(
            int(t).rem_euclid(86_400),
        ))?)),
        Value::Date(d) => Ok(Value::Time(seconds(Decimal::from_i64((d - 1) * 86_400))?)),
        v => Ok(Value::Time(seconds(num(v, locale)?.value().clone())?)),
    }
}

/// `GetAsTimestamp` for non-text arguments: a number is seconds.
pub fn get_as_timestamp(v: &Value, locale: &Locale) -> Result<Value, CalcError> {
    match v {
        Value::Text(_) if !v.is_empty() => Err(ERR_DATE),
        v if v.is_empty() => Ok(Value::Text(String::new())),
        Value::Date(d) => ts_check(Decimal::from_i64((d - 1) * 86_400)),
        v => ts_check(num(v, locale)?.value().clone()),
    }
}

/// `Base64Decode(text [; fileName])`: text without a file name, otherwise a
/// container. Invalid characters are skipped.
pub fn base64_decode(text: &str, name: Option<&str>) -> Value {
    let mut bits = 0u32;
    let mut n = 0;
    let mut data = Vec::new();
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = (bits << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            data.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    match name {
        Some(name) => Value::Container {
            name: name.to_string(),
            data,
        },
        None => Value::Text(String::from_utf8_lossy(&data).into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        assert_eq!(serial(1, 1, 1), 1);
        assert_eq!(serial(2000, 1, 1), 730_120);
        assert_eq!(civil(730_120), (2000, 1, 1));
        assert_eq!(civil(MAX_DAY), (4000, 12, 31));
    }
}
