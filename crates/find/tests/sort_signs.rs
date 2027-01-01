//! Signs in sorts, as FileMaker Pro 26.0.1 on a Mac sorts them.

#![allow(clippy::unwrap_used)]

use fmfind::sort::{Order, SortKey, SortSpec, sort};
use fmfind::summary::groups;
use fmfind::{FieldType, Language, MemTable, RecordId, Table};

/// `values`, one a record, sorted by their field.
fn sorted<'a>(ty: FieldType, lang: Language, order: Order, values: &[&'a str]) -> Vec<&'a str> {
    grouped(ty, lang, order, values).concat()
}

/// The same in groups, as a sub-summary part counts them.
fn grouped<'a>(
    ty: FieldType,
    lang: Language,
    order: Order,
    values: &[&'a str],
) -> Vec<Vec<&'a str>> {
    let mut t = MemTable::new(fmlocale::fr_fr());
    t.add_field("f", ty, lang);
    for (id, v) in (0..).zip(values) {
        t.add_record(id, &[("f", v)]);
    }
    let by = SortSpec::new(vec![SortKey::new("f", order)]);
    let ids: Vec<RecordId> = sort(&t, &(), &t.records(), &by).unwrap();
    let sorted: Vec<&str> = ids.iter().map(|&id| values[id as usize]).collect();
    let runs = groups(&t, &ids, &by.keys, "f").unwrap();
    runs.into_iter().map(|r| sorted[r].to_vec()).collect()
}

const WEIGHTED: [Language; 3] = [Language::English, Language::French, Language::Default];

/// What is before the first word doesn't count: these cats are alike, and
/// keep the order of their records. Inside a text, signs count.
#[test]
fn signs_before_the_first_word() {
    for lang in WEIGHTED {
        let values = [
            "dog", "(cat", "zebra", "\"ant\"", "cat", "- cat", "bat", "@cat", "“cat", "$5", "4",
            "6",
        ];
        assert_eq!(
            sorted(FieldType::Text, lang, Order::Ascending, &values),
            [
                "4", "$5", "6", "\"ant\"", "bat", "(cat", "cat", "- cat", "@cat", "“cat", "dog",
                "zebra",
            ],
            "{lang:?}"
        );
        let values = [
            "mousetrap",
            "mouse@trap",
            "mouse-trap",
            "mouse trap",
            "mouse",
        ];
        assert_eq!(
            sorted(FieldType::Text, lang, Order::Ascending, &values),
            [
                "mouse",
                "mouse trap",
                "mouse-trap",
                "mouse@trap",
                "mousetrap"
            ],
            "{lang:?}"
        );
    }
}

/// The first word counts only in the first line. Spaces that join words
/// count as well. *Unicode* passes over two kinds of spaces only.
#[test]
fn where_the_first_word_is_looked_for() {
    let values = [
        "cat",
        "\rcat",
        "-\ncat",
        "(cat)\rdog",
        "★cat",
        "\u{a0}cat",
        "",
        "\tcat",
        "1",
        "\u{3000}cat",
    ];
    for lang in WEIGHTED {
        assert_eq!(
            sorted(FieldType::Text, lang, Order::Ascending, &values),
            [
                "\rcat",
                "-\ncat",
                "",
                "\u{a0}cat",
                "1",
                "cat",
                "★cat",
                "\tcat",
                "\u{3000}cat",
                "(cat)\rdog",
            ],
            "{lang:?}"
        );
    }
    assert_eq!(
        sorted(
            FieldType::Text,
            Language::Unicode,
            Order::Ascending,
            &values
        ),
        [
            "\rcat",
            "",
            "\tcat",
            "(cat)\rdog",
            "-\ncat",
            "1",
            "cat",
            "\u{3000}cat",
            "\u{a0}cat",
            "★cat",
        ]
    );
}

/// A value without any word is among the empty ones, whatever the field's
/// type. What isn't a date or a number comes after the others, all alike.
#[test]
fn values_without_a_word() {
    for lang in WEIGHTED {
        let values = ["b", "?", "", "a", "-", "..."];
        let up = sorted(FieldType::Text, lang, Order::Ascending, &values);
        assert_eq!(up, ["?", "", "-", "...", "a", "b"], "{lang:?}");
        let down = sorted(FieldType::Text, lang, Order::Descending, &values);
        assert_eq!(down, ["b", "a", "?", "", "-", "..."], "{lang:?}");
    }
    let values = ["x1", "05/03/2020", "?", "abc", "01/01/2021", "", "-"];
    let up = sorted(
        FieldType::Date,
        Language::Default,
        Order::Ascending,
        &values,
    );
    assert_eq!(up, ["?", "", "-", "05/03/2020", "01/01/2021", "x1", "abc"]);
    let down = sorted(
        FieldType::Date,
        Language::Default,
        Order::Descending,
        &values,
    );
    assert_eq!(
        down,
        ["x1", "abc", "01/01/2021", "05/03/2020", "?", "", "-"]
    );
    let values = ["5", "?", "xy", "-3", "", ".", "ab"];
    let up = sorted(
        FieldType::Number,
        Language::Default,
        Order::Ascending,
        &values,
    );
    assert_eq!(up, ["?", "", ".", "-3", "5", "xy", "ab"]);
}

/// Values that sort alike are one group: `- cat` and `cat`, but not `(cat)`,
/// because the sign after the word counts.
#[test]
fn groups_of_values_with_signs() {
    let values = ["(cat)", "cat", "?", "- cat", "câts", "", "Cat", "cats"];
    for lang in WEIGHTED {
        let got = grouped(FieldType::Text, lang, Order::Ascending, &values);
        assert_eq!(
            got,
            [
                vec!["?", ""],
                vec!["cat", "- cat", "Cat"],
                vec!["(cat)"],
                vec!["cats"],
                vec!["câts"],
            ],
            "{lang:?}"
        );
    }
    let values = ["abc", "2", "-", "xyz", "1", "", "01"];
    let got = grouped(
        FieldType::Number,
        Language::Default,
        Order::Ascending,
        &values,
    );
    assert_eq!(
        got,
        [
            vec!["-", ""],
            vec!["1", "01"],
            vec!["2"],
            vec!["abc", "xyz"],
        ]
    );
}

/// A value belongs to the entry of a value list that is the same text,
/// signs included, whatever the case and the accents; to the last one when
/// there are several. An entry without any word stands for all such values,
/// one that isn't a number for all that aren't. Each is one group.
#[test]
fn value_lists() {
    let list = |l: &[&str]| Order::ValueList(l.iter().map(|s| s.to_string()).collect());
    let values = [
        "cats", "(cat)", "cât", "- cat", "?", "(dog", "Cat", "", "dog", "  cat",
    ];
    // (In *Par défaut* an accent still makes another value: not measured.)
    for lang in [Language::English, Language::French] {
        let got = grouped(FieldType::Text, lang, list(&["cat", "dog", "Cat"]), &values);
        assert_eq!(
            got,
            [
                vec!["dog"],
                vec!["cât", "Cat"],
                vec!["?", ""],
                vec!["- cat", "  cat"],
                vec!["(cat)"],
                vec!["cats"],
                vec!["(dog"],
            ],
            "{lang:?}"
        );
        let got = grouped(
            FieldType::Text,
            lang,
            list(&["(dog", "?", "  cat"]),
            &values,
        );
        assert_eq!(
            got,
            [
                vec!["(dog"],
                vec!["?", ""],
                vec!["  cat"],
                vec!["- cat", "Cat"],
                vec!["cât"],
                vec!["(cat)"],
                vec!["cats"],
                vec!["dog"],
            ],
            "{lang:?}"
        );
    }
    let values = ["1", "abc", "2", "", "xyz", "?", "01"];
    let got = grouped(
        FieldType::Number,
        Language::Default,
        list(&["xyz", "2", "abc"]),
        &values,
    );
    assert_eq!(
        got,
        [
            vec!["2"],
            vec!["abc", "xyz"],
            vec!["", "?"],
            vec!["1", "01"],
        ]
    );
}
