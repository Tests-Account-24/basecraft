//! Save a Copy as XML of a damaged file whose layout object lists itself
//! among its contents. Alone in its file: when it fails, the whole test
//! process ends (a stack overflow cannot be caught).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use fmstore::layouts as fl;

/// A rectangle whose contents (field 6) are itself: the file opens, the
/// app's reader drops the circle, and Save a Copy as XML ends (with the
/// document or a refusal) instead of overflowing the stack.
#[test]
#[ignore = "defect found 2026-12-29"]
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
