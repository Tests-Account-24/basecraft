//! LAY-10 v1.0: the file's icon library (catalogue `1f`) and the SVG
//! side of button icons. A button's field 16.4–16.6 is
//! [`crate::layouts::ButtonIcon`].
//!
//! - One icon is node `1f/05/<n>`: `02` the stream directory
//!   ([`stream_directory`]), `04` a 16-byte id (also the key of the index
//!   `1f/01/08/<id>`), `12` = `00000001`, and the streams under keys named
//!   by their ASCII type: [`FNAM`] (a path list `image` + the file name,
//!   [`fnam`]), [`GLPH`] (`01`), [`SVG`] (the SVG text).
//! - [`add_icon`] / [`read_icons`]; [`import_svg`] is FileMaker's import
//!   rewrite (content wrapped in `<g class="fm_fill">`, CR LF).
//! - BaseCraft ships no built-in drawings: a « built-in » icon is the
//!   caller's SVG stored as [`DEFAULT_ICON_NAME`]; [`PLACEHOLDER_SVG`] is
//!   BaseCraft's own neutral default (a disc).
//! - [`svg_icon_paths`]: the SVG subset BaseCraft draws (`path` with
//!   any path data, `rect`, `circle`; `fill`, `stroke`, `stroke-width`
//!   attributes; `viewBox`) to [`IconPath`]s for [`crate::pdf`].
//!
//! Choices, each 🔸 or silent in the spec:
//! - FNAM is a SCH-05 path list whose « scheme » is `image` and whose
//!   folder is empty (`00`): this is what makes the observed sizes (18 for
//!   `ic.svg`, 24 for `_default.svg`) and the clipboard hex add up;
//! - the index value `1f/01/08/<id>` is the icon's number as an id value
//!   (`01 <n>`); key `12` is always `00000001`; `GLPH` always `01`;
//! - a new icon takes the number above every existing one, from 1; adding
//!   the same name and (rewritten) SVG again returns the existing number
//!   (a built-in icon is copied once, « when it is first used »);
//! - nothing ever removes an icon (an imported icon outlives its button);
//! - the import rewrite keeps everything up to the root's open tag and
//!   from its close tag, trims the content, and leaves an SVG already
//!   using `fm_fill` unwrapped;
//! - a pasted icon (`<ButtonObj>` of the clipboard) is matched by name and
//!   drawing, as [`add_icon`] does.

use std::collections::BTreeMap;

use crate::occurrences::{SourcePath, encode_paths, parse_paths};
use crate::pdf::{IconPath, Seg, Stroke};
use crate::stream::{FullKey, Key};
use crate::tables::{
    Author, Items, TableError, commit, get, id_value, items, key_number, marker, new_uid,
    parse_key_number, touch,
};
use crate::tree::ItemKey;
use crate::update::Layout as Storage;

/// The icon catalogue.
pub const LIBRARY: u8 = 0x1F;
/// Stream types, which are also the keys of the streams.
pub const FNAM: [u8; 4] = *b"FNAM";
pub const GLPH: [u8; 4] = *b"GLPH";
pub const SVG: [u8; 4] = *b"SVG ";
/// The folder of every icon name.
pub const ICON_FOLDER: &str = "image";
/// The name a built-in icon is stored under.
pub const DEFAULT_ICON_NAME: &str = "_default.svg";
/// BaseCraft's own neutral default icon (drawn for BaseCraft: a disc).
pub const PLACEHOLDER_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" \
width=\"24\" height=\"24\" viewBox=\"0 0 24 24\">\r\n<g class=\"fm_fill\">\r\n\
<circle cx=\"12\" cy=\"12\" r=\"8\"/>\r\n</g>\r\n</svg>\r\n";

const ENTRIES: u8 = 0x05;
const HEADER: u8 = 0x01;
const ID_INDEX: u8 = 0x08;
const DIRECTORY: u8 = 0x02;
const ID: u8 = 0x04;
const KEY_12: u8 = 0x12;
const UID: u8 = 0xD8;

/// One icon of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    /// `n` of `1f/05/<n>`, a button's 16.4.
    pub number: u32,
    /// The file name of `FNAM` (`ic.svg`, `_default.svg`).
    pub name: String,
    /// `GLPH`.
    pub glyph: Vec<u8>,
    /// `SVG `.
    pub svg: String,
    /// Key `04`.
    pub id: Vec<u8>,
}

/// The node `1f/05/<n>`.
pub fn icon_node(n: u32) -> Option<FullKey> {
    Some(vec![vec![LIBRARY], vec![ENTRIES], key_number(n)?])
}

/// The directory `02`: a 2-byte count, then per stream its type and its
/// 4-byte length (`0003 FNAM 00000012 GLPH 00000001 SVG 00000115`).
pub fn stream_directory(streams: &[([u8; 4], usize)]) -> Option<Vec<u8>> {
    let mut out = u16::try_from(streams.len()).ok()?.to_be_bytes().to_vec();
    for (t, len) in streams {
        out.extend(t);
        out.extend(u32::try_from(*len).ok()?.to_be_bytes());
    }
    Some(out)
}

/// The `FNAM` stream of file name `name`: `00000001 05 "image" 00 <count>
/// <name>`, XOR-5A.
pub fn fnam(name: &str) -> Option<Vec<u8>> {
    encode_paths(&[SourcePath {
        scheme: ICON_FOLDER.into(),
        dir: String::new(),
        name: name.into(),
    }])
}

/// FileMaker's rewrite of an imported SVG: the root's content wrapped in
/// `<g class="fm_fill">`, every line ending CR LF.
pub fn import_svg(svg: &str) -> String {
    let lf = svg.replace("\r\n", "\n").replace('\r', "\n");
    let wrapped = (|| {
        if lf.contains("fm_fill") {
            return None;
        }
        let start = lf.find("<svg")?;
        let open = start + lf[start..].find('>')? + 1;
        let close = lf.rfind("</svg")?;
        (close >= open && !lf[..open].ends_with("/>")).then(|| {
            format!(
                "{}\n<g class=\"fm_fill\">\n{}\n</g>\n{}",
                &lf[..open],
                lf[open..close].trim(),
                &lf[close..]
            )
        })
    })();
    wrapped.unwrap_or(lf).replace('\n', "\r\n")
}

fn icons_of(m: &Items) -> BTreeMap<u32, Icon> {
    let base = [vec![LIBRARY], vec![ENTRIES]];
    let mut out = BTreeMap::new();
    for k in m
        .keys()
        .filter(|k| k.full.len() > 2 && k.full.starts_with(&base))
    {
        let Some(n) = parse_key_number(&k.full[2]) else {
            continue;
        };
        if out.contains_key(&n) {
            continue;
        }
        let at = &k.full[..3];
        let val = |key: &[u8]| {
            let mut p = at.to_vec();
            p.push(key.to_vec());
            get(m, p).cloned().unwrap_or_default()
        };
        let name = parse_paths(&val(&FNAM))
            .and_then(|p| p.into_iter().next())
            .map(|p| p.name)
            .unwrap_or_default();
        out.insert(
            n,
            Icon {
                number: n,
                name,
                glyph: val(&GLPH),
                svg: String::from_utf8_lossy(&val(&SVG)).into_owned(),
                id: val(&[ID]),
            },
        );
    }
    out
}

/// The streams of icon `n`, as the clipboard carries them.
pub(crate) fn streams_of(m: &Items, n: u32) -> Vec<([u8; 4], Vec<u8>)> {
    let Some(at) = icon_node(n) else {
        return vec![];
    };
    let stream = |k: [u8; 4]| Some((k, get(m, [&at[..], &[k.to_vec()]].concat())?.clone()));
    [FNAM, GLPH, SVG].into_iter().filter_map(stream).collect()
}

/// The icon library, by number.
pub fn read_icons(file: &[u8]) -> Result<BTreeMap<u32, Icon>, TableError> {
    Ok(icons_of(&crate::tables::items_under(
        file,
        &[vec![LIBRARY]],
    )?))
}

/// Adds the SVG `svg` named `file_name` to the library (after
/// [`import_svg`]) and returns its number, the button's 16.4; an icon of
/// the same name and SVG already there is returned instead. For a
/// built-in icon, `file_name` is [`DEFAULT_ICON_NAME`].
pub fn add_icon(
    file: &mut Vec<u8>,
    svg: &str,
    file_name: &str,
    who: Author<'_>,
    storage: Storage,
) -> Result<u32, TableError> {
    let svg = import_svg(svg);
    let before = items(file)?;
    let icons = icons_of(&before);
    if let Some(i) = icons.values().find(|i| i.name == file_name && i.svg == svg) {
        return Ok(i.number);
    }
    let n = icons.keys().max().map_or(Some(1), |n| n.checked_add(1));
    let n = n.ok_or(TableError::NoId)?;
    let at = icon_node(n).ok_or(TableError::NoId)?;
    let name = fnam(file_name).ok_or(TableError::NoId)?;
    let glyph = vec![1];
    let dir = stream_directory(&[(FNAM, name.len()), (GLPH, 1), (SVG, svg.len())])
        .ok_or(TableError::NoId)?;
    let id = new_uid();
    let mut m = before.clone();
    let index = vec![vec![LIBRARY], vec![HEADER], vec![ID_INDEX]];
    for node in [&index[..1], &index[..2], &index[..], &at[..2], &at[..]] {
        if !m.contains_key(&ItemKey::value(node.to_vec())) {
            marker(&mut m, node);
        }
    }
    let put = |m: &mut Items, key: &[u8], v: Vec<u8>| {
        let mut p = at.clone();
        p.push(key.to_vec());
        m.insert(ItemKey::value(p), v);
    };
    put(&mut m, &[DIRECTORY], dir);
    put(&mut m, &[ID], id.clone());
    put(&mut m, &[KEY_12], vec![0, 0, 0, 1]);
    put(&mut m, &FNAM, name);
    put(&mut m, &GLPH, glyph);
    put(&mut m, &SVG, svg.into_bytes());
    put(&mut m, &[UID], new_uid());
    let mut ix: Vec<Key> = index;
    ix.push(id);
    m.insert(ItemKey::value(ix), id_value(n).ok_or(TableError::NoId)?);
    touch(&mut m, &at, who)?;
    commit(file, &before, &m, storage)?;
    Ok(n)
}

// ---------------------------------------------------------------- SVG → PDF

/// Inherited paint of an SVG group.
#[derive(Debug, Clone, Copy)]
struct Paint {
    fill: Option<[f64; 3]>,
    stroke: Option<[f64; 3]>,
    width: f64,
    /// The `transform`s in force, as an affine `[a b c d e f]`.
    m: [f64; 6],
}

const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m` then `n` applied inside it (`m × n`).
fn compose(m: [f64; 6], n: [f64; 6]) -> [f64; 6] {
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

/// An SVG `transform` list (matrix, translate, scale, rotate, skewX,
/// skewY); `None` when it does not parse.
fn transform(v: &str) -> Option<[f64; 6]> {
    let mut m = IDENTITY;
    let mut rest = v.trim();
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let close = open + rest[open..].find(')')?;
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let a = numbers(&rest[open + 1..close]);
        let n = match (name, a.as_slice()) {
            ("matrix", &[a, b, c, d, e, f]) => [a, b, c, d, e, f],
            ("translate", &[x]) => [1.0, 0.0, 0.0, 1.0, x, 0.0],
            ("translate", &[x, y]) => [1.0, 0.0, 0.0, 1.0, x, y],
            ("scale", &[s]) => [s, 0.0, 0.0, s, 0.0, 0.0],
            ("scale", &[x, y]) => [x, 0.0, 0.0, y, 0.0, 0.0],
            ("rotate", &[r, ref c @ ..]) if c.is_empty() || c.len() == 2 => {
                let (s, co) = r.to_radians().sin_cos();
                let rot = [co, s, -s, co, 0.0, 0.0];
                match c {
                    &[x, y] => compose(
                        compose([1.0, 0.0, 0.0, 1.0, x, y], rot),
                        [1.0, 0.0, 0.0, 1.0, -x, -y],
                    ),
                    _ => rot,
                }
            }
            ("skewX", &[t]) => [1.0, 0.0, t.to_radians().tan(), 1.0, 0.0, 0.0],
            ("skewY", &[t]) => [1.0, t.to_radians().tan(), 0.0, 1.0, 0.0, 0.0],
            _ => return None,
        };
        m = compose(m, n);
        rest = rest[close + 1..].trim_start();
    }
    Some(m)
}

/// `<name attr="v" …>`: the name, the attributes, whether it closes.
struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
    end: bool,
    empty: bool,
}

fn tags(svg: &str) -> Vec<Tag<'_>> {
    let mut out = vec![];
    let mut rest = svg;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let Some(j) = rest.find('>') else { break };
        let body = &rest[..j];
        rest = &rest[j + 1..];
        if body.starts_with(['?', '!']) {
            continue;
        }
        let end = body.starts_with('/');
        let empty = body.ends_with('/');
        let body = body.trim_start_matches('/').trim_end_matches('/');
        let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
        let mut attrs = vec![];
        let mut a = &body[name_end..];
        while let Some(eq) = a.find('=') {
            let key = a[..eq].trim();
            let v = a[eq + 1..].trim_start();
            let Some(q) = v.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                break;
            };
            let Some(close) = v[1..].find(q) else { break };
            attrs.push((key, &v[1..=close]));
            a = &v[close + 2..];
        }
        out.push(Tag {
            name: &body[..name_end],
            attrs,
            end,
            empty,
        });
    }
    out
}

/// `#rgb`, `#rrggbb` and a few names; `Some(None)` for `none`.
fn colour(v: &str) -> Option<Option<[f64; 3]>> {
    let v = v.trim();
    let hex = |s: &str| u8::from_str_radix(s, 16).ok().map(|b| f64::from(b) / 255.0);
    Some(Some(match v {
        "none" => return Some(None),
        "black" => [0.0; 3],
        "white" => [1.0; 3],
        "red" => [1.0, 0.0, 0.0],
        _ => {
            let h = v.strip_prefix('#').filter(|h| h.is_ascii())?;
            let h: String = match h.len() {
                3 => h.chars().flat_map(|c| [c, c]).collect(),
                6 => h.into(),
                _ => return None,
            };
            [hex(&h[0..2])?, hex(&h[2..4])?, hex(&h[4..6])?]
        }
    }))
}

fn numbers(s: &str) -> Vec<f64> {
    s.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .collect()
}

/// The tokens of a path `d`: commands and numbers (`-1.5.5e2` is three
/// numbers: a sign or a second point starts the next one).
fn path_tokens(d: &str) -> Option<Vec<Result<char, f64>>> {
    let mut out = vec![];
    let b = d.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() && c != b'e' && c != b'E' {
            out.push(Ok(char::from(c)));
            i += 1;
        } else if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.') {
            let start = i;
            i += usize::from(matches!(c, b'-' | b'+'));
            let mut dot = false;
            while i < b.len() {
                match b[i] {
                    b'0'..=b'9' => i += 1,
                    b'.' if !dot => {
                        dot = true;
                        i += 1;
                    }
                    b'e' | b'E' => {
                        i += 1;
                        i += usize::from(i < b.len() && matches!(b[i], b'-' | b'+'));
                    }
                    _ => break,
                }
            }
            out.push(Err(d[start..i].parse().ok()?));
        } else if c.is_ascii_whitespace() || c == b',' {
            i += 1;
        } else {
            return None;
        }
    }
    Some(out)
}

/// A path `d` (SVG path data: M L H V C S Q T A Z, absolute and
/// relative) as absolute moves, lines and cubic curves; `None` when it
/// does not parse.
fn path_segs(d: &str) -> Option<Vec<Seg>> {
    let tokens = path_tokens(d)?;
    let mut out = vec![];
    let (mut cur, mut start) = ((0.0, 0.0), (0.0, 0.0));
    // The last control point, for S (cubic) and T (quadratic).
    let mut last_c: Option<(f64, f64)> = None;
    let mut last_q: Option<(f64, f64)> = None;
    let mut i = 0;
    let mut cmd = ' ';
    while i < tokens.len() {
        if let Ok(c) = tokens[i] {
            cmd = c;
            i += 1;
            if matches!(c, 'Z' | 'z') {
                out.push(Seg::Close);
                cur = start;
                (last_c, last_q) = (None, None);
                continue;
            }
        }
        let arity = match cmd.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => return None,
        };
        let mut n = Vec::with_capacity(arity);
        for _ in 0..arity {
            match tokens.get(i) {
                Some(Err(v)) => n.push(*v),
                _ => return None,
            }
            i += 1;
        }
        let rel = cmd.is_ascii_lowercase();
        let pt = |k: usize| {
            if rel {
                (cur.0 + n[k], cur.1 + n[k + 1])
            } else {
                (n[k], n[k + 1])
            }
        };
        let reflect =
            |c: Option<(f64, f64)>| c.map_or(cur, |c| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1));
        let (mut nc, mut nq) = (None, None);
        let to = match cmd.to_ascii_uppercase() {
            'M' => {
                let p = pt(0);
                out.push(Seg::Move(p.0, p.1));
                start = p;
                // Further pairs are lines.
                cmd = if rel { 'l' } else { 'L' };
                p
            }
            'L' => {
                let p = pt(0);
                out.push(Seg::Line(p.0, p.1));
                p
            }
            'H' => {
                let p = (if rel { cur.0 + n[0] } else { n[0] }, cur.1);
                out.push(Seg::Line(p.0, p.1));
                p
            }
            'V' => {
                let p = (cur.0, if rel { cur.1 + n[0] } else { n[0] });
                out.push(Seg::Line(p.0, p.1));
                p
            }
            'C' | 'S' => {
                let (c1, c2, p) = if cmd.eq_ignore_ascii_case(&'C') {
                    (pt(0), pt(2), pt(4))
                } else {
                    (reflect(last_c), pt(0), pt(2))
                };
                out.push(Seg::Curve(c1.0, c1.1, c2.0, c2.1, p.0, p.1));
                nc = Some(c2);
                p
            }
            'Q' | 'T' => {
                let (q, p) = if cmd.eq_ignore_ascii_case(&'Q') {
                    (pt(0), pt(2))
                } else {
                    (reflect(last_q), pt(0))
                };
                let c1 = (
                    cur.0 + 2.0 / 3.0 * (q.0 - cur.0),
                    cur.1 + 2.0 / 3.0 * (q.1 - cur.1),
                );
                let c2 = (p.0 + 2.0 / 3.0 * (q.0 - p.0), p.1 + 2.0 / 3.0 * (q.1 - p.1));
                out.push(Seg::Curve(c1.0, c1.1, c2.0, c2.1, p.0, p.1));
                nq = Some(q);
                p
            }
            _ => {
                let p = pt(5);
                arc(
                    &mut out,
                    cur,
                    (n[0], n[1]),
                    n[2],
                    n[3] != 0.0,
                    n[4] != 0.0,
                    p,
                );
                p
            }
        };
        cur = to;
        (last_c, last_q) = (nc, nq);
    }
    Some(out)
}

/// An elliptical arc from `p0` to `p` (SVG's endpoint form) as cubic
/// curves of at most a quarter turn each; a line when a radius is 0.
fn arc(
    out: &mut Vec<Seg>,
    p0: (f64, f64),
    r: (f64, f64),
    angle: f64,
    large: bool,
    sweep: bool,
    p: (f64, f64),
) {
    let (mut rx, mut ry) = (r.0.abs(), r.1.abs());
    if rx == 0.0 || ry == 0.0 || p0 == p {
        out.push(Seg::Line(p.0, p.1));
        return;
    }
    let (sin, cos) = angle.to_radians().sin_cos();
    let (dx, dy) = ((p0.0 - p.0) / 2.0, (p0.1 - p.1) / 2.0);
    let (x1, y1) = (cos * dx + sin * dy, -sin * dx + cos * dy);
    let l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if l > 1.0 {
        (rx, ry) = (rx * l.sqrt(), ry * l.sqrt());
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let (cx1, cy1) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let c = (
        cos * cx1 - sin * cy1 + (p0.0 + p.0) / 2.0,
        sin * cx1 + cos * cy1 + (p0.1 + p.1) / 2.0,
    );
    let ang = |ux: f64, uy: f64| uy.atan2(ux);
    let t1 = ang((x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = ang((-x1 - cx1) / rx, (-y1 - cy1) / ry) - t1;
    let tau = std::f64::consts::TAU;
    if sweep && dt < 0.0 {
        dt += tau;
    } else if !sweep && dt > 0.0 {
        dt -= tau;
    }
    let parts = (dt.abs() / (tau / 4.0)).ceil().max(1.0);
    let step = dt / parts;
    let e = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |t: f64| {
        let (s, co) = t.sin_cos();
        (rx * co, ry * s)
    };
    let world = |(x, y): (f64, f64)| (c.0 + cos * x - sin * y, c.1 + sin * x + cos * y);
    let mut t = t1;
    for _ in 0..parts as usize {
        let (a, b) = (point(t), point(t + step));
        let c1 = world((a.0 - e * a.1 * rx / ry, a.1 + e * a.0 * ry / rx));
        let c2 = world((b.0 + e * b.1 * rx / ry, b.1 - e * b.0 * ry / rx));
        let end = world(b);
        out.push(Seg::Curve(c1.0, c1.1, c2.0, c2.1, end.0, end.1));
        t += step;
    }
    if let Some(Seg::Curve(.., x, y)) = out.last_mut() {
        (*x, *y) = p;
    }
}

/// A circle as four curves, control points at 0.552 of the radius, from
/// the top clockwise (y down), as PRN-02 §2.8.6.
fn circle(cx: f64, cy: f64, r: f64) -> Vec<Seg> {
    let k = 0.552 * r;
    vec![
        Seg::Move(cx, cy - r),
        Seg::Curve(cx + k, cy - r, cx + r, cy - k, cx + r, cy),
        Seg::Curve(cx + r, cy + k, cx + k, cy + r, cx, cy + r),
        Seg::Curve(cx - k, cy + r, cx - r, cy + k, cx - r, cy),
        Seg::Curve(cx - r, cy - k, cx - k, cy - r, cx, cy - r),
        Seg::Close,
    ]
}

/// A rectangle as PRN-02 §2.8.6: four lines back to the start, then `h`.
fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Seg> {
    vec![
        Seg::Move(x, y),
        Seg::Line(x + w, y),
        Seg::Line(x + w, y + h),
        Seg::Line(x, y + h),
        Seg::Line(x, y),
        Seg::Close,
    ]
}

/// The SVG subset BaseCraft writes, as [`IconPath`]s in
/// [`crate::pdf::ICON_VIEW`] units (the `viewBox` scaled to it). Inside
/// a `fm_fill` group the default fill is `icon_colour`; outside it,
/// black (SVG's default); an element's own `fill` wins. Returns the
/// paths and a note per element or attribute skipped (🔸 outside the
/// subset).
pub fn svg_icon_paths(svg: &str, icon_colour: [f64; 3]) -> (Vec<IconPath>, Vec<String>) {
    let mut paths = vec![];
    let mut notes = vec![];
    let mut stack = vec![Paint {
        fill: Some([0.0; 3]),
        stroke: None,
        width: 1.0,
        m: IDENTITY,
    }];
    let (mut origin, mut scale) = ((0.0, 0.0), 1.0);
    for t in tags(svg) {
        if t.end {
            if matches!(t.name, "g" | "svg") && stack.len() > 1 {
                stack.pop();
            }
            continue;
        }
        let attr = |n: &str| t.attrs.iter().find(|a| a.0 == n).map(|a| a.1);
        let mut paint = *stack.last().unwrap_or(&Paint {
            fill: None,
            stroke: None,
            width: 1.0,
            m: IDENTITY,
        });
        if t.name == "g" && attr("class").is_some_and(|c| c.split(' ').any(|c| c == "fm_fill")) {
            paint.fill = Some(icon_colour);
        }
        for (k, v) in &t.attrs {
            match *k {
                "fill" | "stroke" => match colour(v) {
                    Some(c) if *k == "fill" => paint.fill = c,
                    Some(c) => paint.stroke = c,
                    None => notes.push(format!("<{}> {k}=\"{v}\" skipped", t.name)),
                },
                "stroke-width" => match v.trim().parse() {
                    Ok(w) => paint.width = w,
                    Err(_) => notes.push(format!("<{}> stroke-width=\"{v}\" skipped", t.name)),
                },
                "transform" => match transform(v) {
                    Some(n) => paint.m = compose(paint.m, n),
                    None => notes.push(format!("<{}> transform=\"{v}\" skipped", t.name)),
                },
                "style" | "opacity" | "fill-opacity" | "stroke-opacity" => {
                    notes.push(format!("<{}> {k} skipped", t.name))
                }
                _ => {}
            }
        }
        let num = |n: &str| attr(n).and_then(|v| v.trim().parse::<f64>().ok());
        let segs = match t.name {
            "svg" => {
                if let [x, y, w, _] = numbers(attr("viewBox").unwrap_or(""))[..]
                    && w > 0.0
                {
                    (origin, scale) = ((x, y), crate::pdf::ICON_VIEW / w);
                }
                if !t.empty {
                    stack.push(paint);
                }
                None
            }
            "g" => {
                if !t.empty {
                    stack.push(paint);
                }
                None
            }
            "rect" => Some(rect(
                num("x").unwrap_or(0.0),
                num("y").unwrap_or(0.0),
                num("width").unwrap_or(0.0),
                num("height").unwrap_or(0.0),
            )),
            "circle" => Some(circle(
                num("cx").unwrap_or(0.0),
                num("cy").unwrap_or(0.0),
                num("r").unwrap_or(0.0),
            )),
            "polygon" | "polyline" => {
                let n = numbers(attr("points").unwrap_or(""));
                let mut segs: Vec<Seg> = n
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(i, p)| match i {
                        0 => Seg::Move(p[0], p[1]),
                        _ => Seg::Line(p[0], p[1]),
                    })
                    .collect();
                if t.name == "polygon" && !segs.is_empty() {
                    segs.push(Seg::Close);
                }
                Some(segs)
            }
            "path" => {
                let s = path_segs(attr("d").unwrap_or(""));
                if s.is_none() {
                    notes.push("<path> d not understood, skipped".into());
                }
                s
            }
            other => {
                notes.push(format!("<{other}> skipped"));
                None
            }
        };
        let Some(segs) = segs else { continue };
        let m = paint.m;
        let at = |x: f64, y: f64| {
            let (x, y) = (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
            ((x - origin.0) * scale, (y - origin.1) * scale)
        };
        let segs = segs
            .into_iter()
            .map(|s| match s {
                Seg::Move(x, y) => {
                    let (x, y) = at(x, y);
                    Seg::Move(x, y)
                }
                Seg::Line(x, y) => {
                    let (x, y) = at(x, y);
                    Seg::Line(x, y)
                }
                Seg::Curve(a, b, c, d, e, f) => {
                    let ((a, b), (c, d), (e, f)) = (at(a, b), at(c, d), at(e, f));
                    Seg::Curve(a, b, c, d, e, f)
                }
                Seg::Close => Seg::Close,
            })
            .collect();
        paths.push(IconPath {
            segs,
            fill: paint.fill,
            stroke: paint.stroke.map(|rgb| Stroke {
                width: paint.width * scale,
                rgb,
            }),
        });
    }
    (paths, notes)
}
