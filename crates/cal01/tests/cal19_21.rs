//! CAL-19 v1.0 §3 (K01–K11) and CAL-21 v1.0 §3 (M01–M09), with the
//! examples of both §2. Results are read as the spec's Data Viewer shows
//! them: CR as `|`, LF as `/LF/`, then `#` and the error. CAL-21 runs on a
//! fixture of the file `des` (CAL-20): layout `P` current, fields `fnd::n`
//! empty and `C::t` = `123abc`, 50 records (IDs 1–33, 52–68) found.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

use cal01::design::{BaseTable, Field, Layout, LayoutObject, Occurrence, Relationship};
use cal01::{Context, Design, MemoryContext, Value, evaluate};

const FND: u32 = 1_065_089;
const C: u32 = 1_065_090;

/// The analyst's 1 × 1 PNG (70 bytes, MD5 2CD8BDE4…).
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

struct Des;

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
        [(FND, "fnd"), (C, "C")]
            .map(|(id, n)| Occurrence {
                id,
                name: n.into(),
                table: 129,
                file: String::new(),
            })
            .to_vec()
    }
    fn fields(&self, _table: u32) -> Vec<Field> {
        [(6, "t", "Text"), (7, "n", "Number")]
            .map(|(id, n, ty)| Field {
                id,
                name: n.into(),
                kind: "Standard".into(),
                data_type: ty.into(),
                indexed: true,
                repetitions: 1,
                comment: String::new(),
            })
            .to_vec()
    }
    fn layouts(&self) -> Vec<Layout> {
        vec![Layout {
            id: 2,
            name: "P".into(),
            occurrence: FND,
        }]
    }
    fn layout_objects(&self, _layout: u32) -> Vec<LayoutObject> {
        vec![
            LayoutObject {
                name: "po".into(),
                container: true,
                children: vec![fo(C, 6, "", [65, 623, 265, 645])],
                ..LayoutObject::default()
            },
            fo(FND, 7, "fn", [400, 300, 600, 322]),
            fo(C, 6, "pt", [65, 623, 265, 645]),
        ]
    }
    fn scripts(&self) -> Vec<(u32, String)> {
        vec![]
    }
    fn value_lists(&self) -> Vec<(u32, String)> {
        vec![]
    }
    fn value_list_items(&self, _id: u32) -> Vec<String> {
        vec![]
    }
    fn relationships(&self) -> Vec<Relationship> {
        vec![]
    }
    fn current_layout(&self) -> Option<u32> {
        Some(2)
    }
}

struct Ctx {
    mem: MemoryContext,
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
        Some(&Des)
    }
    fn found_ids(&self) -> Vec<u64> {
        (1..=33).chain(52..=68).collect()
    }
}

fn ctx() -> Ctx {
    let t = |s: &str| Value::Text(s.into());
    Ctx {
        mem: MemoryContext {
            table: "fnd".into(),
            fields: vec![
                ("fnd".into(), "t".into(), t("")),
                ("fnd".into(), "n".into(), t("")),
                ("C".into(), "t".into(), t("123abc")),
            ],
            current_year: 2026,
            ..MemoryContext::default()
        },
    }
}

/// `result#error` as the Data Viewer reads it; `refused` when the formula
/// does not parse.
fn run(src: &str) -> String {
    let loc = fmlocale::fr_fr();
    let mut c = ctx();
    if cal01::parse(src, loc, &c).is_err() {
        return "refused".into();
    }
    let out = evaluate(src, loc, &mut c);
    format!(
        "{}#{}",
        out.text(loc).replace('\r', "|").replace('\n', "/LF/"),
        out.error
    )
}

fn png(rest: &str) -> String {
    format!("Let ( png = Base64Decode ( \"{PNG}\" ; \"p.png\" ) ; {rest} )")
}

fn vectors() -> Vec<(&'static str, String, String)> {
    let s = String::from;
    let ids = || (1..=33).chain(52..=68).map(|i| i.to_string());
    let md5_png = "2CD8BDE463F5D82AAE0F0CEC061D6B8F";
    let all = format!(
        "[General]|Filename: p.png|Storage Type: Embedded|MD5: {md5_png}|File Size: 70|\
         Internal Size: 115|External Size: 0|External Files: 0||[Image]|Width: 1|Height: 1|\
         DPI Width: 72|DPI Height: 72|Transparency: 1 (True)#0"
    );
    let owner = "{|\t\"APIVers\" : 1,|\t\"Object\" : |\t{|\t\t\"Index\" : 4294967295,|\t\t\"Name\" : \"\",|\t\t\"Owners\" : |\t\t{|\t\t\t\"Layout\" : |\t\t\t{|\t\t\t\t\"Name\" : \"\",|\t\t\t\t\"UUID\" : \"\"|\t\t\t}|\t\t}|\t}|}#0";
    let hex = |alg: &str| format!("HexEncode ( CryptDigest ( \"abc\" ; \"{alg}\" ) )");
    vec![
        // ---------------------------------------------------- CAL-19 §3
        ("K01", s("Base64Encode ( \"Hello\" )"), s("SGVsbG8=|/LF/#0")),
        (
            "K02",
            s("Base64EncodeRFC ( 4648 ; \"???>\" )"),
            s("Pz8/Pg==#0"),
        ),
        (
            "K03",
            s(
                "Base64EncodeRFC ( 1421 ; \"abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij\" )",
            ),
            s(
                "YWJjZGVmZ2hpamFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpamFiY2RlZmdo|/LF/aWphYmNkZWZnaGlqYWJjZGVmZ2hpag==|/LF/#0",
            ),
        ),
        ("K04", s("Base64Decode ( \"SGVsbG8\" )"), s("?#0")),
        ("K05", s("HexEncode ( \"é€\" )"), s("C3A9E282AC#0")),
        ("K06", s("HexDecode ( \"486\" )"), s("?#0")),
        (
            "K07",
            s("HexEncode ( TextEncode ( \"aé¶b\" ; \"utf-8\" ; 4 ) )"),
            s("61C3A90D0A62#0"),
        ),
        ("K08", hex("md5"), s("900150983CD24FB0D6963F7D28E17F72#0")),
        (
            "K09",
            s("GetAsText ( CryptDigest ( \"abc\" ; \"MD5\" ) )"),
            s("digest.data#0"),
        ),
        ("K10", png("GetContainerAttribute ( png ; \"all\" )"), all),
        ("K11", s("GetWidth ( \"abc\" )"), s("0#0")),
        // ---------------------------------------------------- CAL-19 §2
        ("S01", s("Base64Decode ( \"w6k=\" )"), s("é#0")),
        (
            "S02",
            s("GetAsText ( Base64Decode ( \"w6k=\" ; \"a.txt\" ) )"),
            s("a.txt#0"),
        ),
        (
            "S03",
            s("GetAsText ( HexDecode ( \"48\" ; \"h.bin\" ) )"),
            s("h.bin#0"),
        ),
        (
            "S04",
            s("GetAsText ( TextEncode ( \"a\" ; \"utf-8\" ; 1 ) )"),
            s("utf-8.txt#0"),
        ),
        (
            "S05",
            png("HexEncode ( png )"),
            s(
                "89504E470D0A1A0A0000000D49484452000000010000000108060000001F15C4890000000D4944415478DA63FCCFC0500F000485018084A98C210000000049454E44AE426082#0",
            ),
        ),
        (
            "S06",
            s("Base64EncodeRFC ( 2045 ; \"Hello\" )"),
            s("SGVsbG8=|/LF/#0"),
        ),
        (
            "S07",
            s("Base64EncodeRFC ( 3501 ; \"???>\" )"),
            s("Pz8/Pg==#0"),
        ),
        ("S08", s("Base64EncodeRFC ( 9999 ; \"a\" )"), s("YQ==#0")),
        ("S09", s("Base64Decode ( \"SGVsbG8=\" )"), s("Hello#0")),
        ("S10", s("Base64Decode ( \"Pz8_\" )"), s("?#0")),
        ("S11", s("Base64Decode ( \"@@@\" )"), s("#0")),
        (
            "S12",
            s("Base64Decode ( \"SGVs\" & Char ( 13 ) & Char ( 10 ) & \"bG8=\" )"),
            s("Hello#0"),
        ),
        ("S13", s("HexEncode ( \"Hello\" )"), s("48656C6C6F#0")),
        ("S14", s("HexDecode ( \"48656c6c6f\" )"), s("Hello#0")),
        ("S15", s("HexDecode ( \"zz\" )"), s("?#0")),
        (
            "S16",
            s("HexEncode ( TextEncode ( \"aé¶b\" ; \"utf-8\" ; 1 ) )"),
            s("61C3A90D62#0"),
        ),
        (
            "S17",
            s("HexEncode ( TextEncode ( \"aé¶b\" ; \"utf-8\" ; 2 ) )"),
            s("61C3A90D62#0"),
        ),
        (
            "S18",
            s("HexEncode ( TextEncode ( \"aé¶b\" ; \"utf-8\" ; 3 ) )"),
            s("61C3A90A62#0"),
        ),
        (
            "S19",
            s("HexEncode ( TextEncode ( \"aé\" ; \"windows-1252\" ; 1 ) )"),
            s("61E9#0"),
        ),
        ("S20", s("TextEncode ( \"a\" ; \"utf-16\" ; 1 )"), s("?#0")),
        ("S21", s("TextEncode ( \"a\" ; \"zzz\" ; 1 )"), s("?#0")),
        (
            "S22",
            s("TextDecode ( TextEncode ( \"aé€\" ; \"utf-8\" ; 1 ) ; \"utf-8\" )"),
            s("aé€#0"),
        ),
        (
            "S23",
            s("TextDecode ( HexDecode ( \"61E9\" ; \"x\" ) ; \"windows-1252\" )"),
            s("aé#0"),
        ),
        ("S24", hex("MD5"), s("900150983CD24FB0D6963F7D28E17F72#0")),
        (
            "S25",
            hex("SHA1"),
            s("A9993E364706816ABA3E25717850C26C9CD0D89D#0"),
        ),
        (
            "S26",
            hex("SHA224"),
            s("23097D223405D8228642A477BDA255B32AADBCE4BDA0B3F7E36C9DA7#0"),
        ),
        (
            "S27",
            hex("SHA256"),
            s("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD#0"),
        ),
        (
            "S28",
            hex("SHA384"),
            s(
                "CB00753F45A35E8BB5A03D699AC65007272C32AB0EDED1631A8B605A43FF5BED8086072BA1E7CC2358BAECA134C825A7#0",
            ),
        ),
        (
            "S29",
            hex("SHA512"),
            s(
                "DDAF35A193617ABACC417349AE20413112E6FA4E89A97EA20A9EEEE64B55D39A2192992A274FC1A836BA3C23A3FEEBBD454D4423643CE80E2A9AC94FA54CA49F#0",
            ),
        ),
        ("S30", s("CryptDigest ( \"abc\" ; \"zz\" )"), s("?#0")),
        ("S31", s("CryptDigest ( \"abc\" ; \"SHA3-256\" )"), s("?#0")),
        (
            "S32",
            s("HexEncode ( CryptDigest ( \"é\" ; \"MD5\" ) )"),
            s("66DDCD97CFDEABB2F6FB8A999B4BC76F#0"),
        ),
        (
            "S33",
            s("Base64Encode ( CryptDigest ( \"abc\" ; \"SHA256\" ) )"),
            s("ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=|/LF/#0"),
        ),
        (
            "S34",
            s("GetContainerAttribute ( HexDecode ( \"4869\" ; \"t.txt\" ) ; \"all\" )"),
            s(
                "[General]|Filename: t.txt|Storage Type: Embedded|MD5: C1A5298F939E87E8F962A5EDFC206918|File Size: 2|Internal Size: 34|External Size: 0|External Files: 0#0",
            ),
        ),
        (
            "S35",
            s("GetContainerAttribute ( \"abc\" ; \"all\" )"),
            s(
                "[General]|Filename:|Storage Type: Text|MD5: 900150983CD24FB0D6963F7D28E17F72|File Size: ?|Internal Size: 3|External Size: 0|External Files: 0#0",
            ),
        ),
        (
            "S36",
            png(
                "GetContainerAttribute ( png ; \"width\" ) & \"/\" & GetContainerAttribute ( png ; \"height\" ) & \"/\" & GetContainerAttribute ( png ; \"fileSize\" ) & \"/\" & GetContainerAttribute ( png ; \"MD5\" )",
            ),
            format!("1/1/70/{md5_png}#0"),
        ),
        (
            "S37",
            png("GetContainerAttribute ( png ; \"zz\" )"),
            s("?#0"),
        ),
        (
            "S38",
            png("GetWidth ( png ) & \"/\" & GetHeight ( png )"),
            s("1/1#0"),
        ),
        (
            "S39",
            s("GetHeight ( HexDecode ( \"4869\" ; \"t.txt\" ) )"),
            s("0#0"),
        ),
        (
            "S40",
            png(
                "GetAsText ( GetThumbnail ( png ; 10 ; 10 ) ) & \"/\" & GetWidth ( GetThumbnail ( png ; 10 ; 10 ) )",
            ),
            s("p.png/1#0"),
        ),
        ("S41", png("VerifyContainer ( png )"), s("?#0")),
        ("S42", png("GetLiveText ( png )"), s("?#3")),
        ("S43", png("ReadQRCode ( png )"), s("?#3")),
        ("S44", s("CryptEncrypt ( \"a\" ; \"k\" )"), s("refused")),
        // ---------------------------------------------------- CAL-21 §3
        (
            "M01",
            s("ConvertToFileMakerPath ( \"C:\\Dir\\a b.txt\" ; WinPath )"),
            s("file:/C:/Dir/a b.txt#0"),
        ),
        (
            "M02",
            s("ConvertFromFileMakerPath ( \"filewin:/C:/Dir/a b.txt\" ; URLPath )"),
            s("file:///C:/Dir/a%20b.txt#0"),
        ),
        (
            "M03",
            s("WinPath & \"/\" & PosixPath & \"/\" & URLPath"),
            s("2/1/3#0"),
        ),
        ("M04", s("GetBaseTableName ( C::t )"), s("fnd#0")),
        (
            "M05",
            s("GetRecordIDsFromFoundSet ( 3 )"),
            s("1-33|52-68#0"),
        ),
        (
            "M06",
            s("GetRecordIDsFromFoundSet ( 2 )"),
            format!("[{}]#0", ids().collect::<Vec<_>>().join(",")),
        ),
        (
            "M07",
            s("GetLayoutObjectAttribute ( \"fn\" ; \"bounds\" )"),
            s("408 435 608 457 0#0"),
        ),
        (
            "M08",
            s("GetLayoutObjectAttribute ( \"fn\" ; \"zz\" )"),
            s("#0"),
        ),
        ("M09", s("GetLayoutObjectOwnerInfo ( \"po\" )"), s(owner)),
        // ---------------------------------------------------- CAL-21 §2
        (
            "T01",
            s("ConvertToFileMakerPath ( \"/Users/x/a b.txt\" ; PosixPath )"),
            s("file:/C:/Users/x/a b.txt#0"),
        ),
        (
            "T02",
            s("ConvertToFileMakerPath ( \"file:///C:/Dir/a%20b.txt\" ; URLPath )"),
            s("file:/C:/Dir/a b.txt#0"),
        ),
        (
            "T03",
            s("ConvertToFileMakerPath ( \"a b.txt\" ; WinPath )"),
            s("file:a b.txt#0"),
        ),
        // `\\` is one backslash in a literal: the value is `\\srv\sh\a.txt`.
        (
            "T04",
            s(r#"ConvertToFileMakerPath ( "\\\\srv\sh\a.txt" ; WinPath )"#),
            s("file:/srv/sh/a.txt#0"),
        ),
        ("T05", s("ConvertToFileMakerPath ( \"x\" ; 99 )"), s("?#0")),
        (
            "T06",
            s("ConvertFromFileMakerPath ( \"filewin:/C:/Dir/a b.txt\" ; WinPath )"),
            s("C:\\Dir\\a b.txt#0"),
        ),
        (
            "T07",
            s("ConvertFromFileMakerPath ( \"filewin:/C:/Dir/a b.txt\" ; PosixPath )"),
            s("?#0"),
        ),
        (
            "T08",
            s("ConvertFromFileMakerPath ( \"file:a b.txt\" ; WinPath )"),
            s("a b.txt#0"),
        ),
        (
            "T09",
            s("ConvertFromFileMakerPath ( \"filemac:/Vol/d/a.txt\" ; WinPath )"),
            s("?#0"),
        ),
        (
            "T10",
            s("ConvertFromFileMakerPath ( \"zz\" ; WinPath )"),
            s("zz#0"),
        ),
        ("T11", s("GetFieldName ( fnd::t )"), s("fnd::t#0")),
        ("T12", s("GetFieldName ( C::t )"), s("C::t#0")),
        ("T13", s("GetFieldName ( \"fnd::t\" )"), s("refused")),
        ("T14", s("GetFieldName ( $x )"), s("refused")),
        (
            "T15",
            s("GetFieldName ( Evaluate ( \"fnd::t\" ) )"),
            s("fnd::t#0"),
        ),
        (
            "T16",
            s("GetRecordIDsFromFoundSet ( 0 )"),
            format!("{}#0", ids().collect::<Vec<_>>().join("|")),
        ),
        (
            "T17",
            s("GetRecordIDsFromFoundSet ( 1 )"),
            format!(
                "[{}]#0",
                ids()
                    .map(|i| format!("\"{i}\""))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        ),
        (
            "T18",
            s("GetRecordIDsFromFoundSet ( 4 )"),
            s("[\"1-33\",\"52-68\"]#0"),
        ),
        ("T19", s("GetRecordIDsFromFoundSet ( 5 )"), s("?#0")),
        ("T20", s("GetRecordIDsFromFoundSet ( 9 )"), s("?#0")),
        (
            "T21",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"objectType\" ) & \"/\" & GetLayoutObjectAttribute ( \"po\" ; \"objectType\" )",
            ),
            s("field/portal#0"),
        ),
        (
            "T22",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"source\" ) & \"/\" & GetLayoutObjectAttribute ( \"pt\" ; \"source\" )",
            ),
            s("fnd::n/C::t#0"),
        ),
        (
            "T23",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"content\" ) & \"/\" & GetLayoutObjectAttribute ( \"pt\" ; \"content\" )",
            ),
            s("/123abc#0"),
        ),
        (
            "T24",
            s(
                "List ( GetLayoutObjectAttribute ( \"fn\" ; \"left\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"top\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"width\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"height\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"rotation\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"startPoint\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"endPoint\" ) )",
            ),
            s("408|435|200|22|0|408 435|608 457#0"),
        ),
        (
            "T25",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"isFrontTabPanel\" ) & GetLayoutObjectAttribute ( \"fn\" ; \"isActive\" ) & GetLayoutObjectAttribute ( \"fn\" ; \"isObjectHidden\" )",
            ),
            s("000#0"),
        ),
        (
            "T26",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"enclosingObject\" ) & GetLayoutObjectAttribute ( \"pt\" ; \"enclosingObject\" ) & GetLayoutObjectAttribute ( \"fn\" ; \"containedObjects\" ) & GetLayoutObjectAttribute ( \"po\" ; \"containedObjects\" ) & GetLayoutObjectAttribute ( \"fn\" ; \"name\" )",
            ),
            s("#0"),
        ),
        (
            "T27",
            s("GetLayoutObjectAttribute ( \"zz\" ; \"bounds\" )"),
            s("#0"),
        ),
        (
            "T28",
            s("GetLayoutObjectAttribute ( \"fn\" ; \"bounds\" ; 1 ; 1 )"),
            s("408 435 608 457 0#0"),
        ),
        ("T29", s("LayoutObjectUUID"), s("?#0")),
        (
            "T30",
            s("GetLayoutObjectOwnerInfo ( Get ( UUID ) )"),
            s(owner),
        ),
        (
            "T31",
            s("GetAddonInfo ( \"zz\" )"),
            s("{|\t\"APIVers\" : 2|}#0"),
        ),
        ("T32", s("GetAddonInfo ( \"\" )"), s("?#0")),
        ("T33", s("ListPersistentDataIDs ( \"zz\" )"), s("#0")),
        ("T34", s("GetPersistentData ( \"zz\" ; \"\" )"), s("?#0")),
    ]
}

#[test]
fn cal19_21() {
    let (mut pass, mut fail) = (0, vec![]);
    let all = vectors();
    for (id, src, want) in &all {
        let got = run(src);
        if got == *want {
            pass += 1;
        } else {
            fail.push(format!("{id}: {src}\n  got  {got:?}\n  want {want:?}"));
        }
    }
    println!("CAL-19/21: {pass}/{} vectors pass", all.len());
    for f in &fail {
        println!("{f}");
    }
    assert!(fail.is_empty());
}
