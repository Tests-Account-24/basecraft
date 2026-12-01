//! LOC-02 v1.0 §3 vectors that touch the file: G05–G08 (index language
//! at byte 7 of key `02`, French default field names) and the §2.4
//! application-language texts. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmlocale::LocaleElements;
use fmstore::fields::{DataType, NewField, create_field, read_fields};
use fmstore::header::Header;
use fmstore::options::IndexLang;
use fmstore::tables::{Author, create_table_in};
use fmstore::text::{XOR, encode_text};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

/// A new file of locale `loc` with its first table; `(file, table id)`.
fn file(loc: &LocaleElements) -> (Vec<u8>, u32) {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    let t = ok(create_table_in(&mut f, "loc", WHO, Layout::default(), loc)).id;
    (f, t)
}

/// Byte 7 of key `02` of each field `ids`.
fn byte7(f: &[u8], t: u32, ids: &[u32]) -> Vec<u8> {
    let c = ok(read_fields(f, t));
    ids.iter()
        .map(|id| c.fields[id].definition.map_or(0, |d| d.0[7]))
        .collect()
}

#[test]
fn loc02_vectors() {
    let mut t = Tally::default();
    let files: [(&str, &LocaleElements, u8); 4] = [
        ("fr", fmlocale::fr_fr(), 24),
        ("fr-custom", fmlocale::fr_custom(), 24),
        ("de-DE", fmlocale::de_de(), 25),
        ("ja-JP", fmlocale::ja_jp(), 31),
    ];
    for (name, loc, lang) in files {
        let (mut f, tid) = file(loc);
        // G05: every default field but the key, timestamps included.
        let got = byte7(&f, tid, &[2, 3, 4, 5]);
        t.check(&format!("G05 {name}"), got == [lang; 4], || {
            format!("{got:?}")
        });
        // G06: the primary key is Unicode.
        let got = byte7(&f, tid, &[1]);
        t.check(&format!("G06 {name}"), got == [2], || format!("{got:?}"));
        // G08: the names are the (French) application's.
        let c = ok(read_fields(&f, tid));
        let names: Vec<&str> = (1..=5).map(|i| c.fields[&i].name.as_str()).collect();
        t.check(
            &format!("G08 {name}"),
            names
                == [
                    "Clé primaire",
                    "Horodatage de création",
                    "Créé par",
                    "Horodatage de modification",
                    "Modifié par",
                ],
            || format!("{names:?}"),
        );
        // 🔸 A field added later takes the same rule.
        let spec = NewField::standard_in(DataType::Text, loc);
        let (id, _) = ok(create_field(
            &mut f,
            tid,
            "later",
            &spec,
            WHO,
            Layout::default(),
        ));
        let got = byte7(&f, tid, &[id]);
        t.check(&format!("later field {name}"), got == [lang], || {
            format!("{got:?}")
        });
    }

    // G07: fields set to English / Unicode store 21 / 2; 3 and 41 too.
    for (code, id) in [
        (21u16, "English"),
        (2, "Unicode"),
        (3, "Unicode_Standard"),
        (41, "Swedish"),
    ] {
        let (mut f, tid) = file(fmlocale::fr_fr());
        let mut spec = NewField::standard(DataType::Text);
        spec.options = spec.options.with_index_lang(IndexLang::from_code(code));
        let (fid, _) = ok(create_field(
            &mut f,
            tid,
            "x",
            &spec,
            WHO,
            Layout::default(),
        ));
        let got = byte7(&f, tid, &[fid]);
        t.check(&format!("G07 {id}"), got == [code as u8], || {
            format!("{got:?}")
        });
    }

    // §2.4: one byte per character before XOR-5A (`Clé` = 43 6C E9).
    let raw: Vec<u8> = encode_text("Clé").iter().map(|b| b ^ XOR).collect();
    t.check("2.4 Clé bytes", raw == [0x43, 0x6C, 0xE9], || {
        format!("{raw:02X?}")
    });

    // §2.4: layout and standard menu names in the application language,
    // the standard set in English.
    let app = fmstore::applang::current();
    t.check(
        "2.4 Modèle n°4",
        app.layout_name(4) == "Modèle n°4",
        || app.layout_name(4),
    );
    t.check(
        "2.4 menus",
        app.standard_menus[2] == "Fenêtre" && app.standard_menus[8] == "Gérer",
        || format!("{:?}", app.standard_menus),
    );
    t.check(
        "2.4 menu set",
        fmstore::xmlcopy::STANDARD_SET_NAME == "[Standard FileMaker Menus]",
        || fmstore::xmlcopy::STANDARD_SET_NAME.into(),
    );
    t.report("LOC-02 (fmstore)");
}
