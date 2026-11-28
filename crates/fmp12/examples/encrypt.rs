//! Writes an encrypted copy of a plain file, as File › Save an Encrypted
//! Copy does (test files and passwords only):
//! `cargo run -p fmp12 --example encrypt -- in.fmp12 out.fmp12 password shared-id`.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [input, out, password, shared] = a.as_slice() else {
        return Err("usage: encrypt <in.fmp12> <out.fmp12> <password> <shared id>".into());
    };
    let enc = fmp12::ear::Encryption::new(password, "", shared)?;
    std::fs::write(out, fmp12::ear::encrypt(&std::fs::read(input)?, &enc)?)?;
    Ok(())
}
