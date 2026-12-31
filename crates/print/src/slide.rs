//! Objects that slide on paper (docs/SLIDING.md): how big each one prints
//! with what it shows, and the layout as its part then prints. `slide_left`
//! and `slide_up` of `fmstore::paginate` say how far each one moves.

use std::collections::HashMap;

use fmp12::layouts::{SLIDE_LEFT, filled_lines, kind, merge_ranges};
use fmstore::layouts::OBJ_GROUP;
use fmstore::paginate::{Sliding, slide_left, slide_up};

use super::*;

/// What a part shows: its index in the layout's, its record, and the
/// records its summary fields summarize.
pub(super) type Shown<'a> = (usize, Option<usize>, &'a [usize]);

/// A part whose objects slid, as it prints.
pub(super) struct Slid {
    /// Its layout, the objects at their places on paper and as big as they
    /// print, the part as tall as it got.
    pub layout: Layout,
    /// The objects of which nothing prints, by id.
    pub gone: Vec<u64>,
    /// The heights of a repeating field's repetitions, by the object's id.
    pub repetitions: HashMap<u64, Vec<f64>>,
}

/// How big an object prints.
#[derive(Default)]
struct Size {
    width: f64,
    height: f64,
    /// Of each repetition of a repeating field.
    repetitions: Vec<f64>,
    /// The rows a portal shows.
    rows: Option<u32>,
}

/// An object of a part, by its index, as it prints, and how far it moves.
struct Moved {
    index: usize,
    hidden: bool,
    size: Size,
    left: f64,
    up: f64,
}

/// The objects of layout part `part` that have a place of their own on
/// paper, by index: a group's have theirs each, those of a tab or slide
/// control move with it. Empty when none of them slides one of the `ways`
/// ([`SLIDE_LEFT`], [`SLIDE_UP`]).
pub(super) fn objects(ctx: &Ctx, part: usize, ways: u64) -> Vec<usize> {
    let objects = &ctx.layout.objects;
    // 🔸 A blank record, which is there to be filled in, keeps its places.
    let slides = objects.iter().any(|o| o.options & ways != 0);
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
    if here.iter().any(|&i| objects[i].options & ways != 0) {
        here
    } else {
        Vec::new()
    }
}

/// The objects `here` ([`objects`]) slid the `ways` they are to, and how
/// much shorter the part gets.
fn moves(
    out: &mut Out,
    ctx: &Ctx,
    looks: &[Look],
    here: &[usize],
    shown: Shown,
    ways: u64,
) -> (Vec<Moved>, f64) {
    let layout = ctx.layout;
    let p = &layout.parts[shown.0];
    let mut moves: Vec<Moved> = Vec::new();
    for &index in here {
        let o = &layout.objects[index];
        let hidden = o.options & HIDE_WHEN_PRINTING != 0
            || objects::hidden_within(ctx.db, &layout.objects, o, ctx.at(shown.1));
        let size = if hidden {
            Size::default()
        } else {
            size(out, ctx, o, &looks[index], shown, o.options & ways)
        };
        moves.push(Moved {
            index,
            hidden,
            size,
            left: 0.0,
            up: 0.0,
        });
    }
    // The places in the layout both times: neither way changes the other.
    if ways & SLIDE_LEFT != 0 {
        let (here, places) = places(layout, &moves, SLIDE_LEFT, |s| s.width);
        for (k, by) in here.into_iter().zip(slide_left(&places)) {
            moves[k].left = by;
        }
    }
    let (here, places) = places(layout, &moves, SLIDE_UP, |s| s.height);
    let (by, shorter) = slide_up(p.top + p.height, &places);
    for (k, by) in here.into_iter().zip(by) {
        moves[k].up = by;
    }
    let shrinks = matches!(
        p.kind,
        part::BODY
            | part::LEADING_SUB_SUMMARY
            | part::TRAILING_SUB_SUMMARY
            | part::LEADING_GRAND_SUMMARY
            | part::TRAILING_GRAND_SUMMARY
    );
    (moves, if shrinks { shorter } else { 0.0 })
}

/// Those of `moves` that count for the ones sliding `way`, by index, as
/// `slide_left` and `slide_up` take them, with their `size` that way. A
/// hidden one counts when it slides, too: nothing of it prints then.
fn places(
    layout: &Layout,
    moves: &[Moved],
    way: u64,
    size: fn(&Size) -> f64,
) -> (Vec<usize>, Vec<Sliding>) {
    let place = |(k, m): (usize, &Moved)| {
        let o = &layout.objects[m.index];
        let b = layout.absolute(o);
        let place = Sliding {
            bounds: PdfBounds {
                top: b.top,
                left: b.left,
                bottom: b.bottom,
                right: b.right,
            },
            size: size(&m.size),
            options: o.options,
        };
        (!m.hidden || o.options & way != 0).then_some((k, place))
    };
    moves.iter().enumerate().filter_map(place).unzip()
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
    moves(out, ctx, looks, here, shown, SLIDE_UP).1
}

/// `shown` with its objects slid; `None` when none of them can.
pub(super) fn slid(out: &mut Out, ctx: &Ctx, looks: &[Look], shown: Shown) -> Option<Slid> {
    let ways = SLIDE_LEFT | SLIDE_UP;
    let here = objects(ctx, shown.0, ways);
    if here.is_empty() {
        return None;
    }
    let (moves, shorter) = moves(out, ctx, looks, &here, shown, ways);
    let mut slid = Slid {
        layout: ctx.layout.clone(),
        gone: Vec::new(),
        repetitions: HashMap::new(),
    };
    slid.layout.parts[shown.0].height -= shorter;
    for m in moves {
        let (o, size) = (&mut slid.layout.objects[m.index], m.size);
        let b = &mut o.bounds;
        let mut gone = false;
        if o.options & SLIDE_LEFT != 0 {
            gone = size.width <= 0.0 && b.right > b.left;
            b.left -= m.left;
            b.right = b.left + size.width;
        }
        if o.options & SLIDE_UP != 0 {
            gone |= size.height <= 0.0 && b.bottom > b.top;
            b.top -= m.up;
            b.bottom = b.top + size.height;
        }
        if gone {
            slid.gone.push(o.id);
        }
        if let (Some(p), Some(rows)) = (&mut o.portal, size.rows) {
            p.1 = rows;
        }
        if !size.repetitions.is_empty() {
            slid.repetitions.insert(o.id, size.repetitions);
        }
    }
    Some(slid)
}

/// How big object `o` prints, which slides the `ways` given: as big as its
/// content, but never bigger than in the layout. As in FileMaker, these keep
/// their size: a text without merge fields, a container, a checkbox or radio
/// button set, a line, a shape; its width what is not aligned to its left,
/// its height what is not aligned to its top.
fn size(out: &mut Out, ctx: &Ctx, o: &LayoutObject, lk: &Look, shown: Shown, ways: u64) -> Size {
    let b = &o.bounds;
    let (wide, high) = (b.right - b.left, b.bottom - b.top);
    let mut size = Size {
        width: wide,
        height: high,
        ..Size::default()
    };
    let (left, up) = (ways & SLIDE_LEFT != 0, ways & SLIDE_UP != 0);
    // 🔸 A turned one shrinks when it is a field.
    if !(left || up) || o.field.is_none() && !turn(o).is_multiple_of(3600) {
        return size;
    }
    if o.portal.is_some() {
        if let Some((rows, height)) = shown.1.and_then(|r| portal_rows(ctx, o, r)) {
            if up {
                (size.height, size.rows) = (height, Some(rows));
            }
            if left && rows == 0 {
                size.width = 0.0;
            }
        }
        return size;
    }
    let reps = ctx.repetitions(o);
    let each = if reps.is_empty() {
        std::slice::from_ref(o)
    } else {
        &reps
    };
    let content = |o: &LayoutObject| match o.kind {
        kind::TEXT => text_size(out, ctx, o, lk, shown),
        _ => field_size(out, ctx, o, lk, shown),
    };
    let sizes: Vec<Shrunk> = each.iter().map(content).collect();
    if left {
        let widths = sizes.iter().map(|s| s.0.unwrap_or(wide));
        size.width = widths.fold(0.0, f64::max).min(wide);
    }
    if up {
        let share = high / each.len() as f64;
        let height = |s: &Shrunk| s.1.map_or(share, |h| h.min(share));
        let heights: Vec<f64> = sizes.iter().map(height).collect();
        size.height = heights.iter().sum();
        if !reps.is_empty() {
            size.repetitions = heights;
        }
    }
    size
}

/// How far `o` is turned, in tenths of a degree.
fn turn(o: &LayoutObject) -> u64 {
    fmstore::themes::style_rotation(&o.style_raw)
}

/// How wide and how tall an object prints; `None`: as in the layout.
type Shrunk = (Option<f64>, Option<f64>);

/// `size` where an object with that look and those lines shrinks.
fn shrunk(size: (f64, f64), lk: &Look, lines: Lines) -> Shrunk {
    let left = lk.align == 0 && !lk.justify && lines.left;
    (left.then_some(size.0), (lk.valign == 0).then_some(size.1))
}

/// How wide and how tall an object is around its lines: they, its padding,
/// and on each side its border or 1 point. The width is the line's rounded
/// to a whole point, and 1 point more.
fn around(lk: &Look, lines: Lines) -> (f64, f64) {
    let (width, height) = (lines.width.round() + 1.0, lines.height);
    (width + edges(lk, 1, 3), height + edges(lk, 0, 2))
}

/// What a shrunken object keeps free inside its sides `a` and `b` together.
fn edges(lk: &Look, a: usize, b: usize) -> f64 {
    let inset = lk.insets();
    f64::from(lk.padding[a] + lk.padding[b] + inset[a].max(1.0) + inset[b].max(1.0))
}

/// A field, with the lines of its value; nothing without a value. One turned
/// a quarter is as tall as its longest line is wide, and as wide as its
/// lines are high.
fn field_size(
    out: &mut Out,
    ctx: &Ctx,
    o: &LayoutObject,
    lk: &Look,
    (part, record, group): Shown,
) -> Shrunk {
    let body = ctx.layout.parts[part].kind == part::BODY;
    let b = &o.bounds;
    let quarter = !turn(o).is_multiple_of(1800);
    let width = if quarter {
        b.bottom - b.top
    } else {
        b.right - b.left
    };
    let size = |out: &mut Out, words: &Words| {
        let (lk, r) = (&words.look, (0.0, 0.0, width, 0.0));
        if words.text.is_empty() {
            return shrunk((0.0, 0.0), lk, Lines::NONE);
        }
        let lines = out.lines_of(|out| paint_words(out, r, words, Wrap::Field));
        let size = if quarter {
            (
                lines.height + edges(lk, 0, 2),
                lines.width + edges(lk, 1, 3),
            )
        } else {
            around(lk, lines)
        };
        shrunk(size, lk, lines)
    };
    with_words(out, ctx, o, lk, (record, group, body), size).unwrap_or_default()
}

/// A text with merge fields, with its lines but those of empty merge fields.
/// When the last paragraph goes, the line end before it stays, and an empty
/// line with it.
fn text_size(
    out: &mut Out,
    ctx: &Ctx,
    o: &LayoutObject,
    lk: &Look,
    (part, record, group): Shown,
) -> Shrunk {
    let text = o.text.as_deref().unwrap_or("");
    if !o.live_text() || merge_ranges(text).is_empty() {
        return Shrunk::default();
    }
    let lk = &*conditioned(ctx, o, lk, None, record);
    let body = ctx.layout.parts[part].kind == part::BODY;
    let rank = Cell::new(0);
    let fill = |t: &str| ctx.merge(o, (t, &rank), record, group, body);
    let last = |lines: Vec<fmp12::layouts::FilledLine>| lines.last().map(|l| l.0);
    let mut lines = Lines::NONE;
    if let Some(kept) = last(filled_lines(text, &[], fill)) {
        rank.set(0);
        let r = (0.0, 0.0, o.bounds.right - o.bounds.left, 0.0);
        lines = out.lines_of(|out| paint_styled(out, lk, r, o, fill));
        if last(filled_lines(text, &[], |_| "x".into())) > Some(kept) {
            let size = f64::from(lk.font_size.max(4.0));
            lines.height += (out.empty_line(lk, size))
                .map_or(size * fp::LEADING * f64::from(lk.spacing), |l| lk.apart(&l));
        }
    }
    shrunk(around(lk, lines), lk, lines)
}

/// The rows a portal shows, and how tall it is with them alone.
fn portal_rows(ctx: &Ctx, o: &LayoutObject, record: usize) -> Option<(u32, f64)> {
    let (_, rows, first) = o.portal?;
    let related = portal_records(ctx, o, record);
    let skip = first.saturating_sub(1) as usize;
    let shows = (related.len().saturating_sub(skip)).min(rows.max(1) as usize);
    let look = resolve(ctx.theme, &ObjectStyle::parse(&o.style_raw));
    let [top, _, bottom, _] = look.insets().map(f64::from);
    let row = (o.bounds.bottom - o.bounds.top - top - bottom) / rows.max(1) as f64;
    let height = if shows == 0 {
        0.0
    } else {
        top + bottom + shows as f64 * row
    };
    Some((shows as u32, height))
}
