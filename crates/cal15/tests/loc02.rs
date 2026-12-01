//! LOC-02 v1.0 §2.2 / §3 G02–G04: day and month names and date text come
//! from the FILE's locale (the evaluator's), not from the application.
//! Run with `--nocapture` for the summary.

use cal15::eval::evaluate;
use cal15::{Ctx, LocaleElements, Value};

fn eval(expr: &str, locale: &'static LocaleElements) -> String {
    let ctx = Ctx {
        locale,
        current_year: 2026,
    };
    match evaluate(expr, &ctx, &|_| None) {
        Ok(Value::Error(e)) => format!("?{e}"),
        Ok(v) => v.to_text(locale),
        Err(e) => format!("{e:?}"),
    }
}

#[test]
fn loc02_vectors() {
    let (fr, de, ja) = (fmlocale::fr_fr(), fmlocale::de_de(), fmlocale::ja_jp());
    let d = "Date ( 2 ; 1 ; 2021 )";
    let rows: [(&str, String, &'static LocaleElements, &str); 8] = [
        ("2.2 fr day", format!("DayName ( {d} )"), fr, "lundi"),
        ("2.2 fr month", format!("MonthName ( {d} )"), fr, "février"),
        ("G02 day", format!("DayName ( {d} )"), de, "Montag"),
        ("G02 month", format!("MonthName ( {d} )"), de, "Februar"),
        ("G03 day", format!("DayName ( {d} )"), ja, "月曜日"),
        ("G03 month", format!("MonthName ( {d} )"), ja, "2月"),
        ("G04", format!("GetAsText ( {d} )"), ja, "2021/02/01"),
        (
            "2.2 de date",
            format!("GetAsText ( {d} )"),
            de,
            "01.02.2021",
        ),
    ];
    let mut fail = Vec::new();
    for (id, expr, loc, want) in &rows {
        let got = eval(expr, loc);
        if got != *want {
            fail.push(format!("{id}: `{expr}` gave {got:?}, want {want:?}"));
        }
    }
    println!(
        "LOC-02 (cal15) vectors: {} passed, {} failed, 0 skipped",
        rows.len() - fail.len(),
        fail.len()
    );
    assert!(fail.is_empty(), "{fail:#?}");
}
