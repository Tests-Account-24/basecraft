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
    // v1.2 corrects `1e3` → `1000` (v1.1) to `1000,0`.
    s.check(
        "J07",
        &j07,
        " | ",
        r#"20 | x | [10,20,{"c":"x"}] |  | 7 |  | 1,0,,1,5,1000,0"#,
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

/// v1.1 §2.7: triplets, index under a non-array, `[:]` on `[]`, number
/// thresholds, booleans from text, key order.
#[test]
fn more_cases() {
    let mut s = Tally::new("§2.7 v1.1 (J02/J03 triplets, J20–J23)");
    s.check(
        "triplets",
        &[
            r#"JSONSetElement ( "{}" ; [ "b" ; 1 ; JSONNumber ] ; [ "a" ; "x" ; JSONString ] ; [ "c.d" ; 3 ; JSONNumber ] )"#,
            r#"JSONSetElement ( "[]" ; [ "[+]" ; 1 ; JSONNumber ] ; [ "[+]" ; 2 ; JSONNumber ] ; [ "[0]" ; 9 ; JSONNumber ] )"#,
        ],
        " | ",
        r#"{"a":"x","b":1,"c":{"d":3}} | [9,2]"#,
    );
    let not_array = "? in Json::Value::operator[](ArrayIndex): requires arrayValue";
    s.check(
        "index under a number",
        &[
            r#"JSONSetElement ( "{\"a\":1}" ; "a[0]" ; 2 ; JSONNumber )"#,
            r#"JSONSetElement ( "{\"a\":1}" ; "a[+]" ; 2 ; JSONNumber )"#,
        ],
        " | ",
        &format!("{not_array} | {not_array}"),
    );
    s.check(
        "J20",
        &[
            r#"JSONGetElement ( "[]" ; "[:]" )"#,
            r#"JSONSetElement ( "[]" ; "[:]" ; 1 ; JSONNumber )"#,
            r#"JSONDeleteElement ( "[]" ; "[:]" )"#,
        ],
        " | ",
        " | [] | []",
    );
    let num = |v: &str| format!(r#"JSONSetElement ( "[]" ; "[0]" ; {v} ; JSONNumber )"#);
    let nums = [
        "1e14",
        "1e15",
        "1e16",
        "1e17",
        "123456789012345",
        "123456789012345678",
        "1e18",
        "1e19",
        "1,5e20",
        "12345678901234567890",
        "0,0001",
        "0,00001",
        "0,0000001",
        "1e-20",
        "2/3",
        "1/7",
        "10/3",
        "0,1 + 0,2",
    ]
    .map(num);
    s.check(
        "numbers",
        &nums.each_ref().map(String::as_str),
        " ",
        "[100000000000000] [1000000000000000] [10000000000000000] [100000000000000000] \
         [123456789012345] [123456789012345678] [1e+18] [1e+19] [1.5e+20] \
         [1.23456789012346e+19] [0.0001] [0.00001] [0.0000001] [1e-20] \
         [0.666666666666667] [0.142857142857143] [3.33333333333333] [0.3]",
    );
    let boolean = |v: &str| format!(r#"JSONSetElement ( "[]" ; "[0]" ; {v} ; JSONBoolean )"#);
    let bools = [
        r#""TRUE""#,
        r#""True""#,
        r#""true""#,
        "2",
        "-1",
        r#""1""#,
        r#""""#,
        r#""false""#,
    ]
    .map(boolean);
    s.check(
        "J22",
        &bools.each_ref().map(String::as_str),
        " ",
        "[false] [false] [true] [true] [true] [true] [false] [false]",
    );
    let keys = ["a", "B", "é", "Z", "_", "1", "aa", "e", "f", "10", "2"]
        .map(|k| format!(r#"[ "{k}" ; 0 ; JSONNumber ]"#))
        .join(" ; ");
    s.check(
        "J23",
        &[
            &format!(r#"JSONSetElement ( "{{}}" ; {keys} )"#),
            &format!(r#"JSONListKeys ( JSONSetElement ( "{{}}" ; {keys} ) ; "" )"#),
        ],
        " | ",
        r#"{"1":0,"10":0,"2":0,"B":0,"Z":0,"_":0,"a":0,"aa":0,"e":0,"f":0,"é":0} | 1¶10¶2¶B¶Z¶_¶a¶aa¶e¶f¶é"#,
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

/// v1.2 §3.2 (J31–J48).
#[test]
fn v1_2() {
    let mut s = Tally::new("§3.2 v1.2 (J31–J48)");
    let get = |doc: &str| format!(r#"JSONGetElement ( "{{\"a\":{doc}}}" ; "a" )"#);
    for (id, doc, want) in [
        ("J31", "1e3", "1000,0"),
        ("J32", "1.0", "1,0"),
        ("J33", "1E-2", "0,01"),
        ("J34", "0.1234567890123456789", "0,123456789012346"),
        ("J35", "100000000000000000000", "1e+20"),
        ("J36", "12345678901234567890123", "1,23456789012346e+22"),
        ("J37", r#"\"x\ny\""#, "x¶y"),
    ] {
        s.check(id, &[&get(doc)], "", want);
    }
    s.check("J38", &[r#"JSONGetElement ( "[1,2,3]" ; 1 )"#], "", "2");
    let path_err = r#"? * Offset 1 in "[-1]"¶  JSON path syntax error."#;
    s.check(
        "J39",
        &[
            r#"JSONGetElement ( "[-1]" ; "[-1]" )"#,
            r#"JSONGetElement ( "[1]" ; "[-1]" )"#,
        ],
        " | ",
        &format!("{path_err} | {path_err}"),
    );
    let dup = "? * Line 1, Column 8¶  Duplicate key: 'a'";
    s.check(
        "J40",
        &[r#"JSONGetElement ( "{\"a\":1,\"a\":2}" ; "a" )"#],
        "",
        dup,
    );
    let set = |v: &str, t: &str| format!(r#"JSONSetElement ( "{{}}" ; "a" ; {v} ; {t} )"#);
    s.check(
        "J41",
        &[&set(r#""bad[""#, "JSONRaw")],
        "",
        r#"{"a":"bad["}"#,
    );
    s.check("J42", &[&set(r#""[1,""#, "JSONArray")], "", r#"{"a":[]}"#);
    s.check(
        "J43",
        &[&set(r#""""#, "JSONArray"), &set(r#""""#, "JSONObject")],
        ", ",
        r#"{"a":[]}, {"a":{}}"#,
    );
    s.check(
        "J44",
        &[&set(r#""{}""#, "JSONArray"), &set(r#""[]""#, "JSONObject")],
        ", ",
        r#"{"a":[]}, {"a":{}}"#,
    );
    s.check(
        "J45",
        &[r#"JSONSetElement ( "{\"a\":1,\"a\":2}" ; "c" ; 1 ; JSONNumber )"#],
        "",
        dup,
    );
    s.check(
        "J46",
        &[
            r#"JSONFormatElements ( "[1]" )"#,
            r#"JSONFormatElements ( "[{},[],1]" )"#,
            r#"JSONFormatElements ( "[1e2]" )"#,
        ],
        "; ",
        "[ 1 ]; [ {}, [], 1 ]; [ 100.0 ]",
    );
    s.check(
        "J47",
        &[r#"JSONFormatElements ( "[[1,2],[3]]" )"#],
        "",
        "[¶⇥[ 1, 2 ],¶⇥[ 3 ]¶]",
    );
    let list = r#"JSONListValues ( "[1,\"two\",{\"x\":1},null,true]" ; "" )"#;
    s.check(
        "J48",
        &[list, &format!("ValueCount ( {list} )")],
        "; ",
        r#"1¶two¶{"x":1}¶1; 4"#,
    );
    s.finish();
}

/// `JSONFormatElements ( "<json>" )` with the quotes escaped.
fn fmt(json: &str) -> String {
    format!("JSONFormatElements ( \"{}\" )", json.replace('"', "\\\""))
}

fn arr(items: &[String]) -> String {
    format!("[{}]", items.join(","))
}

/// The one-line form `[ a, b ]`.
fn line(items: &[String]) -> String {
    format!("[ {} ]", items.join(", "))
}

/// The broken form, one element per line, the brackets at `tabs` tabs.
fn broken(items: &[String], tabs: usize) -> String {
    let t = "⇥".repeat(tabs);
    let rows: Vec<String> = items.iter().map(|i| format!("¶{t}⇥{i}")).collect();
    format!("[{}¶{t}]", rows.join(","))
}

fn ints(n: usize) -> Vec<String> {
    (1..=n).map(|i| i.to_string()).collect()
}

fn zeros(n: usize) -> Vec<String> {
    vec!["0".to_string(); n]
}

/// `{"a":"x","b":{"c":<items>}}` and its expected form around `c`.
fn deep(items: &[String]) -> String {
    fmt(&format!(r#"{{"a":"x","b":{{"c":{}}}}}"#, arr(items)))
}
fn deep_want(c: &str) -> String {
    format!("{{¶⇥\"a\" : \"x\",¶⇥\"b\" : ¶⇥{{¶⇥⇥\"c\" : {c}¶⇥}}¶}}")
}

#[test]
fn one_line_rule() {
    let mut s = Tally::new("§3.3 v1.3 one-line arrays (J50–J56)");
    let a36 = format!("\"{}\"", "a".repeat(36));
    let b27 = format!("\"{}\"", "b".repeat(27));
    let b28 = format!("\"{}\"", "b".repeat(28));
    let s27 = vec![a36.clone(), b27.clone()];
    let s28 = vec![a36.clone(), b28.clone()];

    s.check("J50", &[&fmt(&arr(&ints(20)))], "", &line(&ints(20)));
    for n in 21..=26 {
        let id = format!("J51 n={n}");
        s.check(&id, &[&fmt(&arr(&ints(n)))], "", &broken(&ints(n), 0));
    }
    s.check("J52 23", &[&fmt(&arr(&zeros(23)))], "", &line(&zeros(23)));
    s.check(
        "J52 24",
        &[&fmt(&arr(&zeros(24)))],
        "",
        &broken(&zeros(24), 0),
    );
    // Strings, at the top level (§2.5) and under a key (J53).
    s.check("§2.5 36+27", &[&fmt(&arr(&s27))], "", &line(&s27));
    s.check("§2.5 36+28", &[&fmt(&arr(&s28))], "", &broken(&s28, 0));
    s.check(
        "J53 27",
        &[&fmt(&format!(r#"{{"l":{}}}"#, arr(&s27)))],
        "",
        &format!("{{¶⇥\"l\" : [ {a36}, {b27} ]¶}}"),
    );
    s.check(
        "J53 28",
        &[&fmt(&format!(r#"{{"l":{}}}"#, arr(&s28)))],
        "",
        &format!("{{¶⇥\"l\" : ¶⇥[¶⇥⇥{a36},¶⇥⇥{b28}¶⇥]¶}}"),
    );
    // Depth 2: the same thresholds.
    s.check("J54", &[&deep(&ints(20))], "", &deep_want(&line(&ints(20))));
    for n in 21..=26 {
        let id = format!("J55 n={n}");
        let want = deep_want(&format!("¶⇥⇥{}", broken(&ints(n), 2)));
        s.check(&id, &[&deep(&ints(n))], "", &want);
    }
    let want = deep_want(&line(&zeros(23)));
    s.check("depth 2, 23 zeros", &[&deep(&zeros(23))], "", &want);
    let want = deep_want(&format!("¶⇥⇥{}", broken(&zeros(24), 2)));
    s.check("depth 2, 24 zeros", &[&deep(&zeros(24))], "", &want);
    let want = deep_want(&line(&s27));
    s.check("depth 2, 36+27", &[&deep(&s27)], "", &want);
    let want = deep_want(&format!("¶⇥⇥[¶⇥⇥⇥{a36},¶⇥⇥⇥{b28}¶⇥⇥]"));
    s.check("depth 2, 36+28", &[&deep(&s28)], "", &want);
    let empties = vec!["{}".to_string(); 24];
    s.check("J56", &[&fmt(&arr(&empties))], "", &broken(&empties, 0));
    s.finish();
}
