//! IO-03 v1.2 §2.4: XML import. A minimal XML reader ([`parse`]:
//! elements, attributes, text, CDATA, comments and processing
//! instructions skipped, the five predefined entities and `&#…;`), then
//! the FMPXMLRESULT grammar ([`read_fmpxmlresult`]). The run, mapping and
//! storing are [`crate::runtime::Runtime::import_xml`].
//!
//! Errors: a root other than `FMPXMLRESULT` (FMPDSORESULT, any other
//! vocabulary) is [`XML_GRAMMAR`] (717, [`GRAMMAR_ALERT`]); a document
//! that does not parse, or is empty, is [`XML_PARSE`] (718,
//! « Erreur d'analyse XML : <message> Numéro de ligne : l Numéro de
//! colonne : c »).
//!
//! Choices, each 🔸 or silent in the spec:
//! - the parser messages are our own short English ones (FileMaker's come
//!   from its parser); the tag mismatch copies the observed form
//!   « Opening and ending tag mismatch: FIELD line 2 and METADATA »;
//! - lines and columns count from 1, columns in characters; an error is
//!   placed where it is found (a tag mismatch after the end tag's name);
//! - a document type declaration is skipped, its entities not read; an
//!   entity other than the five predefined ones is an error;
//! - line ends are not normalised here (the import turns CR LF and LF into
//!   ¶); attribute values are not normalised;
//! - the root is matched by its name only (`xmlns` not checked); a missing
//!   `METADATA` or `RESULTSET` reads as none; an element other than `COL`
//!   in a `ROW` is ignored;
//! - the input must be UTF-8 (a BOM dropped); any other bytes are 718.

/// `Get ( LastError )` of a source that is not FMPXMLRESULT.
pub const XML_GRAMMAR: u16 = 717;
/// `Get ( LastError )` of a source that does not parse.
pub const XML_PARSE: u16 = 718;
/// The alert of [`XML_GRAMMAR`].
pub const GRAMMAR_ALERT: &str = "Les informations XML/XSL sont insuffisantes pour que l'importation ou l'exportation puisse s'effectuer.";

/// An XML element.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

/// An element's content: a child element or text (CDATA included,
/// entities decoded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    El(Element),
    Text(String),
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The child elements named `name`.
    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter_map(move |c| match c {
            Node::El(e) if e.name == name => Some(e),
            _ => None,
        })
    }

    /// The text of the element's own text nodes.
    pub fn text(&self) -> String {
        self.children
            .iter()
            .filter_map(|c| match c {
                Node::Text(t) => Some(t.as_str()),
                Node::El(_) => None,
            })
            .collect()
    }
}

/// A parse error, placed at a line and column (from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

/// Elements nested deeper than this are an error (a guard against
/// hostile files).
const MAX_DEPTH: usize = 1000;

struct Parser {
    s: Vec<char>,
    i: usize,
}

impl Parser {
    fn at(&self, pos: usize) -> (usize, usize) {
        let before = &self.s[..pos.min(self.s.len())];
        let line = 1 + before.iter().filter(|&&c| c == '\n').count();
        let col = 1 + before.iter().rev().take_while(|&&c| c != '\n').count();
        (line, col)
    }

    fn err<T>(&self, message: impl Into<String>) -> Result<T, ParseError> {
        let (line, column) = self.at(self.i);
        Err(ParseError {
            message: message.into(),
            line,
            column,
        })
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn starts(&self, p: &str) -> bool {
        p.chars()
            .enumerate()
            .all(|(k, c)| self.s.get(self.i + k) == Some(&c))
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }

    /// Skips past `end`, or fails with `what` at the end of the data.
    fn skip_past(&mut self, end: &str, what: &str) -> Result<(), ParseError> {
        while self.i < self.s.len() {
            if self.starts(end) {
                self.i += end.chars().count();
                return Ok(());
            }
            self.i += 1;
        }
        self.err(format!("{what} not terminated"))
    }

    /// Comments, processing instructions and (prolog only) a DOCTYPE.
    fn skip_misc(&mut self, doctype: bool) -> Result<(), ParseError> {
        loop {
            self.skip_ws();
            if self.starts("<?") {
                self.skip_past("?>", "Processing instruction")?;
            } else if self.starts("<!--") {
                self.skip_past("-->", "Comment")?;
            } else if doctype && self.starts("<!DOCTYPE") {
                let mut depth = 0i32;
                loop {
                    match self.peek() {
                        None => return self.err("DOCTYPE not terminated"),
                        Some('[') => depth += 1,
                        Some(']') => depth -= 1,
                        Some('>') if depth <= 0 => {
                            self.i += 1;
                            break;
                        }
                        _ => {}
                    }
                    self.i += 1;
                }
            } else {
                return Ok(());
            }
        }
    }

    fn name(&mut self) -> Result<String, ParseError> {
        let start = self.i;
        while self
            .peek()
            .is_some_and(|c| !c.is_whitespace() && !"/>=<\"'!?&;".contains(c))
        {
            self.i += 1;
        }
        if self.i == start {
            return self.err("Invalid name");
        }
        Ok(self.s[start..self.i].iter().collect())
    }

    /// Text up to `stop` (or the end), entities decoded.
    fn chars_until(&mut self, stop: char, out: &mut String) -> Result<(), ParseError> {
        while let Some(c) = self.peek() {
            if c == stop {
                return Ok(());
            }
            if c == '&' {
                out.push(self.entity()?);
                continue;
            }
            if c == '<' {
                return self.err("Unescaped '<' not allowed in attribute values");
            }
            out.push(c);
            self.i += 1;
        }
        Ok(())
    }

    fn entity(&mut self) -> Result<char, ParseError> {
        let start = self.i;
        self.i += 1;
        let end = (self.i..self.s.len().min(self.i + 12)).find(|&k| self.s[k] == ';');
        let Some(end) = end else {
            return self.err("EntityRef: expecting ';'");
        };
        let body: String = self.s[self.i..end].iter().collect();
        let c = match body.as_str() {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "apos" => '\'',
            "quot" => '"',
            b => {
                let n = match (b.strip_prefix("#x"), b.strip_prefix('#')) {
                    (Some(h), _) => u32::from_str_radix(h, 16).ok(),
                    (None, Some(d)) => d.parse().ok(),
                    _ => {
                        self.i = start;
                        return self.err(format!("Entity '{b}' not defined"));
                    }
                };
                match n.and_then(char::from_u32).filter(|&c| c != '\0') {
                    Some(c) => c,
                    None => {
                        self.i = start;
                        return self.err("Invalid character reference");
                    }
                }
            }
        };
        self.i = end + 1;
        Ok(c)
    }

    /// The start tag at `<`, and whether it closes itself.
    fn start_tag(&mut self) -> Result<(Element, bool), ParseError> {
        self.i += 1;
        let mut e = Element {
            name: self.name()?,
            ..Element::default()
        };
        let mut names = std::collections::HashSet::new();
        loop {
            let had_ws = self.peek().is_some_and(char::is_whitespace);
            self.skip_ws();
            match self.peek() {
                None => return self.err(format!("Premature end of data in tag {}", e.name)),
                Some('/') => {
                    self.i += 1;
                    if self.peek() != Some('>') {
                        return self.err("Expected '>'");
                    }
                    self.i += 1;
                    return Ok((e, true));
                }
                Some('>') => {
                    self.i += 1;
                    return Ok((e, false));
                }
                Some(_) if !had_ws => return self.err("Attributes must be separated by spaces"),
                Some(_) => {
                    let n = self.name()?;
                    self.skip_ws();
                    if self.peek() != Some('=') {
                        return self.err(format!("Specification mandates value for attribute {n}"));
                    }
                    self.i += 1;
                    self.skip_ws();
                    let q = match self.peek() {
                        Some(q @ ('"' | '\'')) => q,
                        _ => return self.err("AttValue: \" or ' expected"),
                    };
                    self.i += 1;
                    let mut v = String::new();
                    self.chars_until(q, &mut v)?;
                    if self.peek().is_none() {
                        return self.err("AttValue: ' expected");
                    }
                    self.i += 1;
                    if !names.insert(n.clone()) {
                        return self.err(format!("Attribute {n} redefined"));
                    }
                    e.attrs.push((n, v));
                }
            }
        }
    }

    /// An element at `<`. The open ones are kept in a list: a call for each
    /// level would take most of a program's stack at [`MAX_DEPTH`].
    fn element(&mut self) -> Result<Element, ParseError> {
        // The elements around `e` and where they start. The line is counted
        // for a message only: for every element it would read the document
        // again.
        let mut open: Vec<(Element, usize)> = Vec::new();
        let mut start = self.i;
        let (mut e, mut closed) = self.start_tag()?;
        let mut text = String::new();
        loop {
            if closed {
                let Some((mut parent, at)) = open.pop() else {
                    return Ok(e);
                };
                parent.children.push(Node::El(e));
                (e, start, closed) = (parent, at, false);
            }
            match self.peek() {
                None => {
                    return self.err(format!(
                        "Premature end of data in tag {} line {}",
                        e.name,
                        self.at(start).0
                    ));
                }
                Some('<') if self.starts("</") => {
                    flush(&mut e, &mut text);
                    self.i += 2;
                    let close = self.name()?;
                    if close != e.name {
                        return self.err(format!(
                            "Opening and ending tag mismatch: {} line {} and {close}",
                            e.name,
                            self.at(start).0
                        ));
                    }
                    self.skip_ws();
                    if self.peek() != Some('>') {
                        return self.err("Expected '>'");
                    }
                    self.i += 1;
                    closed = true;
                }
                Some('<') if self.starts("<![CDATA[") => {
                    self.i += 9;
                    let start = self.i;
                    self.skip_past("]]>", "CData section")?;
                    text.extend(&self.s[start..self.i - 3]);
                }
                // Only them: the white space after one is the element's text.
                Some('<') if self.starts("<!--") => self.skip_past("-->", "Comment")?,
                Some('<') if self.starts("<?") => self.skip_past("?>", "Processing instruction")?,
                Some('<') => {
                    flush(&mut e, &mut text);
                    if open.len() >= MAX_DEPTH {
                        return self.err("Excessive depth in document");
                    }
                    let at = self.i;
                    let (child, empty) = self.start_tag()?;
                    open.push((std::mem::replace(&mut e, child), start));
                    (start, closed) = (at, empty);
                }
                Some('&') => text.push(self.entity()?),
                Some(c) => {
                    text.push(c);
                    self.i += 1;
                }
            }
        }
    }
}

fn flush(e: &mut Element, text: &mut String) {
    if !text.is_empty() {
        e.children.push(Node::Text(std::mem::take(text)));
    }
}

/// The root element of `text` (module notes).
pub fn parse(text: &str) -> Result<Element, ParseError> {
    let mut p = Parser {
        s: text
            .strip_prefix('\u{FEFF}')
            .unwrap_or(text)
            .chars()
            .collect(),
        i: 0,
    };
    p.skip_misc(true)?;
    match p.peek() {
        None => return p.err("Document is empty"),
        Some('<') => {}
        Some(_) => return p.err("Start tag expected, '<' not found"),
    }
    let root = p.element()?;
    p.skip_misc(false)?;
    if p.peek().is_some() {
        return p.err("Extra content at the end of the document");
    }
    Ok(root)
}

/// An FMPXMLRESULT document: the `METADATA` field names, and per `ROW`
/// per `COL` its `DATA` texts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct XmlResult {
    pub fields: Vec<String>,
    pub rows: Vec<Vec<Vec<String>>>,
}

/// Why an XML source was not imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlImportError {
    /// Not FMPXMLRESULT: 717.
    Grammar,
    /// Does not parse: 718.
    Parse(ParseError),
}

impl XmlImportError {
    pub fn code(&self) -> u16 {
        match self {
            Self::Grammar => XML_GRAMMAR,
            Self::Parse(_) => XML_PARSE,
        }
    }

    /// The alert shown without error capture.
    pub fn alert(&self) -> String {
        match self {
            Self::Grammar => GRAMMAR_ALERT.into(),
            Self::Parse(e) => format!(
                "Erreur d'analyse XML : {} Numéro de ligne : {} Numéro de colonne : {}",
                e.message, e.line, e.column
            ),
        }
    }
}

/// Reads an FMPXMLRESULT file (module notes).
pub fn read_fmpxmlresult(bytes: &[u8]) -> Result<XmlResult, XmlImportError> {
    let text = std::str::from_utf8(bytes).map_err(|e| {
        let good = String::from_utf8_lossy(&bytes[..e.valid_up_to()]);
        let p = Parser {
            s: good.chars().collect(),
            i: usize::MAX,
        };
        let (line, column) = p.at(usize::MAX);
        XmlImportError::Parse(ParseError {
            message: "Input is not proper UTF-8".into(),
            line,
            column,
        })
    })?;
    let root = parse(text).map_err(XmlImportError::Parse)?;
    if root.name != "FMPXMLRESULT" {
        return Err(XmlImportError::Grammar);
    }
    let fields = root
        .all("METADATA")
        .flat_map(|m| m.all("FIELD"))
        .map(|f| f.attr("NAME").unwrap_or_default().to_string())
        .collect();
    let rows = root
        .all("RESULTSET")
        .flat_map(|r| r.all("ROW"))
        .map(|row| {
            row.all("COL")
                .map(|c| c.all("DATA").map(Element::text).collect())
                .collect()
        })
        .collect();
    Ok(XmlResult { fields, rows })
}
