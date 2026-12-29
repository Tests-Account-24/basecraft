use fmp12::{File, schema::*, schema_edit::*};
#[test]
fn zz_perf() {
    let f = File::from_bytes(new_file("T").unwrap()).unwrap();
    let mut ed = Editor::open(&f).unwrap();
    let t = ed.table_id("T").unwrap();
    let ids: Vec<u32> = (0..6).map(|i| ed.add_field(t, &FieldSpec::new(&format!("f{i}"), DataType::Text)).unwrap()).collect();
    let g = File::from_bytes(ed.finish().unwrap()).unwrap();
    let recs: Records = (1..200_001u32).map(|r| (r, ids.iter().map(|f| (*f, format!("some words {} here {}", r % 5000, f))).collect())).collect();
    let b = fmp12::save::save_records(&g, &[(t, recs)].into()).unwrap();
    println!("file {} MB", b.len() >> 20);
    let g = File::from_bytes(b).unwrap();
    let on = std::env::var("ON").is_ok();
    let t0 = std::time::Instant::now();
    let mut ed = Editor::open(&g).unwrap();
    let mut s = ed.field_spec(t, ids[0]).unwrap();
    if on { s.storage.indexing = Indexing::All; }
    s.validation.not_empty = true;
    ed.set_field(t, ids[0], &s).unwrap();
    println!("set {:?}", t0.elapsed());
    ed.set_field(t, ids[1], &{ let mut s = ed.field_spec(t, ids[1]).unwrap(); s.comment = "x".into(); s.validation.not_empty = true; s }).unwrap();
    println!("second {:?}", t0.elapsed());
    ed.finish().unwrap();
    println!("finish {:?}", t0.elapsed());
}
