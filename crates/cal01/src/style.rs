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

/// `<`, `>`, `&`, `"` as entities, a return as `<br/>`, a tab as `&#9;`;
/// a non-ASCII character as its HTML 4 entity, else as `&#n;` (v1.1 §2.7).
fn escape(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '<' => s += "&lt;",
            '>' => s += "&gt;",
            '&' => s += "&amp;",
            '"' => s += "&quot;",
            '\r' => s += "<br/>",
            '\t' => s += "&#9;",
            c if c.is_ascii() => s.push(c),
            c => match entity(c) {
                Some(n) => s += &format!("&{n};"),
                None => s += &format!("&#{};", u32::from(c)),
            },
        }
    }
    s
}

/// HTML 4 entities of U+00A0–U+00FF, in code point order.
const LATIN1: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf",
    "laquo", "not", "shy", "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro",
    "para", "middot", "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34", "iquest",
    "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute",
    "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute",
    "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute",
    "THORN", "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil",
    "egrave", "eacute", "ecirc", "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde",
    "ograve", "oacute", "ocirc", "otilde", "ouml", "divide", "oslash", "ugrave", "uacute", "ucirc",
    "uuml", "yacute", "thorn", "yuml",
];

/// Greek capitals from U+0391 (U+03A2 has none) and small letters from
/// U+03B1.
const GREEK_UPPER: [&str; 25] = [
    "Alpha", "Beta", "Gamma", "Delta", "Epsilon", "Zeta", "Eta", "Theta", "Iota", "Kappa",
    "Lambda", "Mu", "Nu", "Xi", "Omicron", "Pi", "Rho", "", "Sigma", "Tau", "Upsilon", "Phi",
    "Chi", "Psi", "Omega",
];
const GREEK_LOWER: [&str; 25] = [
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
    "lambda", "mu", "nu", "xi", "omicron", "pi", "rho", "sigmaf", "sigma", "tau", "upsilon", "phi",
    "chi", "psi", "omega",
];

/// The other non-ASCII HTML 4 entities (the special and symbol sets).
const OTHER: &[(u32, &str)] = &[
    (338, "OElig"),
    (339, "oelig"),
    (352, "Scaron"),
    (353, "scaron"),
    (376, "Yuml"),
    (402, "fnof"),
    (710, "circ"),
    (732, "tilde"),
    (977, "thetasym"),
    (978, "upsih"),
    (982, "piv"),
    (8194, "ensp"),
    (8195, "emsp"),
    (8201, "thinsp"),
    (8204, "zwnj"),
    (8205, "zwj"),
    (8206, "lrm"),
    (8207, "rlm"),
    (8211, "ndash"),
    (8212, "mdash"),
    (8216, "lsquo"),
    (8217, "rsquo"),
    (8218, "sbquo"),
    (8220, "ldquo"),
    (8221, "rdquo"),
    (8222, "bdquo"),
    (8224, "dagger"),
    (8225, "Dagger"),
    (8226, "bull"),
    (8230, "hellip"),
    (8240, "permil"),
    (8242, "prime"),
    (8243, "Prime"),
    (8249, "lsaquo"),
    (8250, "rsaquo"),
    (8254, "oline"),
    (8260, "frasl"),
    (8364, "euro"),
    (8465, "image"),
    (8472, "weierp"),
    (8476, "real"),
    (8482, "trade"),
    (8501, "alefsym"),
    (8592, "larr"),
    (8593, "uarr"),
    (8594, "rarr"),
    (8595, "darr"),
    (8596, "harr"),
    (8629, "crarr"),
    (8656, "lArr"),
    (8657, "uArr"),
    (8658, "rArr"),
    (8659, "dArr"),
    (8660, "hArr"),
    (8704, "forall"),
    (8706, "part"),
    (8707, "exist"),
    (8709, "empty"),
    (8711, "nabla"),
    (8712, "isin"),
    (8713, "notin"),
    (8715, "ni"),
    (8719, "prod"),
    (8721, "sum"),
    (8722, "minus"),
    (8727, "lowast"),
    (8730, "radic"),
    (8733, "prop"),
    (8734, "infin"),
    (8736, "ang"),
    (8743, "and"),
    (8744, "or"),
    (8745, "cap"),
    (8746, "cup"),
    (8747, "int"),
    (8756, "there4"),
    (8764, "sim"),
    (8773, "cong"),
    (8776, "asymp"),
    (8800, "ne"),
    (8801, "equiv"),
    (8804, "le"),
    (8805, "ge"),
    (8834, "sub"),
    (8835, "sup"),
    (8836, "nsub"),
    (8838, "sube"),
    (8839, "supe"),
    (8853, "oplus"),
    (8855, "otimes"),
    (8869, "perp"),
    (8901, "sdot"),
    (8968, "lceil"),
    (8969, "rceil"),
    (8970, "lfloor"),
    (8971, "rfloor"),
    (9001, "lang"),
    (9002, "rang"),
    (9674, "loz"),
    (9824, "spades"),
    (9827, "clubs"),
    (9829, "hearts"),
    (9830, "diams"),
];

/// The HTML 4 entity name of a non-ASCII character.
fn entity(c: char) -> Option<&'static str> {
    let u = u32::from(c);
    let from = |table: &'static [&'static str], start: u32| {
        u.checked_sub(start)
            .and_then(|i| table.get(i as usize))
            .copied()
            .filter(|n| !n.is_empty())
    };
    from(&LATIN1, 0xA0)
        .or_else(|| from(&GREEK_UPPER, 0x391))
        .or_else(|| from(&GREEK_LOWER, 0x3B1))
        .or_else(|| OTHER.iter().find(|e| e.0 == u).map(|e| e.1))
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
/// `Length` counts. Lines end with a return, the last one without; empty
/// text gives empty (v1.1 §2.7).
pub fn get_as_svg(runs: &[Run]) -> String {
    if runs.is_empty() {
        return String::new();
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The 252 HTML 4 entities: the four ASCII ones plus 248 others.
    #[test]
    fn entities() {
        let named = (0x80..0x2700)
            .filter_map(char::from_u32)
            .filter(|c| entity(*c).is_some())
            .count();
        assert_eq!(named + 4, 252);
        assert_eq!(
            escape("é\u{3A3}\u{3C2}\u{3A2}"),
            "&eacute;&Sigma;&sigmaf;&#930;"
        );
    }
}
