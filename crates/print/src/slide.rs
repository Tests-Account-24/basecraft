//! Objects that slide up on paper (docs/SLIDING.md): how tall each one
//! prints with what it shows, and the layout as its part then prints.
//! `fmstore::paginate::slide_up` says how far each one moves.

use std::collections::HashMap;

use fmp12::layouts::{HIDE_WHEN_PRINTING, SLIDE_UP, filled_lines, kind, merge_ranges};
use fmstore::layouts::OBJ_GROUP;
use fmstore::paginate::{Sliding, slide_up};

use super::*;

/// What a part shows: its index in the layout's, its record, and the
/// records its summary fields summarize.
pub(super) type Shown<'a> = (usize, Option<usize>, &'a [usize]);

/// A part whose objects slid up, as it prints.
pub(super) struct Slid {
    /// Its layout, the objects at their places on paper and as tall as they
    /// print, the part as tall as it got.
    pub layout: Layout,
    /// The objects of which nothing prints, by id.
    pub gone: Vec<u64>,
    /// The heights of a repeating field's repetitions, by the object's id.
    pub repetitions: HashMap<u64, Vec<f64>>,
}

/// How tall an object prints.
#[derive(Default)]
struct Size {
    height: f64,
    /// Of each repetition of a repeating field.
    repetitions: Vec<f64>,
    /// The rows a portal shows.
    rows: Option<u32>,
}

/// The objects of layout part `part` that have a place of their own on
/// paper, by index: a group's have theirs each, those of a tab or slide
/// control move with it. Empty when none of them slides up.
pub(super) fn objects(ctx: &Ctx, part: usize) -> Vec<usize> {
    let objects = &ctx.layout.objects;
    // 🔸 A blank record, which is there to be filled in, keeps its places.
    let slides = objects.iter().any(|o| o.options & SLIDE_UP != 0);
    let Some(p) = (ctx.layout.parts.get(part)).filter(|_| slides && !ctx.print.blank) else {
        return Vec::new();
    };
    let alone = |o: &LayoutObject| {
        let up = |o: &&LayoutObject| o.parent.and_then(|id| ctx.find(id));
        std::iter::successors(Some(o), up)
            .skip(1)
            .all(|a| a.kind == OBJ_GROUP)
    };
    let own = |o: &LayoutObject| {
        (p.top..p.top + p.height).contains(&ctx.layout.absolute(o).top)
            && o.kind != OBJ_GROUP
            && !ctx.skipped(o)
            && alone(o)
    };
    let here: Vec<usize> = (0..objects.len()).filter(|&i| own(&objects[i])).collect();
    if here.iter().any(|&i| objects[i].options & SLIDE_UP != 0) {
        here
    } else {
        Vec::new()
    }
}

/// How far each of the objects `here` ([`objects`]) moves up and how tall it
/// prints, by index, and how much shorter the part gets.
fn moves(
    out: &mut Out,
    ctx: &Ctx,
    looks: &[Look],
    here: &[usize],
    shown: Shown,
) -> (Vec<(usize, f64, Size)>, f64) {
    let layout = ctx.layout;
    let p = &layout.parts[shown.0];
    let mut sizes = Vec::new();
    let mut places = Vec::new();
    for &i in here {
        let o = &layout.objects[i];
        let b = layout.absolute(o);
        let whole = Size {
            height: b.bottom - b.top,
            ..Size::default()
        };
        let hidden = o.options & HIDE_WHEN_PRINTING != 0
            || objects::hidden_within(ctx.db, &layout.objects, o, ctx.at(shown.1));
        let size = match (o.options & SLIDE_UP != 0, hidden) {
            // It is not in the way of the others.
            (false, true) => continue,
            (false, false) => whole,
            (true, true) => Size::default(),
            (true, false) => size(out, ctx, o, &looks[i], shown).unwrap_or(whole),
        };
        places.push(Sliding {
            bounds: PdfBounds {
                top: b.top,
                left: b.left,
                bottom: b.bottom,
                right: b.right,
            },
            height: size.height,
            options: o.options,
        });
        sizes.push((i, size));
    }
    let (moved, shorter) = slide_up(p.top + p.height, &places);
    let moves = sizes.into_iter().zip(moved);
    let shrinks = matches!(
        p.kind,
        part::BODY
            | part::LEADING_SUB_SUMMARY
            | part::TRAILING_SUB_SUMMARY
            | part::LEADING_GRAND_SUMMARY
            | part::TRAILING_GRAND_SUMMARY
    );
    (
        moves.map(|((i, size), by)| (i, by, size)).collect(),
        if shrinks { shorter } else { 0.0 },
    )
}

/// How much shorter `shown` prints than its part of the layout, its objects
/// `here` ([`objects`]) slid up.
pub(super) fn shorter(
    out: &mut Out,
    ctx: &Ctx,
    looks: &[Look],
    here: &[usize],
    shown: Shown,
) -> f64 {
    moves(out, ctx, looks, here, shown).1
}

/// `shown` with its objects slid up; `None` when none of them can.
pub(super) fn slid(out: &mut Out, ctx: &Ctx, looks: &[Look], shown: Shown) -> Option<Slid> {
    let here = objects(ctx, shown.0);
    if here.is_empty() {
        return None;
    }
    let (moves, shorter) = moves(out, ctx, looks, &here, shown);
    let mut slid = Slid {
        layout: ctx.layout.clone(),
        gone: Vec::new(),
        repetitions: HashMap::new(),
    };
    slid.layout.parts[shown.0].height -= shorter;
    for (i, by, size) in moves {
        let o = &mut slid.layout.objects[i];
        if o.options & SLIDE_UP == 0 {
            continue;
        }
        if size.height <= 0.0 && o.bounds.bottom > o.bounds.top {
            slid.gone.push(o.id);
        }
        o.bounds.top -= by;
        o.bounds.bottom = o.bounds.top + size.height;
        if let (Some(p), Some(rows)) = (&mut o.portal, size.rows) {
            p.1 = rows;
        }
        if !size.repetitions.is_empty() {
            slid.repetitions.insert(o.id, size.repetitions);
        }
    }
    Some(slid)
}

/// How tall object `o`, which slides up, prints: its content, but never
/// taller than in the layout. `None`: as tall as it is, as FileMaker prints
/// a text without merge fields, a container, a checkbox or radio button set,
/// a line, a shape, and what is aligned to its middle or bottom.
fn size(out: &mut Out, ctx: &Ctx, o: &LayoutObject, lk: &Look, shown: Shown) -> Option<Size> {
    let own = o.bounds.bottom - o.bounds.top;
    let one = |height: f64| Size {
        height: height.min(own),
        ..Size::default()
    };
    // 🔸 A turned one shrinks when it is a field.
    if o.field.is_none() && !turn(o).is_multiple_of(3600) {
        return None;
    }
    if o.portal.is_some() {
        return portal_size(ctx, o, shown.1?);
    }
    if o.kind == kind::TEXT {
        return text_height(out, ctx, o, lk, shown).map(one);
    }
    let reps = ctx.repetitions(o);
    if reps.is_empty() {
        return field_height(out, ctx, o, lk, shown).map(one);
    }
    let share = own / reps.len() as f64;
    let height = |o| field_height(out, ctx, o, lk, shown).map_or(share, |h| h.min(share));
    let repetitions: Vec<f64> = reps.iter().map(height).collect();
    Some(Size {
        height: repetitions.iter().sum(),
        repetitions,
        rows: None,
    })
}

/// How far `o` is turned, in tenths of a degree.
fn turn(o: &LayoutObject) -> u64 {
    fmstore::themes::style_rotation(&o.style_raw)
}

/// What a shrunken object keeps above and below its lines: its padding, and
/// its border or 1 point.
fn around(lk: &Look) -> f64 {
    let inset = lk.insets();
    f64::from(lk.padding[0] + lk.padding[2] + inset[0].max(1.0) + inset[2].max(1.0))
}

/// As tall as its lines; nothing for an empty field. One aligned to its
/// middle or bottom keeps its height, even empty. One turned a quarter is as
/// tall as its longest line is wide.
fn field_height(
    out: &mut Out,
    ctx: &Ctx,
    o: &LayoutObject,
    lk: &Look,
    (part, record, group): Shown,
) -> Option<f64> {
    let body = ctx.layout.parts[part].kind == part::BODY;
    let r = (0.0, 0.0, o.bounds.right - o.bounds.left, 0.0);
    let height = |out: &mut Out, words: &Words| {
        if words.look.valign != 0 {
            return None;
        }
        if words.text.is_empty() {
            return Some(0.0);
        }
        if !turn(o).is_multiple_of(1800) {
            let (inset, least) = (words.look.insets(), words.look.least);
            let point = |side: usize| f64::from(inset[side].max(1.0) - inset[side].max(least));
            return Some(words_width(out, words) + point(1) + point(3));
        }
        let lines = out.lines_height(|out| paint_words(out, r, words, Wrap::Field));
        Some(lines + around(&words.look))
    };
    with_words(out, ctx, o, lk, (record, group, body), height).flatten()
}

/// As tall as its lines without those of empty merge fields. When the last
/// paragraph goes, the line end before it stays, and an empty line with it.
fn text_height(
    out: &mut Out,
    ctx: &Ctx,
    o: &LayoutObject,
    lk: &Look,
    (part, record, group): Shown,
) -> Option<f64> {
    let text = o.text.as_deref().unwrap_or("");
    let lk = &*conditioned(ctx, o, lk, None, record);
    if !o.live_text() || merge_ranges(text).is_empty() || lk.valign != 0 {
        return None;
    }
    let body = ctx.layout.parts[part].kind == part::BODY;
    let rank = Cell::new(0);
    let fill = |t: &str| ctx.merge(o, (t, &rank), record, group, body);
    let last = |lines: Vec<fmp12::layouts::FilledLine>| lines.last().map(|l| l.0);
    let Some(kept) = last(filled_lines(text, &[], fill)) else {
        return Some(around(lk));
    };
    rank.set(0);
    let r = (0.0, 0.0, o.bounds.right - o.bounds.left, 0.0);
    let mut lines = out.lines_height(|out| paint_styled(out, lk, r, o, fill));
    if last(filled_lines(text, &[], |_| "x".into())) > Some(kept) {
        lines += f64::from(lk.font_size.max(4.0)) * fp::LEADING * f64::from(lk.spacing);
    }
    Some(lines + around(lk))
}

/// As tall as the rows it shows; nothing without any.
fn portal_size(ctx: &Ctx, o: &LayoutObject, record: usize) -> Option<Size> {
    let (_, rows, first) = o.portal?;
    let related = portal_records(ctx, o, record);
    let skip = first.saturating_sub(1) as usize;
    let shows = (related.len().saturating_sub(skip)).min(rows.max(1) as usize);
    let look = resolve(ctx.theme, &ObjectStyle::parse(&o.style_raw));
    let [top, _, bottom, _] = look.insets().map(f64::from);
    let row = (o.bounds.bottom - o.bounds.top - top - bottom) / rows.max(1) as f64;
    Some(Size {
        height: if shows == 0 {
            0.0
        } else {
            top + bottom + shows as f64 * row
        },
        repetitions: Vec::new(),
        rows: Some(shows as u32),
    })
}
