//! Date, time and timestamp functions (the `cal15` crate's), plus the
//! built-in `Get()` clock flags.

use crate::eval::{Evaluator, R};
use crate::num;
use crate::value::{self, Value, cal_ctx, day_number, from_cal, to_cal};

/// Calls cal15 function `name` in the calculation's file locale.
fn cal(ev: &mut Evaluator, name: &str, a: &[Value]) -> R {
    let loc = ev.ctx.locale();
    let args: Vec<cal15::Value> = a.iter().map(to_cal).collect();
    from_cal(cal15::call(name, &args, &cal_ctx(loc)), loc)
}

macro_rules! cal15_functions {
    ($($f:ident => $name:literal),* $(,)?) => {
        $(pub fn $f(ev: &mut Evaluator, a: &[Value]) -> R {
            cal(ev, $name, a)
        })*
    };
}

cal15_functions! {
    date => "Date",
    day => "Day",
    day_name => "DayName",
    day_of_week => "DayOfWeek",
    day_of_year => "DayOfYear",
    month => "Month",
    month_name => "MonthName",
    week_of_year => "WeekOfYear",
    week_of_year_fiscal => "WeekOfYearFiscal",
    year => "Year",
    hour => "Hour",
    minute => "Minute",
    seconds => "Seconds",
    time => "Time",
    timestamp => "Timestamp",
    get_as_date => "GetAsDate",
    get_as_time => "GetAsTime",
    get_as_timestamp => "GetAsTimestamp",
}

/// A function outside CAL-15 on the date of `a[0]`, coerced as CAL-15
/// coerces (empty stays empty, invalid is error 500).
pub(crate) fn on_date(ev: &mut Evaluator, a: &[Value], f: impl FnOnce(i64) -> Value) -> R {
    let loc = ev.ctx.locale();
    match cal15::as_date(&to_cal(&a[0]), &cal_ctx(loc)) {
        Ok(d) => Ok(d.map(f).unwrap_or_else(Value::empty)),
        Err(code) => from_cal(cal15::Value::Error(code), loc),
    }
}

const DAYS_J: [&str; 7] = [
    "日曜日",
    "月曜日",
    "火曜日",
    "水曜日",
    "木曜日",
    "金曜日",
    "土曜日",
];

pub fn day_name_j(ev: &mut Evaluator, a: &[Value]) -> R {
    on_date(ev, a, |d| {
        Value::text(DAYS_J[value::day_of_week(d) as usize - 1])
    })
}

// ---- Get() flags that need no database -----------------------------------------

fn now_utc_micros() -> i128 {
    let since = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or_default();
    let epoch = (day_number(1970, 1, 1) - 1) as i128 * 86_400_000_000;
    epoch + since.as_micros() as i128
}

fn uuid() -> String {
    use super::number::random_u64;
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&random_u64().to_le_bytes());
    b[8..].copy_from_slice(&random_u64().to_le_bytes());
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

thread_local! {
    static USER_NAME: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// `Get ( UserName )`: the user name of the application's preferences
/// (FileMaker's Preferences › General › User name), set by the host for
/// its thread. `None` gives back the system account's name.
pub fn set_user_name(name: Option<String>) {
    USER_NAME.with(|u| *u.borrow_mut() = name);
}

fn user_name() -> String {
    USER_NAME
        .with(|u| u.borrow().clone())
        .or_else(|| std::env::var("USERNAME").ok())
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_default()
}

/// Clock and platform flags. CurrentDate, CurrentTime, CurrentTimestamp
/// and CurrentHostTimestamp (a local file's host is this computer) are in
/// the computer's local time, as in FileMaker; the UTC milliseconds and
/// microseconds are UTC.
pub fn builtin_get(flag: &str) -> Option<Value> {
    let micros = now_utc_micros();
    let local = micros / 1_000_000 + super::system::utc_offset_secs() as i128;
    let secs = num::int(local as i64);
    Some(match flag {
        "CurrentDate" => Value::Date(value::ts_date(&secs)),
        "CurrentTime" => Value::Time(value::ts_time(&secs)),
        "CurrentTimestamp" | "CurrentHostTimestamp" => Value::Timestamp(secs),
        "CurrentTimeUTCMilliseconds" => Value::int((micros / 1000) as i64),
        "CurrentTimeUTCMicroseconds" => Value::int(micros as i64),
        "UUID" => Value::Text(uuid()),
        "CalculationRepetitionNumber" => Value::int(1),
        "UserName" => Value::Text(user_name()),
        "SystemPlatform" => Value::int(match std::env::consts::OS {
            "macos" => 1,
            "windows" => -2,
            "ios" => 3,
            _ => 5,
        }),
        "ApplicationArchitecture" => Value::text(match std::env::consts::ARCH {
            "aarch64" => "arm64",
            "x86" => "i386",
            other => other,
        }),
        _ => return super::system::system_get(flag),
    })
}
