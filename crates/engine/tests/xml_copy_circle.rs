//! Save a Copy as XML of a damaged file whose layout object lists itself
//! among its contents. Alone in its file: when it fails, the whole test
//! process ends (a stack overflow cannot be caught).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use fmstore::layouts as fl;

/// A rectangle whose contents (field 6) are itself: the file opens, the
/// app's reader drops the circle, and Save a Copy as XML ends (with the
/// document or a refusal) instead of overflowing the stack.
#[test]
fn save_as_xml_ends_on_an_object_listing_itself() {
    let mut bytes = fmp12::schema_edit::new_file("Items").unwrap();
    let layout = *fl::read_layouts(&bytes).unwrap().keys().next().unwrap();
    let b = fl::Bounds {
        top: 10.0,
        left: 10.0,
        bottom: 30.0,
        right: 60.0,
    };
    let who = fmp12::save::AUTHOR;
    let st = fmstore::update::Layout::default();
    let rec = fl::shape_record(b, fl::OBJ_RECTANGLE);
    let first = fl::add_object(&mut bytes, layout, rec, fl::Place::Auto, who, st).unwrap();
    // The next object's id, in its own list of contents.
    let mut rec = fl::shape_record(b, fl::OBJ_RECTANGLE);
    rec.0.push((6, fl::Value::Int(u64::from(first) + 1)));
    let own = fl::add_object(&mut bytes, layout, rec, fl::Place::Auto, who, st).unwrap();
    let objs = fl::read_objects(&bytes, layout).unwrap();
    assert_eq!(objs.get(own).unwrap().children, [own], "it lists itself");
    // The file opens, with both objects.
    let file = fmp12::File::from_bytes(bytes).unwrap();
    engine::Database::load(&file).unwrap();
    let read = fmp12::layouts::layouts(&file).unwrap();
    let l = read.iter().find(|l| l.id == layout).unwrap();
    assert_eq!(l.objects.len(), 2, "objects the app shows");
    eprintln!("the file opens; saving a copy as XML");
    let o = fmstore::xmlcopy::Options {
        file_name: "Items.fmp12",
        ..Default::default()
    };
    let xml = fmstore::xmlcopy::save_as_xml(file.bytes(), &o);
    eprintln!("ended: {:?}", xml.map(|x| x.len()));
}

/// Two rectangles that list each other, held by a third, and a line of 600 each listing the
/// next: the copy ends, and holds every object of the circle. The same for
/// the clipboard's XML.
#[test]
fn circles_and_endless_nesting_end() {
    let b = fl::Bounds {
        top: 10.0,
        left: 10.0,
        bottom: 30.0,
        right: 60.0,
    };
    let who = fmp12::save::AUTHOR;
    let made = |next: &dyn Fn(u32) -> u32, n: u32| {
        let mut bytes = fmp12::schema_edit::new_file("Items").unwrap();
        let layout = *fl::read_layouts(&bytes).unwrap().keys().next().unwrap();
        // The ids objects get, from the first's.
        let first = {
            let rec = fl::shape_record(b, fl::OBJ_RECTANGLE);
            let st = fmstore::update::Layout::default();
            fl::add_object(&mut bytes.clone(), layout, rec, fl::Place::Auto, who, st).unwrap()
        };
        let edits = (0..n)
            .map(|i| {
                let mut rec = fl::shape_record(b, fl::OBJ_RECTANGLE);
                let child = first + next(i);
                rec.0.push((6, fl::Value::Int(u64::from(child))));
                fl::ObjectEdit::Add(Box::new(rec.into()), fl::Place::Auto)
            })
            .collect();
        let st = fmstore::update::Layout::default();
        let ids = fl::edit_objects(&mut bytes, layout, edits, who, st).unwrap();
        let objs = fl::read_objects(&bytes, layout).unwrap();
        for (i, id) in ids.iter().enumerate() {
            let child = first + next(i as u32);
            assert_eq!(objs.get(*id).unwrap().children, [child]);
        }
        (bytes, layout, ids)
    };
    let o = fmstore::xmlcopy::Options {
        file_name: "Items.fmp12",
        ..Default::default()
    };
    let (bytes, layout, ids) = made(&|i| [1, 2, 1][i as usize], 3);
    let xml = fmstore::xmlcopy::save_as_xml(&bytes, &o).unwrap();
    for id in &ids {
        assert!(xml.contains(&format!(" id=\"{id}\" type=\"Rect")), "{id}");
    }
    fmstore::xmlcopy::layout_objects(&bytes, layout, &ids, &o, 0).unwrap();

    let (bytes, layout, ids) = made(&|i| (i + 1).min(599), 600);
    let xml = fmstore::xmlcopy::save_as_xml(&bytes, &o).unwrap();
    assert!(xml.contains(&format!(" id=\"{}\" type=\"Rect", ids[99])));
    fmstore::xmlcopy::layout_objects(&bytes, layout, &ids[..1], &o, 0).unwrap();
}
