//! CAL-22 v1.0: the Mobile functions on a desktop. Every one returns an
//! empty result with no error and checks none of its arguments, except
//! `GetSensor`, whose sensor name must be one of [`SENSORS`] (§2.1).

/// Name and parameter range of each function.
pub const FUNCTIONS: &[(&str, usize, usize)] = &[
    ("GetAVPlayerAttribute", 1, 2),
    ("GetSensor", 1, 2),
    ("Location", 1, 2),
    ("LocationValues", 1, 2),
    ("RangeBeacons", 1, 4),
];

/// The sensor names `GetSensor` accepts (§2.1). 🔸 Possibly incomplete.
pub const SENSORS: &[&str] = &[
    "batteryLevel",
    "location",
    "locationValues",
    "heading",
    "attitude",
    "rotationRate",
    "magneticField",
    "airPressure",
    "stepCount",
];

pub(crate) fn is_mobile(f: &str) -> bool {
    FUNCTIONS.iter().any(|(n, ..)| *n == f)
}

/// The result of `f` given its first argument as text: empty, or error
/// 1208 for a `GetSensor` name not in [`SENSORS`], compared trimmed and
/// without case.
pub fn call(f: &str, first: &str) -> Result<String, u32> {
    let name = first.trim();
    if f == "GetSensor" && !SENSORS.iter().any(|s| s.eq_ignore_ascii_case(name)) {
        return Err(1208);
    }
    Ok(String::new())
}
