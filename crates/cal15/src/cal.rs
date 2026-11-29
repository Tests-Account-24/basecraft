//! Proleptic Gregorian calendar on day serials, `serial(1,1,1) = 1` (§2.1).

/// Last valid day serial (31/12/4000).
pub const MAX_SERIAL: i64 = 1_460_970;
/// Last valid timestamp, in microseconds (31/12/4000 23:59:59.999999).
pub const MAX_TS_MICROS: i128 = 126_227_807_999_999_999;
pub const DAY_MICROS: i128 = 86_400_000_000;

/// Days since 1970-01-01 (civil-from-days algorithm, any year).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

const EPOCH_OFFSET: i64 = 719_163; // 1 - days_from_civil(1, 1, 1)

/// Day serial of a (year, month 1-12, day) triple; the day may overflow.
pub fn serial(y: i64, m: i64, d: i64) -> i64 {
    days_from_civil(y, m, d) + EPOCH_OFFSET
}

/// (year, month, day) of a serial; works for any serial.
pub fn ymd(serial: i64) -> (i64, i64, i64) {
    let z = serial - EPOCH_OFFSET + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

pub fn days_in_month(y: i64, m: i64) -> i64 {
    serial(y, m + 1, 1) - serial(y, m, 1)
}

pub fn in_range(serial: i64) -> bool {
    (1..=MAX_SERIAL).contains(&serial)
}

/// 1 = Sunday … 7 = Saturday.
pub fn day_of_week(serial: i64) -> i64 {
    serial.rem_euclid(7) + 1
}

pub fn day_of_year(s: i64) -> i64 {
    s - serial(ymd(s).0, 1, 1) + 1
}

pub fn week_of_year(s: i64) -> i64 {
    let jan1 = serial(ymd(s).0, 1, 1);
    (day_of_year(s) - 1 + day_of_week(jan1) - 1).div_euclid(7) + 1
}

pub fn week_of_year_fiscal(s: i64, start: i64) -> i64 {
    let start = start.clamp(1, 7);
    let w0 = s - (day_of_week(s) - start).rem_euclid(7);
    (day_of_year(w0 + 3) - 1).div_euclid(7) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors() {
        assert_eq!(serial(1, 1, 1), 1);
        assert_eq!(serial(4000, 12, 31), MAX_SERIAL);
        assert_eq!(serial(2019, 10, 10), 737_342);
        assert_eq!(day_of_week(1), 2, "0001-01-01 is a Monday");
        assert_eq!(serial(1582, 10, 15) - serial(1582, 10, 4), 11);
    }

    #[test]
    fn round_trip_and_leap_years() {
        for s in (-1000..MAX_SERIAL + 1000).step_by(37) {
            let (y, m, d) = ymd(s);
            assert_eq!(serial(y, m, d), s);
        }
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(2400, 2), 29);
        assert_eq!(days_in_month(2019, 12), 31);
    }

    #[test]
    fn weeks() {
        assert_eq!(week_of_year(serial(2028, 12, 31)), 54);
        assert_eq!(week_of_year(serial(2022, 1, 2)), 2);
        // ISO week with Monday start.
        assert_eq!(week_of_year_fiscal(serial(2021, 1, 1), 2), 53);
        assert_eq!(week_of_year_fiscal(serial(2024, 12, 31), 2), 1);
        assert_eq!(day_of_year(serial(2024, 3, 1)), 61);
    }
}
