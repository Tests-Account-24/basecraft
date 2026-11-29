//! CAL-42a §2.3–§2.4: the tokens of both stored forms, as a flat list.
//!
//! [`decode`] and [`encode`] are exact inverses on everything [`decode`]
//! accepts: every token keeps the bytes that matter, and a byte that is no
//! known token is a [`Tok::Function`] (CAL-42b codes), never dropped.

use crate::Error;
use fmstore::tables::{id_value, key_number, parse_key_number};
use fmstore::text::{char_count, decode_text, encode_text};

/// Which stored form: `05` (source) or `06` (executable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Source,
    Exec,
}

/// A field, by identifiers (§2.6: names are looked up on display).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldRef {
    /// The table occurrence id (1 065 089 = `D00001`).
    pub occurrence: u32,
    /// The field id (7 = `fN`).
    pub field: u32,
}

/// A text as stored: SCSU with XOR `5A` (STO-04), with its decoded text.
/// Decoded bytes are kept as found, so a non-FileMaker SCSU choice
/// re-encodes unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Str {
    text: String,
    stored: Vec<u8>,
}

impl Str {
    pub fn new(text: &str) -> Self {
        Str {
            text: text.to_string(),
            stored: encode_text(text),
        }
    }
    pub fn as_str(&self) -> &str {
        &self.text
    }
    pub fn stored(&self) -> &[u8] {
        &self.stored
    }
    /// The 1-byte character count (UTF-16 units, STO-04 §2.4).
    fn count(&self) -> Result<u8, Error> {
        u8::try_from(char_count(&self.text)).map_err(|_| Error::Unsupported("text over 255 units"))
    }
}

/// A number constant (§2.3): base-10⁹ integer limbs, most significant
/// first, and 2 fraction limbs (18 decimals).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Num {
    pub int: Vec<u32>,
    pub frac: [u32; 2],
    /// `05` only: written with an exponent (suffix `00 40`, else `00 20`).
    pub exponent: bool,
}

const LIMB: u32 = 1_000_000_000;

impl Num {
    /// From decimal digits: `int` (leading zeros allowed) and `frac`
    /// (trailing zeros allowed). `None` past 18 significant decimals.
    pub fn from_digits(int: &str, frac: &str, exponent: bool) -> Option<Num> {
        let int = int.trim_start_matches('0');
        let frac = frac.trim_end_matches('0');
        if frac.len() > 18 || !(int.bytes().chain(frac.bytes())).all(|b| b.is_ascii_digit()) {
            return None;
        }
        let mut limbs = Vec::new();
        let mut end = int.len();
        while end > 0 {
            let start = end.saturating_sub(9);
            limbs.push(int[start..end].parse().ok()?);
            end = start;
        }
        if limbs.is_empty() {
            limbs.push(0);
        }
        limbs.reverse();
        let f = format!("{frac:0<18}");
        Some(Num {
            int: limbs,
            frac: [f[..9].parse().ok()?, f[9..].parse().ok()?],
            exponent,
        })
    }

    /// The integer digits, no leading zero (`""` for 0).
    pub fn int_digits(&self) -> String {
        let s: String = self
            .int
            .iter()
            .enumerate()
            .map(|(i, l)| {
                if i == 0 {
                    l.to_string()
                } else {
                    format!("{l:09}")
                }
            })
            .collect();
        s.trim_start_matches('0').to_string()
    }

    /// The decimals, no trailing zero.
    pub fn frac_digits(&self) -> String {
        format!("{:09}{:09}", self.frac[0], self.frac[1])
            .trim_end_matches('0')
            .to_string()
    }

    /// The canonical display (§2.1) with decimal separator `dec`: `,1`,
    /// `1,5`, `0`; with [`Num::exponent`] one digit, at least one decimal
    /// and the exponent: `1,0E+20`.
    pub fn to_text(&self, dec: char) -> String {
        let (int, frac) = (self.int_digits(), self.frac_digits());
        if int.is_empty() && frac.is_empty() {
            return "0".into();
        }
        if !self.exponent {
            return match frac.is_empty() {
                true => int,
                false => format!("{int}{dec}{frac}"),
            };
        }
        let (digits, e) = if int.is_empty() {
            let z = frac.len() - frac.trim_start_matches('0').len();
            (frac[z..].to_string(), -(z as i64) - 1)
        } else {
            (format!("{int}{frac}"), int.len() as i64 - 1)
        };
        let digits = digits.trim_end_matches('0');
        let rest = if digits.len() > 1 { &digits[1..] } else { "0" };
        let sign = if e < 0 { '-' } else { '+' };
        format!("{}{dec}{rest}E{sign}{}", &digits[..1], e.abs())
    }
}

/// One token. Which tokens occur in which form is CAL-42a's §2.4; the
/// codec itself accepts each token in both forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    /// `10`.
    Num(Num),
    /// `13` count, text, `00`.
    Text(Str),
    /// `16 0004` occurrence `02 01` field repetition; `17` (`whole`) for a
    /// repeating field as a whole.
    Field {
        whole: bool,
        r: FieldRef,
        rep: u16,
    },
    /// `1A` count, name with its `$` signs.
    Var(Str),
    /// `05`: a Let name, `0B` count, name, `00 00`.
    Local(Str),
    /// `06`: a Let name by slot, `18 00` slot.
    Slot(u8),
    /// An operator of §2.4 ([`crate::codes::OPS`]).
    Op(u8),
    /// `¶` `24`, `True` `22`, `Pi` `97`.
    Const(u8),
    /// `06`: `Get`, `9B` + parameter code.
    Get(u8),
    /// `05`: the parameter of `Get`, `9C` + code.
    GetParam(u8),
    /// A function, and in `06` its 2-byte count when it has one (`Case`,
    /// `List`, `Let`, and any unknown code followed by `00`). In `05`,
    /// `Get` is `Function { code: 9B, count: None }`.
    Function {
        code: u8,
        count: Option<u16>,
    },
    LParen,
    RParen,
    LBracket,
    RBracket,
    /// `;`.
    Semi,
    /// `0C`: whitespace.
    Space(Str),
    /// `0D`: `/* … */`, its inner text.
    Block(Str),
    /// `0E`: `// …`, the text after `//`.
    Line(Str),
}

impl Tok {
    /// Whitespace or a comment.
    pub fn is_trivia(&self) -> bool {
        matches!(self, Tok::Space(_) | Tok::Block(_) | Tok::Line(_))
    }
}

/// Codes always followed by a count in `06` (§2.5).
const COUNTED: [u8; 3] = [0x4C, 0x87, 0xDF];

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], Error> {
        let s = self.b.get(self.i..self.i + n).ok_or(Error::Truncated)?;
        self.i += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        let s = self.take(2)?;
        Ok(u16::from_be_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        let s = self.take(4)?;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn expect(&mut self, want: &[u8], what: &'static str) -> Result<(), Error> {
        match self.take(want.len())? == want {
            true => Ok(()),
            false => Err(Error::Malformed(what)),
        }
    }
    /// A length byte and a key number (`03 D00001`).
    fn id(&mut self) -> Result<u32, Error> {
        let n = usize::from(self.u8()?);
        let k = self.take(n)?;
        parse_key_number(k).ok_or(Error::Malformed("key number"))
    }
    /// A count byte, then the shortest stored text with that many UTF-16
    /// units (and, if `terminated`, followed by `00`). Masked `Z` is `00`,
    /// so the terminator cannot be searched for.
    fn text(&mut self, terminated: bool) -> Result<Str, Error> {
        let count = usize::from(self.u8()?);
        let rest = &self.b[self.i..];
        for len in 0..=rest.len() {
            if terminated && rest.get(len) != Some(&0) {
                continue;
            }
            if let Ok(t) = decode_text(&rest[..len])
                && char_count(&t) == count
            {
                let s = Str {
                    text: t,
                    stored: rest[..len].to_vec(),
                };
                self.i += len + usize::from(terminated);
                return Ok(s);
            }
        }
        Err(Error::Truncated)
    }
    /// `13` + text, inside `0C` / `0D` / `0E`.
    fn inner_text(&mut self) -> Result<Str, Error> {
        self.expect(&[0x13], "text token")?;
        self.text(true)
    }

    fn tok(&mut self, form: Form) -> Result<Tok, Error> {
        let b = self.u8()?;
        Ok(match b {
            0x03 => Tok::Semi,
            0x04 => Tok::LParen,
            0x05 => Tok::RParen,
            0x06 => Tok::LBracket,
            0x07 => Tok::RBracket,
            0x0B => {
                let s = self.text(false)?;
                self.expect(&[0, 0], "Let name tail")?;
                Tok::Local(s)
            }
            0x0C => Tok::Space(self.inner_text()?),
            0x0D => Tok::Block(self.inner_text()?),
            0x0E => Tok::Line(self.inner_text()?),
            0x10 => {
                self.expect(&[0x02], "number kind")?;
                let n = usize::from(self.u16()?);
                self.expect(&[0x00, 0x10], "number 0010")?;
                let mut int = Vec::with_capacity(n);
                for _ in 0..n {
                    int.push(self.u32()?);
                }
                let frac = [self.u32()?, self.u32()?];
                if int.iter().chain(&frac).any(|&l| l >= LIMB) {
                    return Err(Error::Malformed("number limb"));
                }
                let exponent = match form {
                    Form::Exec => false,
                    Form::Source => match self.u16()? {
                        0x0020 => false,
                        0x0040 => true,
                        _ => return Err(Error::Malformed("number suffix")),
                    },
                };
                Tok::Num(Num {
                    int,
                    frac,
                    exponent,
                })
            }
            0x13 => Tok::Text(self.text(true)?),
            0x16 | 0x17 => {
                self.expect(&[0x00, 0x04], "field reference 0004")?;
                let occurrence = self.id()?;
                let n = usize::from(self.u8()?);
                self.expect(&[0x01], "field part 01")?;
                let k = self.take(n.checked_sub(1).ok_or(Error::Malformed("field part"))?)?;
                let field = parse_key_number(k).ok_or(Error::Malformed("field key"))?;
                Tok::Field {
                    whole: b == 0x17,
                    r: FieldRef { occurrence, field },
                    rep: self.u16()?,
                }
            }
            0x18 => {
                self.expect(&[0x00], "slot 00")?;
                Tok::Slot(self.u8()?)
            }
            0x1A => Tok::Var(self.text(false)?),
            0x9B if form == Form::Exec => Tok::Get(self.u8()?),
            0x9C => Tok::GetParam(self.u8()?),
            _ if crate::codes::op(b).is_some() => Tok::Op(b),
            _ if crate::codes::constant(b).is_some() => Tok::Const(b),
            _ => {
                // 🔸 An unknown code followed by `00` is taken as counted:
                // no token starts with `00`.
                let counted = form == Form::Exec
                    && (COUNTED.contains(&b)
                        || (crate::codes::function(b).is_none() && self.b.get(self.i) == Some(&0)));
                Tok::Function {
                    code: b,
                    count: if counted { Some(self.u16()?) } else { None },
                }
            }
        })
    }
}

/// Decodes a whole stored form into its tokens.
pub fn decode(bytes: &[u8], form: Form) -> Result<Vec<Tok>, Error> {
    let mut r = Reader { b: bytes, i: 0 };
    let mut out = Vec::new();
    while r.i < bytes.len() {
        out.push(r.tok(form)?);
    }
    Ok(out)
}

fn put_text(out: &mut Vec<u8>, s: &Str, terminated: bool) -> Result<(), Error> {
    out.push(s.count()?);
    out.extend_from_slice(&s.stored);
    if terminated {
        out.push(0);
    }
    Ok(())
}

fn put_id(out: &mut Vec<u8>, n: u32) -> Result<(), Error> {
    out.extend(id_value(n).ok_or(Error::Unsupported("id beyond 3-byte keys"))?);
    Ok(())
}

/// Encodes tokens as the stored form `form`.
pub fn encode(toks: &[Tok], form: Form) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    for t in toks {
        match t {
            Tok::Semi => out.push(0x03),
            Tok::LParen => out.push(0x04),
            Tok::RParen => out.push(0x05),
            Tok::LBracket => out.push(0x06),
            Tok::RBracket => out.push(0x07),
            Tok::Local(s) => {
                out.push(0x0B);
                put_text(&mut out, s, false)?;
                out.extend_from_slice(&[0, 0]);
            }
            Tok::Space(s) | Tok::Block(s) | Tok::Line(s) => {
                out.push(match t {
                    Tok::Space(_) => 0x0C,
                    Tok::Block(_) => 0x0D,
                    _ => 0x0E,
                });
                out.push(0x13);
                put_text(&mut out, s, true)?;
            }
            Tok::Num(n) => {
                out.extend_from_slice(&[0x10, 0x02]);
                let len = u16::try_from(n.int.len()).map_err(|_| Error::Unsupported("number"))?;
                out.extend_from_slice(&len.to_be_bytes());
                out.extend_from_slice(&[0x00, 0x10]);
                for l in n.int.iter().chain(&n.frac) {
                    out.extend_from_slice(&l.to_be_bytes());
                }
                if form == Form::Source {
                    out.extend_from_slice(if n.exponent { &[0, 0x40] } else { &[0, 0x20] });
                }
            }
            Tok::Text(s) => {
                out.push(0x13);
                put_text(&mut out, s, true)?;
            }
            Tok::Field { whole, r, rep } => {
                out.extend_from_slice(&[if *whole { 0x17 } else { 0x16 }, 0x00, 0x04]);
                put_id(&mut out, r.occurrence)?;
                let k = key_number(r.field).ok_or(Error::Unsupported("field id"))?;
                out.push(k.len() as u8 + 1);
                out.push(0x01);
                out.extend(k);
                out.extend_from_slice(&rep.to_be_bytes());
            }
            Tok::Slot(n) => out.extend_from_slice(&[0x18, 0x00, *n]),
            Tok::Var(s) => {
                out.push(0x1A);
                put_text(&mut out, s, false)?;
            }
            Tok::Get(c) => out.extend_from_slice(&[0x9B, *c]),
            Tok::GetParam(c) => out.extend_from_slice(&[0x9C, *c]),
            Tok::Op(c) | Tok::Const(c) => out.push(*c),
            Tok::Function { code, count } => {
                out.push(*code);
                if let Some(n) = count {
                    out.extend_from_slice(&n.to_be_bytes());
                }
            }
        }
    }
    Ok(out)
}
