//! CAL-11: styled text. A [`Value::Styled`] is a list of runs, each with
//! a [`Format`]; comparisons and text functions see only the characters,
//! `&` keeps the runs, `GetAsCSS` and `GetAsSVG` show them.

use crate::{LocaleElements, Value};

/// The format of a run. `Default` is unformatted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Format {
    pub font: Option<String>,
    /// Points; only sizes above 0 are kept (§2.6).
    pub size: Option<i64>,
    /// 0xRRGGBB.
    pub color: Option<u32>,
    /// The style constants' bits (§2.3), without `Plain`.
    pub styles: u16,
    /// `Plain` was added: the CSS is a full reset.
    pub plain: bool,
}

/// Characters sharing one format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub format: Format,
}

/// Every style bit (`AllStyles`).
pub const ALL_STYLES: i64 = 32767;

/// The style constants (§2.3) by lower-cased name; `Highlight` is none.
pub fn style_constant(lw: &str) -> Option<i64> {
    Some(match lw {
        "plain" => 0,
        "strikethrough" => 1,
        "smallcaps" => 2,
        "superscript" => 4,
        "subscript" => 8,
        "uppercase" => 16,
        "lowercase" => 32,
        "titlecase" => 48,
        "wordunderline" => 64,
        "doubleunderline" => 128,
        "bold" => 256,
        "italic" => 512,
        "underline" => 1024,
        "highlightyellow" => 4096,
        "condense" => 8192,
        "extend" => 16384,
        "allstyles" => ALL_STYLES,
        // TextFont's script argument, which shows nowhere (§2.6).
        // 🔸 Their values are unobserved.
        "roman" => 0,
        "greek" => 1,
        "cyrillic" => 2,
        "centraleurope" => 3,
        "shiftjis" => 4,
        "traditionalchinese" => 5,
        "simplifiedchinese" => 6,
        "oem" => 7,
        "symbol" => 8,
        "other" => 9,
        _ => return None,
    })
}

/// A color number as 0xRRGGBB: negative is black (§2.2). 🔸 Above 0xFFFFFF
/// the low 24 bits are kept.
pub fn color(n: i64) -> u32 {
    if n < 0 { 0 } else { (n & 0xFF_FFFF) as u32 }
}

/// The runs of a value: a plain text is one unformatted run.
pub fn runs(v: &Value, loc: &'static LocaleElements) -> Vec<Run> {
    match v {
        Value::Styled(r) => r.clone(),
        v => {
            let text = v.to_text(loc);
            if text.is_empty() {
                Vec::new()
            } else {
                vec![Run {
                    text,
                    format: Format::default(),
                }]
            }
        }
    }
}

/// The characters of runs.
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// Runs as a value: adjacent runs of one format merged, empty ones dropped;
/// plain text when nothing is formatted.
pub fn value(runs: Vec<Run>) -> Value {
    let mut out: Vec<Run> = Vec::new();
    for r in runs.into_iter().filter(|r| !r.text.is_empty()) {
        match out.last_mut() {
            Some(l) if l.format == r.format => l.text.push_str(&r.text),
            _ => out.push(r),
        }
    }
    if out.iter().all(|r| r.format == Format::default()) {
        Value::Text(plain(&out))
    } else {
        Value::Styled(out)
    }
}

/// Every run's format changed by `f`.
pub fn map(v: &Value, loc: &'static LocaleElements, f: impl Fn(&mut Format)) -> Value {
    let mut r = runs(v, loc);
    r.iter_mut().for_each(|r| f(&mut r.format));
    value(r)
}

/// `TextStyleAdd` (§2.3): the bits add up; `Plain` replaces them.
pub fn add_styles(f: &mut Format, bits: i64) {
    let bits = (bits & ALL_STYLES) as u16;
    if bits == 0 {
        f.styles = 0;
        f.plain = true;
    } else {
        f.styles |= bits;
        f.plain = false;
    }
}

/// `TextStyleRemove`: only the given bits go. 🔸 Removing `Plain` or
/// `AllStyles` also clears `Plain`.
pub fn remove_styles(f: &mut Format, bits: i64) {
    let bits = (bits & ALL_STYLES) as u16;
    f.styles &= !bits;
    if bits == 0 || bits == ALL_STYLES as u16 {
        f.plain = false;
    }
}

const RESET: &str = "font-size: 12px;background-color: normal;font-weight: normal;\
font-style:normal;text-decoration:none;font-variant:normal;letter-spacing: normal;\
text-transform: none;";

/// The CSS of a format (§2.3, §2.4): font, size, color, then the styles.
/// 🔸 The order of the styles among themselves follows the `Plain` reset;
/// underline with strikethrough is one `text-decoration`, superscript wins
/// over subscript and condense over extend.
pub fn css(f: &Format) -> String {
    let mut s = String::new();
    if let Some(font) = &f.font {
        s += &format!("font-family: '{font}';");
    }
    if let Some(z) = f.size {
        s += &format!("font-size: {z}px;");
    }
    if let Some(c) = f.color {
        s += &format!("color: #{c:06X};");
    }
    if f.plain {
        s += RESET;
    }
    let b = f.styles;
    let has = |bit: u16| b & bit != 0;
    if has(4) {
        s += "font-size: 6px;vertical-align: text-top;";
    } else if has(8) {
        s += "font-size: 6px;vertical-align: text-bottom;";
    }
    if has(4096) {
        s += "background-color: #FFFF00;";
    }
    if has(256) {
        s += "font-weight: bold;";
    }
    if has(512) {
        s += "font-style:italic;";
    }
    let deco: Vec<&str> = [(64 | 128 | 1024, "underline"), (1, "line-through")]
        .into_iter()
        .filter(|(bit, _)| has(*bit))
        .map(|(_, d)| d)
        .collect();
    if !deco.is_empty() {
        s += &format!("text-decoration:{} ;", deco.join(" "));
    }
    if has(2) {
        s += "font-variant:small-caps;";
    }
    if has(8192) {
        s += "letter-spacing: -2px;";
    } else if has(16384) {
        s += "letter-spacing: 2px;";
    }
    match b & 48 {
        16 => s += "text-transform: uppercase;",
        32 => s += "text-transform: lowercase;",
        48 => s += "text-transform: capitalize;",
        _ => {}
    }
    s
}

/// `<`, `&`, `>` as entities, a return as `<br/>`.
fn escape(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '<' => s += "&lt;",
            '&' => s += "&amp;",
            '>' => s += "&gt;",
            '\r' => s += "<br/>",
            c => s.push(c),
        }
    }
    s
}

/// `GetAsCSS` (§2.4).
pub fn get_as_css(runs: &[Run]) -> String {
    runs.iter()
        .map(|r| {
            format!(
                "<span style=\"{}\" >{}</span>",
                css(&r.format),
                escape(&r.text)
            )
        })
        .collect()
}

/// `GetAsSVG` (§2.5): positions from 1, the end included, counted as
/// `Length` counts. Lines end with a return, the last one without.
pub fn get_as_svg(runs: &[Run]) -> String {
    let mut s = String::from("<stylelist>\r");
    let mut pos = 0;
    for (i, r) in runs.iter().enumerate() {
        let n = crate::text::length(&r.text);
        s += &format!(
            "<style#{i}>\"{}\", begin: {}, end: {}</style> \r",
            css(&r.format),
            pos + 1,
            pos + n
        );
        pos += n;
    }
    s += "</stylelist>\r<data>\r";
    for (i, r) in runs.iter().enumerate() {
        s += &format!("<span style=\"{i}\">{}</span>\r", escape(&r.text));
    }
    s + "</data>"
}
