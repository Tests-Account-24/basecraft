//! Calculations stored in a file. A calculation node holds key 4 (the
//! context table occurrence), key 5 (the source form `05`, which keeps the
//! formatting) and key 6 (the executable form `06`).
//!
//! The clean-room codec of CAL-42a and CAL-42b (`fmformula`) reads and
//! writes `05`: [`decompile`] shows it as text, [`compile`] checks a
//! formula with cal01's parser (its error codes and alert texts) and writes
//! it. fmp12's earlier codec (`calc_legacy`, `calc_compile`) stays for what
//! the clean one does not cover or writes otherwise than FileMaker, each
//! case found in FileMaker's own files (`tests/fixtures/compiled.tsv`, the
//! starter templates):
//!
//! - reading: `While`, the constants and functions CAL-42b §4 does not list
//!   (`Bold`, `JSONString`, `False`, `JSONValueExists`, …), plug-in and
//!   design functions in FileMaker's form `1D 00 00 15` (CAL-42b: `1D 15`),
//!   numbers of 17 or 18 decimals (FileMaker adds a group for two guard
//!   digits);
//! - writing `05`: the same, a `//` comment, which FileMaker 26 ends with
//!   its line break (CAL-42a: the break is a blank of its own), and every
//!   formula fmformula or cal01 refuses but FileMaker accepts (`True`,
//!   `Location ( 1 )`, `Lookup` of an unrelated occurrence, `Let` on a `$`
//!   variable, `$x[2]`, unary `+`, `Furigana ( t )` …);
//! - writing `06`, always: cal01's tree loses what FileMaker's `06` keeps
//!   (`¶` as `24`, the `[ … ]` groups of `Case` and `Let`, `Evaluate`'s
//!   argument order, a Let slot repeated after `E3`, a comment-only
//!   formula as `00`, the stored bytes of a text), so [`compiled`] derives
//!   it from `05` with the earlier compiler.
//!
//! fmp12 names an occurrence `128 + n` (`03 D0 hi lo`); fmformula by the
//! key number of `D0 hi lo` ([`occ`], [`to_of`]).

use crate::graph::to_ref;
use fmformula::{Error, FieldRef, Form, Str, Tok};

/// Resolves names referenced by a calculation.
pub trait Names {
    /// Field name of `field` in the base table behind table occurrence `to`.
    fn field(&self, to: u32, field: u32) -> Option<String>;
    /// Name of table occurrence `to`.
    fn occurrence(&self, to: u32) -> Option<String>;
    /// Name of custom function `id` (File › Manage › Custom Functions).
    fn custom_function(&self, id: u32) -> Option<String> {
        let _ = id;
        None
    }
}

/// Names a calculation can refer to.
pub trait Resolve {
    /// Table occurrences: (id, name).
    fn occurrences(&self) -> Vec<(u32, String)>;
    /// Fields (id, name) of the base table behind occurrence `to`.
    fn fields(&self, to: u32) -> Vec<(u32, String)>;
    /// Custom functions: (id, name, parameter count).
    fn custom_functions(&self) -> Vec<(u32, String, usize)> {
        Vec::new()
    }
}

/// Keys 5 and 6 of a calculation node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compiled {
    pub tokens: Vec<u8>,
    pub compiled: Vec<u8>,
    /// Fields referred to: (table occurrence, field id).
    pub fields: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    /// Character offset in the source.
    pub at: usize,
    pub message: String,
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (at character {})", self.message, self.at)
    }
}

impl std::error::Error for CompileError {}

/// A source form [`decompile`] cannot read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalcError(pub Error);

impl std::fmt::Display for CalcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "calculation: {}", self.0)
    }
}

impl std::error::Error for CalcError {}

/// fmformula's id of occurrence `to`.
fn occ(to: u32) -> u32 {
    if to == 0 {
        0
    } else {
        crate::valuelists::occ(to)
    }
}

/// The occurrence `to` of fmformula's id.
fn to_of(id: u32) -> u32 {
    fmstore::tables::key_number(id)
        .and_then(|k| to_ref(&[&[3][..], &k].concat()))
        .unwrap_or(0)
}

fn compile_error(src: &str, e: Error) -> CompileError {
    match e {
        Error::Syntax(s) => CompileError {
            at: src.get(..s.span.start).map_or(0, |p| p.chars().count()),
            message: s
                .message()
                .map_or_else(|| format!("syntax error {}", s.code), str::to_string),
        },
        Error::Unresolved(n) => CompileError {
            at: src.find(&n).map_or(0, |p| src[..p].chars().count()),
            message: format!("unknown name {n:?}"),
        },
        e => CompileError {
            at: 0,
            message: e.to_string(),
        },
    }
}

/// [`Names`] as fmformula's, for display: what the file no longer has
/// shows as FileMaker shows it.
struct Shown<'a> {
    names: &'a dyn Names,
    context: u32,
}

impl fmformula::Names for Shown<'_> {
    fn context(&self) -> u32 {
        occ(self.context)
    }
    fn occurrence_name(&self, o: u32) -> Option<String> {
        Some(
            self.names
                .occurrence(to_of(o))
                .unwrap_or_else(|| "<Table Missing>".into()),
        )
    }
    fn field_name(&self, r: FieldRef) -> Option<String> {
        Some(
            self.names
                .field(to_of(r.occurrence), r.field)
                .unwrap_or_else(|| "<Field Missing>".into()),
        )
    }
    fn field_id(&self, _: Option<&str>, _: &str) -> Option<FieldRef> {
        None
    }
    fn custom_function_name(&self, id: u32) -> Option<String> {
        Some(
            self.names
                .custom_function(id)
                .unwrap_or_else(|| "<Function Missing>".into()),
        )
    }
}

/// [`Resolve`] as fmformula's, for compiling.
struct Typed<'a> {
    names: &'a dyn Resolve,
    occurrences: Vec<(u32, String)>,
    context: u32,
    params: &'a [String],
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl fmformula::Names for Typed<'_> {
    fn context(&self) -> u32 {
        occ(self.context)
    }
    fn occurrence_name(&self, o: u32) -> Option<String> {
        let to = to_of(o);
        Some(self.occurrences.iter().find(|t| t.0 == to)?.1.clone())
    }
    fn field_name(&self, r: FieldRef) -> Option<String> {
        let fields = self.names.fields(to_of(r.occurrence));
        Some(fields.into_iter().find(|f| f.0 == r.field)?.1)
    }
    fn field_id(&self, table: Option<&str>, name: &str) -> Option<FieldRef> {
        let to = match table {
            None if self.context == 0 => return None,
            None => self.context,
            Some(t) => self.occurrences.iter().find(|o| same(&o.1, t))?.0,
        };
        let field = self
            .names
            .fields(to)
            .into_iter()
            .find(|f| same(&f.1, name))?
            .0;
        Some(FieldRef {
            occurrence: occ(to),
            field,
        })
    }
    fn custom_function_id(&self, name: &str) -> Option<(u32, usize)> {
        let fs = self.names.custom_functions();
        let f = fs.into_iter().find(|f| same(&f.1, name))?;
        Some((f.0, f.2))
    }
    fn custom_function_name(&self, id: u32) -> Option<String> {
        let fs = self.names.custom_functions();
        Some(fs.into_iter().find(|f| f.0 == id)?.1)
    }
    fn parameters(&self) -> Vec<String> {
        self.params.to_vec()
    }
}

/// The en-US syntax stored formulas are shown and typed in.
fn loc() -> &'static cal01::LocaleElements {
    fmlocale::en_us()
}

/// `and`, `or`, `xor` and `not` are words: without a blank around them
/// (a stream written without trivia) `2or$i` would read as one name
/// (CAL-01 §2.1).
fn spaced(toks: Vec<Tok>) -> Vec<Tok> {
    let keyword = |t: &Tok| matches!(t, Tok::Op(0x1E..=0x21));
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    for (i, t) in toks.iter().enumerate() {
        if keyword(t) {
            if out.last().is_some_and(|p| !p.is_trivia()) {
                out.push(Tok::Space(Str::new(" ")));
            }
            out.push(t.clone());
            if toks.get(i + 1).is_some_and(|n| !n.is_trivia()) {
                out.push(Tok::Space(Str::new(" ")));
            }
        } else {
            out.push(t.clone());
        }
    }
    out
}

/// Decompiles a source form. `context` is the calculation's table occurrence.
pub fn decompile(b: &[u8], context: u32, names: &dyn Names) -> Result<String, CalcError> {
    let clean = fmformula::decode(b, Form::Source)
        .and_then(|t| fmformula::source_text(&spaced(t), loc(), &Shown { names, context }));
    // A form outside CAL-42a/b: the earlier reader (module docs).
    clean.or_else(|e| crate::calc_legacy::decompile(b, context, names).map_err(|_| CalcError(e)))
}

/// Compiles `src` for a calculation evaluated from occurrence `context`
/// (0 for scripts and layouts: every field is then written `TO::Field`).
pub fn compile(src: &str, context: u32, names: &dyn Resolve) -> Result<Compiled, CompileError> {
    compile_with(src, context, &[], names)
}

/// Compiles the calculation of a custom function with parameters
/// `params`: a parameter is written like a Let variable (`0B` name in key
/// 5, `18 slot` in key 6), numbered from 0 in order. No context: fields
/// are written `TO::Field`.
pub fn compile_function(
    src: &str,
    params: &[String],
    names: &dyn Resolve,
) -> Result<Compiled, CompileError> {
    compile_with(src, 0, params, names)
}

fn compile_with(
    src: &str,
    context: u32,
    params: &[String],
    names: &dyn Resolve,
) -> Result<Compiled, CompileError> {
    if src.trim().is_empty() {
        return Err(CompileError {
            at: 0,
            message: "empty calculation".into(),
        });
    }
    let typed = Typed {
        names,
        occurrences: names.occurrences(),
        context,
        params,
    };
    let clean = fmformula::compile(src, loc(), &typed);
    let tokens = match &clean {
        Ok(c) if !legacy_source(&c.source) => c.source.clone(),
        // FileMaker accepts or writes it otherwise (module docs); when
        // both refuse, cal01's error.
        _ => {
            return crate::calc_legacy::compile_with(src, context, params, names)
                .map_err(|old| clean.err().map_or(old, |e| compile_error(src, e)));
        }
    };
    let toks = fmformula::decode(&tokens, Form::Source).map_err(|e| compile_error(src, e))?;
    let mut fields: Vec<(u32, u32)> = toks
        .iter()
        .filter_map(|t| match t {
            Tok::Field { r, .. } => Some((to_of(r.occurrence), r.field)),
            _ => None,
        })
        .collect();
    fields.sort_unstable();
    fields.dedup();
    Ok(Compiled {
        compiled: crate::calc_legacy::compiled(&tokens, params)?,
        tokens,
        fields,
    })
}

/// Whether fmformula writes `05` otherwise than FileMaker: a `//`
/// comment, a module function, a number whose decimals FileMaker stores
/// with two guard digits (module docs).
fn legacy_source(source: &[u8]) -> bool {
    let Ok(toks) = fmformula::decode(source, Form::Source) else {
        return true;
    };
    toks.iter().any(|t| match t {
        Tok::Line(_) => true,
        Tok::Function {
            code: fmformula::Code::Module { .. },
            ..
        } => true,
        Tok::Num(n) => {
            let l = usize::from(n.scale);
            (l + 2).div_ceil(9) != l.div_ceil(9)
        }
        _ => false,
    })
}

/// Key 6 of a stored source form (key 5), by the earlier compiler (module
/// docs). Scripts keep only key 5 in memory ([`crate::scripts::Calc`]);
/// the writer derives key 6 with this.
pub fn compiled(tokens: &[u8]) -> Result<Vec<u8>, CompileError> {
    crate::calc_legacy::compiled(tokens, &[])
}

/// The text of a source form that is one text constant.
pub(crate) fn literal(tokens: &[u8]) -> Option<String> {
    match fmformula::decode(tokens, Form::Source).ok()?.as_slice() {
        [Tok::Text(s)] => Some(s.as_str().to_string()),
        _ => None,
    }
}

/// Every function name the compiler knows, and every `Get` parameter,
/// sorted (for a calculation editor's function list).
pub fn function_names() -> (Vec<&'static str>, Vec<&'static str>) {
    let mut f: Vec<&str> = fmformula::codes_table::FUNCS
        .iter()
        .map(|f| f.name)
        .filter(|n| *n != "Get")
        .collect();
    f.sort_unstable_by_key(|n| n.to_lowercase());
    f.dedup();
    let mut g: Vec<&str> = fmformula::codes_table::GET_PARAMS
        .iter()
        .map(|(_, n)| *n)
        .collect();
    g.sort_unstable_by_key(|n| n.to_lowercase());
    (f, g)
}

/// The names of a file's schema, for [`decompile`] and [`compile`].
#[derive(Debug, Clone, Default)]
pub struct FileNames {
    pub tables: Vec<crate::schema::Table>,
    pub occurrences: Vec<crate::graph::TableOccurrence>,
    /// Custom functions: (id, name, parameter count).
    pub custom_functions: Vec<(u32, String, usize)>,
}

impl FileNames {
    pub fn load(file: &crate::File) -> Result<Self, crate::Error> {
        Ok(FileNames {
            tables: crate::schema::tables(file)?,
            occurrences: crate::graph::table_occurrences(file)?,
            custom_functions: crate::custom_functions::read(file)?
                .into_iter()
                .filter(|f| f.kind == crate::custom_functions::Kind::Function)
                .map(|f| (f.id, f.name, f.params.len()))
                .collect(),
        })
    }

    fn table(&self, to: u32) -> Option<&crate::schema::Table> {
        let bt = self.occurrences.iter().find(|t| t.id == to)?.base_table;
        self.tables.iter().find(|t| t.id == bt)
    }
}

impl Names for FileNames {
    fn field(&self, to: u32, field: u32) -> Option<String> {
        Some(self.table(to)?.fields.get(&field)?.name.clone())
    }
    fn occurrence(&self, to: u32) -> Option<String> {
        Some(self.occurrences.iter().find(|t| t.id == to)?.name.clone())
    }
    fn custom_function(&self, id: u32) -> Option<String> {
        let (_, n, _) = self.custom_functions.iter().find(|f| f.0 == id)?;
        Some(n.clone())
    }
}

impl Resolve for FileNames {
    fn occurrences(&self) -> Vec<(u32, String)> {
        self.occurrences
            .iter()
            .map(|t| (t.id, t.name.clone()))
            .collect()
    }
    fn fields(&self, to: u32) -> Vec<(u32, String)> {
        self.table(to).map_or_else(Vec::new, |t| {
            t.fields.iter().map(|(i, f)| (*i, f.name.clone())).collect()
        })
    }
    fn custom_functions(&self) -> Vec<(u32, String, usize)> {
        self.custom_functions.clone()
    }
}

/// Context table occurrence of a calculation node (key 4), when it is a TO.
pub fn context(key4: &[u8]) -> Option<u32> {
    to_ref(key4)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct N;
    impl Names for N {
        fn field(&self, _: u32, f: u32) -> Option<String> {
            Some(format!("F{f}"))
        }
        fn occurrence(&self, t: u32) -> Option<String> {
            Some(format!("T{t}"))
        }
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn occurrence_ids_map_both_ways() {
        for to in [129, 130, 132, 128 + 0x3FFF] {
            assert_eq!(to_of(occ(to)), to);
        }
        assert_eq!(occ(129), 1_065_089);
    }

    #[test]
    fn get_uuid_with_spacing() {
        let b = hex("9b0c13017a00040c13017a009c650c13017a0005");
        assert_eq!(decompile(&b, 130, &N).unwrap(), "Get ( UUID )");
    }

    #[test]
    fn concatenation_with_fields_and_literal() {
        // First Name & " " & Last Name, context TO 132
        let b = hex(
            "16000403d0000402010100010c13017a00500c13017a0013017a000c13017a00500c13017a0016000403d000040201020001",
        );
        assert_eq!(decompile(&b, 132, &N).unwrap(), "F1 & \" \" & F2");
    }

    #[test]
    fn variables() {
        // $x & "y", from a Set Variable step
        let b = hex("1a027e220c13017a00500c13017a0013012300");
        assert_eq!(decompile(&b, 0, &N).unwrap(), "$x & \"y\"");
    }

    #[test]
    fn keywords_get_blanks() {
        // 2or$i: 2, or, $i without trivia.
        let b = hex("1002000100100000000200000000000000000020201a027e33");
        assert_eq!(decompile(&b, 0, &N).unwrap(), "2 or $i");
    }

    #[test]
    fn number_literals() {
        let one = hex("1002000100100000000100000000000000000020");
        assert_eq!(decompile(&one, 130, &N).unwrap(), "1");
        let mut frac = one.clone();
        frac[10] = 0x05; // 0x05000000 / 1e9
        assert_eq!(decompile(&frac, 130, &N).unwrap(), "1.08388608");
        // Pasted into FileMaker 26: integers of 1e9 and more, 25 decimals.
        let big = hex("1002000400100000007b1b3a0c14149aa4350dfb38d200000000000000000020");
        assert_eq!(
            decompile(&big, 130, &N).unwrap(),
            "123456789012345678901234567890"
        );
        let fine = hex("10020001001900000000075bcd1500bc614e35b7bf440020");
        assert_eq!(
            decompile(&fine, 130, &N).unwrap(),
            ".1234567890123456789012345"
        );
        // CAL-42a §2.1: an exponent shows one digit, a decimal and its sign.
        let exp = hex("100200040010000003e800000000000000000000000000000000000000000040");
        assert_eq!(decompile(&exp, 130, &N).unwrap(), "1.0E+30");
    }
}
