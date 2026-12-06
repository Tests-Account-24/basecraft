//! Prints a file's external container storage (`containers::describe_external`):
//! `cargo run -p fmp12 --example storedump -- file.fmp12 [encryption password]`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pw = a.get(1).map_or("", String::as_str);
    let f = fmp12::File::open_encrypted(&a[0], pw).unwrap();
    let rel = fmstore::containers::base_folder(f.bytes()).unwrap();
    let dir = std::path::Path::new(&a[0]).parent().unwrap().join(rel);
    for l in fmp12::containers::describe_external(&f, &dir).unwrap() {
        println!("{l}");
    }
}
