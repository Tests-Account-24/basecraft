//! Stored formulas made to break the reader: refused, without a stack
//! overflow or a wait.
#![allow(clippy::unwrap_used)]

use fmformula::{Form, Num, Str, Tok, decode, encode, exec_of_source, parse_exec};

const PLUS: u8 = 0x25;
const NEG: u8 = 0x2C;

#[test]
fn endless_nesting() {
    // 2 MB of stack, as any thread has.
    let run = || {
        let none = Default::default();
        for unit in [&[NEG][..], &[0xF8, 0, 0, 0], &[PLUS]] {
            assert!(
                parse_exec(&unit.repeat(100_000), &none).is_err(),
                "{unit:?}"
            );
        }
        let high = [vec![NEG; 190], vec![0x24]].concat();
        assert!(parse_exec(&high, &none).is_ok());
        for t in [Tok::LParen, Tok::Op(0x26)] {
            assert!(exec_of_source(&vec![t; 100_000], &[]).is_err());
        }
        let sum = |n: usize| {
            let one = Tok::Num(Num::from_digits("1", "", false).unwrap());
            let mut t = vec![[one, Tok::Op(PLUS)]; n].concat();
            t.pop();
            exec_of_source(&t, &[])
        };
        assert_eq!(sum(1900).unwrap().len(), 3799);
        assert!(sum(100_000).is_err());
    };
    std::thread::spawn(run).join().unwrap();
}

/// A long text reads as written, whatever its characters; one that does not
/// end, or many short ones before a long rest, take no time.
#[test]
fn long_texts() {
    let t = std::time::Instant::now();
    for text in ["é", "日", "😀", "Ω", "a", "Z", "aé日😀Ω"] {
        let units = text.encode_utf16().count();
        for n in [0, 1, 50, 32_000 / units] {
            let tok = [Tok::Text(Str::new(&text.repeat(n)))];
            let b = encode(&tok, Form::Source).unwrap();
            assert_eq!(decode(&b, Form::Source).unwrap(), tok, "{text} {n}");
        }
    }
    let endless = [&[0x13, 0xFF, 0xFF][..], &vec![b'a'; 300_000]].concat();
    assert!(decode(&endless, Form::Source).is_err());
    let empty = [0x13, 0, 0].repeat(100_000);
    assert_eq!(decode(&empty, Form::Source).unwrap().len(), 100_000);
    assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
}
