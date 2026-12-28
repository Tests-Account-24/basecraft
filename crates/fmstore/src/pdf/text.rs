//! The text of a PDF, for `GetTextFromPDF`.
//!
//! [`text`] reads classic and compressed cross-reference tables, object
//! streams, `FlateDecode` (with predictors) and `ASCII85Decode`,
//! `ToUnicode` maps and the standard encodings. An encrypted, damaged or
//! foreign file gives « ? ».
//!
//! CAL-19 v1.5 §2.11: the pages in order, each in the order of its content
//! stream, one line per line of text (a move of the baseline), lines and
//! pages separated by one return. 🔸 A space for a gap on the same line.
//!
//! ponytail: no table rebuilt when the cross-reference is wrong, no LZW,
//! RunLength or encrypted streams, no predefined CJK character maps other
//! than the Unicode ones; such text is left out.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::image::unfilter;
use super::{Dict, Lex, MAX_VALUES, PdfObj, find_last, lookup};
use crate::xlsx::inflate_max;

/// The most work done for one file, some unit per byte read, value copied
/// or entry built, streams read twice counted twice: it bounds the time and
/// the memory. Past it the text read so far stands.
const MAX_WORK: usize = 64 << 20;
/// Form XObjects nested deeper than this are not drawn.
const MAX_FORMS: u8 = 8;

/// The text of the PDF `data`: `?` when it is encrypted, damaged or not a
/// PDF, empty when it only holds pictures (CAL-19 v1.5 §2.11).
pub fn text(data: &[u8]) -> String {
    let mut out = Out::default();
    let Some(mut doc) = Doc::open(data) else {
        return "?".into();
    };
    // (Past the work limit, what was read stands.)
    if doc.pages(&mut out).is_none() && doc.left > 0 && out.text.is_empty() {
        return "?".into();
    }
    out.text.truncate(out.text.trim_end().len());
    out.text
}

/// a, b, c, d, e, f of a PDF matrix.
type Matrix = [f64; 6];
const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m` applied first, then `n`.
fn mul(m: &Matrix, n: &Matrix) -> Matrix {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

/// `m` moved by `x`, `y` in its own space.
fn moved(m: &Matrix, x: f64, y: f64) -> Matrix {
    mul(&[1.0, 0.0, 0.0, 1.0, x, y], m)
}

#[derive(Default)]
struct Out {
    text: String,
    /// Where the last text ended on the page.
    end: Option<(f64, f64)>,
    /// A space is due before the next character.
    gap: bool,
}

impl Out {
    fn line(&mut self) {
        while self.text.ends_with(' ') {
            self.text.pop();
        }
        if !self.text.is_empty() && !self.text.ends_with('\r') {
            self.text.push('\r');
        }
        (self.end, self.gap) = (None, false);
    }

    /// Text starts at the origin of `m`, a font of `size`: a new line or a
    /// space when that is off the end of the last one.
    fn place(&mut self, m: &Matrix, size: f64) {
        let Some((x, y)) = self.end else { return };
        let (dx, dy) = (m[4] - x, m[5] - y);
        let along = m[0].hypot(m[1]);
        let em = m[2].hypot(m[3]) * size.abs();
        if along == 0.0 || em == 0.0 {
            return;
        }
        if ((dy * m[0] - dx * m[1]) / along).abs() > 0.5 * em {
            self.line();
        } else if ((dx * m[0] + dy * m[1]) / along).abs() > 0.15 * em {
            self.gap = true;
        }
    }

    fn push(&mut self, s: &str) {
        for c in s.chars() {
            let c = match c {
                '\t' | '\r' | '\n' => ' ',
                '\u{FFFD}' => continue,
                c if c.is_control() => continue,
                c => c,
            };
            let spaced = self.text.is_empty() || self.text.ends_with([' ', '\r']);
            if std::mem::take(&mut self.gap) && !spaced && c != ' ' {
                self.text.push(' ');
            }
            self.text.push(c);
        }
    }
}

/// Where an object is: at an offset, or in an object stream, its rank.
#[derive(Clone, Copy)]
enum Loc {
    At(usize),
    In(u32, usize),
}

/// An object stream: its objects' numbers and offsets, its data.
struct Pack {
    index: Vec<(u32, usize)>,
    data: Vec<u8>,
}

/// A codespace range: bytes, lowest, highest.
type Space = (usize, u32, u32);

/// A font: how its codes are cut, read and advanced.
#[derive(Default)]
struct Font {
    /// Codes of one byte; otherwise [`Font::spaces`], two bytes without.
    simple: bool,
    spaces: Vec<Space>,
    /// `ToUnicode`.
    unicode: HashMap<u32, String>,
    /// The codes are UTF-16 (a predefined Unicode character map).
    utf16: bool,
    /// A simple font's 256 codes.
    encoding: Vec<String>,
    /// Code to CID, itself without.
    cids: HashMap<u32, u32>,
    /// Advances at size 1 (by CID), and the others'.
    widths: HashMap<u32, f64>,
    width: f64,
}

impl Font {
    /// The first code of `s`, and its bytes.
    fn code(&self, s: &[u8]) -> (u32, usize) {
        if self.simple {
            return (s.first().map_or(0, |&b| b.into()), 1);
        }
        for n in 1..=4.min(s.len()) {
            let c = number(&s[..n]);
            if self.spaces.iter().any(|r| r.0 == n && r.1 <= c && c <= r.2) {
                return (c, n);
            }
        }
        let n = self.spaces.iter().map(|r| r.0).min().unwrap_or(2);
        (number(&s[..n.min(s.len())]), n)
    }

    fn text(&self, code: u32) -> String {
        match self.unicode.get(&code) {
            Some(t) => t.clone(),
            None if self.utf16 => char::from_u32(code).map_or(String::new(), String::from),
            None => self
                .encoding
                .get(code as usize)
                .cloned()
                .unwrap_or_default(),
        }
    }

    fn advance(&self, code: u32) -> f64 {
        let cid = self.cids.get(&code).copied().unwrap_or(code);
        self.widths.get(&cid).copied().unwrap_or(self.width)
    }
}

/// A character map (`ToUnicode`, or a font's `Encoding`).
#[derive(Default)]
struct CMap {
    spaces: Vec<Space>,
    unicode: HashMap<u32, String>,
    cids: HashMap<u32, u32>,
}

/// Big-endian; the last four bytes.
fn number(b: &[u8]) -> u32 {
    b.iter().fold(0, |n, &b| n << 8 | u32::from(b))
}

fn num(o: Option<&PdfObj>) -> Option<f64> {
    match o? {
        PdfObj::Num(v) => Some(*v),
        _ => None,
    }
}

fn matrix(a: &[PdfObj]) -> Option<Matrix> {
    let mut m = IDENTITY;
    for (i, v) in m.iter_mut().enumerate() {
        *v = num(a.get(i))?;
    }
    Some(m)
}

fn matrix_of(d: &PdfObj, key: &str) -> Option<Matrix> {
    match d.get(key)? {
        PdfObj::Array(a) => matrix(a),
        _ => None,
    }
}

/// The values and bytes of `o`: what a copy costs.
fn weight(o: &PdfObj) -> usize {
    1 + match o {
        PdfObj::Name(n) => n.len(),
        PdfObj::Str(s) => s.len(),
        PdfObj::Array(a) => a.iter().map(weight).sum(),
        PdfObj::Dict(d) => d.iter().map(|(k, v)| k.len() + weight(v)).sum(),
        _ => 0,
    }
}

enum Token {
    Value(PdfObj),
    Operator(String),
}

/// The next token of a content stream or a character map; `None` at its
/// end or where it cannot be read.
fn token(lx: &mut Lex) -> Option<Token> {
    lx.ws();
    Some(match *lx.d.get(lx.at)? {
        b'(' | b'<' | b'[' | b'/' => Token::Value(lx.value()?),
        b'+' | b'-' | b'.' | b'0'..=b'9' => {
            Token::Value(PdfObj::Num(lx.word().parse().unwrap_or(0.0)))
        }
        _ => {
            let from = lx.at;
            let w = lx.word().to_string();
            if lx.at == from {
                lx.at += 1;
            }
            Token::Operator(w)
        }
    })
}

/// The next operator, its operands into `args`.
fn operator(lx: &mut Lex, args: &mut Vec<PdfObj>) -> Option<String> {
    args.clear();
    lx.left = MAX_VALUES;
    loop {
        match token(lx)? {
            Token::Value(v) if args.len() < MAX_VALUES => args.push(v),
            Token::Value(_) => return None,
            Token::Operator(op) => return Some(op),
        }
    }
}

/// The graphics state's part that places text.
#[derive(Clone)]
struct State {
    ctm: Matrix,
    font: Option<Rc<Font>>,
    size: f64,
    char_gap: f64,
    word_gap: f64,
    /// Horizontal scale, 1 for 100 %.
    scale: f64,
    leading: f64,
}

/// An object and, for a stream (read as its dictionary), its bytes.
type Found<'a> = (PdfObj, Option<&'a [u8]>);

struct Doc<'a> {
    data: &'a [u8],
    objects: HashMap<u32, Loc>,
    trailer: Dict,
    /// What is left of [`MAX_WORK`].
    left: usize,
    packs: HashMap<u32, Rc<Pack>>,
    fonts: HashMap<u32, Rc<Font>>,
}

impl<'a> Doc<'a> {
    fn open(data: &'a [u8]) -> Option<Self> {
        // Offsets count from the header, which junk may precede.
        let head = &data[..data.len().min(1024)];
        let data = &data[head.windows(5).position(|w| w == b"%PDF-")?..];
        let at = find_last(data, b"startxref")? + 9;
        let first = usize::try_from(Lex::new(data, at).uint()?).ok()?;
        let mut doc = Doc {
            data,
            objects: HashMap::new(),
            trailer: vec![],
            left: MAX_WORK,
            packs: HashMap::new(),
            fonts: HashMap::new(),
        };
        // Newest section first: the first place given for an object wins.
        let (mut todo, mut seen) = (vec![first], HashSet::new());
        while let Some(at) = todo.pop() {
            if !seen.insert(at) {
                continue;
            }
            let trailer = doc.section(at)?;
            // A hybrid file's compressed section comes before the previous.
            for key in ["Prev", "XRefStm"] {
                let at = lookup(&trailer, key).and_then(PdfObj::int);
                todo.extend(at.and_then(|v| usize::try_from(v).ok()));
            }
            if doc.trailer.is_empty() {
                doc.trailer = trailer;
            }
        }
        lookup(&doc.trailer, "Encrypt").is_none().then_some(doc)
    }

    /// Takes `n` off the work left.
    fn spend(&mut self, n: usize) -> Option<()> {
        let left = self.left.checked_sub(n);
        self.left = left.unwrap_or(0);
        left.map(|_| ())
    }

    /// [`Doc::spend`] for all that `lx` went through since `from`.
    fn spend_read(&mut self, lx: &Lex, from: usize) -> Option<()> {
        self.spend(lx.at.max(lx.far).saturating_sub(from))
    }

    /// Reads the cross-reference section at `at`; its trailer.
    fn section(&mut self, at: usize) -> Option<Dict> {
        let mut lx = Lex::new(self.data, at);
        if lx.word() != "xref" {
            return self.stream_section(at);
        }
        loop {
            let w = lx.word().to_string();
            if w == "trailer" {
                break;
            }
            let first: u32 = w.parse().ok()?;
            for i in 0..lx.uint()? {
                let at = usize::try_from(lx.uint()?).ok()?;
                lx.uint()?;
                let n = first.checked_add(u32::try_from(i).ok()?)?;
                if lx.word() == "n" {
                    self.objects.entry(n).or_insert(Loc::At(at));
                }
            }
        }
        let trailer = lx.value();
        self.spend(lx.at.saturating_sub(at))?;
        match trailer? {
            PdfObj::Dict(d) => Some(d),
            _ => None,
        }
    }

    fn stream_section(&mut self, at: usize) -> Option<Dict> {
        let (PdfObj::Dict(d), Some(raw)) = self.object_at(at, None, 0)? else {
            return None;
        };
        let data = self.decode(&d, raw)?;
        let ints = |key: &str| -> Option<Vec<usize>> {
            let Some(PdfObj::Array(a)) = lookup(&d, key) else {
                return None;
            };
            a.iter().map(|v| usize::try_from(v.int()?).ok()).collect()
        };
        let &[a, b, c] = ints("W")?.as_slice() else {
            return None;
        };
        if a > 4 || b > 8 || c > 4 || a + b + c == 0 {
            return None;
        }
        let index = ints("Index").unwrap_or_else(|| vec![0, usize::MAX]);
        let mut rows = data.chunks_exact(a + b + c);
        for part in index.as_chunks::<2>().0 {
            for i in 0..part[1] {
                let Some(row) = rows.next() else { break };
                let n = u32::try_from(part[0].checked_add(i)?).ok()?;
                let kind = if a == 0 { 1 } else { number(&row[..a]) };
                let place = row[a..a + b]
                    .iter()
                    .fold(0u64, |n, &b| n << 8 | u64::from(b));
                let loc = match kind {
                    1 => Loc::At(usize::try_from(place).ok()?),
                    2 => Loc::In(u32::try_from(place).ok()?, number(&row[a + b..]) as usize),
                    _ => continue,
                };
                self.spend(16)?;
                self.objects.entry(n).or_insert(loc);
            }
        }
        Some(d)
    }

    /// Object `n`. `depth`: the objects being read for this one (a
    /// `/Length` is one).
    fn object(&mut self, n: u32, depth: u8) -> Option<Found<'a>> {
        self.spend(64)?;
        match *self.objects.get(&n)? {
            Loc::At(at) => self.object_at(at, Some(n), depth),
            Loc::In(pack, i) => {
                let pack = self.pack(pack, depth)?;
                let at = pack.index.get(i).filter(|e| e.0 == n)?.1;
                let mut lx = Lex::new(&pack.data, at);
                let v = lx.value();
                self.spend_read(&lx, at)?;
                Some((v?, None))
            }
        }
    }

    /// The object written at `at`, which must be object `n` if given.
    fn object_at(&mut self, at: usize, n: Option<u32>, depth: u8) -> Option<Found<'a>> {
        let mut lx = Lex::new(self.data, at);
        let head = (|| {
            let found = lx.uint()?;
            if n.is_some_and(|n| u64::from(n) != found) {
                return None;
            }
            lx.uint()?;
            if lx.word() != "obj" {
                return None;
            }
            let v = lx.value()?;
            let stream = matches!(v, PdfObj::Dict(_)) && lx.word() == "stream";
            Some((v, stream))
        })();
        self.spend_read(&lx, at)?;
        let (v, stream) = head?;
        if !stream {
            return Some((v, None));
        }
        let from = match self.data.get(lx.at..)? {
            [b'\r', b'\n', ..] => lx.at + 2,
            [b'\r' | b'\n', ..] => lx.at + 1,
            _ => lx.at,
        };
        let len = match v.get("Length")? {
            PdfObj::Ref(l, _) if depth == 0 => self.object(*l, 1)?.0.int()?,
            o => o.int()?,
        };
        let raw = self.data.get(from..)?.get(..usize::try_from(len).ok()?)?;
        Some((v, Some(raw)))
    }

    fn pack(&mut self, n: u32, depth: u8) -> Option<Rc<Pack>> {
        if let Some(p) = self.packs.get(&n) {
            return Some(p.clone());
        }
        let Loc::At(at) = *self.objects.get(&n)? else {
            return None;
        };
        let (PdfObj::Dict(d), Some(raw)) = self.object_at(at, Some(n), depth)? else {
            return None;
        };
        let data = self.decode(&d, raw)?;
        let int = |k| usize::try_from(lookup(&d, k).and_then(PdfObj::int)?).ok();
        let (count, first) = (int("N")?, int("First")?);
        let mut index = vec![];
        let mut lx = Lex::new(&data, 0);
        for _ in 0..count {
            let n = u32::try_from(lx.uint()?).ok()?;
            index.push((n, first.checked_add(usize::try_from(lx.uint()?).ok()?)?));
        }
        let pack = Rc::new(Pack { index, data });
        self.packs.insert(n, pack.clone());
        Some(pack)
    }

    /// `o`, or the object it refers to.
    fn resolve(&mut self, o: &PdfObj) -> Option<PdfObj> {
        match o {
            PdfObj::Ref(n, _) => Some(self.object(*n, 0)?.0),
            o => {
                self.spend(weight(o))?;
                Some(o.clone())
            }
        }
    }

    /// Entry `name` of a dictionary that a content stream looks up any
    /// number of times; `None` when the work ran out.
    fn named<'d>(&mut self, d: &'d PdfObj, name: &str) -> Option<Option<&'d PdfObj>> {
        self.spend(d.dict().map_or(0, <[_]>::len))?;
        Some(d.get(name))
    }

    /// Entry `key` of `o`, resolved.
    fn entry(&mut self, o: &PdfObj, key: &str) -> Option<PdfObj> {
        self.resolve(o.get(key)?)
    }

    /// An entry that is one value or an array of them.
    fn list(&mut self, d: &[(String, PdfObj)], key: &str) -> Option<Vec<PdfObj>> {
        let Some(o) = lookup(d, key) else {
            return Some(vec![]);
        };
        Some(match self.resolve(o)? {
            PdfObj::Array(a) => a,
            o => vec![o],
        })
    }

    /// The bytes of a stream of dictionary `d`.
    fn decode(&mut self, d: &[(String, PdfObj)], raw: &[u8]) -> Option<Vec<u8>> {
        let filters = self.list(d, "Filter")?;
        let params = self.list(d, "DecodeParms")?;
        self.spend(raw.len())?;
        let mut data = raw.to_vec();
        for (i, f) in filters.iter().enumerate() {
            data = match f.name()? {
                "FlateDecode" => {
                    let z = data.get(2..)?;
                    let out = inflate_max(z, self.left);
                    // A stream that fails may have grown as far as DEFLATE
                    // goes.
                    let most = z.len().saturating_mul(1032);
                    self.spend(out.as_ref().map_or(most, Vec::len))?;
                    let p = params.get(i).and_then(|p| self.resolve(p));
                    unpredict(out?, &p.unwrap_or(PdfObj::Null))?
                }
                "ASCII85Decode" => {
                    let out = ascii85(&data, self.left);
                    self.spend(out.as_ref().map_or(data.len(), Vec::len))?;
                    out?
                }
                _ => return None,
            };
        }
        Some(data)
    }

    /// The pages' text, in order; `None` when the work ran out.
    fn pages(&mut self, out: &mut Out) -> Option<()> {
        let root = lookup(&self.trailer, "Root")?.clone();
        let root = self.resolve(&root)?;
        let mut todo = vec![(root.get("Pages")?.clone(), Rc::new(PdfObj::Null))];
        let mut seen = HashSet::new();
        while let Some((node, inherited)) = todo.pop() {
            if node.reference().is_some_and(|n| !seen.insert(n)) {
                continue;
            }
            self.spend(1)?;
            let Some(node) = self.resolve(&node) else {
                continue;
            };
            let resources = match node.get("Resources") {
                Some(r) => Rc::new(r.clone()),
                None => inherited,
            };
            if let Some(kids) = self.entry(&node, "Kids") {
                if let PdfObj::Array(kids) = kids {
                    let kids = kids.into_iter().rev();
                    todo.extend(kids.map(|k| (k, resources.clone())));
                }
                continue;
            }
            let Some(contents) = node.get("Contents") else {
                continue;
            };
            let parts = match self.resolve(contents) {
                Some(PdfObj::Array(a)) => a,
                _ => vec![contents.clone()],
            };
            let mut body = vec![];
            for p in parts {
                if let Some(n) = p.reference()
                    && let Some((PdfObj::Dict(d), Some(raw))) = self.object(n, 0)
                    && let Some(b) = self.decode(&d, raw)
                {
                    body.extend(b);
                    body.push(b'\n');
                }
            }
            self.draw(&body, &resources, IDENTITY, 0, out);
            out.line();
        }
        Some(())
    }

    /// Runs a content stream for its text.
    fn draw(&mut self, body: &[u8], resources: &PdfObj, ctm: Matrix, forms: u8, out: &mut Out) {
        let mut st = State {
            ctm,
            font: None,
            size: 0.0,
            char_gap: 0.0,
            word_gap: 0.0,
            scale: 1.0,
            leading: 0.0,
        };
        let resources = self.resolve(resources).unwrap_or(PdfObj::Null);
        let font_dict = self.entry(&resources, "Font").unwrap_or(PdfObj::Null);
        let form_dict = self.entry(&resources, "XObject").unwrap_or(PdfObj::Null);
        let mut fonts: HashMap<String, Option<Rc<Font>>> = HashMap::new();
        let mut saved: Vec<State> = vec![];
        let (mut tm, mut line) = (IDENTITY, IDENTITY);
        let mut args: Vec<PdfObj> = vec![];
        let mut lx = Lex::new(body, 0);
        while let Some(op) = operator(&mut lx, &mut args) {
            let n = |i: usize| num(args.get(i)).unwrap_or(0.0);
            match op.as_str() {
                "q" if saved.len() < 1000 => saved.push(st.clone()),
                "q" => return,
                "Q" => st = saved.pop().unwrap_or(st),
                "cm" => {
                    if let Some(m) = matrix(&args) {
                        st.ctm = mul(&m, &st.ctm);
                    }
                }
                "BT" => (tm, line) = (IDENTITY, IDENTITY),
                "Tm" => {
                    if let Some(m) = matrix(&args) {
                        (tm, line) = (m, m);
                    }
                }
                "Tc" => st.char_gap = n(0),
                "Tw" => st.word_gap = n(0),
                "Tz" => st.scale = n(0) / 100.0,
                "TL" => st.leading = n(0),
                "Td" | "TD" => {
                    if op == "TD" {
                        st.leading = -n(1);
                    }
                    line = moved(&line, n(0), n(1));
                    tm = line;
                }
                "T*" => {
                    line = moved(&line, 0.0, -st.leading);
                    tm = line;
                }
                "Tf" => {
                    st.size = n(1);
                    if let Some(name) = args.first().and_then(PdfObj::name) {
                        if !fonts.contains_key(name) {
                            let Some(f) = self.named(&font_dict, name) else {
                                return;
                            };
                            let f = f.and_then(|f| self.font(f));
                            fonts.insert(name.into(), f);
                        }
                        st.font = fonts.get(name).cloned().flatten();
                    }
                }
                "Tj" | "TJ" | "'" | "\"" => {
                    if op == "\"" {
                        (st.word_gap, st.char_gap) = (n(0), n(1));
                    }
                    if op == "'" || op == "\"" {
                        line = moved(&line, 0.0, -st.leading);
                        tm = line;
                    }
                    let shown = match args.last() {
                        Some(PdfObj::Array(a)) => a.as_slice(),
                        Some(o) => std::slice::from_ref(o),
                        None => &[],
                    };
                    if self.show(shown, &st, &mut tm, out).is_none() {
                        return;
                    }
                }
                "Do" if forms < MAX_FORMS => {
                    let name = args.first().and_then(PdfObj::name).unwrap_or("");
                    let Some(form) = self.named(&form_dict, name) else {
                        return;
                    };
                    let form = form.and_then(PdfObj::reference);
                    if let Some((form, Some(raw))) = form.and_then(|n| self.object(n, 0))
                        && form.get("Subtype").and_then(PdfObj::name) == Some("Form")
                        && let Some(body) = form.dict().and_then(|d| self.decode(d, raw))
                    {
                        let m = matrix_of(&form, "Matrix").unwrap_or(IDENTITY);
                        let r = form.get("Resources").unwrap_or(&resources);
                        self.draw(&body, r, mul(&m, &st.ctm), forms + 1, out);
                    }
                }
                // An inline image: on to its end.
                "ID" => {
                    let rest = body.get(lx.at..).unwrap_or_default();
                    let blank = |b: Option<&u8>| b.is_none_or(u8::is_ascii_whitespace);
                    let end = rest.windows(3).enumerate().position(|(i, w)| {
                        &w[1..] == b"EI" && blank(w.first()) && blank(rest.get(i + 3))
                    });
                    let Some(end) = end else { return };
                    lx.at += end + 3;
                }
                _ => {}
            }
        }
    }

    /// Shows a `TJ` array's strings and moves; `None` when the work ran
    /// out.
    fn show(&mut self, a: &[PdfObj], st: &State, tm: &mut Matrix, out: &mut Out) -> Option<()> {
        let Some(font) = &st.font else {
            return Some(());
        };
        for o in a {
            let mut rest = match o {
                PdfObj::Num(v) => {
                    *tm = moved(tm, -v / 1000.0 * st.size * st.scale, 0.0);
                    continue;
                }
                PdfObj::Str(s) => s.as_slice(),
                _ => continue,
            };
            out.place(&mul(tm, &st.ctm), st.size);
            while !rest.is_empty() {
                let (code, len) = font.code(rest);
                rest = rest.get(len..).unwrap_or_default();
                let t = font.text(code);
                self.spend(t.len() + 1 + font.spaces.len())?;
                out.push(&t);
                let mut w = font.advance(code) * st.size + st.char_gap;
                if len == 1 && code == 32 {
                    w += st.word_gap;
                }
                *tm = moved(tm, w * st.scale, 0.0);
            }
            let m = mul(tm, &st.ctm);
            out.end = Some((m[4], m[5]));
        }
        Some(())
    }

    fn font(&mut self, o: &PdfObj) -> Option<Rc<Font>> {
        if let Some(f) = o.reference().and_then(|n| self.fonts.get(&n)) {
            return Some(f.clone());
        }
        let d = self.resolve(o)?;
        let font = Rc::new(if d.get("Subtype")?.name() == Some("Type0") {
            self.composite(&d)?
        } else {
            self.simple(&d)?
        });
        if let Some(n) = o.reference() {
            self.fonts.insert(n, font.clone());
        }
        Some(font)
    }

    /// The character map of entry `key`, and its name when it is one.
    fn cmap_of(&mut self, d: &PdfObj, key: &str) -> (CMap, Option<String>) {
        let found = match d.get(key) {
            Some(PdfObj::Ref(n, _)) => self.object(*n, 0),
            o => o.map(|o| (o.clone(), None)),
        };
        match found {
            Some((PdfObj::Name(n), _)) => (CMap::default(), Some(n)),
            Some((PdfObj::Dict(d), Some(raw))) => {
                let data = self.decode(&d, raw).unwrap_or_default();
                (self.cmap(&data), None)
            }
            _ => (CMap::default(), None),
        }
    }

    fn cmap(&mut self, data: &[u8]) -> CMap {
        let mut map = CMap::default();
        let mut lx = Lex::new(data, 0);
        let mut args: Vec<PdfObj> = vec![];
        while let Some(op) = operator(&mut lx, &mut args) {
            if self.map(&mut map, &op, &args).is_none() {
                break;
            }
        }
        map
    }

    /// One `end…` operator of a character map.
    fn map(&mut self, map: &mut CMap, op: &str, args: &[PdfObj]) -> Option<()> {
        let code = |o: &PdfObj| match o {
            PdfObj::Str(s) => Some(number(s)),
            _ => None,
        };
        // The codes of a range with their rank, 65536 at most.
        let range = |r: &[PdfObj]| {
            let codes = code(&r[0]).zip(code(&r[1]));
            let codes = codes.map(|(a, b)| (a..=b.min(a.saturating_add(0xFFFF))).zip(0u32..));
            codes.into_iter().flatten()
        };
        match op {
            "endcodespacerange" => {
                for r in args.as_chunks::<2>().0 {
                    if let (PdfObj::Str(a), PdfObj::Str(b)) = (&r[0], &r[1])
                        && (1..=4).contains(&a.len())
                        && map.spaces.len() < 100
                    {
                        map.spaces.push((a.len(), number(a), number(b)));
                    }
                }
            }
            "endbfchar" => {
                for r in args.as_chunks::<2>().0 {
                    if let (Some(c), PdfObj::Str(t)) = (code(&r[0]), &r[1]) {
                        self.spend(32)?;
                        map.unicode.insert(c, utf16(t, 0));
                    }
                }
            }
            "endbfrange" => {
                for r in args.as_chunks::<3>().0 {
                    for (c, i) in range(r) {
                        let t = match &r[2] {
                            PdfObj::Str(t) => utf16(t, i),
                            PdfObj::Array(a) => match a.get(i as usize) {
                                Some(PdfObj::Str(t)) => utf16(t, 0),
                                _ => break,
                            },
                            _ => break,
                        };
                        self.spend(32)?;
                        map.unicode.insert(c, t);
                    }
                }
            }
            "endcidchar" => {
                for r in args.as_chunks::<2>().0 {
                    if let (Some(c), Some(cid)) = (code(&r[0]), r[1].int()) {
                        self.spend(32)?;
                        map.cids.insert(c, cid as u32);
                    }
                }
            }
            "endcidrange" => {
                for r in args.as_chunks::<3>().0 {
                    let Some(cid) = r[2].int() else { continue };
                    for (c, i) in range(r) {
                        self.spend(32)?;
                        map.cids.insert(c, (cid as u32).wrapping_add(i));
                    }
                }
            }
            _ => {}
        }
        Some(())
    }

    fn composite(&mut self, d: &PdfObj) -> Option<Font> {
        let (unicode, name) = self.cmap_of(d, "ToUnicode");
        let (codes, encoding) = self.cmap_of(d, "Encoding");
        let encoding = encoding.unwrap_or_default();
        let mut font = Font {
            // `ToUnicode /Identity-H`, or a predefined Unicode map.
            utf16: name.is_some() || encoding.contains("UCS2") || encoding.contains("UTF16"),
            unicode: unicode.unicode,
            cids: codes.cids,
            width: 1.0,
            ..Font::default()
        };
        if !font.utf16 && !encoding.starts_with("Identity") {
            font.spaces = if codes.spaces.is_empty() {
                unicode.spaces
            } else {
                codes.spaces
            };
        }
        let Some(PdfObj::Array(list)) = self.entry(d, "DescendantFonts") else {
            return Some(font);
        };
        let Some(cid) = list.first().and_then(|o| self.resolve(o)) else {
            return Some(font);
        };
        if let Some(w) = num(cid.get("DW")) {
            font.width = w / 1000.0;
        }
        let Some(PdfObj::Array(w)) = self.entry(&cid, "W") else {
            return Some(font);
        };
        // `c [w…]`: from c on; `c d w`: from c to d.
        let mut at = 0;
        while let Some(first) = w.get(at).and_then(PdfObj::int) {
            let first = first as u32;
            if let Some(PdfObj::Array(a)) = w.get(at + 1) {
                let widths = a.iter().map_while(|v| num(Some(v)));
                let codes = first..=u32::MAX;
                font.widths.extend(codes.zip(widths.map(|w| w / 1000.0)));
                at += 2;
                continue;
            }
            let last = w.get(at + 1).and_then(PdfObj::int);
            let (Some(last), Some(w)) = (last, num(w.get(at + 2))) else {
                break;
            };
            for c in first..=(last as u32).min(first.saturating_add(0xFFFF)) {
                self.spend(32)?;
                font.widths.insert(c, w / 1000.0);
            }
            at += 3;
        }
        Some(font)
    }

    fn simple(&mut self, d: &PdfObj) -> Option<Font> {
        // Its 256 codes.
        self.spend(4096)?;
        let kind = d.get("Subtype")?.name()?;
        let name = d.get("BaseFont").and_then(PdfObj::name).unwrap_or("");
        let encoding = self.entry(d, "Encoding");
        let base = match &encoding {
            Some(PdfObj::Name(n)) => Some(n.as_str()),
            Some(e) => e.get("BaseEncoding").and_then(PdfObj::name),
            // 🔸 A TrueType font that names none.
            None if kind == "TrueType" => Some("WinAnsiEncoding"),
            None => None,
        };
        let mut codes: Vec<String> = match base {
            Some("MacRomanEncoding") => (0..=255).map(|b| byte(b, "macintosh")).collect(),
            Some("WinAnsiEncoding") => (0..=255).map(|b| byte(b, "windows-1252")).collect(),
            // Their own characters, not letters: only what the file names.
            _ if name.ends_with("Symbol") || name.ends_with("Dingbats") => {
                vec![String::new(); 256]
            }
            _ => (0..=255).map(standard).collect(),
        };
        if let Some(PdfObj::Array(a)) = encoding.and_then(|e| self.entry(&e, "Differences")) {
            let mut at = 0;
            for o in a.iter().take(1024) {
                match o {
                    PdfObj::Num(v) => at = *v as usize,
                    PdfObj::Name(n) => {
                        self.spend(256 * n.split('_').count())?;
                        if let Some(c) = codes.get_mut(at) {
                            *c = glyph_text(n);
                        }
                        at = at.saturating_add(1);
                    }
                    _ => {}
                }
            }
        }
        let mut font = Font {
            simple: true,
            unicode: self.cmap_of(d, "ToUnicode").0.unicode,
            width: if name.contains("Courier") { 0.6 } else { 0.5 },
            ..Font::default()
        };
        if let Some(PdfObj::Array(w)) = self.entry(d, "Widths") {
            let first = d.get("FirstChar").and_then(PdfObj::int).unwrap_or(0);
            let unit = match matrix_of(d, "FontMatrix") {
                Some(m) if kind == "Type3" => m[0],
                _ => 0.001,
            };
            for (c, w) in (first as u32..=255).zip(&w) {
                if let Some(w) = num(Some(w)) {
                    font.widths.insert(c, w * unit);
                }
            }
        } else if !name.contains("Courier") {
            // One of the 14 standard fonts: Helvetica's advances, near
            // enough to Times' to tell a space.
            for (c, t) in (0u32..).zip(&codes) {
                let i = t.bytes().next().and_then(|b| b.checked_sub(b' '));
                if let Some(w) = i.and_then(|i| HELVETICA.get(usize::from(i))) {
                    font.widths.insert(c, f64::from(*w) / 1000.0);
                }
            }
        }
        font.encoding = codes;
        Some(font)
    }
}

/// UTF-16BE `b` with `add` added to its last unit; one byte is a Latin-1
/// character.
fn utf16(b: &[u8], add: u32) -> String {
    if let [b] = b {
        return char::from_u32(u32::from(*b) + add).map_or(String::new(), String::from);
    }
    let mut u: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .take(32)
        .map(|p| u16::from_be_bytes([p[0], p[1]]))
        .collect();
    if let Some(last) = u.last_mut() {
        *last = last.wrapping_add(add as u16);
    }
    String::from_utf16_lossy(&u)
}

/// Undoes the predictor of a `/DecodeParms`.
fn unpredict(mut data: Vec<u8>, p: &PdfObj) -> Option<Vec<u8>> {
    let int = |key, default| match p.get(key) {
        Some(v) => usize::try_from(v.int()?).ok().filter(|v| *v <= 1 << 20),
        None => Some(default),
    };
    let predictor = int("Predictor", 1)?;
    if predictor < 2 {
        return Some(data);
    }
    let depth = int("BitsPerComponent", 8)?;
    let bits = int("Colors", 1)?.checked_mul(depth)?;
    let stride = bits.checked_mul(int("Columns", 1)?)?.div_ceil(8);
    let pixel = (bits / 8).max(1);
    if stride == 0 {
        return None;
    }
    if predictor >= 10 {
        return unfilter(&data, stride, pixel);
    }
    // TIFF's, of whole bytes.
    if depth != 8 {
        return None;
    }
    for row in data.chunks_mut(stride) {
        for i in pixel..row.len() {
            row[i] = row[i].wrapping_add(row[i - pixel]);
        }
    }
    Some(data)
}

/// `None` past `max` bytes, too.
fn ascii85(data: &[u8], max: usize) -> Option<Vec<u8>> {
    let mut out = vec![];
    let mut group: Vec<u32> = vec![];
    let value = |g: &[u32]| {
        g.iter()
            .fold(0u32, |n, d| n.wrapping_mul(85).wrapping_add(*d))
            .to_be_bytes()
    };
    for &c in data {
        if out.len() > max {
            return None;
        }
        match c {
            b'~' => break,
            b'z' if group.is_empty() => out.extend([0; 4]),
            b'!'..=b'u' => group.push(u32::from(c - b'!')),
            c if c.is_ascii_whitespace() || c == 0 => {}
            _ => return None,
        }
        if group.len() == 5 {
            out.extend(value(&group));
            group.clear();
        }
    }
    let n = group.len();
    if n > 1 {
        group.resize(5, 84);
        out.extend(&value(&group)[..n - 1]);
    }
    Some(out)
}

/// Ligatures as their letters.
fn plain(c: char) -> String {
    match c {
        '\u{FB01}' => "fi".into(),
        '\u{FB02}' => "fl".into(),
        c => c.into(),
    }
}

/// Byte `b` in one of the encodings of `TextDecode`.
fn byte(b: u8, encoding: &str) -> String {
    let t = cal01::container::decode(&[b], encoding).unwrap_or_default();
    t.chars().map(plain).collect()
}

/// `StandardEncoding` from A1 to FB, a space for none.
const STANDARD: &str = concat!(
    "¡¢£⁄¥ƒ§¤'“«‹›\u{FB01}\u{FB02}",
    " –†‡· ¶•‚„”»…‰ ¿",
    " `´ˆ˜¯˘˙¨ ˚¸ ˝˛ˇ",
    "—               ",
    " Æ ª    ŁØŒº    ",
    " æ   ı  łøœß",
);

/// Byte `b` in `StandardEncoding`.
fn standard(b: u8) -> String {
    match b {
        b'\'' => "’".into(),
        b'`' => "‘".into(),
        0x20..0x7F => char::from(b).into(),
        0xA1.. => STANDARD
            .chars()
            .nth(usize::from(b - 0xA1))
            .filter(|c| *c != ' ')
            .map_or(String::new(), plain),
        _ => String::new(),
    }
}

/// Helvetica's advances, from the space to `~`.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// Glyph names (`Differences`) of consecutive characters from the first.
const GLYPHS: &[(u32, &str)] = &[
    (
        0x20,
        "space exclam quotedbl numbersign dollar percent ampersand quotesingle parenleft \
         parenright asterisk plus comma hyphen period slash zero one two three four five six \
         seven eight nine colon semicolon less equal greater question at",
    ),
    (
        0x5B,
        "bracketleft backslash bracketright asciicircum underscore grave",
    ),
    (0x7B, "braceleft bar braceright asciitilde"),
    (
        0xA0,
        "nbspace exclamdown cent sterling currency yen brokenbar section dieresis copyright \
         ordfeminine guillemotleft logicalnot softhyphen registered macron degree plusminus \
         twosuperior threesuperior acute mu paragraph periodcentered cedilla onesuperior \
         ordmasculine guillemotright onequarter onehalf threequarters questiondown Agrave Aacute \
         Acircumflex Atilde Adieresis Aring AE Ccedilla Egrave Eacute Ecircumflex Edieresis \
         Igrave Iacute Icircumflex Idieresis Eth Ntilde Ograve Oacute Ocircumflex Otilde \
         Odieresis multiply Oslash Ugrave Uacute Ucircumflex Udieresis Yacute Thorn germandbls \
         agrave aacute acircumflex atilde adieresis aring ae ccedilla egrave eacute ecircumflex \
         edieresis igrave iacute icircumflex idieresis eth ntilde ograve oacute ocircumflex \
         otilde odieresis divide oslash ugrave uacute ucircumflex udieresis yacute thorn \
         ydieresis Amacron amacron Abreve abreve Aogonek aogonek Cacute cacute Ccircumflex \
         ccircumflex Cdotaccent cdotaccent Ccaron ccaron Dcaron dcaron Dcroat dcroat Emacron \
         emacron Ebreve ebreve Edotaccent edotaccent Eogonek eogonek Ecaron ecaron Gcircumflex \
         gcircumflex Gbreve gbreve Gdotaccent gdotaccent Gcommaaccent gcommaaccent Hcircumflex \
         hcircumflex Hbar hbar Itilde itilde Imacron imacron Ibreve ibreve Iogonek iogonek \
         Idotaccent dotlessi IJ ij Jcircumflex jcircumflex Kcommaaccent kcommaaccent \
         kgreenlandic Lacute lacute Lcommaaccent lcommaaccent Lcaron lcaron Ldot ldot Lslash \
         lslash Nacute nacute Ncommaaccent ncommaaccent Ncaron ncaron napostrophe Eng eng \
         Omacron omacron Obreve obreve Ohungarumlaut ohungarumlaut OE oe Racute racute \
         Rcommaaccent rcommaaccent Rcaron rcaron Sacute sacute Scircumflex scircumflex Scedilla \
         scedilla Scaron scaron Tcommaaccent tcommaaccent Tcaron tcaron Tbar tbar Utilde utilde \
         Umacron umacron Ubreve ubreve Uring uring Uhungarumlaut uhungarumlaut Uogonek uogonek \
         Wcircumflex wcircumflex Ycircumflex ycircumflex Ydieresis Zacute zacute Zdotaccent \
         zdotaccent Zcaron zcaron longs",
    ),
    (0x192, "florin"),
    (0x2C6, "circumflex caron"),
    (0x2D8, "breve dotaccent ring ogonek tilde hungarumlaut"),
    (0x2013, "endash emdash"),
    (0x2018, "quoteleft quoteright quotesinglbase"),
    (0x201C, "quotedblleft quotedblright quotedblbase"),
    (0x2020, "dagger daggerdbl bullet"),
    (0x2026, "ellipsis"),
    (0x2030, "perthousand"),
    (0x2039, "guilsinglleft guilsinglright"),
    (0x2044, "fraction"),
    (0x20AC, "Euro"),
    (0x2122, "trademark"),
    (0x2212, "minus"),
];

/// The characters of a glyph name: `eacute`, `f_i`, `a.alt`, `uni00E9`,
/// `u1F600`; none for a name that says nothing.
fn glyph_text(name: &str) -> String {
    let name = name.split('.').next().unwrap_or("");
    name.split('_').map(glyph_part).collect()
}

fn glyph_part(name: &str) -> String {
    if matches!(name, "fi" | "fl" | "ff" | "ffi" | "ffl")
        || (name.len() == 1 && name.as_bytes()[0].is_ascii_alphabetic())
    {
        return name.into();
    }
    let found = GLYPHS.iter().find_map(|(first, list)| {
        let i = list.split(' ').position(|x| x == name)?;
        char::from_u32(first + u32::try_from(i).ok()?)
    });
    if let Some(c) = found {
        return c.into();
    }
    let hex = |h: &str| u32::from_str_radix(h, 16).ok();
    if let Some(h) = name.strip_prefix("uni")
        && h.len() >= 4
        && h.is_ascii()
    {
        let units: Option<Vec<u16>> = (0..h.len() / 4)
            .map(|i| u16::try_from(hex(&h[4 * i..4 * i + 4])?).ok())
            .collect();
        return units.map_or(String::new(), |u| String::from_utf16_lossy(&u));
    }
    name.strip_prefix('u')
        .filter(|h| (4..=6).contains(&h.len()))
        .and_then(hex)
        .and_then(char::from_u32)
        .map_or(String::new(), String::from)
}

#[cfg(test)]
mod tests {
    use super::{glyph_text, standard};

    #[test]
    fn names_and_standard_encoding() {
        for (name, text) in [
            ("A", "A"),
            ("at", "@"),
            ("tilde", "˜"),
            ("ydieresis", "ÿ"),
            ("Amacron", "Ā"),
            ("dotlessi", "ı"),
            ("Zcaron", "Ž"),
            ("longs", "ſ"),
            ("f_f_i", "ffi"),
            ("eacute.sc", "é"),
            ("uni00E90041", "éA"),
            ("u1F600", "😀"),
            ("g123", ""),
            ("uniéé", ""),
            (".notdef", ""),
        ] {
            assert_eq!(glyph_text(name), text, "{name}");
        }
        for (b, text) in [
            (0x27, "’"),
            (0xA1, "¡"),
            (0xAE, "fi"),
            (0xB0, ""),
            (0xB7, "•"),
            (0xBF, "¿"),
            (0xCF, "ˇ"),
            (0xD0, "—"),
            (0xE1, "Æ"),
            (0xE8, "Ł"),
            (0xF1, "æ"),
            (0xF5, "ı"),
            (0xFB, "ß"),
        ] {
            assert_eq!(standard(b), text, "{b:X}");
        }
    }
}
