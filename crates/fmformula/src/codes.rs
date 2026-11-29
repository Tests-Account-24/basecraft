//! The codes CAL-42a gives (§2.3–§2.5). The rest is CAL-42b.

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

/// How many operands a function takes in `06`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arity {
    Fixed(usize),
    /// A 2-byte count follows the code.
    Counted,
}

/// The functions of §2.5, by code, with their canonical (English) name.
pub const FUNCTIONS: &[(u8, &str, Arity)] = &[
    (0x2D, "Abs", Arity::Fixed(1)),
    (0x57, "Left", Arity::Fixed(2)),
    (0x4B, "If", Arity::Fixed(3)),
    (0x4C, "Case", Arity::Counted),
    (0x87, "List", Arity::Counted),
    (0xDF, "Let", Arity::Counted),
    (0x9B, "Get", Arity::Fixed(0)),
    (0x89, "GetRepetition", Arity::Fixed(2)),
    (0x70, "Date", Arity::Fixed(3)),
    (0x7D, "Time", Arity::Fixed(3)),
    (0x7E, "Timestamp", Arity::Fixed(2)),
    (0x3D, "SetPrecision", Arity::Fixed(2)),
];

pub const CASE: u8 = 0x4C;
pub const LIST: u8 = 0x87;
pub const LET: u8 = 0xDF;
pub const GET: u8 = 0x9B;
pub const GET_REPETITION: u8 = 0x89;
pub const SET_PRECISION: u8 = 0x3D;

/// `Get` parameters (§2.5).
pub const GET_PARAMS: &[(u8, &str)] = &[(0x25, "RecordID"), (0x65, "UUID")];

pub fn op(c: u8) -> Option<&'static str> {
    OPS.iter().find(|o| o.0 == c).map(|o| o.1)
}

pub fn constant(c: u8) -> Option<&'static str> {
    CONSTS.iter().find(|o| o.0 == c).map(|o| o.1)
}

pub fn function(c: u8) -> Option<(&'static str, Arity)> {
    FUNCTIONS.iter().find(|f| f.0 == c).map(|f| (f.1, f.2))
}

/// A function's code by name, case-insensitive.
pub fn function_code(name: &str) -> Option<(u8, &'static str)> {
    FUNCTIONS
        .iter()
        .find(|f| f.1.eq_ignore_ascii_case(name))
        .map(|f| (f.0, f.1))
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
        0x50 => B::Concat,
        0x25 => B::Add,
        0x26 => B::Sub,
        0x27 => B::Mul,
        0x28 => B::Div,
        0x29 => B::Pow,
        _ => return None,
    })
}
