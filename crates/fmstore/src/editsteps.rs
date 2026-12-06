//! The storage-independent rules of the editing steps (SCR-12): the
//! selection Set Selection makes, and what replacing a selection gives.
//! Selections are (start, size) in characters from 1; (0, 0) is not
//! placed (the end of the text). The fields are the host's.

/// Set Selection on a text of `len` characters: from `start` (1 without
/// it) to `end` inclusive, truncated, at most the text; a start outside
/// the text puts the cursor at its end; no end selects nothing.
pub fn selection(start: Option<f64>, end: Option<f64>, len: u32) -> (u32, u32) {
    let len = i64::from(len);
    let s = start.map_or(1, |n| n.trunc() as i64);
    if s < 1 || s > len + 1 {
        return (len as u32 + 1, 0);
    }
    let size = end.map_or(0, |e| ((e.trunc() as i64).min(len) - s + 1).max(0));
    (s as u32, size as u32)
}

/// `sel` within a text of `len` characters ((0, 0): the end).
pub fn clamp_selection(sel: (u32, u32), len: u32) -> (u32, u32) {
    if sel.0 == 0 {
        return (len + 1, 0);
    }
    let start = sel.0.min(len + 1);
    (start, sel.1.min(len + 1 - start))
}

/// The selection an editing or insert step acts on in a field of `len`
/// characters: all of it with « select entire contents » (SCR-12 §2.3,
/// SCR-13 §2.1), else `active` (the field's selection, when the host
/// uses it) within the text, else the insertion point at the end.
pub fn target(select_all: bool, active: Option<(u32, u32)>, len: u32) -> (u32, u32) {
    if select_all {
        (1, len)
    } else {
        clamp_selection(active.unwrap_or((0, 0)), len)
    }
}

/// `text` with selection `sel` replaced by `with`, and the cursor after it.
pub fn splice(text: &str, sel: (u32, u32), with: &str) -> (String, u32) {
    let chars: Vec<char> = text.chars().collect();
    let (start, size) = clamp_selection(sel, chars.len() as u32);
    let (s, n) = ((start - 1) as usize, size as usize);
    let mut out: String = chars[..s].iter().collect();
    out.push_str(with);
    out.extend(&chars[s + n..]);
    (out, start + with.chars().count() as u32)
}

/// Cut, Copy, Clear or Paste (with the clipboard's text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit<'a> {
    Cut,
    Copy,
    Clear,
    Paste(&'a str),
}

/// What an editing step leaves: the field's new text (`None`: unchanged),
/// its selection, and the text for the clipboard (`None`: left as is).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited {
    pub text: Option<String>,
    pub selection: (u32, u32),
    pub copied: Option<String>,
}

/// `op` on `text` at `sel` (SCR-12 §2.3): Copy and Cut put the selection
/// on the clipboard, Cut and Clear remove it (the cursor where it was),
/// Paste replaces it (the cursor after). An empty selection changes no
/// text, and Copy or Cut of it leaves no pasteable text on the clipboard
/// (`Some("")`, v1.2 F03, F04); an empty clipboard (Paste) changes
/// nothing (the step is 3, the host's).
pub fn edit(text: &str, sel: (u32, u32), op: Edit) -> Edited {
    let chars: Vec<char> = text.chars().collect();
    let sel = clamp_selection(sel, chars.len() as u32);
    let (s, n) = ((sel.0 - 1) as usize, sel.1 as usize);
    let same = Edited {
        text: None,
        selection: sel,
        copied: None,
    };
    match op {
        Edit::Paste("") => same,
        Edit::Paste(clip) => {
            let (t, at) = splice(text, sel, clip);
            Edited {
                text: Some(t),
                selection: (at, 0),
                copied: None,
            }
        }
        Edit::Clear if n == 0 => same,
        _ if n == 0 => Edited {
            copied: Some(String::new()),
            ..same
        },
        _ => {
            let picked: String = chars[s..s + n].iter().collect();
            let copied = (op != Edit::Clear).then_some(picked);
            if op == Edit::Copy {
                return Edited { copied, ..same };
            }
            Edited {
                text: Some(splice(text, sel, "").0),
                selection: (sel.0, 0),
                copied,
            }
        }
    }
}

/// A whole-record copy (SCR-12 v1.3 F10, v1.4–v1.5 §2.8): one column
/// per field object (and per merge field of a text object), given with
/// its place, top to bottom on the layout (not the tab order, object
/// order or field creation order), tab-separated. The place is
/// `(top, left)`: a portal's fields share the portal's top and go left
/// to right (v1.5 F15); other objects give 0 as left. A column holds
/// one value, or a portal field's shown rows: the first row's value
/// takes the column's place, each further row adds a line (CR) holding
/// each field's value in its own column and empty values elsewhere.
/// 🔸 Objects side by side on one row keep their given order.
pub fn record_copy(mut columns: Vec<((f64, f64), Vec<String>)>) -> String {
    columns.sort_by(|a, b| (a.0.0.total_cmp(&b.0.0)).then(a.0.1.total_cmp(&b.0.1)));
    let lines = columns.iter().map(|c| c.1.len()).max().unwrap_or(1).max(1);
    (0..lines)
        .map(|i| {
            let row: Vec<&str> = columns
                .iter()
                .map(|c| c.1.get(i).map_or("", String::as_str))
                .collect();
            row.join("\t")
        })
        .collect::<Vec<_>>()
        .join("\r")
}

/// The one value of an object showing several repetitions in a
/// whole-record copy (SCR-12 v1.5 F15): the repetitions shown, joined
/// by U+001D, empty ones keeping their separators (v1.6 F18), on each
/// row of a portal too (F19).
pub fn repetitions_value(shown: &[String]) -> String {
    shown.join("\u{1d}")
}

/// The fields of a text object's merge fields, in order, through
/// `field` (the inside of `<<…>>`); its literal text and symbols give
/// nothing (SCR-12 v1.5 F15: one value per merge field).
pub fn merge_fields<R>(text: &str, mut field: impl FnMut(&str) -> Option<R>) -> Vec<R> {
    let mut out = vec![];
    crate::merge::scan(text, |open, inner| {
        if open == '<' {
            out.extend(field(inner));
        }
        None
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.3 F10: `n`, `t`, `d` placed top to bottom as `t`, `d`, `n`;
    /// v1.4 F11, F12: a second `t` object at the bottom, `rpB` (`R2`),
    /// and a portal of 3 shown rows (`c`, empty, `x`) above `rpB`.
    #[test]
    fn record_copy_order() {
        let v = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let objs = vec![
            ((90.0, 0.0), v(&["77"])),
            ((10.0, 0.0), v(&["TT"])),
            ((50.0, 0.0), v(&["04/03/2021"])),
        ];
        assert_eq!(record_copy(objs.clone()), "TT\t04/03/2021\t77");
        let mut f11 = objs;
        f11.extend([((200.0, 0.0), v(&["R2"])), ((300.0, 0.0), v(&["TT"]))]);
        assert_eq!(record_copy(f11.clone()), "TT\t04/03/2021\t77\tR2\tTT");
        f11.push(((150.0, 0.0), v(&["c", "", "x"])));
        assert_eq!(
            record_copy(f11),
            "TT\t04/03/2021\t77\tc\tR2\tTT\r\t\t\t\t\t\r\t\t\tx\t\t"
        );
        assert_eq!(record_copy(vec![]), "");
    }

    /// v1.5 F15–F17, layout `CQ`: `t`; `rp` showing 1 to 3; `C::n` on
    /// the layout; a portal of `C::t`, `C::n` (given right to left here);
    /// texts `MM <<fnd::n>>`, `MR <<C::t>>`.
    #[test]
    fn record_copy_v15() {
        let v = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let cq = |t: &str, rp: &[&str], n: &str, pt: &[&str], pn: &[&str], m: &str, c: &str| {
            record_copy(vec![
                ((10.0, 0.0), v(&[t])),
                ((40.0, 0.0), v(&[&repetitions_value(&v(rp))])),
                ((70.0, 0.0), v(&[n])),
                ((100.0, 80.0), v(pn)),
                ((100.0, 10.0), v(pt)),
                ((200.0, 0.0), v(&[m])),
                ((230.0, 0.0), v(&[c])),
            ])
        };
        let f15 = cq(
            "TT",
            &["R1", "R2", "R3"],
            "12,5",
            &["c", "", "x"],
            &["12,5", "", "20"],
            "77",
            "c",
        );
        let want = "TT\tR1\u{1d}R2\u{1d}R3\t12,5\tc\t12,5\t77\tc\r\t\t\t\t\t\t\r\t\t\tx\t20\t\t";
        assert_eq!(f15, want);
        // F16 (`rp` empty), F17 (no related record: one line).
        let f16 = cq(
            "T2",
            &["", "", ""],
            "9",
            &["a", "y", "c"],
            &["9", "11", "1,50"],
            "88",
            "a",
        );
        // v1.6 F18: the empty repetitions keep their separators.
        let want = "T2\t\u{1d}\u{1d}\t9\ta\t9\t88\ta\r\t\t\ty\t11\t\t\r\t\t\tc\t1,50\t\t";
        assert_eq!(f16, want);
        // F18 (record 4, only `rp[1]`).
        let f17 = cq("c", &["R1", "", ""], "", &[""], &[""], "10", "");
        assert_eq!(f17, "c\tR1\u{1d}\u{1d}\t\t\t\t10\t");
        assert_eq!(repetitions_value(&v(&["", "R2", ""])), "\u{1d}R2\u{1d}");
        let text = "MM <<\u{1}\u{2}\u{e}0003D000020107>> {{1015}} <<$$v>>";
        assert_eq!(merge_fields(text, crate::merge::decode_ref).len(), 1);
    }

    /// v1.6 F19–F20 and §2.8: a portal column `C::rp` showing 2
    /// repetitions gives them joined on every row (`P2␝`, then `␝`);
    /// a text `M2 <<fnd::t>> mid <<fnd::n>>` one value per merge field,
    /// in text order; one line per related record (4 of 10 rows shown).
    #[test]
    fn record_copy_v16() {
        let v = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let rp = |a: &str| repetitions_value(&v(&[a, ""]));
        let mut rows = vec![rp("P2")];
        rows.extend((0..3).map(|_| rp("")));
        let merged = merge_fields("M2 <<fnd::t>> mid <<fnd::n>>", |s| match s {
            "fnd::t" => Some("TT".to_string()),
            "fnd::n" => Some("77".to_string()),
            _ => None,
        });
        assert_eq!(merged, v(&["TT", "77"]));
        let mut cols = vec![((10.0, 0.0), rows)];
        cols.extend(merged.into_iter().map(|m| ((300.0, 0.0), vec![m])));
        let copy = record_copy(cols);
        assert_eq!(copy, "P2\u{1d}\tTT\t77\r\u{1d}\t\t\r\u{1d}\t\t\r\u{1d}\t\t");
        assert_eq!(copy.split('\r').count(), 4);
    }

    #[test]
    fn selections() {
        // Set Selection 2..3 of "Lyon": "yo" (inclusive end).
        assert_eq!(selection(Some(2.0), Some(3.0), 4), (2, 2));
        assert_eq!(selection(Some(9.0), Some(3.0), 4), (5, 0));
        assert_eq!(selection(Some(2.0), None, 4), (2, 0));
        assert_eq!(splice("Lyon", (2, 2), "X"), ("LXn".to_string(), 3));
        assert_eq!(splice("ab", (0, 0), "c"), ("abc".to_string(), 4));
    }

    #[test]
    fn clipboard_steps() {
        // SCR-12 annex A: B, D, H, L.
        let t = "Jean Dupont";
        let copy = edit(t, (2, 3), Edit::Copy);
        assert_eq!((copy.text, copy.copied), (None, Some("ean".into())));
        let cut = edit(t, (1, 4), Edit::Cut);
        assert_eq!(cut.text.as_deref(), Some(" Dupont"));
        assert_eq!(
            (cut.selection, cut.copied.as_deref()),
            ((1, 0), Some("Jean"))
        );
        let clear = edit(" Dupont", (1, 7), Edit::Clear);
        assert_eq!((clear.text.as_deref(), clear.copied), (Some(""), None));
        let paste = edit("ean", (4, 0), Edit::Paste("Jean"));
        assert_eq!(
            (paste.text.as_deref(), paste.selection),
            (Some("eanJean"), (8, 0))
        );
        assert_eq!(edit(t, (12, 0), Edit::Cut).text, None);
        // v1.2 F03, F04: Copy or Cut of an insertion point empties the
        // clipboard.
        for op in [Edit::Copy, Edit::Cut] {
            assert_eq!(edit(t, (12, 0), op).copied.as_deref(), Some(""));
        }
        assert_eq!(edit(t, (12, 0), Edit::Clear).copied, None);
        assert_eq!(edit(t, (1, 2), Edit::Paste("")).text, None);
        assert_eq!(target(true, None, 4), (1, 4));
        assert_eq!(target(false, None, 4), (5, 0));
    }
}
