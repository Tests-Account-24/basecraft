//! What a file's formats and a source's own bytes change in the texts
//! exported and imported (IO-02, IO-03, IO-06).

#![allow(clippy::unwrap_used)]

use fmlocale::DateOrder;
use fmstore::fields::DataType;
use fmstore::folderimport::{Cell, scan};
use fmstore::runtime::MemFs;
use fmstore::textio::{FolderOptions, XmlField, XmlMeta, XmlRow, write_dsoresult, write_xmlresult};
use fmstore::xlsx::{XCell, import_text, read_sheet, styles, zip};

const META: XmlMeta<'_> = XmlMeta {
    database: "x.fmp12",
    layout: "",
};

/// IO-03 §2.2: the date and time formats are the file's.
#[test]
fn xml_formats_are_the_files() {
    let mut fr = fmlocale::en_us().clone();
    fr.date_order = DateOrder::Dmy;
    fr.twelve_hour = false;
    let fr = write_xmlresult(&META, &fr, 0, &[], &[]);
    assert!(fr.contains("DATEFORMAT=\"D/m/yyyy\""), "{fr}");
    assert!(fr.contains("TIMEFORMAT=\"k:mm:ss \""), "{fr}");
    let us = write_xmlresult(&META, fmlocale::en_us(), 0, &[], &[]);
    assert!(us.contains("DATEFORMAT=\"M/d/yyyy\""), "{us}");
    assert!(us.contains("TIMEFORMAT=\"h:mm:ss a\""), "{us}");
}

/// IO-03 §2.3: an element per field, named as XML allows.
#[test]
fn dso_names_and_values() {
    let field = |name: &str| XmlField {
        name: name.into(),
        ty: DataType::Text,
        empty_ok: true,
        max_repeat: 1,
    };
    let row = XmlRow {
        id: 3,
        mod_id: 2,
        cols: vec![
            vec!["a & b".into()],
            vec!["x".into(), "y".into()],
            Vec::new(),
        ],
    };
    let fields = [field("Full Name"), field("Pets::Pet"), field("1st (old)")];
    let xml = write_dsoresult(&META, &fields, &[row]);
    let want = "<ROW MODID=\"2\" RECORDID=\"3\"><Full_Name>a &amp; b</Full_Name>\
                <Pets.Pet><DATA>x</DATA><DATA>y</DATA></Pets.Pet><_1st__old_></_1st__old_></ROW></FMPDSORESULT>";
    assert!(xml.ends_with(want), "{xml}");
    assert!(fmstore::xmlimport::parse(&xml).is_ok());
}

/// IO-02 §2.4: a date column's code follows the file's order.
#[test]
fn excel_dates_follow_the_files_order() {
    for (order, want) in [
        (DateOrder::Mdy, "mm/dd/yyyy hh:mm:ss"),
        (DateOrder::Dmy, "dd/mm/yyyy hh:mm:ss"),
        (DateOrder::Ymd, "yyyy/mm/dd hh:mm:ss"),
    ] {
        let s = styles(&[DataType::Timestamp], order);
        assert!(s.contains(&format!("formatCode=\"{want}\"")), "{s}");
    }
}

/// IO-02 §2.6: what is no day count is kept as written, not made a date.
#[test]
fn numbers_that_are_no_day() {
    let us = fmlocale::en_us();
    for v in ["NaN", "inf", "-inf", "1e300", "-999999999"] {
        for ty in [DataType::Date, DataType::Timestamp] {
            assert_eq!(import_text(&XCell::Num(v.into()), ty, us), v, "{ty:?}");
        }
    }
    for v in ["NaN", "inf"] {
        assert_eq!(import_text(&XCell::Num(v.into()), DataType::Time, us), v);
    }
    let day = import_text(&XCell::Num("43845".into()), DataType::Date, us);
    assert_eq!(day, "1/15/2020");
}

/// A workbook with macros is read as any other.
#[test]
fn a_workbook_with_macros() {
    let part = |n: &'static str, x: &str| (n, x.as_bytes().to_vec());
    let parts = [
        part(
            "[Content_Types].xml",
            r#"<Types><Override PartName="/xl/workbook.xml" ContentType="application/vnd.ms-excel.sheet.macroEnabled.main+xml"/></Types>"#,
        ),
        part(
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="A" r:id="r1"/></sheets></workbook>"#,
        ),
        part(
            "xl/_rels/workbook.xml.rels",
            r#"<R><Relationship Id="r1" Target="a.xml"/></R>"#,
        ),
        part(
            "xl/a.xml",
            r#"<worksheet><row r="1"><c><v>7</v></c></row></worksheet>"#,
        ),
    ];
    let wb = read_sheet(&zip(&parts, (0, 0)), None).unwrap();
    assert!(matches!(&wb.rows[0][0], Some(XCell::Num(v)) if v == "7"));
}

/// IO-03 §2.4: the text around a comment or an instruction stays whole.
#[test]
fn a_comment_inside_a_value() {
    let xml = "<a>Jean<!-- x --> Dupont<?p q?>\r suite</a>";
    let a = fmstore::xmlimport::parse(xml).unwrap();
    assert_eq!(a.text(), "Jean Dupont\r suite");
}

/// IO-06: a text file comes as its own bytes, and a picture kept by
/// reference in a network folder keeps the server's two slashes.
#[test]
fn folder_cells() {
    let mut fs = MemFs::default();
    let png = b"\x89PNG\r\n\x1a\n rest".to_vec();
    fs.files.insert("//srv/share/a.png".into(), png);
    fs.files
        .insert("//srv/share/t.txt".into(), b"\xE9t\xE9".to_vec());
    let dir = std::path::Path::new("//srv/share");
    let mut o = FolderOptions {
        subfolders: false,
        pictures: true,
        by_reference: true,
    };
    let rows = scan(&fs, dir, o).unwrap().rows;
    assert!(matches!(&rows[0][0], Cell::Text(t) if t == "image://srv/share/a.png"));
    o.pictures = false;
    let rows = scan(&fs, dir, o).unwrap().rows;
    assert!(matches!(&rows[0][0], Cell::File(b) if b == b"\xE9t\xE9"));
}
