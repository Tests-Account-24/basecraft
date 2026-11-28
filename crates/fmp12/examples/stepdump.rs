//! Prints every script step: id, bytes 22–23, option bits, the raw record
//! and each parameter key in hex, for diffing steps FileMaker wrote:
//! `cargo run -p fmp12 --example stepdump -- file.fmp12`.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: stepdump <file.fmp12>")?;
    let file = fmp12::File::open(&path)?;
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    for s in fmp12::scripts::scripts(&file)? {
        println!("script {} {:?}", s.id, s.name);
        for (i, st) in s.steps.iter().enumerate() {
            println!(
                "  {i}: id {} arg {} options {:#x} raw {}",
                st.id,
                st.arg,
                st.options,
                hex(&st.raw)
            );
            for ((p, k), v) in &st.raw_params.kv {
                println!("    {p:?} key {k}: {}", hex(v));
            }
            for (p, k, v) in &st.raw_params.long {
                println!("    {p:?} long {}: {}", hex(k), hex(v));
            }
        }
    }
    Ok(())
}
