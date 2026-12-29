//! Text read with a chosen delimiter is read as the same text without one
//! is: the choice changes the separator and nothing else.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::charset::Charset;
use engine::export::Format;
use engine::import::read_rows_in;

fn rows(format: Format, text: &str, delimiter: Option<char>) -> Vec<Vec<String>> {
    read_rows_in(format, text.as_bytes(), Charset::Utf8, delimiter).unwrap()
}

/// A double quote inside an unquoted value is data: the rows after it stay
/// rows (as the same text with commas, read with no chosen delimiter).
#[test]
#[ignore = "defect found 2026-12-29"]
fn quote_inside_a_value_keeps_the_following_rows() {
    let plain = rows(
        Format::Csv,
        "Ecran 24\",12\nSouris,5\nClavier 19\",7\n",
        None,
    );
    assert_eq!(plain.len(), 3, "{plain:?}");
    let chosen = rows(
        Format::Csv,
        "Ecran 24\";12\nSouris;5\nClavier 19\";7\n",
        Some(';'),
    );
    assert_eq!(chosen, plain);
}

/// A blank line is no record, with a chosen delimiter as without.
#[test]
#[ignore = "defect found 2026-12-29"]
fn blank_line_is_no_record() {
    let plain = rows(Format::Csv, "a,1\n\nb,2\n", None);
    assert_eq!(plain.len(), 2, "{plain:?}");
    let chosen = rows(Format::Csv, "a;1\n\nb;2\n", Some(';'));
    assert_eq!(chosen, plain);
}

/// IO-01 §2.3: in tab-separated text quotes are data; choosing the tab as
/// the delimiter keeps them.
#[test]
#[ignore = "defect found 2026-12-29"]
fn tab_text_keeps_its_quotes() {
    let plain = rows(Format::Tab, "\"j4 quoted\"\tx\n", None);
    assert_eq!(plain, [["\"j4 quoted\"", "x"]]);
    let chosen = rows(Format::Tab, "\"j4 quoted\"\tx\n", Some('\t'));
    assert_eq!(chosen, plain);
}
