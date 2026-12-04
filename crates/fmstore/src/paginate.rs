//! PRN-01 v1.2: a list report split into pages (preview and print).
//!
//! [`paginate`] stacks the parts from the top of the printable area: on
//! each page the header, then, in found-set order, each record's leading
//! sub-summaries (at a group's first record, only when the found set is
//! sorted by their field), its body, and its trailing sub-summaries (at a
//! group's last record); after the last record, the trailing grand
//! summary once (§2.4–2.5). A part is placed only when it fits entirely
//! above the footer (or the bottom of the printable area); it may end
//! exactly on that limit. A part that does not fit starts the next page,
//! after its header. The footer sits at the bottom of every page. A
//! sub-summary with « Saut de page avant chaque occurrence » starts a new
//! page for each occurrence but the first.
//!
//! [`report_parts`] maps a layout's parts (LAY-01) by type. 🔸 Title
//! header and footer, leading grand summary and navigation parts map to
//! [`PartKind::Other`] and are skipped.
//!
//! Integration (BaseCraft's earlier print code, 🔸 PRN-01 §5): a title
//! header and a title footer take the header's and the footer's place on
//! page 1, and a leading grand summary prints once before the first
//! record. [`report_parts`] does not produce them.
//!
//! [`print_objects`] is the object pass for one placed part: « Masquer à
//! l'impression » and « Glisser vers la gauche » (§2.5).

use std::ops::Range;

use fmfind::sort::FoundSet;
use fmfind::summary::{groups, sort_keys};
use fmfind::{RecordId, Table};

use crate::layouts::{
    Bounds, Object, PART_BODY, PART_FOOTER, PART_HEADER, PART_SUB_SUMMARY_ABOVE,
    PART_SUB_SUMMARY_BELOW, PART_TRAILING_SUMMARY, Part,
};
use crate::scripts::FieldRef;

/// A part as the paginator sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum PartKind {
    Header,
    Body,
    /// A sub-summary printed before its group, by this field (type 3).
    LeadingSubSummary(String),
    /// A sub-summary printed after its group, by this field (type 5).
    TrailingSubSummary(String),
    /// The trailing grand summary (type 6).
    GrandSummary,
    Footer,
    /// Integration (module notes): page 1's header and footer, and the
    /// leading grand summary.
    TitleHeader,
    TitleFooter,
    LeadingGrandSummary,
    /// Any other part: not printed.
    Other(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReportPart {
    pub kind: PartKind,
    pub height: f64,
    /// « Saut de page avant chaque occurrence » (sub-summaries).
    pub page_break_before: bool,
}

/// The page and its printable area, in points (y going down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSetup {
    pub width: f64,
    pub height: f64,
    pub margin: f64,
}

impl Default for PageSetup {
    /// §2.3–2.4: A4 portrait, 12 points of margin on every side.
    fn default() -> Self {
        Self {
            width: 595.0,
            height: 842.0,
            margin: 12.0,
        }
    }
}

impl PageSetup {
    pub fn top(&self) -> f64 {
        self.margin
    }
    pub fn bottom(&self) -> f64 {
        self.height - self.margin
    }
}

/// What a placed part shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Placed {
    Header,
    Body(RecordId),
    /// A sub-summary by `field`: leading at its group's first record,
    /// trailing at its last.
    SubSummary {
        field: String,
        record: RecordId,
        leading: bool,
    },
    GrandSummary,
    Footer,
    /// Integration (module notes).
    TitleHeader,
    TitleFooter,
    LeadingGrandSummary,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedPart {
    pub placed: Placed,
    /// Its top, from the top of the page.
    pub y: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// From 1 (`{{NuméroPage}}`, `Get ( PageNumber )`).
    pub number: usize,
    pub parts: Vec<PlacedPart>,
}

impl Page {
    /// The records whose body is on this page.
    pub fn records(&self) -> Vec<RecordId> {
        self.parts
            .iter()
            .filter_map(|p| match p.placed {
                Placed::Body(r) => Some(r),
                _ => None,
            })
            .collect()
    }
}

/// A layout's parts, top to bottom, for [`paginate`], by type (§2.5).
/// `field` names a sub-summary's sort field; a sub-summary without one
/// is [`PartKind::Other`].
pub fn report_parts(parts: &[Part], field: impl Fn(FieldRef) -> Option<String>) -> Vec<ReportPart> {
    parts
        .iter()
        .map(|p| {
            let k = p.kind().unwrap_or(0);
            let sub = || p.sort_field().and_then(&field);
            let kind = match k {
                PART_HEADER => PartKind::Header,
                PART_BODY => PartKind::Body,
                PART_FOOTER => PartKind::Footer,
                PART_TRAILING_SUMMARY => PartKind::GrandSummary,
                PART_SUB_SUMMARY_ABOVE => {
                    sub().map_or(PartKind::Other(k), PartKind::LeadingSubSummary)
                }
                PART_SUB_SUMMARY_BELOW => {
                    sub().map_or(PartKind::Other(k), PartKind::TrailingSubSummary)
                }
                _ => PartKind::Other(k),
            };
            ReportPart {
                kind,
                height: p.height().unwrap_or(0.0),
                page_break_before: p.page_break_before(),
            }
        })
        .collect()
}

/// A sub-summary to print, with the found set's groups by its field.
struct Sub<'a> {
    field: &'a str,
    height: f64,
    page_break: bool,
    leading: bool,
    groups: Vec<Range<usize>>,
}

/// Splits `found` into pages (module notes). An empty found set gives one
/// page with its header, grand summary and footer (🔸).
pub fn paginate<T: Table + ?Sized>(
    parts: &[ReportPart],
    table: &T,
    found: &FoundSet,
    setup: &PageSetup,
) -> Vec<Page> {
    let records = &found.records;
    let height = |k: &PartKind| parts.iter().find(|p| &p.kind == k).map(|p| p.height);
    let header = height(&PartKind::Header).map(|h| (Placed::Header, h));
    let body = height(&PartKind::Body);
    let footer = height(&PartKind::Footer).map(|h| (Placed::Footer, h));
    let grand = height(&PartKind::GrandSummary);
    let leading = height(&PartKind::LeadingGrandSummary);
    let title_header = height(&PartKind::TitleHeader).map(|h| (Placed::TitleHeader, h));
    let title_footer = height(&PartKind::TitleFooter).map(|h| (Placed::TitleFooter, h));
    // Page `n`'s header and footer: the title ones on page 1.
    let head = |n: usize| {
        if n == 1 {
            title_header.clone().or(header.clone())
        } else {
            header.clone()
        }
    };
    let foot = |n: usize| {
        if n == 1 {
            title_footer.clone().or(footer.clone())
        } else {
            footer.clone()
        }
    };
    // Records stop above the footer.
    let limit = |n: usize| setup.bottom() - foot(n).map_or(0.0, |f| f.1);
    // Sub-summaries with their groups; none when the found set is not
    // sorted by their field.
    let keys = sort_keys(found);
    let subs: Vec<Sub> = parts
        .iter()
        .filter_map(|p| {
            let (field, leading) = match &p.kind {
                PartKind::LeadingSubSummary(f) => (f.as_str(), true),
                PartKind::TrailingSubSummary(f) => (f.as_str(), false),
                _ => return None,
            };
            Some(Sub {
                field,
                height: p.height,
                page_break: p.page_break_before,
                leading,
                groups: groups(table, records, keys, field)?,
            })
        })
        .collect();

    let mut pages = vec![new_page(1, head(1), setup)];
    // Places a part; `brk` starts a new page unless this one is empty.
    let mut place = |placed, h: f64, brk: bool| {
        let fits = pages.last().is_some_and(|p| {
            // ponytail: a part taller than the printable area is placed
            // alone and overflows, instead of looping (🔸).
            let alone = p
                .parts
                .iter()
                .all(|x| matches!(x.placed, Placed::Header | Placed::TitleHeader));
            alone || (!brk && next_y(p, setup) + h <= limit(p.number))
        });
        if !fits {
            let n = pages.len() + 1;
            pages.push(new_page(n, head(n), setup));
        }
        let Some(page) = pages.last_mut() else {
            return;
        };
        let y = next_y(page, setup);
        page.parts.push(PlacedPart {
            placed,
            y,
            height: h,
        });
    };
    // The sub-summaries on one side of record `i`.
    let place_subs =
        |i: usize, r: RecordId, leading: bool, place: &mut dyn FnMut(Placed, f64, bool)| {
            for s in subs.iter().filter(|s| s.leading == leading) {
                let at = |g: &Range<usize>| if leading { g.start } else { g.end - 1 };
                if let Some(n) = s.groups.iter().position(|g| at(g) == i) {
                    let placed = Placed::SubSummary {
                        field: s.field.to_string(),
                        record: r,
                        leading,
                    };
                    place(placed, s.height, s.page_break && n > 0);
                }
            }
        };
    if let Some(h) = leading {
        place(Placed::LeadingGrandSummary, h, false);
    }
    for (i, &r) in records.iter().enumerate() {
        place_subs(i, r, true, &mut place);
        if let Some(h) = body {
            place(Placed::Body(r), h, false);
        }
        place_subs(i, r, false, &mut place);
    }
    if let Some(h) = grand {
        place(Placed::GrandSummary, h, false);
    }
    for p in &mut pages {
        if let Some((placed, height)) = foot(p.number) {
            let y = limit(p.number);
            p.parts.push(PlacedPart { placed, y, height });
        }
    }
    pages
}

fn new_page(number: usize, header: Option<(Placed, f64)>, setup: &PageSetup) -> Page {
    let parts = header
        .map(|(placed, h)| PlacedPart {
            placed,
            y: setup.top(),
            height: h,
        })
        .into_iter()
        .collect();
    Page { number, parts }
}

/// Where the next part goes: below the last one.
fn next_y(page: &Page, setup: &PageSetup) -> f64 {
    page.parts.last().map_or(setup.top(), |p| p.y + p.height)
}

/// Text widths for sliding: fonts are out of scope, so the caller
/// measures. Any `Fn(&str) -> f64` is one.
pub trait Measure {
    fn width(&self, text: &str) -> f64;
}

impl<F: Fn(&str) -> f64> Measure for F {
    fn width(&self, text: &str) -> f64 {
        self(text)
    }
}

/// An object as printed: its id and bounds, in layout coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawn {
    pub id: u32,
    pub bounds: Bounds,
}

/// The objects of one placed part as printed (§2.5), in input order:
/// - one hidden when printing is not drawn, and keeps its place: the
///   others do not slide into its space (🔸, as observed);
/// - one that slides left shrinks to its content's width (`content`,
///   measured by `measure`, never wider than it was; unchanged when
///   `content` gives `None`), and moves with its nearest left neighbour
///   (vertically overlapping) keeping the original gap.
///
/// Objects without bounds are skipped.
pub fn print_objects<'a>(
    objects: impl IntoIterator<Item = &'a Object>,
    content: impl Fn(&Object) -> Option<String>,
    measure: &dyn Measure,
) -> Vec<Drawn> {
    let objs: Vec<(&Object, Bounds)> = objects
        .into_iter()
        .filter_map(|o| Some((o, o.bounds?)))
        .collect();
    let mut order: Vec<usize> = (0..objs.len()).collect();
    order.sort_by(|&a, &b| objs[a].1.left.total_cmp(&objs[b].1.left));
    let mut new: Vec<Bounds> = objs.iter().map(|o| o.1).collect();
    for (k, &i) in order.iter().enumerate() {
        let (o, orig) = objs[i];
        if !o.slides_left() || o.hidden_when_printing() {
            continue;
        }
        let mut b = orig;
        if let Some(t) = content(o) {
            b.right = b.left + measure.width(&t).min(orig.right - orig.left);
        }
        // ponytail: O(n²) neighbour scan; a part holds a few objects.
        let left = order[..k]
            .iter()
            .filter(|&&j| {
                let n = objs[j].1;
                n.right <= orig.left && n.top < orig.bottom && orig.top < n.bottom
            })
            .max_by(|&&a, &&b| objs[a].1.right.total_cmp(&objs[b].1.right));
        if let Some(&j) = left {
            let dx = new[j].right - objs[j].1.right;
            b.left += dx;
            b.right += dx;
        }
        new[i] = b;
    }
    objs.iter()
        .zip(new)
        .filter(|(o, _)| !o.0.hidden_when_printing())
        .map(|(o, bounds)| Drawn { id: o.0.id, bounds })
        .collect()
}
