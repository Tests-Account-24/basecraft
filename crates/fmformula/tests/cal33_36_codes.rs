//! CAL-33 and CAL-36 v1.0 §2.1: the stored codes of the 21 `Get`
//! functions, alone and in the concatenated formula of script `gA`.

use cal01::Expr;
use fmformula::*;

type R = Result<(), Error>;

fn loc() -> &'static cal01::LocaleElements {
    fmlocale::fr_fr()
}

/// In the order of the spec's formula; the codes of CAL-33 §3.
const F: [(&str, u8); 21] = [
    ("ScriptParameter", 0x3E),
    ("ScriptName", 0x1A),
    ("ScriptResult", 0x50),
    ("LastError", 0x03),
    ("LastMessageChoice", 0x21),
    ("ScriptAnimationState", 0x6D),
    ("TransactionOpenState", 0x84),
    ("AllowAbortState", 0x46),
    ("ErrorCaptureState", 0x47),
    ("RecordNumber", 0x14),
    ("RecordID", 0x25),
    ("FoundCount", 0x07),
    ("TotalRecordCount", 0x13),
    ("RecordOpenState", 0x4F),
    ("RecordOpenCount", 0x4E),
    ("RecordModificationCount", 0x26),
    ("LayoutName", 0x0A),
    ("LayoutNumber", 0x0B),
    ("LayoutTableName", 0x3D),
    ("WindowName", 0x30),
    ("WindowMode", 0x0D),
];

/// One space in `05` (CAL-42a §3.1 `_`).
const SP: [u8; 5] = [0x0C, 0x13, 0x01, 0x7A, 0x00];

/// Both forms re-encode byte for byte; `06` converts to an `Expr` and back.
fn roundtrip(c: &Compiled, n: &NameTable) -> Result<Expr, Error> {
    let src = decode(&c.source, Form::Source)?;
    assert_eq!(encode(&src, Form::Source)?, c.source);
    assert_eq!(encode(&decode(&c.exec, Form::Exec)?, Form::Exec)?, c.exec);
    let node = parse_exec(&c.exec, &arity_hints(&src))?;
    let e = to_expr(&node, n, &let_names(&src))?;
    assert_eq!(encode(&exec_tokens(&e, n)?, Form::Exec)?, c.exec);
    Ok(e)
}

#[test]
fn each_code() -> R {
    let n = NameTable::default();
    for (p, code) in F {
        let c = compile(&format!("Get ( {p} )"), loc(), &n)?;
        assert_eq!(c.exec, [0x9B, code], "{p} 06");
        let mut s = vec![0x9B];
        s.extend(SP);
        s.push(0x04);
        s.extend(SP);
        s.extend([0x9C, code]);
        s.extend(SP);
        s.push(0x05);
        assert_eq!(c.source, s, "{p} 05");
        assert_eq!(roundtrip(&c, &n)?, Expr::Get(p), "{p}");
        assert_eq!(
            source_text(&decode(&c.source, Form::Source)?, loc(), &n)?,
            format!("Get ( {p} )")
        );
    }
    println!(
        "CAL-33/36: {} stored codes compile, decode and round-trip",
        F.len()
    );
    Ok(())
}

/// The formula of step 1 of `gA`: its `Get` codes in order (the spec gives
/// only those, not the whole bytes).
#[test]
fn concatenated() -> R {
    let n = NameTable::default();
    let text = F
        .iter()
        .map(|(p, _)| format!("\"{p}=\" & Get ( {p} )"))
        .collect::<Vec<_>>()
        .join(" & ");
    let c = compile(&text, loc(), &n)?;
    roundtrip(&c, &n)?;
    let codes = |form: Form, bytes: &[u8]| -> Result<Vec<u8>, Error> {
        Ok(decode(bytes, form)?
            .into_iter()
            .filter_map(|t| match t {
                Tok::Get(c) => Some(c),
                _ => None,
            })
            .collect())
    };
    let want: Vec<u8> = F.iter().map(|f| f.1).collect();
    assert_eq!(codes(Form::Exec, &c.exec)?, want);
    println!(
        "CAL-33/36: concatenated formula, 06 {} bytes, Get codes {:02X?}",
        c.exec.len(),
        want
    );
    Ok(())
}
