//! Evaluation speed: `cargo test -p calc --release --test bench -- --ignored --nocapture`.

use calc::{MemoryContext, Value};

#[test]
#[ignore]
fn million_evaluations() {
    let src = "Let ( [ n = Upper ( First ) & \" \" & Last ; t = Length ( n ) ] ; \
               If ( t > 10 ; Left ( n ; 10 ) & \"…\" ; n & \" (\" & Qty * Price & \")\" ) )";
    let mut ctx = MemoryContext::default()
        .with_field("First", vec![Value::text("ada")])
        .with_field("Last", vec![Value::text("Lovelace")])
        .with_field("Qty", vec![Value::int(3)])
        .with_field("Price", vec![Value::text("2.5")]);
    assert_eq!(calc::eval_text(src, &mut ctx), "ADA Lovela…");
    let start = std::time::Instant::now();
    for _ in 0..1_000_000 {
        calc::evaluate(src, &mut ctx).unwrap();
    }
    println!("1 000 000 evaluations: {:.2?}", start.elapsed());
}
