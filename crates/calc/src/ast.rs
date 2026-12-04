//! The syntax tree calc's evaluator runs, built from cal01's parse
//! ([`crate::parser`]).

use crate::num::Num;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(Num),
    Text(String),
    /// `Table::Field`, `Field`, `Field[2]`. A bare name (no table, no
    /// repetition) may also be a Let variable or a constant like JSONString;
    /// the evaluator decides.
    Field {
        table: Option<String>,
        name: String,
        rep: Option<Box<Expr>>,
    },
    /// `$local` or `$$global`; `name` keeps the dollar signs.
    Var {
        name: String,
        rep: Option<Box<Expr>>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
    /// `[a ; b ; c]` as used by Let, While and Substitute.
    List(Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// An argument cal01 already evaluated ([`crate::bridge`]).
    Value(Result<crate::Value, crate::EvalError>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Plus,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Xor,
}
