//! The codes of CAL-42a (§2.3–§2.4) and CAL-42b (§4, transcribed by
//! `gen/gen_codes.py` into [`crate::codes_table`]).

/// Operators (§2.4), with their display. `26` is binary minus in `06`
/// and any minus in `05`; `2C` is unary minus (`06`).
pub const OPS: &[(u8, &str)] = &[
    (0x25, "+"),
    (0x26, "-"),
    (0x2C, "-"),
    (0x27, "*"),
    (0x28, "/"),
    (0x29, "^"),
    (0x50, "&"),
    (0x44, "="),
    (0x46, "≠"),
    (0x41, "<"),
    (0x49, ">"),
    (0x43, "≤"),
    (0x48, "≥"),
    // CAL-42a §2.4 v1.1: the ASCII spellings have tokens of their own.
    (0x42, "<="),
    (0x47, ">="),
    (0x45, "<>"),
    (0x1F, "and"),
    (0x20, "or"),
    (0x21, "xor"),
    (0x1E, "not"),
];

pub const NEG: u8 = 0x2C;
pub const NOT: u8 = 0x1E;

/// `¶`, `True`, `Pi`.
pub const CONSTS: &[(u8, &str)] = &[(0x24, "¶"), (0x22, "True"), (0x97, "Pi")];
pub const PILCROW: u8 = 0x24;
pub const TRUE: u8 = 0x22;
pub const PI: u8 = 0x97;

/// A function's code (CAL-42b §2.1). In `06`, shapes B, D and E add a
/// 2-byte count ([`crate::Tok::Function`]); 🔸 `05` holds the code alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Code {
    /// Shapes A and B: one byte.
    Byte(u8),
    /// Shape C: `FA`–`FE` (0 to 4 arguments), then a rank.
    Fixed { prefix: u8, rank: u8 },
    /// Shape D: `F9`, then a rank.
    Var(u8),
    /// Shape E: `1D` (count) `15`, a 4-letter module, `00`, a number.
    Module { module: [u8; 4], number: u8 },
}

impl Code {
    /// The number of arguments a shape C prefix fixes.
    pub fn fixed_arity(self) -> Option<usize> {
        match self {
            Code::Fixed { prefix, .. } => Some(usize::from(prefix - FIXED0)),
            _ => None,
        }
    }
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Code::Byte(b) => write!(f, "{b:02X}"),
            Code::Fixed { prefix, rank } => write!(f, "{prefix:02X} {rank:02X}"),
            Code::Var(r) => write!(f, "F9 {r:02X}"),
            Code::Module { module, number } => {
                write!(f, "1D {} {number:02X}", String::from_utf8_lossy(module))
            }
        }
    }
}

/// The five shapes of CAL-42b §2.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// One byte, a fixed number of arguments.
    A,
    /// One byte and a 2-byte count.
    B,
    /// `FA`–`FE` + rank, 0 to 4 arguments.
    C,
    /// `F9` + rank + count.
    D,
    /// External module.
    E,
}

/// One function of the CAL-42b table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Func {
    /// The canonical (English) name, as cal01 holds it.
    pub name: &'static str,
    pub category: &'static str,
    pub code: Code,
    pub shape: Shape,
    /// Arguments of the smallest accepted call (CAL-42b §3): exact for
    /// shapes A and C (except `If`: 2 or 3), a minimum otherwise.
    pub arity: usize,
    /// `06` holds the arguments last first.
    pub reversed: bool,
    /// Bit *i*: argument *i* is a reference to the whole field (`17`);
    /// `0xFF`: every argument.
    pub whole: u8,
}

impl Func {
    pub fn whole_arg(&self, i: usize) -> bool {
        self.whole == 0xFF || (i < 8 && self.whole & (1 << i) != 0)
    }
}

pub use crate::codes_table::{FUNCS, GET_PARAMS};

pub const FIXED0: u8 = 0xFA;
pub const VAR: u8 = 0xF9;
pub const MODULE: u8 = 0x1D;

pub const IF: u8 = 0x4B;
pub const CASE: u8 = 0x4C;
pub const CHOOSE: u8 = 0x4D;
pub const LIST: u8 = 0x87;
pub const LET: u8 = 0xDF;
/// `Get`: not one of the 230 (§2.2); `9B` + parameter in `06`.
pub const GET: u8 = 0x9B;
pub const GET_REPETITION: u8 = 0x89;
pub const SET_PRECISION: u8 = 0x3D;
/// `Evaluate`: the count, then a second 2-byte word (🔸 `0000` observed),
/// kept as [`crate::Tok::Word`].
pub const EVALUATE: u8 = 0xDC;
/// `GetField`: 🔸 its count is the arguments after the first, as `Choose`.
pub const GET_FIELD: u8 = 0xDD;
/// `While`: 🔸 layout uncertain (§2.1); kept as tokens, not as a tree.
pub const WHILE: u8 = 0xF8;
/// A custom function call (SCH-07 §2.3 v1.1): the source form always, and
/// the executable form for a call nested in another expression.
pub const CALL_NEW: u8 = 0x1B;
/// A custom function call in `06` in final position (the formula's result).
/// Both evaluate alike.
pub const CALL: u8 = 0x1C;
/// The function reference after [`CALL`] / [`CALL_NEW`].
pub const CALL_REF: u8 = 0x14;

pub fn op(c: u8) -> Option<&'static str> {
    OPS.iter().find(|o| o.0 == c).map(|o| o.1)
}

pub fn constant(c: u8) -> Option<&'static str> {
    CONSTS.iter().find(|o| o.0 == c).map(|o| o.1)
}

/// A function by code. `Get` (`9B`) is not in the table: see [`GET`].
pub fn function(c: Code) -> Option<&'static Func> {
    FUNCS.iter().find(|f| f.code == c)
}

/// A function by name, case-insensitive.
pub fn function_named(name: &str) -> Option<&'static Func> {
    FUNCS.iter().find(|f| f.name.eq_ignore_ascii_case(name))
}

/// The name shown for a function code (`Get` included).
pub fn function_name(c: Code) -> Option<&'static str> {
    match c {
        Code::Byte(GET) => Some("Get"),
        _ => function(c).map(|f| f.name),
    }
}

/// Shape B codes, followed by a count in `06`.
pub fn counted(b: u8) -> bool {
    function(Code::Byte(b)).is_some_and(|f| f.shape == Shape::B)
}

pub fn get_param(c: u8) -> Option<&'static str> {
    GET_PARAMS.iter().find(|p| p.0 == c).map(|p| p.1)
}

pub fn get_code(name: &str) -> Option<u8> {
    GET_PARAMS
        .iter()
        .find(|p| p.1.eq_ignore_ascii_case(name))
        .map(|p| p.0)
}

/// The binary operator code of a cal01 operator.
pub fn binop_code(op: cal01::BinOp) -> u8 {
    use cal01::{BinOp as B, Cmp as C};
    match op {
        B::Or => 0x20,
        B::Xor => 0x21,
        B::And => 0x1F,
        B::Cmp(C::Eq) => 0x44,
        B::Cmp(C::Ne) => 0x46,
        B::Cmp(C::Lt) => 0x41,
        B::Cmp(C::Gt) => 0x49,
        B::Cmp(C::Le) => 0x43,
        B::Cmp(C::Ge) => 0x48,
        B::Cmp(C::NeAscii) => 0x45,
        B::Cmp(C::LeAscii) => 0x42,
        B::Cmp(C::GeAscii) => 0x47,
        B::Concat => 0x50,
        B::Add => 0x25,
        B::Sub => 0x26,
        B::Mul => 0x27,
        B::Div => 0x28,
        B::Pow => 0x29,
    }
}

/// The cal01 operator of a binary operator code.
pub fn binop(c: u8) -> Option<cal01::BinOp> {
    use cal01::{BinOp as B, Cmp as C};
    Some(match c {
        0x20 => B::Or,
        0x21 => B::Xor,
        0x1F => B::And,
        0x44 => B::Cmp(C::Eq),
        0x46 => B::Cmp(C::Ne),
        0x41 => B::Cmp(C::Lt),
        0x49 => B::Cmp(C::Gt),
        0x43 => B::Cmp(C::Le),
        0x48 => B::Cmp(C::Ge),
        0x45 => B::Cmp(C::NeAscii),
        0x42 => B::Cmp(C::LeAscii),
        0x47 => B::Cmp(C::GeAscii),
        0x50 => B::Concat,
        0x25 => B::Add,
        0x26 => B::Sub,
        0x27 => B::Mul,
        0x28 => B::Div,
        0x29 => B::Pow,
        _ => return None,
    })
}
