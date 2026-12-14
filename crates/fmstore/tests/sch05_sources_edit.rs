//! SCH-05 §2.1, §2.2: editing and deleting a FileMaker data source of the
//! catalog `20` ([`set_source`], [`delete_source`]), on a synthetic file.
#![allow(clippy::unwrap_used, clippy::panic)]

use fmstore::header::Header;
use fmstore::occurrences::{
    SourcePath, add_source, delete_source, encode_paths, read_source_catalog, read_sources,
    set_source,
};
use fmstore::tables::Author;
use fmstore::text::encode_text;
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::valuelists::{VlDef, create_value_list};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn lines(s: &str) -> Vec<SourcePath> {
    s.split(';').map(|l| SourcePath::parse(l.trim())).collect()
}

#[test]
fn edit_and_delete_sources() {
    let lay = Layout::default();
    let mut f = build_items(Header::new(0x1000), &[], lay).unwrap();
    let vlx = add_source(&mut f, "vlx", &lines("file:vlx"), WHO, lay).unwrap();
    let multi = add_source(&mut f, "m", &lines("file:dsx"), WHO, lay).unwrap();

    // The same name and paths change nothing: the file stays byte-identical.
    let before = f.clone();
    set_source(&mut f, vlx, "vlx", &lines("file:vlx"), WHO, lay).unwrap();
    assert_eq!(f, before, "unchanged source");

    // §2.2: `file:absent` and `file:dsx` (two lines): count `00000002`;
    // `04 "file" 00 06 "absent"`; `04 "file" 00 03 "dsx"`.
    set_source(
        &mut f,
        multi,
        "multi",
        &lines("file:absent; file:dsx"),
        WHO,
        lay,
    )
    .unwrap();
    let s = read_sources(&f).unwrap();
    assert_eq!(s[&multi].name, "multi");
    let mut want = vec![0, 0, 0, 2];
    for name in ["absent", "dsx"] {
        want.push(4);
        want.extend(encode_text("file"));
        want.push(0);
        want.push(name.len() as u8);
        want.extend(encode_text(name));
    }
    assert_eq!(
        encode_paths(&s[&multi].paths).unwrap(),
        want,
        "§2.2 two lines"
    );
    let shown: Vec<String> = s[&multi].paths.iter().map(SourcePath::display).collect();
    assert_eq!(shown.join("; "), "file:absent; file:dsx");
    // The name stays unique among the sources.
    assert!(set_source(&mut f, multi, "VLX", &lines("file:x"), WHO, lay).is_err());

    // A source a value list of another file uses (SCH-06 `e1`) is kept.
    create_value_list(&mut f, "e1", &VlDef::external(vlx, 1), &[], WHO, lay).unwrap();
    assert!(delete_source(&mut f, vlx, WHO, lay).is_err(), "in use");

    delete_source(&mut f, multi, WHO, lay).unwrap();
    let s = read_sources(&f).unwrap();
    assert_eq!(s.keys().copied().collect::<Vec<_>>(), [vlx]);
    let c = read_source_catalog(&f).unwrap();
    assert_eq!(c.count, 1, "04");
    assert_eq!(c.last_id, Some(multi), "00 kept");
    assert_eq!(c.order.values().copied().collect::<Vec<_>>(), [vlx]);
    assert_eq!(c.names.values().copied().collect::<Vec<_>>(), [vlx]);
    // The next source still takes a new id.
    let n = add_source(&mut f, "n", &lines("file:n"), WHO, lay).unwrap();
    assert_eq!(n, multi + 1);
}
