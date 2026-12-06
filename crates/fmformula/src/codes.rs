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

/// The one-byte constants (CAL-42a §2.3, CAL-42b §4.3 v1.2), the same
/// token in `05` and `06`.
pub const CONSTS: &[(u8, &str)] = &[
    (0x24, "¶"),
    (0x22, "True"),
    (0x23, "False"),
    (0x97, "Pi"),
    (0xAA, "Plain"),
    (0xAB, "Bold"),
    (0xAC, "Italic"),
    (0xAD, "Underline"),
    (0xAE, "Condense"),
    (0xAF, "Extend"),
    (0xB0, "Strikethrough"),
    (0xB1, "SmallCaps"),
    (0xB2, "Superscript"),
    (0xB3, "Subscript"),
    (0xB4, "Uppercase"),
    (0xB5, "Lowercase"),
    (0xB6, "Titlecase"),
    (0xB7, "WordUnderline"),
    (0xB8, "DoubleUnderline"),
    (0xB9, "AllStyles"),
    (0xC8, "HighlightYellow"),
    // v1.3 (V22): LookupNext's directions, TextFont's scripts.
    (0xBC, "Lower"),
    (0xBD, "Higher"),
    (0xBE, "Roman"),
    (0xBF, "Greek"),
    (0xC0, "Cyrillic"),
    (0xC1, "CentralEurope"),
    (0xC2, "ShiftJIS"),
    (0xC3, "TraditionalChinese"),
    (0xC4, "SimplifiedChinese"),
    (0xC5, "OEM"),
    (0xC6, "Symbol"),
    (0xC7, "Other"),
];
pub const LOWER: u8 = 0xBC;
pub const HIGHER: u8 = 0xBD;
pub const PILCROW: u8 = 0x24;
pub const TRUE: u8 = 0x22;
pub const FALSE: u8 = 0x23;
pub const PI: u8 = 0x97;

/// The constants of shape C without argument, `FA` + rank (CAL-42b §4.3):
/// the JSON types (v1.2), the path types and `GetRecordIDsFromFoundSet`'s
/// (v1.3, V22).
pub const FIXED_CONSTS: &[(u8, &str)] = &[
    (0x01, "JSONString"),
    (0x02, "JSONNumber"),
    (0x03, "JSONObject"),
    (0x04, "JSONArray"),
    (0x05, "JSONBoolean"),
    (0x06, "JSONNull"),
    (0x07, "JSONRaw"),
    (0x08, "PosixPath"),
    (0x09, "URLPath"),
    (0x0A, "WinPath"),
    (0x0C, "ValueNumber"),
    (0x0D, "ValueNumberRanges"),
    (0x0E, "JSONStringRanges"),
    (0x0F, "ROWID"),
    (0x10, "ROWMODID"),
];

/// The `[ … ]` group of `Substitute` and `JSONSetElement` in `06`: `19`, a
/// 2-byte count, the items last first (CAL-42b v1.3 §2.7, V19).
pub const GROUP: u8 = 0x19;

/// A constant written as a word (not `¶`), case-insensitive: its token,
/// the same in `05` and `06`.
pub fn constant_named(name: &str) -> Option<crate::Tok> {
    let find = |t: &[(u8, &'static str)]| {
        t.iter()
            .find(|c| c.1.eq_ignore_ascii_case(name))
            .map(|c| c.0)
    };
    match find(CONSTS) {
        Some(PILCROW) => None,
        Some(c) => Some(crate::Tok::Const(c)),
        None => find(FIXED_CONSTS).map(|rank| {
            crate::Tok::func(Code::Fixed {
                prefix: FIXED0,
                rank,
            })
        }),
    }
}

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

/// Functions added in CAL-42b v1.2 and v1.3 (§4.3, §2.6), outside the
/// 230, with the argument counts tried (`JSONUniqueValues`: 2 or 3;
/// `JSONRemoveValues`: 3 or 4).
#[rustfmt::skip]
pub const ADDED: &[Func] = &[
    Func { name: "JSONValueExists", category: "JSON", code: Code::Fixed { prefix: 0xFD, rank: 0x05 }, shape: Shape::C, arity: 3, reversed: false, whole: 0x00 },
    Func { name: "JSONAnyValuesExist", category: "JSON", code: Code::Fixed { prefix: 0xFD, rank: 0x07 }, shape: Shape::C, arity: 3, reversed: false, whole: 0x00 },
    Func { name: "JSONUniqueValues", category: "JSON", code: Code::Var(0x0D), shape: Shape::D, arity: 2, reversed: true, whole: 0x00 },
    Func { name: "JSONValueCount", category: "JSON", code: Code::Fixed { prefix: 0xFD, rank: 0x06 }, shape: Shape::C, arity: 3, reversed: false, whole: 0x00 },
    Func { name: "JSONRemoveValues", category: "JSON", code: Code::Var(0x0E), shape: Shape::D, arity: 3, reversed: true, whole: 0x00 },
];

/// A function also written without parentheses, with no argument:
/// `WindowNames` (v1.3 §2.7, V20), and those without parameters.
pub fn bare(f: &Func) -> bool {
    f.arity == 0 || f.name == "WindowNames"
}

/// The functions of CAL-42b §4.1, then [`ADDED`].
pub fn all_functions() -> impl Iterator<Item = &'static Func> {
    FUNCS.iter().chain(ADDED)
}

pub const FIXED0: u8 = 0xFA;
pub const VAR: u8 = 0xF9;
pub const MODULE: u8 = 0x1D;

pub const IF: u8 = 0x4B;
pub const CASE: u8 = 0x4C;
pub const CHOOSE: u8 = 0x4D;
pub const LIST: u8 = 0x87;
pub const LET: u8 = 0xDF;
pub const LOOKUP: u8 = 0xE0;
/// Its field is whole too (CAL-42b v1.3 §4.3: `E1 0002 BC 17 …`).
pub const LOOKUP_NEXT: u8 = 0xE1;
/// `Get`: not one of the 230 (§2.2); `9B` + parameter in `06`.
pub const GET: u8 = 0x9B;
pub const GET_REPETITION: u8 = 0x89;
pub const SET_PRECISION: u8 = 0x3D;
/// `Evaluate`: the count, then a second 2-byte word (🔸 `0000` observed),
/// kept as [`crate::Tok::Word`].
pub const EVALUATE: u8 = 0xDC;
/// `GetField`: 🔸 its count is the arguments after the first, as `Choose`.
pub const GET_FIELD: u8 = 0xDD;
/// `While` (CAL-42b §2.1, corrected in v1.3): in `06` `F8 00`, the 2-byte
/// count of the initial bindings, the bindings, the condition, the 2-byte
/// count of the loop bindings ([`crate::Tok::Count`]), the loop bindings,
/// the result; in `05` `F8 00`.
pub const WHILE: u8 = 0xF8;
/// `06`: the assignment of a `Let` / `While` binding, `E3` value
/// repetition target (CAL-42a §2.3 v1.2).
pub const ASSIGN: u8 = 0xE3;
/// `06`: a variable's repetition, `E4` repetition variable.
pub const VAR_REP: u8 = 0xE4;
/// `GetAsNumber`, also the unary plus in `06` (CAL-42a §2.4 v1.2).
pub const GET_AS_NUMBER: u8 = 0x68;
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
    all_functions().find(|f| f.code == c)
}

/// A function by name, case-insensitive.
pub fn function_named(name: &str) -> Option<&'static Func> {
    all_functions().find(|f| f.name.eq_ignore_ascii_case(name))
}

/// The name shown for a function code (`Get` included).
pub fn function_name(c: Code) -> Option<&'static str> {
    match c {
        Code::Byte(GET) => Some("Get"),
        Code::Fixed {
            prefix: FIXED0,
            rank,
        } if function(c).is_none() => FIXED_CONSTS.iter().find(|t| t.0 == rank).map(|t| t.1),
        _ => function(c).map(|f| f.name),
    }
}

/// Shape B codes and [`GROUP`], followed by a count in `06`.
pub fn counted(b: u8) -> bool {
    b == GROUP || function(Code::Byte(b)).is_some_and(|f| f.shape == Shape::B)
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
