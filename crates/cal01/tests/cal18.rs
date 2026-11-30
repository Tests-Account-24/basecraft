//! CAL-18 §3 vectors (JSON functions), evaluated as in the Data Viewer of
//! a French file. Results show a return as `¶` and a tab as `⇥`. Each
//! section prints a summary (`--nocapture`).
#![allow(clippy::panic, clippy::unwrap_used)]

use cal01::{LocaleElements, MemoryContext};

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

fn dv(src: &str) -> String {
    let mut ctx = MemoryContext {
        table: "t".into(),
        ..MemoryContext::default()
    };
    cal01::evaluate(src, loc(), &mut ctx)
        .text(loc())
        .replace('\r', "¶")
        .replace('\t', "⇥")
}

struct Tally {
    section: &'static str,
    rows: Vec<(String, String, String)>,
}

impl Tally {
    fn new(section: &'static str) -> Self {
        Tally {
            section,
            rows: Vec::new(),
        }
    }
    /// Expressions joined with `sep` (the spec's ` | `, or `,` / `/`
    /// where the analyst joined them in one formula).
    fn check(&mut self, id: &str, srcs: &[&str], sep: &str, want: &str) {
        let got = srcs.iter().map(|s| dv(s)).collect::<Vec<_>>().join(sep);
        self.rows.push((id.into(), want.into(), got));
    }
    fn finish(self) {
        let pass = self.rows.iter().filter(|r| r.1 == r.2).count();
        let total = self.rows.len();
        println!("CAL-18 {}: {pass}/{total} pass", self.section);
        for (id, e, g) in &self.rows {
            if e != g {
                println!("  FAIL {id}\n    expected {e}\n    got      {g}");
            }
        }
        assert_eq!(pass, total, "failures in {}", self.section);
    }
}

const SYNTAX: &str = "Syntax error: value, object or array expected.";
const NOT_DOC: &str = "A valid JSON document must be either an array or an object value.";

#[test]
fn setting() {
    let mut s = Tally::new("§3 setting (J01–J06)");
    s.check(
        "J01",
        &[
            r#"JSONSetElement ( "{}" ; "b" ; 1 ; JSONNumber )"#,
            r#"JSONSetElement ( "{}" ; "a" ; "x" ; JSONString )"#,
            r#"JSONSetElement ( "" ; "a" ; 1 ; JSONNumber )"#,
        ],
        " | ",
        r#"{"b":1} | {"a":"x"} | {"a":1}"#,
    );
    s.check(
        "J02",
        &[
            r#"JSONSetElement ( JSONSetElement ( JSONSetElement ( "{}" ; "b" ; 1 ; JSONNumber ) ; "a" ; 2 ; JSONNumber ) ; "c" ; 3 ; JSONNumber )"#,
            r#"JSONSetElement ( "{\"z\":1,\"a\":2}" ; "m" ; 3 ; JSONNumber )"#,
            r#"JSONSetElement ( "{\"b\":1,\"a\":2}" ; "b" ; 9 ; JSONNumber )"#,
        ],
        " | ",
        r#"{"a":2,"b":1,"c":3} | {"a":2,"m":3,"z":1} | {"a":2,"b":9}"#,
    );
    s.check(
        "J03",
        &[r#"Let ( [
            j = JSONSetElement ( "{}" ; "n1" ; 1,5 ; JSONNumber ) ;
            j = JSONSetElement ( j ; "n2" ; 10/3 ; JSONNumber ) ;
            j = JSONSetElement ( j ; "n3" ; 1e20 ; JSONNumber ) ;
            j = JSONSetElement ( j ; "n4" ; 0,1 ; JSONNumber ) ;
            j = JSONSetElement ( j ; "n5" ; -0 ; JSONNumber ) ;
            j = JSONSetElement ( j ; "n6" ; "12abc" ; JSONNumber ) ;
            j = JSONSetElement ( j ; "n7" ; "" ; JSONNumber ) ;
            j = JSONSetElement ( j ; "n8" ; 10^29 ; JSONNumber ) ] ; j )"#],
        "",
        r#"{"n1":1.5,"n2":3.33333333333333,"n3":1e+20,"n4":0.1,"n5":0,"n6":12,"n7":0,"n8":1e+29}"#,
    );
    s.check(
        "J04",
        &[r#"Let ( [
            j = JSONSetElement ( "{}" ; "b1" ; 1 ; JSONBoolean ) ;
            j = JSONSetElement ( j ; "b0" ; 0 ; JSONBoolean ) ;
            j = JSONSetElement ( j ; "bt" ; "true" ; JSONBoolean ) ;
            j = JSONSetElement ( j ; "bx" ; "abc" ; JSONBoolean ) ;
            j = JSONSetElement ( j ; "nu" ; "" ; JSONNull ) ;
            j = JSONSetElement ( j ; "rw" ; "[1, 2]" ; JSONRaw ) ;
            j = JSONSetElement ( j ; "ob" ; "{\"x\":1}" ; JSONObject ) ;
            j = JSONSetElement ( j ; "ar" ; "[1]" ; JSONArray ) ] ; j )"#],
        "",
        r#"{"ar":[1],"b0":false,"b1":true,"bt":true,"bx":false,"nu":null,"ob":{"x":1},"rw":[1,2]}"#,
    );
    s.check(
        "J05",
        &[r#"Let ( [
            j = JSONSetElement ( "{}" ; "s1" ; "a\"b" ; JSONString ) ;
            j = JSONSetElement ( j ; "s2" ; "l1¶l2" ; JSONString ) ;
            j = JSONSetElement ( j ; "s3" ; "é€/" ; JSONString ) ;
            j = JSONSetElement ( j ; "s4" ; Char ( 9 ) & Char ( 1 ) ; JSONString ) ;
            j = JSONSetElement ( j ; "s5" ; "12" ; JSONString ) ] ; j )"#],
        "",
        r#"{"s1":"a\"b","s2":"l1\rl2","s3":"é€/","s4":"\t\u0001","s5":"12"}"#,
    );
    s.check(
        "J06",
        &[
            r#"JSONSetElement ( "{}" ; "a.b.c" ; 1 ; JSONNumber )"#,
            r#"JSONSetElement ( "{}" ; "a[2]" ; 1 ; JSONNumber )"#,
            r#"JSONSetElement ( "[]" ; "[2]" ; 1 ; JSONNumber )"#,
            r#"JSONSetElement ( "[1,2]" ; "[+]" ; 3 ; JSONNumber )"#,
            r#"JSONSetElement ( "[1,2]" ; "[:]" ; 9 ; JSONNumber )"#,
            r#"JSONSetElement ( "{}" ; "['a.b']" ; 1 ; JSONNumber )"#,
        ],
        " | ",
        r#"{"a":{"b":{"c":1}}} | {"a":[null,null,1]} | [null,null,1] | [1,2,3] | [1,9] | {"a.b":1}"#,
    );
    s.finish();
}

#[test]
fn reading() {
    let mut s = Tally::new("§3 reading, delete, lists, types (J07, J09–J11)");
    let doc = r#""{\"a\":{\"b\":[10,20,{\"c\":\"x\"}]}}""#;
    let get = |p: &str| format!("JSONGetElement ( {doc} ; \"{p}\" )");
    let scalars = r#""{\"t\":true,\"f\":false,\"n\":null,\"d\":1.50,\"e\":1e3}""#;
    let sc = |p: &str| format!("JSONGetElement ( {scalars} ; \"{p}\" )");
    let j07 = [
        get("a.b[1]"),
        get("a.b[2].c"),
        get("a.b"),
        get("zz"),
        r#"JSONGetElement ( "[5,6,7]" ; "[:]" )"#.into(),
        r#"JSONGetElement ( "[5,6,7]" ; "[9]" )"#.into(),
        format!(
            "{} & \",\" & {} & \",\" & {} & \",\" & {} & \",\" & {}",
            sc("t"),
            sc("f"),
            sc("n"),
            sc("d"),
            sc("e")
        ),
    ];
    let j07: Vec<&str> = j07.iter().map(String::as_str).collect();
    s.check(
        "J07",
        &j07,
        " | ",
        r#"20 | x | [10,20,{"c":"x"}] |  | 7 |  | 1,0,,1,5,1000"#,
    );
    s.check(
        "J09",
        &[
            r#"JSONDeleteElement ( "{\"a\":1,\"b\":2}" ; "a" )"#,
            r#"JSONDeleteElement ( "[1,2,3]" ; "[1]" )"#,
            r#"JSONDeleteElement ( "{\"a\":1}" ; "zz" )"#,
            r#"JSONDeleteElement ( "[1,2,3]" ; "[:]" )"#,
        ],
        " | ",
        r#"{"b":2} | [1,3] | {"a":1} | [1,2]"#,
    );
    s.check(
        "J10",
        &[
            r#"JSONListKeys ( "{\"c\":1,\"a\":2,\"b\":3}" ; "" )"#,
            r#"JSONListKeys ( "[5,6,7]" ; "" )"#,
            r#"JSONListValues ( "{\"d\":\"t\",\"c\":[1,2],\"b\":1,\"a\":{\"x\":1}}" ; "" )"#,
            r#"JSONListValues ( "[5,\"x\",true]" ; "" )"#,
            r#"JSONListKeys ( "1" ; "" )"#,
            r#"JSONListKeys ( "{\"a\":1}" ; "a" )"#,
        ],
        " | ",
        &format!(
            r#"a¶b¶c | 0¶1¶2 | {{"x":1}}¶1¶[1,2]¶t | 5¶x¶1 | ? * Line 1, Column 1¶  {NOT_DOC} | "#
        ),
    );
    let types = r#""{\"s\":\"x\",\"n\":1,\"o\":{},\"a\":[],\"b\":true,\"z\":null}""#;
    let ty = |p: &str| format!("JSONGetElementType ( {types} ; \"{p}\" )");
    let j11b = format!(
        "{} & {} & {} & {} & {} & {} & \",\" & {} & \",\" & JSONGetElementType ( \"{{\" ; \"a\" )",
        ty("s"),
        ty("n"),
        ty("o"),
        ty("a"),
        ty("b"),
        ty("z"),
        ty("missing"),
    );
    s.check(
        "J11",
        &[
            r#"JSONString & "," & JSONNumber & "," & JSONObject & "," & JSONArray & "," & JSONBoolean & "," & JSONNull & "," & JSONRaw"#,
            &j11b,
        ],
        " | ",
        "1,2,3,4,5,6,0 | 123456,? Incorrect key, index, or path,? * Line 1, Column 2¶  Missing '}' or object member name",
    );
    s.finish();
}

#[test]
fn errors_and_format() {
    let mut s = Tally::new("§3 errors and format (J08, J12)");
    s.check(
        "J08",
        &[
            r#"JSONGetElement ( "{" ; "a" )"#,
            r#"JSONGetElement ( "{\"a\":1,}" ; "a" )"#,
            r#"JSONSetElement ( "[1" ; "[0]" ; 1 ; JSONNumber )"#,
            r#"JSONGetElement ( "abc" ; "" )"#,
            r#"JSONGetElement ( "{\"a\":5}" ; "a[0]" )"#,
            r#"JSONSetElement ( "{\"a\":1}" ; "a.b" ; 2 ; JSONNumber )"#,
        ],
        " | ",
        &format!(
            "? * Line 1, Column 2¶  Missing '}}' or object member name \
             | ? * Line 1, Column 8¶  Missing '}}' or object member name \
             | ? * Line 1, Column 3¶  Missing ',' or ']' in array declaration \
             | ? * Line 1, Column 1¶  {SYNTAX}¶* Line 1, Column 2¶  Extra non-whitespace after JSON value. \
             |  \
             | ? in Json::Value::resolveReference(key, end): requires objectValue"
        ),
    );
    s.check(
        "J12",
        &[
            r#"JSONFormatElements ( "{\"b\":1,\"a\":[1,{\"c\":\"x\"}],\"e\":{}}" )"#,
            r#"JSONFormatElements ( "{" )"#,
            r#"JSONFormatElements ( "" )"#,
        ],
        " | ",
        &format!(
            "{{¶⇥\"a\" : ¶⇥[¶⇥⇥1,¶⇥⇥{{¶⇥⇥⇥\"c\" : \"x\"¶⇥⇥}}¶⇥],¶⇥\"b\" : 1,¶⇥\"e\" : {{}}¶}} \
             | ? * Line 1, Column 2¶  Missing '}}' or object member name \
             | ? * Line 1, Column 1¶  {SYNTAX}¶* Line 1, Column 1¶  {NOT_DOC}"
        ),
    );
    s.finish();
}
