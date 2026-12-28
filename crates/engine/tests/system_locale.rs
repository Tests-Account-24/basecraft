//! The computer's formats in what a field shows (LOC-01 §2.4). Alone in
//! its file: the system locale is one for the process.

#![allow(clippy::unwrap_used)]

use calc::functions::{
    follow_file_locale, read_system_locale, set_computer_locale, set_use_system_formats,
};
use engine::format::apply;
use fmp12::formats::Format;
use fmp12::schema::{DateOrder, Locale};

fn german() -> Locale {
    Locale {
        language: 25,
        date_order: DateOrder::Dmy,
        date_separator: '.',
        decimal: ',',
        thousands: '.',
        list_separator: ';',
        am: String::new(),
        pm: String::new(),
        ..Locale::default()
    }
}

/// A creation timestamp in a file made by a German FileMaker, which uses
/// the system's formats as new files do: on a computer whose formats are
/// not known it shows as in its file, on a known one in the computer's.
#[test]
fn a_german_file_shows_german_timestamps() {
    let loc = german();
    let day = calc::value::day_number(2026, 12, 28);
    let secs = calc::num::int(9 * 3600 + 5 * 60 + 7);
    let ts = calc::Value::Timestamp(calc::value::make_ts(day, &secs));
    let shown = || apply(&Format::new_default(), &ts, &loc).unwrap().0;
    let file = engine::format::elements(&loc);
    set_use_system_formats(true);
    set_computer_locale(None);
    follow_file_locale(file);
    assert_eq!(shown(), "28.12.2026 09:05:07");
    // An en-US file, as BaseCraft's new ones, tells nothing.
    follow_file_locale(fmlocale::en_us());
    assert_eq!(shown(), "28/12/2026 09:05:07");
    set_computer_locale(Some(fmlocale::en_us()));
    follow_file_locale(file);
    assert_eq!(shown(), "12/28/2026 9:05:07 AM");
    // Windows gives this computer's, whatever they are.
    if cfg!(windows) {
        fmlocale::set_system_locale(fmlocale::fr_custom());
        read_system_locale();
        assert_ne!(fmlocale::system_locale(), fmlocale::fr_custom());
    }
}
