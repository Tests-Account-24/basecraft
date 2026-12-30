//! STO-D3 R2: a file of another format is not opened, and the file already
//! open in the window stays as it is, with its own path.

use super::*;

#[test]
fn a_file_of_another_format_leaves_the_open_one_alone() {
    let dir = std::env::temp_dir().join(format!("basecraft-format-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let good = fmp12::schema_edit::new_file("T").unwrap();
    let with = |number: Option<u16>| {
        use fmstore::tree::{ItemKey, build_items, scan_items};
        let mut items = scan_items(&good).unwrap();
        let key = ItemKey::value(vec![vec![2], vec![5]]);
        items.retain(|(k, _)| *k != key);
        items.extend(number.map(|n| (key, n.to_be_bytes().to_vec())));
        items.sort();
        let head = fmstore::header::Header::parse(&good).unwrap();
        build_items(head, &items, Default::default()).unwrap()
    };
    let path = dir.join("good.fmp12");
    std::fs::write(&path, &good).unwrap();
    let mut app = App::default();
    app.load_path(&path);
    assert!(app.doc.is_some(), "{:?}", app.error);
    for (name, number) in [
        ("old.fmp12", Some(1100)),
        ("later.fmp12", Some(2601)),
        ("none.fmp12", None),
    ] {
        let (other, bytes) = (dir.join(name), with(number));
        std::fs::write(&other, &bytes).unwrap();
        app.messages.clear();
        app.load_path(&other);
        assert!(app.messages[0].1.contains(name), "{:?}", app.messages);
        assert_eq!(app.doc.as_ref().unwrap().path.as_ref(), Some(&path));
        assert_eq!(std::fs::read(&other).unwrap(), bytes);
        // The browser opens bytes.
        app.messages.clear();
        app.open(name.into(), bytes);
        assert_eq!(app.messages.len(), 1);
    }
    drop(app);
    std::fs::remove_dir_all(&dir).unwrap();
}
