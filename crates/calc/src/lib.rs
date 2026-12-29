//! FileMaker calculation language: formulas are read by the clean-room
//! parser of CAL-01 (`cal01`, see [`parser`]) and run by this evaluator.
//!
//! ```
//! let mut ctx = calc::MemoryContext::default();
//! assert_eq!(calc::eval_text("Left ( \"Hello\" ; 2 )", &mut ctx), "He");
//! ```

pub mod ast;
mod bridge;
pub mod collate;
pub mod error;
pub mod eval;
pub mod functions;
pub mod num;
pub mod parser;
pub mod schema;
pub mod value;

pub use ast::Expr;
pub use bridge::{Held, MOST_HELD, held, hold, with_stack};
pub use error::{EvalError, ParseError};
pub use eval::{Context, CustomFunction, Evaluator, MemoryContext};
pub use parser::{parse, parse_in, parse_with};
pub use value::Locale;
pub use value::Value;

/// Parses and evaluates `src`.
/// The formula is read in the context's [`Context::formula_locale`].
pub fn evaluate(src: &str, ctx: &mut dyn Context) -> Result<Value, EvalError> {
    evaluate_with_code(src, ctx).map(|(v, _)| v)
}

/// Like [`evaluate`], with the code EvaluationError would report for a
/// result (0, or an error a function absorbed: `Count ( 1 ; 1/0 )` is 1
/// with error 15).
pub fn evaluate_with_code(src: &str, ctx: &mut dyn Context) -> Result<(Value, u32), EvalError> {
    let e = parser::parse_stored_cached(
        src,
        &|n| ctx.custom_function(n).map(|f| f.params.len()),
        ctx.formula_locale(),
    )?;
    bridge::run(&e, ctx)
}

/// The result as FileMaker displays it: text, or `?` on any error.
pub fn eval_text(src: &str, ctx: &mut dyn Context) -> String {
    evaluate(src, ctx)
        .map(|v| v.to_text())
        .unwrap_or_else(|_| "?".into())
}

#[cfg(test)]
mod host_tests;
#[cfg(test)]
mod tests;
