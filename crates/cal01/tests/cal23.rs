//! CAL-23 v1.1 §3: the Japanese functions in a ja-JP file, through the
//! Data Viewer text. Run with `--nocapture` for the summary.

use cal01::{MemoryContext, data_viewer};
use fmlocale::LocaleElements;

fn dv(src: &str, loc: &'static LocaleElements) -> String {
    let mut c = MemoryContext {
        current_year: 2026,
        ..MemoryContext::default()
    };
    data_viewer(src, loc, &mut c)
}

fn check(cases: &[(&str, &str)], loc: &'static LocaleElements) -> usize {
    for (src, want) in cases {
        assert_eq!(dv(src, loc), *want, "{src}");
    }
    cases.len()
}

/// The 36 expressions: §3 J01–J15 and the §2.1 era boundaries.
const VECTORS: &[(&str, &str)] = &[
    ("DayNameJ ( Date ( 2 ; 1 ; 2021 ) )", "月曜日"),
    ("MonthNameJ ( Date ( 12 ; 1 ; 2021 ) )", "12月"),
    ("YearName ( Date ( 5 ; 1 ; 2019 ) ; 0 )", "令和元"),
    ("YearName ( Date ( 5 ; 1 ; 2019 ) ; 1 )", "(令)元"),
    ("YearName ( Date ( 5 ; 1 ; 2019 ) ; 2 )", "R1"),
    ("YearName ( Date ( 1 ; 7 ; 1989 ) ; 0 )", "昭和64"),
    ("YearName ( Date ( 1 ; 8 ; 1989 ) ; 0 )", "平成元"),
    ("YearName ( Date ( 1 ; 1 ; 1800 ) ; 0 )", "西暦1800"),
    ("YearName ( Date ( 1 ; 1 ; 1800 ) ; 1 )", "(西)1800"),
    ("YearName ( Date ( 1 ; 1 ; 1800 ) ; 2 )", "1800 CE"),
    (
        "Hiragana ( \"カタカナ ｶﾀｶﾅ abc\" )",
        "かたかな かたかな abc",
    ),
    (
        "KanaZenkaku ( \"ｶﾀｶﾅ ｶﾞﾊﾟ ABC 123\" )",
        "カタカナ ガパ ABC 123",
    ),
    (
        "RomanZenkaku ( \"ABC abc 123!\" )",
        "ＡＢＣ　ａｂｃ　１２３！",
    ),
    (
        "KanjiNumeral ( \"123 4567 2026年\" )",
        "一二三 四五六七 二〇二六年",
    ),
    ("NumToJText ( 12345 ; 0 ; 0 )", "12345"),
    ("NumToJText ( 12345 ; 1 ; 0 )", "12,345"),
    ("NumToJText ( 12345 ; 2 ; 0 )", "1万2345"),
    ("NumToJText ( 12345 ; 3 ; 0 )", "1万2千3百4十5"),
    ("NumToJText ( 12345 ; 3 ; 3 )", "壱萬弐阡参陌四拾伍"),
    ("NumToJText ( 10 ; 3 ; 2 )", "十"),
    ("NumToJText ( 10 ; 3 ; 3 )", "壱拾"),
    ("NumToJText ( -12 ; 0 ; 1 )", "－１２"),
    ("Furigana ( \"東京\" ; 0 )", ""),
    ("YearName ( Date ( 12 ; 31 ; 4000 ) ; 0 )", "令和1982"),
    // §2.1 boundaries.
    ("YearName ( Date ( 9 ; 7 ; 1868 ) ; 0 )", "西暦1868"),
    ("YearName ( Date ( 9 ; 8 ; 1868 ) ; 0 )", "明治元"),
    ("YearName ( Date ( 12 ; 31 ; 1868 ) ; 0 )", "明治元"),
    ("YearName ( Date ( 1 ; 1 ; 1869 ) ; 0 )", "明治2"),
    ("YearName ( Date ( 7 ; 29 ; 1912 ) ; 0 )", "明治45"),
    ("YearName ( Date ( 7 ; 30 ; 1912 ) ; 0 )", "大正元"),
    ("YearName ( Date ( 12 ; 24 ; 1926 ) ; 0 )", "大正15"),
    ("YearName ( Date ( 12 ; 25 ; 1926 ) ; 0 )", "昭和元"),
    ("YearName ( Date ( 1 ; 7 ; 1989 ) ; 0 )", "昭和64"),
    ("YearName ( Date ( 1 ; 8 ; 1989 ) ; 0 )", "平成元"),
    ("YearName ( Date ( 4 ; 30 ; 2019 ) ; 0 )", "平成31"),
    ("YearName ( Date ( 5 ; 1 ; 2019 ) ; 0 )", "令和元"),
];

/// §2.3: 12345 for each separator (rows) and type (columns); `None` is
/// unobserved (🔸 separator 1, type 3).
const TABLE: [[Option<&str>; 4]; 4] = [
    [
        Some("12345"),
        Some("１２３４５"),
        Some("一二三四五"),
        Some("壱弐参四伍"),
    ],
    [
        Some("12,345"),
        Some("１２，３４５"),
        Some("一二,三四五"),
        None,
    ],
    [
        Some("1万2345"),
        Some("１万２３４５"),
        Some("一万二三四五"),
        Some("壱万弐参四伍"),
    ],
    [
        Some("1万2千3百4十5"),
        Some("１万２千３百４十５"),
        Some("一万二千三百四十五"),
        Some("壱萬弐阡参陌四拾伍"),
    ],
];

/// The other §2.1–§2.4 statements.
const RULES: &[(&str, &str)] = &[
    ("DayNameJ ( \"\" )", ""),
    ("MonthNameJ ( \"\" )", ""),
    ("YearName ( \"\" ; 0 )", ""),
    ("DayNameJ ( 1 )", "月曜日"),
    ("YearName ( 1 ; 0 )", "西暦1"),
    ("YearName ( 1 ; 2 )", "1 CE"),
    ("MonthNameJ ( Date ( 13 ; 1 ; 2021 ) )", "1月"),
    ("YearName ( Date ( 1 ; 1 ; 2026 ) ; 1 )", "(令)8"),
    ("YearName ( Date ( 1 ; 1 ; 2026 ) ; 2 )", "R8"),
    ("YearName ( Date ( 1 ; 1 ; 2026 ) ; 3 )", "令和8"),
    ("YearName ( Date ( 1 ; 1 ; 2026 ) ; -1 )", "令和8"),
    ("YearName ( Date ( 1 ; 1 ; 1900 ) ; 1 )", "(明)33"),
    ("YearName ( Date ( 1 ; 1 ; 1900 ) ; 2 )", "M33"),
    ("YearName ( Date ( 9 ; 8 ; 1868 ) ; 2 )", "M1"),
    ("YearName ( Date ( 1 ; 1 ; 1990 ) ; 2 )", "H2"),
    ("YearName ( Date ( 1 ; 1 ; 1950 ) ; 2 )", "S25"),
    ("YearName ( Date ( 1 ; 1 ; 1920 ) ; 2 )", "T9"),
    ("Hiragana ( \"ヴァヵヶ\" )", "ゔぁゕゖ"),
    ("Hiragana ( \"ｳﾞ\" )", "ヴ"),
    (
        "Katakana ( \"ひらがな ゔぁ ゕゖ ゝゞ abc\" )",
        "ヒラガナ ヴァ ヵヶ ヽヾ abc",
    ),
    (
        "KanaHankaku ( \"ガパヴーヰヱ、。「」ＡＢ１　\" )",
        "ｶﾞﾊﾟｳﾞｰヰヱ、。「」ＡＢ１　",
    ),
    ("KanaZenkaku ( \"ｰ､｡｢｣ﾞﾟ ｱﾞ\" )", "ー､｡｢｣ﾞﾟ アﾞ"),
    ("RomanHankaku ( \"ＡＢ　１！ア\" )", "AB 1!ア"),
    ("RomanZenkaku ( \"~\\\\'\\\" ¥ｱ\" )", "～＼＇＂　¥ｱ"),
    ("KanjiNumeral ( \"1.5 -3 ０１２\" )", "一.五 -三 〇一二"),
    ("KanjiNumeral ( 10 )", "一〇"),
    ("NumToJText ( 110 ; 3 ; 2 )", "百十"),
    ("NumToJText ( 1000 ; 3 ; 2 )", "千"),
    ("NumToJText ( 1100 ; 3 ; 2 )", "千百"),
    ("NumToJText ( 10000 ; 3 ; 2 )", "一万"),
    ("NumToJText ( 20000 ; 3 ; 2 )", "二万"),
    ("NumToJText ( 1000 ; 3 ; 3 )", "壱阡"),
    ("NumToJText ( 10000 ; 3 ; 3 )", "壱萬"),
    ("NumToJText ( 100010001 ; 0 ; 2 )", "一〇〇〇一〇〇〇一"),
    ("NumToJText ( 100010001 ; 0 ; 3 )", "壱〇〇〇壱〇〇〇壱"),
    ("NumToJText ( 1234567890123 ; 2 ; 0 )", "1兆2345億6789万123"),
    (
        "NumToJText ( 1234567890123 ; 3 ; 2 )",
        "一兆二千三百四十五億六千七百八十九万百二十三",
    ),
    ("NumToJText ( 10^16 ; 2 ; 0 )", "1京"),
    ("NumToJText ( 10^20 ; 2 ; 0 )", "1垓"),
    ("NumToJText ( 0 ; 3 ; 2 )", "〇"),
    ("NumToJText ( -12 ; 0 ; 0 )", "-12"),
    ("NumToJText ( -12 ; 3 ; 2 )", "-十二"),
    ("NumToJText ( 12345 ; 9 ; 0 )", "12345"),
    ("NumToJText ( 12345 ; 0 ; 9 )", "12345"),
    ("NumToJText ( \"abc\" ; 3 ; 2 )", "abc"),
    ("NumToJText ( \"\" ; 3 ; 2 )", ""),
    ("Furigana ( \"とうきょう\" ; 4 )", ""),
    ("Furigana ( \"ｶﾀｶﾅ\" ; -1 )", ""),
];

/// Decimals, written `1,5` in the observed ja-JP file: a typed formula
/// follows the active locale, the French system's in state 1 (LOC-01
/// v1.2 §2.4.1), whatever the file's `Num.Decimal`.
const DECIMALS: &[(&str, &str)] = &[
    ("NumToJText ( 1,5 ; 0 ; 0 )", "1.5"),
    ("NumToJText ( 1,5 ; 3 ; 2 )", "一.五"),
    ("NumToJText ( 12345,678 ; 1 ; 1 )", "１２，３４５．６７８"),
];

#[test]
fn cal23_vectors() {
    let ja = fmlocale::ja_jp();
    let n = check(VECTORS, ja);
    let mut cells = 0;
    for (sep, row) in TABLE.iter().enumerate() {
        for (t, want) in row.iter().enumerate() {
            if let Some(want) = want {
                assert_eq!(
                    dv(&format!("NumToJText ( 12345 ; {sep} ; {t} )"), ja),
                    *want
                );
                cells += 1;
            }
        }
    }
    let rules = check(RULES, ja) + check(DECIMALS, ja);
    println!(
        "CAL-23 vectors: {n} expressions, {cells}/16 NumToJText cells (1 unobserved), \
         {rules} rules: all passed"
    );
}

/// J16 (v1.1): separator 3, types 0, 1, 2 and 3.
const J16: &[(i64, [&str; 4])] = &[
    (10, ["十", "十", "十", "壱拾"]),
    (110, ["百十", "百十", "百十", "壱陌壱拾"]),
    (1000, ["千", "千", "千", "壱阡"]),
    (1100, ["千百", "千百", "千百", "壱阡壱陌"]),
    (
        1234,
        [
            "千2百3十4",
            "千２百３十４",
            "千二百三十四",
            "壱阡弐陌参拾四",
        ],
    ),
    (10000, ["1万", "１万", "一万", "壱萬"]),
    (
        11111,
        [
            "1万千百十1",
            "１万千百十１",
            "一万千百十一",
            "壱萬壱阡壱陌壱拾壱",
        ],
    ),
];

/// J17 (v1.1): type 3, separators 0, 1, 2 and 3.
const J17: &[(i64, [&str; 4])] = &[
    (
        6789,
        ["六七八九", "六,七八九", "六七八九", "六阡七陌八拾九"],
    ),
    (9, ["九", "九", "九", "九"]),
    (
        12345678,
        [
            "壱弐参四伍六七八",
            "壱弐,参四伍,六七八",
            "壱弐参四万伍六七八",
            "壱阡弐陌参拾四萬伍阡六陌七拾八",
        ],
    ),
    (16, ["壱六", "壱六", "壱六", "壱拾六"]),
    (1006, ["壱〇〇六", "壱,〇〇六", "壱〇〇六", "壱阡六"]),
];

/// J18, J19 (v1.1): the middle dot, the only punctuation converted.
const J18_19: &[(&str, &str)] = &[
    ("KanaHankaku ( \"ヴァ・ヵ\" )", "ｳﾞｧ･ヵ"),
    ("Code ( KanaHankaku ( \"・\" ) )", "65381"),
    ("Code ( KanaZenkaku ( \"･\" ) )", "12539"),
    ("KanaZenkaku ( \"ｳﾞｧ･\" )", "ヴァ・"),
    ("KanaZenkaku ( \"ｰ･｡､｢｣\" )", "ー・｡､｢｣"),
    ("KanaHankaku ( \"ー・。、「」\" )", "ｰ･。、「」"),
    ("Katakana ( \"・\" )", "・"),
    ("Hiragana ( \"･\" )", "･"),
];

#[test]
fn cal23_v11_vectors() {
    let ja = fmlocale::ja_jp();
    for (n, row) in J16 {
        for (t, want) in row.iter().enumerate() {
            assert_eq!(
                dv(&format!("NumToJText ( {n} ; 3 ; {t} )"), ja),
                *want,
                "{n} type {t}"
            );
        }
    }
    for (n, row) in J17 {
        for (sep, want) in row.iter().enumerate() {
            assert_eq!(
                dv(&format!("NumToJText ( {n} ; {sep} ; 3 )"), ja),
                *want,
                "{n} sep {sep}"
            );
        }
    }
    check(J18_19, ja);
}
