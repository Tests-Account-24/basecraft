//! Date, time and timestamp functions (the `cal15` crate's), plus the
//! built-in `Get()` clock flags.

use crate::eval::{Evaluator, R};
use crate::num;
use crate::value::{self, Value, cal_ctx, day_number, from_cal, to_cal};

/// Calls cal15 function `name` in the calculation's file locale.
fn cal(ev: &mut Evaluator, name: &str, a: &[Value]) -> R {
    let loc = ev.ctx.locale();
    let mut args: Vec<cal15::Value> = a.iter().map(to_cal).collect();
    cal01::date_numbers(name, &mut args, loc)
        .map_err(|c| crate::EvalError::new(c, "invalid number"))?;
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

// ---- Get() flags that need no database -----------------------------------------

/// The time since 1970-01-01 00:00 UTC, on the browser's clock in the web
/// build: what its application gives [`fmlocale::set_clock`].
pub fn unix_now() -> std::time::Duration {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or_default()
}

fn now_utc_micros() -> i128 {
    let since = fmlocale::unix_now();
    let epoch = (day_number(1970, 1, 1) - 1) as i128 * 86_400_000_000;
    epoch + since.as_micros() as i128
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

/// `Get ( PersistentID )` (CAL-30 v1.1 §2.5): cal01's MD5 of the
/// machine's SMBIOS system UUID (`system::system_uuid`).
fn persistent_id() -> String {
    cal01::persistent_id_of_uuid(super::system::system_uuid())
}

/// `Get ( UserName )`; also the login dialog's pre-filled account name.
pub fn user_name() -> String {
    USER_NAME
        .with(|u| u.borrow().clone())
        .or_else(|| std::env::var("USERNAME").ok())
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_default()
}

/// The machine's values for `Get` (clock, platform, folders): cal01 gives
/// them their result type, and has the rest (constants of a local file,
/// UUIDs). CurrentDate, CurrentTime, CurrentTimestamp and
/// CurrentHostTimestamp (a local file's host is this computer) are in the
/// computer's local time, whole seconds (CAL-35 §2.2); the UTC
/// milliseconds and microseconds count from 0001-01-01 UTC.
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
        "UserName" => Value::Text(user_name()),
        "PersistentID" => Value::text(persistent_id()),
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
        "InstalledFMPluginsAsJSON" => {
            let t = |f| builtin_get(f).map(|v| v.to_text()).unwrap_or_default();
            Value::Text(cal01::no_plugins_json(
                &t("ApplicationArchitecture"),
                &t("SystemPlatform"),
                &t("SystemVersion"),
            ))
        }
        _ => return super::system::system_get(flag),
    })
}
