//! CAL-20 v1.0 §3 (G01–G10) and the §2.2 table, on a [`Design`] fixture
//! of the test file `des`: table `fnd` (129) with occurrences `fnd`, `C`,
//! `D`; layouts `fnd`, `P`, `LC`; 8 scripts; 15 value lists. Results are
//! read with returns shown as `|` and the error after `#`, as the spec's
//! `Substitute ( expression ; ¶ ; "|" ) & "#" & Get ( LastError )`.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

use cal01::design::{BaseTable, Field, Layout, LayoutObject, Occurrence, Relationship};
use cal01::{Context, Design, MemoryContext, Value, evaluate};

const FND: u32 = 1_065_089;
const C: u32 = 1_065_090;
const D: u32 = 1_065_091;

struct Des;

fn field(id: u32, name: &str, kind: &str, ty: &str, indexed: bool) -> Field {
    Field {
        id,
        name: name.into(),
        kind: kind.into(),
        data_type: ty.into(),
        indexed,
        repetitions: 1,
        comment: String::new(),
    }
}

fn fo(occ: u32, f: u32, name: &str, bounds: [i64; 4]) -> LayoutObject {
    LayoutObject {
        name: name.into(),
        field: Some((occ, f)),
        bounds,
        repetitions: 1,
        vertical: true,
        style: "Standard".into(),
        ..LayoutObject::default()
    }
}

impl Design for Des {
    fn file_name(&self) -> String {
        "des".into()
    }
    fn database_names(&self) -> Vec<String> {
        vec!["des".into()]
    }
    fn window_names(&self) -> Vec<String> {
        vec!["des".into()]
    }
    fn context_occurrence(&self) -> Option<u32> {
        Some(FND)
    }
    fn tables(&self) -> Vec<BaseTable> {
        vec![BaseTable {
            id: 129,
            name: "fnd".into(),
            comment: String::new(),
        }]
    }
    fn occurrences(&self) -> Vec<Occurrence> {
        [(FND, "fnd"), (C, "C"), (D, "D")]
            .map(|(id, n)| Occurrence {
                id,
                name: n.into(),
                table: 129,
                file: String::new(),
            })
            .to_vec()
    }
    fn fields(&self, table: u32) -> Vec<Field> {
        if table != 129 {
            return vec![];
        }
        vec![
            field(6, "t", "Standard", "Text", true),
            field(7, "n", "Standard", "Number", true),
            field(8, "d", "Standard", "Date", true),
            field(10, "ts", "Standard", "Timestamp", true),
            field(11, "id", "StoredCalc", "Number", true),
            field(12, "tU", "Standard", "Text", true),
            field(13, "u", "Standard", "Text", true),
            field(14, "un", "Standard", "Text", true),
            field(15, "uR", "Standard", "Text", true),
            field(16, "uS", "Standard", "Text", true),
            field(17, "g", "Standard", "Number", true),
            field(18, "Horodatage de création", "Standard", "Timestamp", false),
        ]
    }
    fn layouts(&self) -> Vec<Layout> {
        [(1, "fnd", FND), (2, "P", FND), (3, "LC", C)]
            .map(|(id, n, o)| Layout {
                id,
                name: n.into(),
                occurrence: o,
            })
            .to_vec()
    }
    fn layout_objects(&self, layout: u32) -> Vec<LayoutObject> {
        let z = [0; 4];
        match layout {
            1 => [
                (FND, 6),
                (FND, 7),
                (FND, 8),
                (C, 7),
                (FND, 10),
                (FND, 11),
                (FND, 12),
                (D, 7),
                (C, 6),
                (FND, 13),
                (FND, 14),
                (FND, 15),
                (FND, 16),
            ]
            .iter()
            .map(|&(o, f)| fo(o, f, "", z))
            .collect(),
            2 => {
                let mut v: Vec<LayoutObject> = (0..8).map(|_| fo(FND, 6, "", z)).collect();
                v.push(LayoutObject {
                    name: "po".into(),
                    container: true,
                    children: vec![fo(C, 6, "", [65, 623, 265, 645])],
                    ..LayoutObject::default()
                });
                v.push(fo(FND, 7, "fn", [400, 300, 600, 322]));
                v.push(fo(C, 6, "pt", [65, 623, 265, 645]));
                v
            }
            _ => vec![LayoutObject {
                name: String::new(),
                ..LayoutObject::default()
            }],
        }
    }
    fn scripts(&self) -> Vec<(u32, String)> {
        ["S1", "N0", "N1", "P1", "P2", "E1", "E2", "G1"]
            .iter()
            .enumerate()
            .map(|(i, n)| (i as u32 + 1, n.to_string()))
            .collect()
    }
    fn value_lists(&self) -> Vec<(u32, String)> {
        // Hook order is not id order: the functions sort.
        let mut v: Vec<(u32, String)> = (3..=12)
            .chain([14, 15])
            .map(|i| (i, format!("v{i}")))
            .collect();
        v.push((16, "e2".into()));
        v.push((2, "c1".into()));
        v.push((1, "f1".into()));
        v
    }
    fn value_list_items(&self, id: u32) -> Vec<String> {
        match id {
            2 => ["b", "a", "-", "Élan", "b", "10"]
                .map(String::from)
                .to_vec(),
            1 => [" espaces ", "@b", "@home", "#1", "x?y"]
                .map(String::from)
                .to_vec(),
            _ => vec![],
        }
    }
    fn relationships(&self) -> Vec<Relationship> {
        [C, D]
            .map(|o| Relationship {
                left: FND,
                right: o,
                predicates: vec![(11, "=".into(), 17)],
            })
            .to_vec()
    }
}

struct Ctx {
    mem: MemoryContext,
    des: Des,
}

impl Context for Ctx {
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        self.mem.field(table, name)
    }
    fn variable(&self, name: &str, rep: i64) -> Value {
        self.mem.variable(name, rep)
    }
    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.mem.set_variable(name, rep, value);
    }
    fn current_year(&self) -> i32 {
        2026
    }
    fn design(&self) -> Option<&dyn Design> {
        Some(&self.des)
    }
}

/// `result#error`, returns as `|`.
fn run(src: &str) -> String {
    let mut ctx = Ctx {
        mem: MemoryContext::default(),
        des: Des,
    };
    let out = evaluate(src, fmlocale::fr_fr(), &mut ctx);
    format!(
        "{}#{}",
        out.text(fmlocale::fr_fr()).replace('\r', "|"),
        out.error
    )
}

const VECTORS: &[(&str, &str, &str)] = &[
    ("G01", r#"TableNames ( "" )"#, "C|D|fnd#0"),
    ("G02", r#"TableIDs ( "" )"#, "1065090|1065091|1065089#0"),
    (
        "G03",
        r#"FieldNames ( "" ; "P" )"#,
        "t|t|t|t|t|t|t|t|C::t|n|C::t#0",
    ),
    (
        "G04",
        r#"FieldType ( "" ; "fnd::id" )"#,
        "StoredCalc Number Indexed 1#0",
    ),
    (
        "G05",
        r#"FieldBounds ( "" ; "P" ; "fnd::n" )"#,
        "400 300 600 322 0#0",
    ),
    ("G06", r#"LayoutObjectNames ( "" ; "P" )"#, "po|<|>|fn|pt#0"),
    (
        "G07",
        r#"RelationInfo ( "" ; "C" )"#,
        "Source:des|Table:fnd|Options:|fnd::id = C::g#0",
    ),
    (
        "G08",
        r#"ValueListItems ( "" ; "c1" )"#,
        "b|a|-|Élan|b|10#0",
    ),
    ("G09 FieldNames", r#"FieldNames ( "" ; "zz" )"#, "#0"),
    ("G09 FieldType", r#"FieldType ( "" ; "fnd::zz" )"#, "#0"),
    ("G10", r#"BaseTableIDs ( "" )"#, "129#0"),
    // §2.2.
    ("BaseTableNames", r#"BaseTableNames ( "" )"#, "fnd#0"),
    (
        "BaseTableComment",
        r#"BaseTableComment ( "" ; "fnd" )"#,
        "#0",
    ),
    ("DatabaseNames", "DatabaseNames", "des#0"),
    (
        "FieldNames fnd",
        r#"FieldNames ( "" ; "fnd" )"#,
        "t|n|d|C::n|ts|id|tU|D::n|C::t|u|un|uR|uS#0",
    ),
    (
        "FieldIDs fnd",
        r#"FieldIDs ( "" ; "fnd" )"#,
        "6|7|8|1065090::7|10|11|12|1065091::7|1065090::6|13|14|15|16#0",
    ),
    ("FieldIDs LC", r#"FieldIDs ( "" ; "LC" )"#, "#0"),
    (
        "FieldType t",
        r#"FieldType ( "" ; "fnd::t" )"#,
        "Standard Text Indexed 1#0",
    ),
    (
        "FieldType d",
        r#"FieldType ( "" ; "fnd::d" )"#,
        "Standard Date Indexed 1#0",
    ),
    (
        "FieldType creation",
        r#"FieldType ( "" ; "fnd::Horodatage de création" )"#,
        "Standard Timestamp Unindexed 1#0",
    ),
    (
        "FieldType bare",
        r#"FieldType ( "" ; "t" )"#,
        "Standard Text Indexed 1#0",
    ),
    (
        "FieldRepetitions",
        r#"FieldRepetitions ( "" ; "P" ; "fnd::t" )"#,
        "1 vertical#0",
    ),
    (
        "FieldBounds portal",
        r#"FieldBounds ( "" ; "P" ; "C::t" )"#,
        "65 623 265 645 0#0",
    ),
    (
        "FieldStyle",
        r#"FieldStyle ( "" ; "P" ; "fnd::t" )"#,
        "Standard#0",
    ),
    ("FieldComment", r#"FieldComment ( "" ; "fnd::t" )"#, "#0"),
    (
        "FieldAnnotation",
        r#"FieldAnnotation ( "" ; "fnd::t" )"#,
        "#0",
    ),
    (
        "FieldDisplayNames",
        r#"FieldDisplayNames ( "" ; "fnd::t" )"#,
        "#0",
    ),
    (
        "GetNextSerialValue",
        r#"GetNextSerialValue ( "" ; "fnd::id" )"#,
        "#0",
    ),
    ("LayoutNames", r#"LayoutNames ( "" )"#, "fnd|P|LC#0"),
    ("LayoutIDs", r#"LayoutIDs ( "" )"#, "1|2|3#0"),
    (
        "RelationInfo fnd",
        r#"RelationInfo ( "" ; "fnd" )"#,
        "Source:des|Table:C|Options:|C::g = fnd::id||Source:des|Table:D|Options:|D::g = fnd::id#0",
    ),
    (
        "ScriptNames",
        r#"ScriptNames ( "" )"#,
        "S1|N0|N1|P1|P2|E1|E2|G1#0",
    ),
    ("ScriptIDs", r#"ScriptIDs ( "" )"#, "1|2|3|4|5|6|7|8#0"),
    (
        "ValueListNames",
        r#"ValueListNames ( "" )"#,
        "f1|c1|v3|v4|v5|v6|v7|v8|v9|v10|v11|v12|v14|v15|e2#0",
    ),
    (
        "ValueListIDs",
        r#"ValueListIDs ( "" )"#,
        "1|2|3|4|5|6|7|8|9|10|11|12|14|15|16#0",
    ),
    (
        "ValueListItems f1",
        r#"ValueListItems ( "" ; "f1" )"#,
        " espaces |@b|@home|#1|x?y#0",
    ),
    ("WindowNames file", r#"WindowNames ( "" )"#, "des#0"),
    ("WindowNames bare", "WindowNames", "des#0"),
    // §2.1.
    ("own name", r#"TableNames ( "des" )"#, "C|D|fnd#0"),
    ("other file", r#"TableNames ( "zz" )"#, "#0"),
    ("LayoutNames zz", r#"LayoutNames ( "zz" )"#, "#0"),
    ("ValueListItems zz", r#"ValueListItems ( "" ; "zz" )"#, "#0"),
    (
        "case",
        r#"FieldNames ( "" ; "FND" ) = FieldNames ( "" ; "fnd" )"#,
        "1#0",
    ),
    (
        "no final return",
        r#"Right ( LayoutNames ( "" ) ; 1 )"#,
        "C#0",
    ),
];

#[test]
fn cal20_design_functions() {
    let (mut pass, mut fail) = (0, vec![]);
    for (id, src, want) in VECTORS {
        let got = run(src);
        if got == *want {
            pass += 1;
        } else {
            fail.push(format!("{id}: {src} = {got:?}, want {want:?}"));
        }
    }
    // Without a design hook, every function is empty.
    let mut plain = MemoryContext::default();
    let out = evaluate(r#"TableNames ( "" )"#, fmlocale::fr_fr(), &mut plain);
    if out.text(fmlocale::fr_fr()).is_empty() && out.error == 0 {
        pass += 1;
    } else {
        fail.push("no hook".into());
    }
    println!(
        "CAL-20 vectors: {pass} passed, {} failed, 0 skipped",
        fail.len()
    );
    for f in &fail {
        println!("  FAILED: {f}");
    }
    assert!(fail.is_empty());
}
