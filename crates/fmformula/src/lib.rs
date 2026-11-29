//! Clean-room CAL-42a v1.0: the stored forms of a formula.
//!
//! - [`token`]: the tokens of the source form `05` and of the executable
//!   form `06`, decoded and re-encoded byte for byte ([`decode`],
//!   [`encode`]); an unknown function code is kept as
//!   [`Tok::Function`].
//! - [`tree`]: `06` as a prefix tree ([`parse_exec`]); an unknown code
//!   stays a [`Node`] with its operands.
//! - [`expr`]: `06` ↔ cal01's [`cal01::Expr`] ([`to_expr`],
//!   [`exec_tokens`]) and an `Expr` as `05` tokens ([`source_tokens`]).
//! - [`source`]: formula text ↔ `05` ([`lex_source`], [`source_text`])
//!   and [`compile`]: text → both forms, `06` through cal01's parser.
//! - [`node`]: the formula node `t/03/05/f/05` (keys `04`, `05`, `06`).
//!
//! Names never appear in a stored formula (§2.6): every conversion takes a
//! [`Names`] resolver. Choices where the spec is silent are marked 🔸.

pub mod codes;
pub mod expr;
pub mod node;
pub mod source;
pub mod token;
pub mod tree;

pub use expr::{exec_tokens, source_tokens, to_expr};
pub use node::{Formula, formula_path, read_formula, write_formula};
pub use source::{Compiled, compile, lex_source, source_expr, source_text};
pub use token::{FieldRef, Form, Num, Str, Tok, decode, encode};
pub use tree::{Node, arity_hints, let_names, parse_exec};

use std::fmt;

/// Why a formula could not be read, converted or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes end inside a token or an expression.
    Truncated,
    /// The bytes are no valid token or expression.
    Malformed(&'static str),
    /// Valid, but outside what CAL-42a describes (CAL-42b codes, a `While`,
    /// more than 18 decimals …).
    Unsupported(&'static str),
    /// A function code whose operand count or name is unknown (CAL-42b).
    UnknownFunction(u8),
    /// An identifier the resolver has no name for, or a name it has no
    /// identifier for.
    Unresolved(String),
    /// cal01 refused the formula text.
    Syntax(cal01::SyntaxError),
    /// The file could not be read or changed.
    Store(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Truncated => f.write_str("formula truncated"),
            Error::Malformed(w) => write!(f, "malformed formula: {w}"),
            Error::Unsupported(w) => write!(f, "unsupported: {w}"),
            Error::UnknownFunction(c) => write!(f, "unknown function code {c:02X}"),
            Error::Unresolved(n) => write!(f, "unresolved name or id: {n}"),
            Error::Syntax(e) => write!(f, "syntax error {}", e.code),
            Error::Store(e) => write!(f, "store: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// Identifiers ↔ names of the file's fields and table occurrences.
pub trait Names {
    /// The occurrence the formula is evaluated from (key `04`): its fields
    /// are written unqualified.
    fn context(&self) -> u32;
    fn occurrence_name(&self, occurrence: u32) -> Option<String>;
    fn field_name(&self, r: FieldRef) -> Option<String>;
    /// `table` is `None` for the context occurrence; names match
    /// case-insensitively (CAL-01 §2.1).
    fn field_id(&self, table: Option<&str>, name: &str) -> Option<FieldRef>;
}

/// A [`Names`] from lists, enough for tests and small callers.
#[derive(Clone, Debug, Default)]
pub struct NameTable {
    pub context: u32,
    pub occurrences: Vec<(u32, String)>,
    /// `(occurrence, field, name)`.
    pub fields: Vec<(u32, u32, String)>,
}

impl Names for NameTable {
    fn context(&self) -> u32 {
        self.context
    }
    fn occurrence_name(&self, occurrence: u32) -> Option<String> {
        let o = self.occurrences.iter().find(|o| o.0 == occurrence)?;
        Some(o.1.clone())
    }
    fn field_name(&self, r: FieldRef) -> Option<String> {
        let f = self
            .fields
            .iter()
            .find(|f| (f.0, f.1) == (r.occurrence, r.field))?;
        Some(f.2.clone())
    }
    fn field_id(&self, table: Option<&str>, name: &str) -> Option<FieldRef> {
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let occurrence = match table {
            None => self.context,
            Some(t) => self.occurrences.iter().find(|o| same(&o.1, t))?.0,
        };
        let f = self
            .fields
            .iter()
            .find(|f| f.0 == occurrence && same(&f.2, name))?;
        Some(FieldRef {
            occurrence,
            field: f.1,
        })
    }
}
