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

/// The order Copy with no field copies the record's fields in (SCR-12
/// v1.3 §2.5, F10): its field objects, given with their top, from top to
/// bottom on the layout; not the tab order, object order or field
/// creation order. 🔸 Objects on one row keep their given order.
pub fn copy_order<T>(mut objects: Vec<(f64, T)>) -> Vec<T> {
    objects.sort_by(|a, b| a.0.total_cmp(&b.0));
    objects.into_iter().map(|o| o.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.3 F10: `n`, `t`, `d` placed top to bottom as `t`, `d`, `n`.
    #[test]
    fn record_copy_order() {
        let objs = vec![(90.0, "n"), (10.0, "t"), (50.0, "d")];
        assert_eq!(copy_order(objs), ["t", "d", "n"]);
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
