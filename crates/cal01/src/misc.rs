//! CAL-21 v1.0: miscellaneous functions.
//!
//! - Paths (§2.1) on [`crate::Context::windows`]: Windows (observed) uses
//!   `file:/C:/…`, `C:` being the current drive (🔸). Elsewhere (🔸
//!   unobserved) a POSIX path gets no drive and `filemac:` is accepted.
//! - `GetFieldName` / `GetBaseTableName` (§2.2) through the design hook.
//! - `GetRecordIDsFromFoundSet` (§2.3) from [`crate::Context::found_ids`];
//!   🔸 a range of one record is `n`.
//! - `GetLayoutObjectAttribute` (§2.4): the named object of the current
//!   layout ([`crate::Design::current_layout`]), bounds offset by
//!   [`WINDOW_ORIGIN`]; `name` is always empty (🔸). LAY-02 v1.4 §2.9:
//!   `isFrontTabPanel` and `isFrontPanel` are both
//!   [`LayoutObject::front`]; `enclosingObject` is the nearest named
//!   object holding it (a panel, a popover button, a button bar),
//!   `containedObjects` its content as `LayoutObjectNames` lists it
//!   (`n6¶<¶>` for a popover button); a portal neither encloses nor
//!   contains (its field `pt` gave empty). LAY-05:
//!   `isObjectHidden` is 1 when the object's hide calculation
//!   ([`crate::design::LayoutObject::hide`]) is true on the current record
//!   (a failed evaluation is false 🔸); `content` is unaffected.
//!   LAY-03: `content` of an object with a format is its displayed text
//!   ([`crate::display`]), from the stored text when the hook gives it.
//!   LAY-06: the bounds are [`LayoutObject::shown`] (anchors applied) when
//!   the hook gives them. LAY-09: `content` of an object without a field
//!   is its text through [`crate::Design::merge_text`]. NET-05: a web
//!   viewer's `source` is [`LayoutObject::text`] and its `content`
//!   [`LayoutObject::style`], as the hook fills them.
//! - Objects, add-ons and persistent data (§2.5): the not-found results.

use crate::design::{self, Design, LayoutObject};
use crate::eval::R;
use crate::{Context, Value};

/// The functions of this module with their parameter ranges.
/// `LayoutObjectUUID` is written without parentheses.
pub const FUNCTIONS: &[(&str, usize, usize)] = &[
    ("ConvertFromFileMakerPath", 2, 2),
    ("ConvertToFileMakerPath", 2, 2),
    ("GetAddonInfo", 1, 1),
    ("GetBaseTableName", 1, 1),
    ("GetFieldName", 1, 1),
    ("GetLayoutObjectAttribute", 2, 4),
    ("GetLayoutObjectOwnerInfo", 1, 1),
    ("GetPersistentData", 2, 2),
    ("GetRecordIDsFromFoundSet", 1, 2),
    ("ListPersistentDataIDs", 1, 1),
];

/// `PosixPath`, `WinPath`, `URLPath`, by lower-cased name.
pub fn path_constant(lw: &str) -> Option<i64> {
    Some(match lw {
        "posixpath" => 1,
        "winpath" => 2,
        "urlpath" => 3,
        _ => return None,
    })
}

/// The `GetRecordIDsFromFoundSet` types (v1.1.2 §2.3), by lower-cased name.
pub fn found_set_constant(lw: &str) -> Option<i64> {
    Some(match lw {
        "valuenumber" => 0,
        "rowid" => 1,
        "valuenumberranges" => 3,
        "jsonstringranges" => 4,
        "rowmodid" => 33,
        _ => return None,
    })
}

/// Where a layout's content starts in the window (§2.4: `FieldBounds`
/// 400 300 against `bounds` 408 435). 🔸 Toolbar and margins unobserved.
pub const WINDOW_ORIGIN: (i64, i64) = (8, 135);

/// The current drive added to a POSIX path on Windows (🔸).
const DRIVE: &str = "C:";

fn has_drive(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(x)) => {
                out.push(x);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                char::from(b).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// `ConvertToFileMakerPath` (§2.1); `None` (`?`) for an unknown type or a
/// URL that is not `file:`.
pub fn to_filemaker_path(path: &str, kind: i64, windows: bool) -> Option<String> {
    let p = match kind {
        1 => path.to_string(),
        2 => path.replace('\\', "/"),
        3 => {
            let rest = path
                .get(..5)
                .filter(|s| s.eq_ignore_ascii_case("file:"))
                .map(|_| &path[5..])?;
            // `file:///C:/…`, `file://host/…`, `file:/…`.
            let rest = match rest.strip_prefix("//") {
                Some(r) if r.starts_with('/') => r.to_string(),
                Some(r) => format!("//{r}"),
                None => rest.to_string(),
            };
            percent_decode(&rest)
        }
        _ => return None,
    };
    // 🔸 A UNC path keeps one slash (`\\srv\sh` → `/srv/sh`), no drive.
    let unc = p.starts_with("//");
    let p = if unc {
        format!("/{}", p.trim_start_matches('/'))
    } else {
        p
    };
    let rooted = p.starts_with('/') && !has_drive(&p[1..]);
    Some(if has_drive(&p) {
        format!("file:/{p}")
    } else if rooted && windows && !unc {
        format!("file:/{DRIVE}{p}")
    } else {
        format!("file:{p}")
    })
}

/// `ConvertFromFileMakerPath` (§2.1); `Err(0)` (`?`) for an unknown type,
/// the other platform's scheme or, on Windows, a POSIX path; `Err(5)`
/// for a `filewin:` path to POSIX. A `filemac:` path to POSIX keeps its
/// volume under `/Volumes` (v1.1).
pub fn from_filemaker_path(path: &str, kind: i64, windows: bool) -> Result<String, u32> {
    if !(1..=3).contains(&kind) {
        return Err(0);
    }
    let lw = path.to_ascii_lowercase();
    let (scheme, p) = ["filewin:", "filemac:", "file:"]
        .into_iter()
        .find(|s| lw.starts_with(s))
        .map(|s| (s, &path[s.len()..]))
        .unwrap_or(("", path));
    match (scheme, kind) {
        ("", _) => return Ok(path.to_string()),
        // 🔸 On a Mac too (only observed on Windows).
        ("filemac:", 1) => return Ok(format!("/Volumes{p}")),
        ("filewin:", 1) => return Err(5),
        ("filemac:", _) if windows => return Err(0),
        ("filewin:", _) if !windows => return Err(0),
        _ => {}
    }
    Ok(match kind {
        1 if windows => return Err(0),
        1 => p.to_string(),
        2 => {
            let p = if p.starts_with('/') && has_drive(&p[1..]) {
                &p[1..]
            } else {
                p
            };
            p.replace('/', "\\")
        }
        _ if p.starts_with('/') => format!("file://{}", percent_encode(p)),
        _ => percent_encode(p),
    })
}

/// `GetRecordIDsFromFoundSet` (§2.3); `None` (`?`) for a type beyond 4.
pub fn record_ids(ids: &[u64], kind: i64) -> Option<String> {
    let ranges = || {
        let mut out: Vec<(u64, u64)> = Vec::new();
        for &id in ids {
            match out.last_mut() {
                Some(r) if r.1.checked_add(1) == Some(id) => r.1 = id,
                _ => out.push((id, id)),
            }
        }
        out.into_iter()
            .map(|(a, b)| {
                if a == b {
                    a.to_string()
                } else {
                    format!("{a}-{b}")
                }
            })
            .collect::<Vec<_>>()
    };
    let quoted = |v: Vec<String>| {
        format!(
            "[{}]",
            v.iter()
                .map(|s| format!("\"{s}\""))
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let plain = || ids.iter().map(u64::to_string).collect::<Vec<_>>();
    Some(match kind {
        0 => plain().join("\r"),
        1 => quoted(plain()),
        2 => format!("[{}]", plain().join(",")),
        3 => ranges().join("\r"),
        4 => quoted(ranges()),
        _ => return None,
    })
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// A field reference's (occurrence, field, base table) names as the design
/// holds them; `table` `None` is the context occurrence.
pub fn field_names(
    d: &dyn Design,
    table: Option<&str>,
    name: &str,
) -> Option<(String, String, String)> {
    let occs = d.occurrences();
    let occ = match table {
        Some(t) => occs.iter().find(|o| same(&o.name, t)),
        None => occs.iter().find(|o| Some(o.id) == d.context_occurrence()),
    }?;
    let field = d
        .fields(occ.table)
        .into_iter()
        .find(|f| same(&f.name, name))?;
    let base = d
        .tables()
        .into_iter()
        .find(|t| t.id == occ.table)
        .map(|t| t.name)
        .unwrap_or_default();
    Some((occ.name.clone(), field.name, base))
}

/// `GetLayoutObjectAttribute` (§2.4): empty for an unknown object or
/// attribute.
pub fn layout_object_attribute(
    ctx: &mut dyn Context,
    object: &str,
    attr: &str,
    loc: &'static fmlocale::LocaleElements,
) -> String {
    let Some(d) = ctx.design() else {
        return String::new();
    };
    let Some(layout) = d.current_layout() else {
        return String::new();
    };
    let mut found: Option<LayoutObject> = None;
    design::walk(&d.layout_objects(layout), &mut |o| {
        if found.is_none() && !o.name.is_empty() && same(&o.name, object) {
            found = Some(o.clone());
        }
    });
    let Some(o) = found else {
        return String::new();
    };
    // LAY-05 §2.1: the hide calculation on the current record.
    if attr.eq_ignore_ascii_case("isObjectHidden") {
        let hidden = o.hide.is_some_and(|e| crate::test(&e, loc, ctx));
        return u8::from(hidden).to_string();
    }
    let source = || {
        let (oc, fd) = o.field?;
        let occ = d.occurrences().into_iter().find(|x| x.id == oc)?;
        let f = d.fields(occ.table).into_iter().find(|f| f.id == fd)?;
        Some((occ.name, f.name))
    };
    let (dx, dy) = WINDOW_ORIGIN;
    let [l, t, r, b] = o.shown.unwrap_or(o.bounds);
    let (l, t, r, b) = (l + dx, t + dy, r + dx, b + dy);
    match attr.to_ascii_lowercase().as_str() {
        "objecttype" => {
            if !o.kind.is_empty() {
                o.kind.clone()
            } else if o.field.is_some() {
                "field".into()
            } else if o.container {
                "portal".into()
            } else {
                String::new()
            }
        }
        // NET-05: the hook gives a web viewer's page in `text` and its
        // DOM (from the host's engine) in `style`.
        "source" if o.kind == "web viewer" => o.text.clone().unwrap_or_default(),
        "content" if o.kind == "web viewer" => o.style.clone(),
        "source" => source()
            .map(|(a, b)| format!("{a}::{b}"))
            .unwrap_or_default(),
        "content" => {
            let Some((a, b)) = source() else {
                return o
                    .text
                    .as_deref()
                    .map(|t| {
                        if o.literal {
                            t.to_string()
                        } else {
                            d.merge_text(t)
                        }
                    })
                    .unwrap_or_default();
            };
            let text = || {
                ctx.field(Some(&a), &b)
                    .map(|v| v.to_text(loc))
                    .unwrap_or_default()
            };
            match (&o.format, o.field) {
                (Some(fmt), Some((oc, fd))) => {
                    let ty = d
                        .occurrences()
                        .into_iter()
                        .find(|x| x.id == oc)
                        .and_then(|occ| d.fields(occ.table).into_iter().find(|f| f.id == fd))
                        .map(|f| f.data_type)
                        .unwrap_or_default();
                    let stored = d.field_text(oc, fd).unwrap_or_else(text);
                    let use_system = ctx.data_entry() != fmlocale::DataEntryOption::AlwaysFile;
                    let sys = fmlocale::system_locale();
                    crate::display::display(
                        &stored,
                        &ty,
                        fmt,
                        ctx.current_year(),
                        loc,
                        sys,
                        use_system,
                    )
                }
                _ => text(),
            }
        }
        "bounds" => format!("{l} {t} {r} {b} {}", o.rotation),
        "left" => l.to_string(),
        "top" => t.to_string(),
        "width" => (r - l).to_string(),
        "height" => (b - t).to_string(),
        "rotation" => o.rotation.to_string(),
        "startpoint" => format!("{l} {t}"),
        "endpoint" => format!("{r} {b}"),
        "isactive" => {
            let active = ctx.get("ActiveLayoutObjectName").to_text(loc);
            u8::from(same(&active, &o.name)).to_string()
        }
        "enclosingobject" => enclosing(&d.layout_objects(layout), object, "").unwrap_or_default(),
        "containedobjects" => {
            let mut out = Vec::new();
            if !is_portal(&o) {
                design::names(&o.children, &mut out);
            }
            out.join("\r")
        }
        "isfronttabpanel" | "isfrontpanel" => u8::from(o.front).to_string(),
        _ => String::new(),
    }
}

fn is_portal(o: &LayoutObject) -> bool {
    o.kind == "portal" || (o.kind.is_empty() && o.container)
}

/// The nearest named object enclosing the object named `name` (`outer`
/// so far); `None` when not found.
fn enclosing(objs: &[LayoutObject], name: &str, outer: &str) -> Option<String> {
    objs.iter().find_map(|o| {
        if !o.name.is_empty() && same(&o.name, name) {
            return Some(outer.to_string());
        }
        let inner = if is_portal(o) {
            ""
        } else if o.name.is_empty() {
            outer
        } else {
            &o.name
        };
        enclosing(&o.children, name, inner)
    })
}

/// `GetLayoutObjectOwnerInfo` of an object not found (§2.5).
pub const OWNER_NOT_FOUND: &str = "{\r\t\"APIVers\" : 1,\r\t\"Object\" : \r\t{\r\t\t\"Index\" : 4294967295,\r\t\t\"Name\" : \"\",\r\t\t\"Owners\" : \r\t\t{\r\t\t\t\"Layout\" : \r\t\t\t{\r\t\t\t\t\"Name\" : \"\",\r\t\t\t\t\"UUID\" : \"\"\r\t\t\t}\r\t\t}\r\t}\r}";

/// The §2.5 functions, with no object, add-on or data to find.
pub fn not_found(f: &str, arg: &str) -> R {
    Ok(Value::Text(match f {
        "GetLayoutObjectOwnerInfo" => OWNER_NOT_FOUND.into(),
        "GetAddonInfo" if arg.is_empty() => return Err(0),
        "GetAddonInfo" => "{\r\t\"APIVers\" : 2\r}".into(),
        "ListPersistentDataIDs" => String::new(),
        // GetPersistentData, LayoutObjectUUID (outside an object).
        _ => return Err(0),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_ids() {
        let to = |p, k| to_filemaker_path(p, k, true);
        assert_eq!(
            to("C:\\Dir\\a b.txt", 2).as_deref(),
            Some("file:/C:/Dir/a b.txt")
        );
        assert_eq!(
            to("/Users/x/a b.txt", 1).as_deref(),
            Some("file:/C:/Users/x/a b.txt")
        );
        assert_eq!(
            to("file:///C:/Dir/a%20b.txt", 3).as_deref(),
            Some("file:/C:/Dir/a b.txt")
        );
        assert_eq!(to("a b.txt", 2).as_deref(), Some("file:a b.txt"));
        assert_eq!(
            to("\\\\srv\\sh\\a.txt", 2).as_deref(),
            Some("file:/srv/sh/a.txt")
        );
        assert_eq!(to("x", 99), None);
        let from = |p, k| from_filemaker_path(p, k, true).ok();
        assert_eq!(
            from("filewin:/C:/Dir/a b.txt", 2).as_deref(),
            Some("C:\\Dir\\a b.txt")
        );
        assert_eq!(
            from("filewin:/C:/Dir/a b.txt", 3).as_deref(),
            Some("file:///C:/Dir/a%20b.txt")
        );
        assert_eq!(from_filemaker_path("filewin:/C:/a.txt", 1, true), Err(5));
        assert_eq!(
            from("filemac:/Macintosh HD/a.txt", 1).as_deref(),
            Some("/Volumes/Macintosh HD/a.txt")
        );
        assert_eq!(from("file:a b.txt", 2).as_deref(), Some("a b.txt"));
        assert_eq!(from("filemac:/Vol/d/a.txt", 2), None);
        assert_eq!(from("zz", 2).as_deref(), Some("zz"));
        let ids = [1, 2, 3, 7, 9, 10];
        assert_eq!(record_ids(&ids, 3).as_deref(), Some("1-3\r7\r9-10"));
        assert_eq!(
            record_ids(&ids, 4).as_deref(),
            Some("[\"1-3\",\"7\",\"9-10\"]")
        );
        assert_eq!(record_ids(&[], 2).as_deref(), Some("[]"));
        assert_eq!(record_ids(&ids, 5), None);
    }
}
