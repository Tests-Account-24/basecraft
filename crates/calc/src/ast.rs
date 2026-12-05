//! The arguments cal01's evaluator hands to calc's own functions
//! ([`crate::bridge`]): fields not yet read, and values.

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    /// `Table::Field`, `Field`, `Field[2]`. A bare name (no table, no
    /// repetition) may also be a Let name the bridge bound, or a constant
    /// like JSONString.
    Field {
        table: Option<String>,
        name: String,
        rep: Option<Box<Expr>>,
    },
    /// A call calc builds itself (`Status` reads `Get`).
    Call { name: String, args: Vec<Expr> },
    /// `[a ; b ; c]` groups of JSONSetElement, Substitute and the
    /// Evaluate trigger fields.
    List(Vec<Expr>),
    /// An argument cal01 already evaluated.
    Value(Result<crate::Value, crate::EvalError>),
}
