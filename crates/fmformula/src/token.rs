//! CAL-42a §2.3–§2.4 and CAL-42b §2: the tokens of both stored forms, as
//! a flat list.
//!
//! [`decode`] and [`encode`] are exact inverses on everything [`decode`]
//! accepts: every token keeps the bytes that matter, and a byte that is no
//! known token is a [`Tok::Function`] with an unknown [`Code`], never
//! dropped.

use crate::Error;
use crate::codes::{self, Code};
use fmstore::tables::{id_value, key_number, parse_id_value, parse_key_number};
use fmstore::text::{char_count, decode_text, decode_text_units, encode_text};

/// Which stored form: `05` (source) or `06` (executable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Source,
    Exec,
}

/// A field, by identifiers (§2.6: names are looked up on display).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FieldRef {
    /// The table occurrence id (1 065 089 = `D00001`), always stored.
    pub occurrence: u32,
    /// The field id within that occurrence's table (CAL-42b §2.3).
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

/// The largest character count (CAL-42b §2.4: `8000 | n`).
const MAX_COUNT: usize = 0x7FFF;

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
    /// The character count (UTF-16 units, STO-04 §2.4): 1 byte below 128,
    /// else `8000 | n` (CAL-42b §2.4).
    fn put_count(&self, out: &mut Vec<u8>) -> Result<(), Error> {
        match char_count(&self.text) {
            n @ 0..=127 => out.push(n as u8),
            n @ 128..=MAX_COUNT => out.extend_from_slice(&(0x8000 | n as u16).to_be_bytes()),
            _ => return Err(Error::Unsupported("text over 32 767 units")),
        }
        Ok(())
    }
}

/// A number constant (CAL-42a §2.3, CAL-42b §2.5): base-10⁹ integer limbs,
/// most significant first, and ⌈(scale + 2) / 9⌉ fraction limbs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Num {
    pub int: Vec<u32>,
    pub frac: Vec<u32>,
    /// The `0010` field: the literal's decimals, at least 16.
    pub scale: u16,
    /// `05` only: written with an exponent (suffix `00 40`, else `00 20`).
    pub exponent: bool,
}

const LIMB: u32 = 1_000_000_000;
/// The smallest scale (CAL-02's D).
const MIN_SCALE: usize = 16;

/// CAL-42b v1.3 §2.5: ⌈(scale + 2) / 9⌉ fraction limbs (V15).
fn frac_limbs(scale: u16) -> usize {
    (usize::from(scale) + 2).div_ceil(9)
}

impl Num {
    /// From decimal digits: `int` (leading zeros allowed) and `frac`
    /// (trailing zeros allowed). 🔸 The scale counts the decimals without
    /// trailing zeros. `None` on a non-digit or past 65 535 decimals.
    pub fn from_digits(int: &str, frac: &str, exponent: bool) -> Option<Num> {
        let int = int.trim_start_matches('0');
        let frac = frac.trim_end_matches('0');
        if !(int.bytes().chain(frac.bytes())).all(|b| b.is_ascii_digit()) {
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
        let scale = u16::try_from(frac.len().max(MIN_SCALE)).ok()?;
        let n = frac_limbs(scale);
        let f = format!("{frac:0<w$}", w = 9 * n);
        let frac = (0..n)
            .map(|i| f[9 * i..9 * i + 9].parse().ok())
            .collect::<Option<_>>()?;
        Some(Num {
            int: limbs,
            frac,
            scale,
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

    /// The decimals as stored, every fraction limb (trailing zeros kept).
    pub fn all_frac_digits(&self) -> String {
        self.frac.iter().map(|l| format!("{l:09}")).collect()
    }

    /// The decimals, no trailing zero.
    pub fn frac_digits(&self) -> String {
        self.all_frac_digits().trim_end_matches('0').to_string()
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

/// [`Tok::Field`]'s flag: the field name was written `${…}`.
pub const BRACED_FIELD: u8 = 1;
/// The occurrence name was written `${…}`.
pub const BRACED_OCCURRENCE: u8 = 2;
/// The occurrence was written.
pub const QUALIFIED: u8 = 4;

/// One token. Which tokens occur in which form is CAL-42a's §2.4; the
/// codec itself accepts each token in both forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    /// `10`.
    Num(Num),
    /// `13` count, text, `00`.
    Text(Str),
    /// `16`, a flag (CAL-42b §2.3, CAL-D3 R7: a sum of [`QUALIFIED`],
    /// [`BRACED_FIELD`] and [`BRACED_OCCURRENCE`], kept as read), the
    /// length of the occurrence part, the occurrence, the field (`02 01`
    /// field, from 128 on `03 02` field), the repetition; `17` (`whole`) for a repeating field as a whole.
    Field {
        whole: bool,
        flag: u8,
        r: FieldRef,
        rep: u16,
    },
    /// `1A` count, name with its `$` signs.
    Var(Str),
    /// `05`: a Let name, `0B` count, name, `00 00`.
    Local(Str),
    /// `06`: a Let name or a custom function's parameter by position,
    /// `18` + 2 bytes (SCH-07 §2.2: parameters first, from 0).
    Slot(u16),
    /// A custom function call (SCH-07 §2.3): `flag` ([`codes::CALL_NEW`]
    /// or [`codes::CALL`]), in `06` the argument count (arguments follow
    /// last first), then the reference `14`, its length, and the
    /// function's id as a key number after its own length.
    Custom {
        flag: u8,
        count: Option<u16>,
        id: u32,
    },
    /// An operator of §2.4 ([`crate::codes::OPS`]).
    Op(u8),
    /// `¶` `24`, `True` `22`, `Pi` `97`.
    Const(u8),
    /// `06`: `Get`, `9B` + parameter code.
    Get(u8),
    /// `05`: the parameter of `Get`, `9C` + code.
    GetParam(u8),
    /// A function. In `06`, shapes B, D and E carry their 2-byte count, as
    /// does an unknown 1-byte code followed by `00`. In `05`, `Get` is
    /// `Function { code: Byte(9B), count: None }`.
    Function {
        code: Code,
        count: Option<u16>,
    },
    /// `06`: `00`, an absent argument (`If` without else, CAL-42b §2.1).
    Missing,
    /// `06`: the 2-byte word after the count of `Evaluate`.
    Word(u16),
    /// `06`: the 2-byte count of `While`'s loop bindings (see
    /// [`codes::WHILE`]).
    Count(u16),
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
    /// A function token without count.
    pub fn func(code: Code) -> Tok {
        Tok::Function { code, count: None }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
    /// Expressions open around the one being read ([`Reader::expr`]).
    depth: usize,
}

/// Expressions of the executable form nested deeper than this do not read
/// (a hostile file would exhaust the stack).
/// ponytail: a chain of more operators is refused too, though the source
/// form takes 2 000; the app reads that one only.
pub(crate) const MAX_DEPTH: usize = 200;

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
    /// A field or a custom function (CAL-42b §2.3): the length of the key
    /// with its own length, then both. BaseCraft up to 0.1.4 wrote 1 for
    /// the length of a 2- or 3-byte key too: still read.
    fn key_ref(&mut self, what: &'static str) -> Result<u32, Error> {
        let n = usize::from(self.u8()?);
        let s = self.take(n)?;
        match s.split_first() {
            Some((&l, k)) if l == 1 || usize::from(l) == k.len() => parse_key_number(k),
            _ => None,
        }
        .ok_or(Error::Malformed(what))
    }
    /// A character count: 1 byte, or `8000 | n` (CAL-42b §2.4).
    fn count(&mut self) -> Result<usize, Error> {
        let b = self.u8()?;
        Ok(match b & 0x80 {
            0 => usize::from(b),
            _ => usize::from(b & 0x7F) << 8 | usize::from(self.u8()?),
        })
    }
    /// A count, then the shortest stored text with that many UTF-16 units
    /// (and, if `terminated`, followed by `00`). Masked `Z` is `00`, so the
    /// terminator cannot be searched for.
    fn text(&mut self, terminated: bool) -> Result<Str, Error> {
        let start = self.i;
        let count = self.count()?;
        let long = self.i - start == 2;
        let rest = &self.b[self.i..];
        let (_, least) = decode_text_units(rest, count).map_err(|_| Error::Truncated)?;
        // Tags that write nothing may follow the text.
        for len in least..=rest.len().min(least + 8) {
            if terminated && rest.get(len) != Some(&0) {
                continue;
            }
            if let Ok(t) = decode_text(&rest[..len])
                && char_count(&t) == count
            {
                // The short form whenever it fits, so encode is exact.
                if long != (count >= 128) {
                    return Err(Error::Malformed("text count form"));
                }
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
    /// The count of shapes B, D and E, in `06` only.
    fn count16(&mut self, form: Form) -> Result<Option<u16>, Error> {
        match form {
            Form::Exec => Ok(Some(self.u16()?)),
            Form::Source => Ok(None),
        }
    }

    fn tok(&mut self, form: Form) -> Result<Tok, Error> {
        let b = self.u8()?;
        Ok(match b {
            0x00 if form == Form::Exec => Tok::Missing,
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
                let scale = self.u16()?;
                let mut int = Vec::with_capacity(n);
                for _ in 0..n {
                    int.push(self.u32()?);
                }
                let frac = (0..frac_limbs(scale))
                    .map(|_| self.u32())
                    .collect::<Result<Vec<_>, _>>()?;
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
                    scale,
                    exponent,
                })
            }
            0x13 => Tok::Text(self.text(true)?),
            0x16 | 0x17 => {
                let flag = self.u8()?;
                let n = usize::from(self.u8()?);
                let occurrence =
                    parse_id_value(self.take(n)?).ok_or(Error::Malformed("occurrence"))?;
                let field = self.key_ref("field key")?;
                Tok::Field {
                    whole: b == 0x17,
                    flag,
                    r: FieldRef { occurrence, field },
                    rep: self.u16()?,
                }
            }
            0x18 => Tok::Slot(self.u16()?),
            codes::CALL_NEW | codes::CALL => {
                let count = self.count16(form)?;
                self.expect(&[codes::CALL_REF], "custom function reference")?;
                Tok::Custom {
                    flag: b,
                    count,
                    id: self.key_ref("custom function id")?,
                }
            }
            0x1A => Tok::Var(self.text(false)?),
            codes::MODULE => {
                // CAL-42b §2.1 v1.2: the count is in both forms, always
                // `00 00` in `05`.
                let count = match self.u16()? {
                    n if form == Form::Exec => Some(n),
                    0 => None,
                    _ => return Err(Error::Malformed("module count in 05")),
                };
                self.expect(&[0x15], "module 15")?;
                let m = self.take(4)?;
                let module = [m[0], m[1], m[2], m[3]];
                self.expect(&[0x00], "module 00")?;
                let number = self.u8()?;
                Tok::Function {
                    code: Code::Module { module, number },
                    count,
                }
            }
            codes::VAR => {
                let rank = self.u8()?;
                Tok::Function {
                    code: Code::Var(rank),
                    count: self.count16(form)?,
                }
            }
            0xFA..=0xFE => Tok::func(Code::Fixed {
                prefix: b,
                rank: self.u8()?,
            }),
            codes::GET if form == Form::Exec => Tok::Get(self.u8()?),
            0x9C => Tok::GetParam(self.u8()?),
            codes::ASSIGN | codes::VAR_REP if form == Form::Exec => Tok::func(Code::Byte(b)),
            // `F8 00` in both forms, then in `06` the 2-byte count of the
            // initial bindings (see [`codes::WHILE`]).
            codes::WHILE => {
                self.expect(&[0], "While 00")?;
                Tok::Function {
                    code: Code::Byte(b),
                    count: self.count16(form)?,
                }
            }
            _ if codes::op(b).is_some() => Tok::Op(b),
            _ if codes::constant(b).is_some() => Tok::Const(b),
            _ => {
                // 🔸 An unknown code followed by `00` is taken as counted:
                // no other token starts with `00`.
                let known = codes::function(Code::Byte(b)).is_some();
                let counted = form == Form::Exec
                    && (codes::counted(b) || (!known && self.b.get(self.i) == Some(&0)));
                Tok::Function {
                    code: Code::Byte(b),
                    count: if counted { Some(self.u16()?) } else { None },
                }
            }
        })
    }
}

/// Writes a field or a custom function as [`Reader::key_ref`] reads it.
fn put_key_ref(out: &mut Vec<u8>, id: u32) -> Option<()> {
    let k = key_number(id)?;
    out.extend([k.len() as u8 + 1, k.len() as u8]);
    out.extend(k);
    Some(())
}

/// Decodes a whole stored form into its tokens.
pub fn decode(bytes: &[u8], form: Form) -> Result<Vec<Tok>, Error> {
    let mut r = Reader {
        b: bytes,
        i: 0,
        depth: 0,
    };
    let mut out = Vec::new();
    while r.i < bytes.len() {
        r.one(form, &mut out)?;
    }
    Ok(out)
}

impl Reader<'_> {
    /// One token and what follows it in place: `Evaluate`'s word, and for
    /// a `While` in `06` its initial bindings and its condition (read as
    /// whole expressions, to find the loop count), and its loop count.
    /// Outside a `While` decoding stays flat, so an unknown code is still
    /// read.
    fn one(&mut self, form: Form, out: &mut Vec<Tok>) -> Result<(), Error> {
        let t = self.tok(form)?;
        let code = match &t {
            Tok::Function {
                code: Code::Byte(c),
                count: Some(n),
            } => Some((*c, *n)),
            _ => None,
        };
        out.push(t);
        match code {
            Some((codes::EVALUATE, _)) => out.push(Tok::Word(self.u16()?)),
            Some((codes::WHILE, k)) => {
                for _ in 0..=k {
                    self.expr(form, out)?;
                }
                out.push(Tok::Count(self.u16()?));
            }
            _ => {}
        }
        Ok(())
    }

    /// One whole expression of `06`.
    fn expr(&mut self, form: Form, out: &mut Vec<Tok>) -> Result<(), Error> {
        if self.depth > MAX_DEPTH {
            return Err(Error::Malformed("nested too deeply"));
        }
        self.depth += 1;
        let r = self.expr_in(form, out);
        self.depth -= 1;
        r
    }

    fn expr_in(&mut self, form: Form, out: &mut Vec<Tok>) -> Result<(), Error> {
        let at = out.len();
        self.one(form, out)?;
        let n = match &out[at] {
            Tok::Function {
                code: Code::Byte(codes::WHILE),
                ..
            } => match out.last() {
                Some(Tok::Count(m)) => usize::from(*m) + 1,
                _ if form == Form::Source => 0,
                _ => return Err(Error::Malformed("While")),
            },
            t => crate::tree::operands(t, &Default::default())?,
        };
        for _ in 0..n {
            self.expr(form, out)?;
        }
        Ok(())
    }
}

fn put_text(out: &mut Vec<u8>, s: &Str, terminated: bool) -> Result<(), Error> {
    s.put_count(out)?;
    out.extend_from_slice(&s.stored);
    if terminated {
        out.push(0);
    }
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
                if n.frac.len() != frac_limbs(n.scale) {
                    return Err(Error::Malformed("fraction limbs and scale"));
                }
                out.extend_from_slice(&[0x10, 0x02]);
                let len = u16::try_from(n.int.len()).map_err(|_| Error::Unsupported("number"))?;
                out.extend_from_slice(&len.to_be_bytes());
                out.extend_from_slice(&n.scale.to_be_bytes());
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
            Tok::Field {
                whole,
                flag,
                r,
                rep,
            } => {
                let occ = id_value(r.occurrence).ok_or(Error::Unsupported("occurrence id"))?;
                out.push(if *whole { 0x17 } else { 0x16 });
                out.push(*flag);
                out.push(occ.len() as u8);
                out.extend(occ);
                put_key_ref(&mut out, r.field).ok_or(Error::Unsupported("field id"))?;
                out.extend_from_slice(&rep.to_be_bytes());
            }
            Tok::Slot(n) => {
                out.push(0x18);
                out.extend_from_slice(&n.to_be_bytes());
            }
            Tok::Custom { flag, count, id } => {
                out.push(*flag);
                if let Some(n) = count {
                    out.extend_from_slice(&n.to_be_bytes());
                }
                out.push(codes::CALL_REF);
                put_key_ref(&mut out, *id).ok_or(Error::Unsupported("custom function id"))?;
            }
            Tok::Var(s) => {
                out.push(0x1A);
                put_text(&mut out, s, false)?;
            }
            Tok::Get(c) => out.extend_from_slice(&[codes::GET, *c]),
            Tok::GetParam(c) => out.extend_from_slice(&[0x9C, *c]),
            Tok::Op(c) | Tok::Const(c) => out.push(*c),
            Tok::Missing => out.push(0x00),
            Tok::Word(w) => out.extend_from_slice(&w.to_be_bytes()),
            Tok::Count(n) => out.extend_from_slice(&n.to_be_bytes()),
            Tok::Function { code, count } => {
                let count = |out: &mut Vec<u8>| {
                    if let Some(n) = count {
                        out.extend_from_slice(&n.to_be_bytes());
                    }
                };
                match code {
                    Code::Byte(b) => {
                        out.push(*b);
                        if *b == codes::WHILE {
                            out.push(0);
                        }
                        count(&mut out);
                    }
                    Code::Fixed { prefix, rank } => out.extend_from_slice(&[*prefix, *rank]),
                    Code::Var(rank) => {
                        out.extend_from_slice(&[codes::VAR, *rank]);
                        count(&mut out);
                    }
                    Code::Module { module, number } => {
                        out.push(codes::MODULE);
                        match form {
                            Form::Exec => count(&mut out),
                            Form::Source => out.extend_from_slice(&[0, 0]),
                        }
                        out.push(0x15);
                        out.extend_from_slice(module);
                        out.extend_from_slice(&[0x00, *number]);
                    }
                }
            }
        }
    }
    Ok(out)
}
